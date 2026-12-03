# 設計決策記錄（ADR）

> 狀態：**全部已落地**（程式碼與測試存在，非提案）
> 目的：記錄每個核心機制的「選項、否決了什麼、代價」，讓後續修改與 code review 有判準。
> 讀者：要改核心行為的人、想知道「為什麼不是另一種寫法」的面試官。
> 本頁只寫決策；機制的逐步實作見 [`architecture.md`](architecture.md)，硬體事實見
> [`hardware-timing.md`](hardware-timing.md)。

格式固定六欄：**狀態 / 背景 / 選項 / 決定 / 代價 / 驗證**。沒有「代價」的決策不值得記錄。

| # | 決策 | 狀態 | 一句話代價 |
|---|---|---|---|
| [001](#adr-001-instruction-stepped-cpu--schedule_table) | instruction-stepped CPU + 凍結排程表 | 已定案 | 每個 opcode 的存取順序手寫 |
| [002](#adr-002-mappervariant-靜態分派) | `MapperVariant` enum 靜態分派 | 已定案 | 新增 mapper 要改三個地方 |
| [003](#adr-003-單一持有者匯流排無-refcell) | 單一持有者匯流排（無 `RefCell`） | 已定案 | mapper 寫入不能直接碰 PPU → 需要 004 |
| [004](#adr-004-chr-refresh-on-write--dirty-mask) | CHR refresh-on-write + dirty mask | 已定案 | 多一份 8 KiB 副本與同步約定 |
| [005](#adr-005-存檔格式版本化--單一-codec) | 存檔格式版本化 + 單一 codec | 已定案 | 欄位順序手動維護、改格式要 bump |
| [006](#adr-006-測試-harness-不上傳ci-只驗-lint) | 測試 harness 不上傳、CI 只驗 lint | 已定案 | **CI 沒有行為測試** |
| [007](#adr-007-用-lint-取代註解) | 用 lint 取代註解式規範 | 已定案 | 523 條歷史註解待清理 |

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
- **決定**：1。
- **代價**：每個 handler 的存取順序是手寫的，改順序要重跑 `regenerate_schedule_table`；
  跨 frame 的 dot 解析度不是靠 cycle-stepped，而是靠 `89342 mod 3 = 2` 的相位滑動
  （見 `hardware-timing.md` §1）。
- **驗證**：`schedule_table_matches_handlers`（256 個 opcode）；blargg `instr_timing`、
  `ppu_vbl_nmi` 全數通過。選項 3 被否決的硬理由：PPU/APU 的讀取本身有破壞性副作用
  （清 VBL、清 IRQ、推進 `v`），`peek` 會讀錯狀態，真讀則會重複副作用。

## ADR-002 MapperVariant 靜態分派

- **狀態**：已定案
- **背景**：9 種 mapper，`read_prg`/`read_chr` 在每個 CPU cycle 與每個 PPU fetch 都會被呼叫。
- **選項**：
  1. `enum MapperVariant` + `delegate!` 巨集（編譯期展開成 `match`）。
  2. `Box<dyn Mapper>`（動態分派）。
  3. 泛型單態化（每個 mapper 一種 `Console` 型別）。
- **決定**：1。
- **代價**：新增 mapper 要同步改 `MapperVariant`、`delegate!`、`rom.rs` 的 id 對應三處；
  選項 3 被否決是因為它會把 mapper 型別參數擴散到整個 `NesConsole`，測試與平台層都要泛型化。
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
- **決定**：1。
- **代價**：borrow 期間不能回呼。最明顯的後果是 PPU 不能直接向 mapper 要 CHR byte，
  只能持有副本並在寫入後同步 → 這條直接導致 ADR-004；代價是每個 cycle 都沒有執行期
  borrow 檢查，也不會有 `BorrowMutError`。
- **驗證**：編譯期 borrow 檢查即證明；執行期無 panic 路徑（`unwrap_used`/`expect_used`
  在生產碼為 deny）。

## ADR-004 CHR refresh-on-write + dirty mask

- **狀態**：已定案（完整版：[`chr-banking.md`](chr-banking.md)）
- **背景**：PPU 持有一份 8 KiB CHR 副本（ADR-003 的後果），mapper 換 bank 後副本會過期。
- **選項**：
  1. fetch-through：渲染時直接向 mapper 要 byte（`ChrSource`）。
  2. refresh-on-write：mapper 寫入後立刻把映射抄回 `ppu.chr_ram`。
  3. 只在開機時抄一次（最初的做法）。
- **決定**：2，並用 `take_chr_dirty_blocks()` 把每次同步縮到 1 KiB 粒度。
- **代價**：多一份 8 KiB 副本；dirty mask 由 mapper 負責（預設 `0xFF` 全抄，忘記覆寫只會變慢、
  不會變錯）；選項 1 被否決的實證是 **Mario 標題畫面 logo 消失且原因不明**——會讓 golden
  退化的架構，比多一次 memcpy 更貴。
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
- **決定**：2。
- **代價**：欄位順序要手動維持；任何格式變更都要 bump 版本並保留舊版載入分支（目前
  `0x01`–`0x04`）；選項 1 被否決是因為它必須新增依賴（`AGENTS.md` §5 不新增 crate），
  且跨版本可讀性一樣要自己處理。
- **驗證**：`save_load_save_is_byte_identical`、`loaded_state_resumes_identically_on_a_fresh_console`
  （只載回原本那台主機測不出漏存欄位）、`state_format_is_pinned`（長度 20917、FNV-1a
  12664245174736396932）、9 個 mapper 的 round-trip 測試。

## ADR-006 測試 harness 不上傳、CI 只驗 lint

- **狀態**：已定案
- **背景**：`testing/` 依賴 `nes-test-roms-master/`（版權與體積），且 harness 需要讀
  `NesConsole` 的私有 bus 狀態；公開 repo 不適合帶這些檔案。
- **選項**：
  1. 全部上傳，CI 跑完整測試。
  2. harness 留本機；CI 只跑 fmt / clippy / 政策掃描 / 編譯。
  3. 只把「不依賴私有狀態」的測試搬進 `src/` 並上傳（曾實作 4 個測試進 CI）。
- **決定**：2；選項 3 一度採用，之後因「測試檔不上傳」的決定撤回。
- **代價**：**CI 沒有任何行為測試**。CI 綠燈只證明「編譯得過、格式與 lint 正確」，
  不證明模擬器行為正確；行為驗證必須在本機跑 `scripts/verify.ps1 -Full`（56 個單元/契約
  測試 + 63 個 ROM 回歸）。這個限制是刻意的，不是疏漏。
- **驗證**：本機 56 + 63 全綠；CI 的 workflow 只包含 fmt、clippy、兩個政策掃描、`cargo test`（0 tests）。

## ADR-007 用 lint 取代註解

- **狀態**：已定案（執行細節見 [`AGENTS.md`](../AGENTS.md)）
- **背景**：寫在文件裡的「請勿這樣寫」會腐爛；agent 與人都會挑最省力的解讀
  （刪註解、加 `#[allow]`）。
- **選項**：
  1. 靠 code review 檢查風格。
  2. 把規則變成 lint（`Cargo.toml` 的 `[lints]`）＋單一例外形式 `#[expect(lint, reason)]`
     ＋腳本掃描無法用 lint 表達的規則。
  3. 在文件寫更嚴格的規範。
- **決定**：2。
- **代價**：規則必須「加入當天就全綠」才不會被例外淹沒（一次套用 `deny(unwrap, expect)`
  曾產生 123 個警告，其中 119 個在測試碼）；`#[expect]` 仍是人工例外，需要寫理由；
  **目前 `src/` 仍有 453 條 `//` 註解**（裝飾性橫幅已移除，其餘多為硬體事實與測試依據）。
  這條規則現在不是 prose：`verify.ps1` 與 CI 的 comment ratchet 以
  `.github/comment-baseline.txt` 鎖住上限，只准往下調。
- **驗證**：`scripts/verify.ps1` 的五個階段（fmt / clippy / 兩個掃描 / 測試）；
  `clippy::pedantic` 全組 852 條與 `restriction` 全組 6364 條已實測並明確拒絕，
  理由記錄在 `AGENTS.md` §8。

---

## 維護規則

1. 新增決策時，先寫「否決了什麼」與「代價」；寫不出來代表還沒想清楚，先不要記。
2. 決策被推翻時不要刪除，把狀態改成「已被 ADR-00N 取代」並保留原因。
3. 有量測才寫數字；沒有量測就寫「未量測」。
