# Rust_UI 提案 ADR 與實作前 Spike 清單

> 狀態：**全部為提案中／待 Spike 驗證**（尚未實作或定案）
>
> 格式沿用 [`docs/core/design-decisions.md`](../core/design-decisions.md) 的六欄規範：**狀態 / 背景 / 選項 / 決定與理由 / 代價 / 驗證**。

| # | 決策 | 狀態 | 一句話代價 |
| --- | --- | --- | --- |
| [UI-001](#ui-adr-001-workspace-整合邊界與-crate-拆分) | 前端隔離邊界（Workspace Crate vs Feature） | 待決策 | 若不拆 crate 則靠編譯速度與 feature 換取單一專案簡潔 |
| [UI-002](#ui-adr-002-gpui-來源與元件庫選型) | GPUI 依賴來源與 `gpui-component` 選型 | 待 Spike | 鎖定單一分支與 pre-1.0 升級需人工驗證 |
| [UI-003](#ui-adr-003-600988-hz-音訊時鐘-worker-與有界覆寫槽) | 60.0988 Hz 音訊時鐘 Worker + 有界覆寫槽 | 提案中 | UI 可能跳幀（但不拖慢遊戲速度或音訊） |
| [UI-004](#ui-adr-004-stage-1-採-bgraframe-與-renderimage-呈現) | 先用 `BgraFrame` + `RenderImage`，再視數據升級 GPU Surface | 待 Spike | 多一次 CPU `0x00RRGGBB` → BGRA 轉換與 Atlas 上傳 |
| [UI-005](#ui-adr-005-第一版不做內建-ai-ui-與優先建驗證迴圈) | 第一版不做產品內建 AI UI，先建測試與截圖驗證迴圈 | 提案中 | 第一版無自然語言診斷面板 |
| [UI-006](#ui-adr-006-windows-桌面版採單檔-portable-exe-優先) | Windows 桌面版採無黑窗單檔 Portable `.exe` 優先 | 提案中 | 第一版不含安裝程式與自動 `.nes` 副檔名註冊 |

---

## UI-ADR-001 Workspace 整合邊界與 Crate 拆分

- **狀態**：待決策（實作前須依 [`AGENTS.md`](../../AGENTS.md) §6 與人類確認）
- **背景**：[`Cargo.toml`](../../Cargo.toml) 目前為單一 binary crate（`minifb` + `rodio`），[`AGENTS.md`](../../AGENTS.md) §5 禁止未經確認新增依賴，且 [ADR-008](../core/design-decisions.md#adr-008-平台無關核心邊界與-cartridge-黑盒) 要求核心不碰平台 I/O；而 GPUI 編譯體積與依賴樹較重。
- **選項**：
  1. 改為 Cargo Workspace：主模擬器核心抽成共用 crate（或維持 root binary + lib 邊界），GPUI 前端放獨立成員 crate（例如 `crates/nes-gpui`），核心預設不編譯 GPUI。
  2. 單一 crate 內以 Cargo feature（`--features gpui-ui`）切換，共用 `NesConsole` 模組。
  3. 複製或另起獨立 repo，透過路徑依賴連結本專案。
- **決定與理由**：待拍板（傾向選 1）。獨立成員 crate 讓 [`scripts/verify.ps1`](../../scripts/verify.ps1) 的日常核心回歸與 blargg ROM 測試不必每次連結 GPUI；不優先選 2 是因單一 crate 的 `Cargo.toml` 仍會耦合重量級 UI 依賴；不優先選 3 是為避免跨 repo 版本同步困難。
- **代價**：選項 1 需在 `Rust_Nes` 暴露最小 `lib.rs` 或把 `NesConsole` 模組群抽出，與 [`AGENTS.md`](../../AGENTS.md) §7「目前無 `lib.rs`」現況有差異，因此必須明確批准才可調整。
- **驗證**：核心 `scripts/verify.ps1 -Full` 編譯與執行時間不因引入 GPUI 而退化；`core_bridge` 在無 `gpui` 依賴下可單獨 `cargo check`。

## UI-ADR-002 GPUI 來源與元件庫選型

- **狀態**：待 Spike
- **背景**：GPUI 處於 pre-1.0 且與 Zed 主倉綁定，2026 年存在 Zed git tag、`gpui-unofficial` 追蹤包、以及 `open-gpui` / `GPUI-CE` 等社群分支；同時手寫桌面捲軸、Dock 與 Command Palette 成本高。
- **選項**：
  1. 鎖定 Zed git tag / `gpui-unofficial` + `gpui-component`（搭配 `Cargo.lock` 固定）。
  2. 使用獨立分支 `open-gpui` / `GPUI-CE` + 自製最小元件。
  3. 不使用元件庫，全部用原生 `gpui` `div()` / `canvas()` 手刻。
- **決定與理由**：待 Spike-2 實測 Windows 11 建置與穩定性後拍板（傾向選 1）。優先沿用 Zed 主線修復與 `gpui-component` 現成桌面元件以降低重造輪子成本；暫不選 2/3 是避免維護獨立社群分支差異或從零手刻捲軸、Dock 與 Command Palette。
- **代價**：選 Zed 追蹤路徑需承擔跟隨上游 API 調整的維護成本；選 `gpui-component` 則同時引入較大依賴樹。
- **驗證**：在乾淨 Windows 環境 `cargo build` 成功，且能開啟視窗、接收鍵盤事件與顯示中文／等寬字型。

## UI-ADR-003 60.0988 Hz 音訊時鐘 Worker 與有界覆寫槽

- **狀態**：提案中
- **背景**：NES 硬體幀率為 60.0988 Hz，且現有 [`src/pacer.rs`](../../src/pacer.rs) 依 [ADR-009](../core/design-decisions.md#adr-009-音訊佇列回饋的-600988-hz-畫面節奏) 靠 [`AudioOut::TARGET_QUEUED_FRAMES`](../../src/audio.rs#L19-L23) 微調幀間隔以吸收音訊時鐘誤差。GPUI 視窗迴圈受 OS 合成、VSync 與 Windows modal 拖曳影響。
- **選項**：
  1. 獨立 Worker Thread 執行 `NesConsole::step_frame()` 與 `AudioOut`，透過最新覆寫槽傳送 `Arc<BgraFrame>` 並呼叫 `cx.notify()`。
  2. 在 GPUI UI Thread 用計時器驅動 `step_frame()`。
- **決定與理由**：選 1。模擬時序與音訊緩衝與 OS UI 迴圈解耦，拖曳視窗或螢幕 60.0 Hz VSync 不會扯歪 60.0988 Hz 步調；否決 2 是因為 UI Thread 計時器會被 Windows modal message loop 與合成節奏阻塞。
- **代價**：當顯示器固定 60.0 Hz 或視窗拖曳時，UI 偶爾會略過一幀繪製。
- **驗證**：連跑 3,600 幀同時拖曳視窗 5 次，模擬端 `frame_interval` p50 維持 ~16.64 ms，音訊佇列不觸及 `MAX_QUEUED_FRAMES` 上限或乾涸。

## UI-ADR-004 Stage 1 採 `BgraFrame` 與 `RenderImage` 呈現

- **狀態**：待 Spike
- **背景**：[`src/ppu.rs`](../../src/ppu.rs) 輸出 `0x00RRGGBB`（alpha 為 `0x00`），而 GPUI 的 `RenderImage` 需 BGRA 格式且每次產出新 `ImageId` 會進入 GPUI sprite atlas。
- **選項**：
  1. Stage 1 在 `core_bridge` 集中轉換為 `BgraFrame`（補 `0xFF` alpha）後走 `RenderImage`；若實測成為瓶頸或需 CRT shader 再換為 `surface()` / `wgpu` interop。
  2. 一開始就透過 `gpui_interop` / DirectX 11 或 `wgpu` 自建紋理管線。
- **決定與理由**：先驗證選項 1；若 Spike-3 顯示紋理上傳或 Atlas 回收異常，再直接切換為選項 2。先以最小跨平台複雜度驗證色彩與幀率穩態，避免在尚未量出瓶頸前過早綁死特定平台 GPU interop。
- **代價**：選項 1 每幀需對 256×240（61,440 像素）做一次 RGB→BGRA＋alpha 轉換與 CPU→GPU 上傳。
- **驗證**：Spike-3 量測 `256×240` 轉換與渲染每幀耗時，以及連續 3,600 幀的記憶體／VRAM 穩態。

## UI-ADR-005 第一版不做內建 AI UI 與優先建驗證迴圈

- **狀態**：提案中
- **背景**：過度在設計期加入 AI 助手 UI 與外部端點權限模型會分散精力；依 Lauren Tan 倒金字塔原則，環境與自動化驗證比產品內的假想 AI 面板優先。
- **選項**：
  1. 第一版專注可測試的 UI 架構（型別邊界、Token lint、截圖驗證、pacing 數據），不納入產品內 AI UI。
  2. 第一版預留 AI 側欄、模型設定頁與權限切換器。
- **決定與理由**：選 1。聚焦可驗證的模擬器前端與測試迴圈，避免在第一版畫面尚未跑通前引入推測性的 AI 面板與權限複雜度（否決 2）。
- **代價**：第一版沒有自然語言除錯助手；若未來需要，可在已驗證的唯讀 `Inspector` 快照上外掛。
- **驗證**：UI 範圍乾淨收斂於模擬器工作台與除錯檢視，無多餘未接線的空面板。

## UI-ADR-006 Windows 桌面版採單檔 Portable `.exe` 優先

- **狀態**：提案中
- **背景**：使用者希望下載後雙擊即可玩，不需開啟 PowerShell 打 `cargo run -- "rom.nes"`；目前 `src/main.rs` 預設開 console 視窗、無檔案選擇器，且把存檔寫在相對工作目錄的 `savestate.dat`。
- **選項**：
  1. Release 啟用 `windows_subsystem = "windows"`、透過 `build.rs` 嵌入 `.ico` 與 DPI manifest、支援空啟動＋檔案對話框／拖放載入＋固定 `%APPDATA%`（與可攜模式）路徑，第一階段以單檔 Portable `.exe`（ZIP）發佈；Phase 3 再評估安裝包與 `.nes` 副檔名關聯。
  2. 第一階段即導入 WiX / MSIX / Inno Setup 安裝包與登錄檔副檔名關聯。
  3. 維持命令列啟動，另寫 `.bat` 腳本包裝。
- **決定與理由**：選 1。免安裝單檔即可達成零指令雙擊體驗且打包成本最低；否決 2 是避免第一階段就捲入安裝器與登錄檔維護；否決 3 是因 `.bat` 包裝仍會閃出黑窗且路徑／權限體驗差。
- **代價**：第一版不會自動在開始功能表建立捷徑或註冊 `.nes` 副檔名（使用者仍可把 `.nes` 拖進視窗或手動設預設程式）。
- **驗證**：Spike-5 與 [`gpui-architecture.md`](gpui-architecture.md#75-雙擊桌面版驗收清單) 在空白資料夾雙擊實測通過，且 `dumpbin /dependents` 確認無非系統 DLL 遺漏。

---

## 動工前 Spike 檢查表（必須全部有量測結果才進入 Phase 1）

| Spike | 驗證問題 | 成功標準（必須留存實測數據或截圖） |
| --- | --- | --- |
| **Spike-1：`Send` 與音訊執行緒** | `NesConsole` 與 `AudioOut`（`rodio::OutputStream`）在 Windows 是否可安全位於或移至 Worker Thread？ | 確認 `NesConsole: Send`；確定 `AudioOut` 應「移動」或「在 Worker Thread 內建立」才符合型別與平台安全。 |
| **Spike-2：Windows GPUI 基線** | 選定的 GPUI 版本＋`gpui-component` 在 Windows 11 能否順利建置，且與 DPI awareness / `timeBeginPeriod(1)` 相容？ | 開啟實體視窗、顯示 1:1 物理像素（首行 scanline 不糊）、確認實際選用的 crate 來源與版本。 |
| **Spike-3：60.0988 Hz `RenderImage` 穩態** | 連續以 60.0988 Hz 更新 `256×240` `BgraFrame` 會不會造成 GPUI Sprite Atlas 記憶體／VRAM 洩漏或高 CPU 佔用？ | 連續 3,600 幀（60 秒）無持續性記憶體爬升，記錄單幀轉換＋呈現 CPU 耗時與顯示幀率。 |
| **Spike-4：自動化測試與截圖管線** | GPUI `#[gpui::test]` 與視窗／offscreen 截圖能否在 `scripts/verify.ps1` 環境下自動執行？ | 成功在無人工點選的情況下，執行一組 Action 狀態測試並輸出一張可檢視／比對 hash 的渲染畫面 PNG。 |
| **Spike-5：無黑窗 Portable `.exe` 打包** | 啟用 `windows_subsystem = "windows"`、嵌入 `.ico`／DPI manifest 後，把 `.exe` 移至空白資料夾雙擊啟動，是否無黑窗且原生檔案選擇器正常？ | 乾淨資料夾雙擊開啟無 console 視窗、可透過檔案對話框開啟 `.nes`、無遺漏外部 DLL。 |
