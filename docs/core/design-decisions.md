# 設計決策記錄（ADR）

> 狀態：**全部已落地**（程式碼與測試存在，非提案）
> 目的：記錄每個核心機制的「選項、否決了什麼、代價」，讓後續修改與 code review 有判準。
> 讀者：要改核心行為的人、想知道「為什麼不是另一種寫法」的面試官。
> 本頁只寫決策；機制的逐步實作見 [`architecture.md`](architecture.md)，硬體事實見
> [`hardware-timing.md`](hardware-timing.md)。

格式固定六欄：**狀態 / 背景 / 選項 / 決定與理由 / 代價 / 驗證**。沒有「代價」的決策不值得記錄。

| # | 決策 | 狀態 | 一句話代價 |
|---|---|---|---|
| [001](#adr-001-instruction-stepped-cpu--schedule_table) | instruction-stepped CPU + 凍結排程表 | 已定案 | 每個 opcode 的存取順序手寫 |
| [002](#adr-002-mappervariant-靜態分派) | `MapperVariant` enum 靜態分派 | 已定案 | 新增 mapper 要改三個地方 |
| [003](#adr-003-單一持有者匯流排無-refcell) | 單一持有者匯流排（無 `RefCell`） | 已定案 | mapper 寫入不能直接碰 PPU → 需要 004 |
| [004](#adr-004-chr-refresh-on-write--dirty-mask) | CHR refresh-on-write + dirty mask | 已定案 | 多一份 8 KiB 副本與同步約定 |
| [005](#adr-005-存檔格式版本化--單一-codec) | 存檔格式版本化 + 單一 codec | 已定案 | 欄位順序手動維護、改格式要 bump |
| [006](#adr-006-測試-harness-不上傳ci-只驗-lint) | 測試 harness 不上傳、CI 只驗 lint | 已被 ADR-010 取代 | CI 沒有行為測試（已改公開 56 個快速測試） |
| [007](#adr-007-用-lint-取代註解) | 用 lint 取代註解式規範 | 已定案 | 453 條歷史註解待清理 |
| [008](#adr-008-平台無關核心邊界與-cartridge-黑盒) | 平台無關核心邊界 + `Cartridge` 黑盒 | 已定案 | 前端需自己搬運畫面、音訊與按鍵狀態 |
| [009](#adr-009-音訊佇列回饋的-600988-hz-畫面節奏) | 音訊佇列回饋的 60.0988 Hz 畫面節奏 | 已定案 | 60 Hz 螢幕每 ~10 秒重複一格；無自動回歸測試 |
| [010](#adr-010-公開-testing-單元測試移除-local_harnessrom-留本機) | 公開 `testing/` 單元測試（移除 `local_harness`），ROM 留本機 | 已定案 | 63 個 ROM 回歸仍須本機放齊 ROM 手動跑 `--ignored` |

---

## ADR-001 instruction-stepped CPU + schedule_table

- **狀態**：已定案（禁區，見 `hardware-timing.md` §7 第 6 條）
- **背景**：需要通過 `ppu_vbl_nmi` 這類 1-dot 解析度的測試，但不想付 micro-op 模型的
  複雜度與執行成本。
- **選項**：
  1. instruction-stepped：一條指令內依序呼叫 `bus.read`/`bus.write`，每次存取先 tick
     1 CPU cycle，剩餘內部 cycle 最後補齊；用 `testing/schedule_table.rs` 凍結 256 個
     opcode 的存取形狀。
  2. micro-op / master clock 狀態機：每個 cycle 一個狀態。
  3. record-and-replay：先 `peek` 錄製存取、再無副作用重放。
- **決定與理由**：選 1。handler 讀起來像線性資料流且足以通過全部 timing 測試；否決 2 是為了避免每個 cycle 狀態機的複雜度與執行成本；否決 3 的硬理由是 PPU/APU 的讀取本身有破壞性副作用（清 VBL、清 IRQ、推進 `v`），`peek` 會讀錯狀態、真讀則會重複副作用。
- **代價**：每個 handler 的存取順序是手寫的，改順序要重跑 `regenerate_schedule_table`；
  跨 frame 的 dot 解析度不是靠 cycle-stepped，而是靠 `89342 mod 3 = 2` 的相位滑動
  （見 `hardware-timing.md` §1）。
- **驗證**：`schedule_table_matches_handlers`（256 個 opcode）；blargg `instr_timing`、
  `ppu_vbl_nmi` 全數通過。

## ADR-002 MapperVariant 靜態分派

- **狀態**：已定案
- **背景**：9 種 mapper，`read_prg`/`read_chr` 在每個 CPU cycle 與每個 PPU fetch 都會被呼叫。
- **選項**：
  1. `enum MapperVariant` + `delegate!` 巨集（編譯期展開成 `match`）。
  2. `Box<dyn Mapper>`（動態分派）。
  3. 泛型單態化（每個 mapper 一種 `Console` 型別）。
- **決定與理由**：選 1。熱路徑無 vtable 且 `match` 窮舉由編譯器把關；否決 2 是避免熱路徑動態分派與 lifetime 傳染；否決 3 是因為它會把 mapper 型別參數擴散到整個 `NesConsole`，測試與平台層都要泛型化。
- **代價**：新增 mapper 要同步改 `MapperVariant`、`delegate!`、`rom.rs` 的 id 對應三處。
- **驗證**：熱路徑無 vtable；9 個 mapper 的 save/load round-trip 測試；新增 mapper 時漏改任何
  一處都是編譯錯誤（`match` 窮舉）。

## ADR-003 單一持有者匯流排（無 RefCell）

- **狀態**：已定案
- **背景**：CPU、PPU、APU、mapper 互相需要對方的狀態（CPU 讀 PPU 暫存器、PPU 需要 CHR、
  mapper 需要 IRQ 線）。
- **選項**：
  1. `MainBus` 直接擁有 PPU/APU/RAM/mapper，對外只給 `&mut self`。
  2. `Rc<RefCell<...>>` 共享可變（PPU 直接呼叫 mapper）。
  3. 事件隊列／訊息傳遞。
- **決定與理由**：選 1。由編譯期 borrow 檢查保證唯一可變所有權，每個 cycle 沒有執行期 borrow 檢查成本，也不會出現 `BorrowMutError` panic；否決 2 是為避免 `Rc<RefCell<_>>` 執行期借用檢查與熱路徑崩潰風險；否決 3 會打散同步的 CPU/PPU/APU 逐 cycle 時序。
- **代價**：borrow 期間不能回呼。最明顯的後果是 PPU 不能直接向 mapper 要 CHR byte，
  只能持有副本並在寫入後同步 → 這條直接導致 ADR-004。
- **驗證**：編譯期 borrow 檢查即證明；執行期無 panic 路徑（`unwrap_used`/`expect_used`
  在生產碼為 deny）。

## ADR-004 CHR refresh-on-write + dirty mask

- **狀態**：已定案（完整版：[`chr-banking.md`](chr-banking.md)）
- **背景**：PPU 持有一份 8 KiB CHR 副本（ADR-003 的後果），mapper 換 bank 後副本會過期。
- **選項**：
  1. fetch-through：渲染時直接向 mapper 要 byte（`ChrSource`）。
  2. refresh-on-write：mapper 寫入後立刻把映射抄回 `ppu.chr_ram`。
  3. 只在開機時抄一次（最初的做法）。
- **決定與理由**：選 2，並用 `take_chr_dirty_blocks()` 把每次同步縮到 1 KiB 粒度。寫入當下即更新副本可正確支援 mid-frame 換 bank；否決 1 的實證是 **Mario 標題畫面 logo 消失且原因不明**——會讓 golden 退化的架構比多一次 memcpy 更貴；否決 3 無法應付 MMC3 等遊戲在運行中切換 CHR bank。
- **代價**：多一份 8 KiB 副本；dirty mask 由 mapper 負責（預設 `0xFF` 全抄，忘記覆寫只會變慢、
  不會變錯）。
- **驗證**：`chr_refresh_only_copies_banks_a_write_can_touch`、FME-7 的 block 測試、
  golden frames 不變；MMC3 量測 Kirby 3.87 → 2.72 ms（−29%，release / headless / 1200 frames）。

## ADR-005 存檔格式版本化 + 單一 codec

- **狀態**：已定案
- **背景**：存檔原本由三個地方各自手寫 offset（`nes.rs`、`apu.rs`、各 mapper），
  `apu::load_state` 長到 347 行；且 **PPU 的 `ctrl`/`status`/`mask` 從未寫入檔案**，
  重新啟動後按 F7 會得到整幀全黑。
- **選項**：
  1. serde + bincode 等現成序列化。
  2. 手寫 `Writer`/`Reader`（`src/state.rs`）＋版本 byte ＋格式 pin 測試。
  3. 維持各模組自理。
- **決定與理由**：選 2。單一 codec 消除重複手寫 offset 與截斷 panic 風險，且配合 format pin 可立刻抓出讀寫不對稱；否決 1 是因為必須新增依賴（`AGENTS.md` §5 不新增 crate），且跨版本相容仍得自己維護；否決 3 已證實會造成 347 行脆弱載入碼與漏存 `PPUMASK` 這類隱性 bug。
- **代價**：欄位順序要手動維持；任何格式變更都要 bump 版本並保留舊版載入分支（目前
  `0x01`–`0x04`）。
- **驗證**：`save_load_save_is_byte_identical`、`loaded_state_resumes_identically_on_a_fresh_console`
  （只載回原本那台主機測不出漏存欄位）、`state_format_is_pinned`（長度 20917、FNV-1a
  12664245174736396932）、9 個 mapper 的 round-trip 測試。

## ADR-006 測試 harness 不上傳、CI 只驗 lint

- **狀態**：已被 [ADR-010](#adr-010-公開-testing-單元測試移除-local_harnessrom-留本機) 取代（原為避免上傳第三方 ROM 連帶隱藏整個 `testing/`；實務上 56 個單元／契約測試不依賴 ROM，已移除 `local_harness` 並改由 CI 直接執行）
- **背景**：`testing/` 依賴 `nes-test-roms-master/`（版權與體積），且 harness 需要讀
  `NesConsole` 的私有 bus 狀態；公開 repo 不適合帶這些檔案。
- **選項**：
  1. 全部上傳，CI 跑完整測試。
  2. harness 留本機；CI 只跑 fmt / clippy / 政策掃描 / 編譯。
  3. 只把「不依賴私有狀態」的測試搬進 `src/` 並上傳（曾實作 4 個測試進 CI）。
- **決定與理由**：選 2。兼顧公開 repo 不夾帶第三方 ROM／測試碼與私有 bus 狀態的測試能力；否決 1 是因 ROM 版權與體積不適合公開上傳；選項 3 一度採用，之後因「測試檔不進公開 `src/`」的決定撤回。
- **代價**：**CI 沒有任何行為測試**。CI 綠燈只證明「編譯得過、格式與 lint 正確」，
  不證明模擬器行為正確；行為驗證必須在本機跑 `scripts/verify.ps1 -Full`（56 個單元/契約
  測試 + 63 個 ROM 回歸）。這個限制是刻意的，不是疏漏。
- **驗證**：本機 56 + 63 全綠；CI 的 workflow 只包含 fmt、clippy、三個政策掃描、`cargo test`（0 tests）。

## ADR-007 用 lint 取代註解

- **狀態**：已定案（執行細節見 [`AGENTS.md`](../../AGENTS.md)）
- **背景**：寫在文件裡的「請勿這樣寫」會腐爛；agent 與人都會挑最省力的解讀
  （刪註解、加 `#[allow]`）。
- **選項**：
  1. 靠 code review 檢查風格。
  2. 把規則變成 lint（`Cargo.toml` 的 `[lints]`）＋單一例外形式 `#[expect(lint, reason)]`
     ＋腳本掃描無法用 lint 表達的規則。
  3. 在文件寫更嚴格的規範。
- **決定與理由**：選 2。將規則交給編譯器與腳本強制執行，並用 `#[expect]` 讓例外在不再觸發時自動過期；否決 1 與 3 是因為人工 review 與純散文規範都會隨時間腐爛，且容易被最省力的解讀繞過。
- **代價**：規則必須「加入當天就全綠」才不會被例外淹沒（一次套用 `deny(unwrap, expect)`
  曾產生 123 個警告，其中 119 個在測試碼）；`#[expect]` 仍是人工例外，需要寫理由；
  **目前 `src/` 仍有 453 條 `//` 註解**（裝飾性橫幅已移除，其餘多為硬體事實與測試依據）。
  這條規則現在不是 prose：`verify.ps1` 與 CI 的 comment ratchet 以
  `.github/comment-baseline.txt` 鎖住上限，只准往下調。
- **驗證**：`scripts/verify.ps1` 的六個階段（fmt / clippy / 三個政策掃描 / 測試）；
  `clippy::pedantic` 全組 852 條與 `restriction` 全組 6364 條已實測並明確拒絕，
  理由記錄在 `AGENTS.md` §8。

## ADR-008 平台無關核心邊界與 Cartridge 黑盒

- **狀態**：已定案（分層細節見 [`architecture.md`](architecture.md) §1、§2.4）
- **背景**：模擬器同時需要服務 `minifb` 視窗、headless 模式、本機測試 harness（`testing/`）與未來的桌面 UI 前端（如 GPUI）；若把視窗、鍵盤、音效裝置或 iNES 檔案解析混進核心，每次換前端或跑測試都會互相牽扯並產生重複實作。
- **選項**：
  1. 平台 I/O 只留在 `main.rs`、`window.rs`、`pacer.rs` 與 `audio.rs`；`NesConsole`（`nes.rs`）只接受 `Cartridge` 黑盒，對外暴露 `step_frame`、`read_frame_buffer`、`drain_audio_samples`、`set_button`、`reset`、`save_state`/`load_state`、`save_battery`。
  2. 讓 `NesConsole` 直接持有視窗與音訊輸出、或直接依賴檔案路徑載入 ROM。
  3. 用 trait 抽象視窗／音訊／鍵盤並注入 `NesConsole` 內部。
- **決定與理由**：選 1。單向資料流（外部驅動核心、拉取畫面與音訊）讓 `minifb`、`--headless`、134 片 ROM 回歸與未來 GPUI 前端都能零改動共用同一顆核心，且 battery save（`.sav`）與 iNES 解析集中在 `Cartridge` 一處，避免各前端重複實作；否決 2 是因為會把平台依賴綁死在核心並阻礙 headless 測試；否決 3 是因為反轉控制會增加多餘 trait 與生命週期複雜度（違反 `AGENTS.md` §5 抽象預算）。
- **代價**：前端必須自己負責主迴圈、像素縮放、按鍵輪詢與定時呼叫 `save_battery()`；核心不主動推播畫面或聲音事件。
- **驗證**：`--headless` 模式與 `testing/` 全 56 + 63 項測試在不開啟視窗與音訊裝置下通過；`battery_save_round_trips`、`unsupported_mapper_is_a_load_error_not_a_panic`。

## ADR-009 音訊佇列回饋的 60.0988 Hz 畫面節奏

- **狀態**：已定案（機制與數據見 [`architecture.md`](architecture.md) §2.6；未來 GPUI 雙執行緒銜接見 [`Rust_UI/adr-and-spikes.md`](../Rust_UI/adr-and-spikes.md#ui-adr-003-600988-hz-音訊時鐘-worker-與有界覆寫槽)）
- **背景**：NTSC NES 幀率為 60.0988 Hz（16.639 ms），且音訊裝置實際取樣率與名目 44100 Hz 存在微小漂移；舊版直接在 `AudioOut::append` 裡 `while sink.len() > 2 { sleep(1ms) }`，導致 Windows 粗粒度 sleep 與 16.6 ms buffer 邊界疊加出嚴重抖動。
- **選項**：
  1. 以音訊佇列深度（`TARGET_QUEUED_FRAMES = 3`）微調 frame 週期（每幀 ±40 µs，夾在 16.2–17.1 ms），搭配 `timeBeginPeriod(1)` ＋ sleep 後 spin 最後 2 ms；`AudioOut::append` 永不阻塞（超過 6 個 buffer 才丟棄緊急閥）；落後時直接重同步不補幀暴衝。
  2. 繼續以音訊佇列阻塞 sleep 限速。
  3. 綁定顯示器 60.0 Hz VSync 作為時鐘。
- **決定與理由**：選 1。將音訊裝置視為真實時鐘但把等待權留給精細 pacer，在不改變遊戲速度的前提下吸收時鐘漂移並消除抖動；否決 2 是因為實測 p50 高達 19.41 ms、p90 21.09 ms，且每幾格出現 1.9 ms 暴衝；否決 3 是因為 `minifb` 不提供 vsync，且 60.0 Hz 螢幕與 60.0988 Hz 硬體頻率不同步，若硬綁 VSync 會拖慢音訊並導致斷音。
- **代價**：60.0 Hz 螢幕與 60.0988 Hz 的更新率差會使 DWM 每約 10 秒重複顯示一格；最後 2 ms spin 佔用少量 CPU（單核約 29%）；目前 pacing 僅靠人工量測，尚無自動回歸測試（記於 [`verification.md`](../verification/verification.md) §2）。
- **驗證**：Mario 20 秒實測 p50 = 16.62 ms、p99 = 18.44 ms、最大 20.45 ms（對比修正前 p50 = 19.41 ms、p90 = 21.09 ms），音訊佇列穩定維持在 2–4 個 buffer。

## ADR-010 公開 `testing/` 單元測試（移除 `local_harness`），ROM 留本機

- **狀態**：已定案（取代 [ADR-006](#adr-006-測試-harness-不上傳ci-只驗-lint)）
- **背景**：ADR-006 以 `local_harness` feature 隱藏整個 `testing/`，導致 CI 永遠只有 0 tests，且本機與文件到處都要帶 `--features local_harness`；但 `testing/` 中 56 個單元／契約測試完全不依賴第三方版權 ROM，只有標記 `#[ignore]` 的 63 個 ROM/golden 測試需要 `nes-test-roms-master/`。
- **選項**：
  1. 移除 `local_harness` feature，全數改為標準 `#[cfg(test)]`，公開 `testing/*.rs` 與 `testing/golden_frames.txt`（繼續 gitignore `nes-test-roms-master/`、`*.nes`、`testing/scripts/` 與第三方說明檔），讓 CI 直接執行 `cargo test`。
  2. 維持 `local_harness` 與 ADR-006，讓 CI 繼續維持 0 tests。
  3. 徹底刪除 `src/` 中的測試掛載，改寫為外部 `tests/` 整合測試。
- **決定與理由**：選 1。在不涉及 ROM 版權且不破壞私有欄位存取能力的前提下，讓 GitHub Actions 與任何 `git clone` 都能直接以 `cargo test` 跑完 56 個核心契約測試（存檔 pin、9 個 mapper round-trip、256 opcode 排程表、中斷 poll），同時移除非標準 feature 旗標；否決 2 是避免 CI 缺乏行為驗證；否決 3 是因改為黑盒整合測試需額外暴露大量核心內部欄位或 `lib.rs`。
- **代價**：63 個依賴版權 ROM 的回歸測試仍標記 `#[ignore]`，CI 不執行，改動硬體時序時仍須在本機跑 `scripts/verify.ps1 -Full`。
- **驗證**：`Cargo.toml` 與 `src/` 零 `local_harness` 殘留；`cargo clippy --all-targets -- -D warnings` 與 `.github/workflows/verify.yml`（含 `cargo test --locked`）覆蓋全部 56 個快速測試。

---

## 維護規則

1. 新增決策時，先寫「否決了什麼」與「代價」；寫不出來代表還沒想清楚，先不要記。
2. 決策被推翻時不要刪除，把狀態改成「已被 ADR-00N 取代」並保留原因。
3. 有量測才寫數字；沒有量測就寫「未量測」。
