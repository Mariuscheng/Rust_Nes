# GPUI 模板架構與 Rust_Nes 接入設計

> 版本：0.2 草案
>
> 文件日期：2026-12-08
>
> 狀態：設計提案（待 Spike 驗證後定案；本文件尚未代表既有實作）

## 1. 模組邊界與克制拆分

依 [`AGENTS.md`](../../AGENTS.md) §5 的抽象預算與 [2025 State of Rust Survey](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/) 對編譯時間的考量，第一階段**不把系統過早拆成四、五個抽象 crate**，也不重寫一套與 [`src/state.rs`](../../src/state.rs) 衝突的持久化層。

目標分層只保留清楚的兩層責任（具體以獨立 workspace crate 或 feature-gated 模組掛載，見 [`adr-and-spikes.md`](adr-and-spikes.md) UI-ADR-001）：

```text
core_bridge（零 GPUI 依賴）
├─ EmulatorCore / NesAdapter  // 包裝 NesConsole（from_cartridge、step_frame、reset、save_state 等）
├─ CoreCommand / CoreEvent    // 有界命令與結構化事件（錯誤、存讀檔結果、Pacing 指標）
├─ BgraFrame                  // 強型別 256×240 BGRA 畫面（已補 alpha = 0xFF）
└─ LatestFrameSlot            // 單向覆寫最新幀槽（不暴露 Mutex 給 UI view）

gpui_frontend（集中封裝 GPUI 與 gpui-component）
├─ theme/tokens.rs            // 唯一允許定義顏色、字級、間距、圓角的模組
├─ keymap/actions.rs          // 全部系統動作（actions!）與 KeyContext 焦點規則
├─ views/
│   ├─ app_shell.rs           // 單視窗主框架、Command Palette、收合控制
│   ├─ library_sidebar.rs     // ROM 清單、播放控制、存檔槽
│   ├─ viewport.rs            // 畫布呈現（RenderImage / canvas，預留 surface 升級點）
│   ├─ inspector_dock.rs      // CPU / PPU / Mapper 唯讀診斷面板
│   └─ diagnostics_bar.rs     // 結構化事件列與 p50/p99/audio queue 指標
└─ platform/                  // 檔案對話框、拖放載入、資料路徑、Windows GUI 子系統 / DPI / timeBeginPeriod(1)
```

**邊界規則**：
* `core_bridge` **不得**依賴 `gpui` 的任何型別（`Entity`、`Context`、`Render`、`Window`）；核心可獨立以純 Rust / headless 模式編譯與測試。
* UI 的持久化只存「視窗尺寸、ROM 目錄、按鍵映射、縮放倍率與主題選擇」等**前端偏好**；NES 遊戲存檔狀態全權交由 [`NesConsole::save_state`](../../src/nes.rs#L177) / `load_state`（[`src/state.rs`](../../src/state.rs) codec）與 `save_battery()` 處理。

## 2. 執行緒與 60.0988 Hz 音訊時鐘模型

[`docs/core/architecture.md`](../core/architecture.md) §2.6 與 [`src/pacer.rs`](../../src/pacer.rs) 已經實證過兩項不能違背的硬體事實：
1. NTSC NES 幀率為 **60.0988 Hz**（`NES_FRAME_TIME = 16.639 ms`），必須靠 [`AudioOut::TARGET_QUEUED_FRAMES`](../../src/audio.rs#L19-L23)（目標 3 個 buffer）微調每幀週期，才能吸收 44100 Hz nominal rate 與實際音訊裝置的時鐘漂移。
2. Windows 視窗拖曳會進入 OS modal message loop，螢幕 60.0 Hz VSync 也與 60.0988 Hz 不同步——**絕不能把 `NesConsole::step_frame()` 放進 GPUI 的 UI/Render 執行緒或綁定 VSync 節奏。**

因此採用雙執行緒分離與單向無鎖／覆寫槽傳遞：

```text
[GPUI Main / Render Thread]                  [Emulation + Audio Worker Thread]
  使用者按下按鍵 / Action                        持續維持 60.0988 Hz 節奏（±40 µs 微調）
        │                                              │
        ├── bounded channel (CoreCommand) ────────────▶│ 處理輸入、Pause/Step/Reset/SaveState
        │                                              │ console.step_frame()
        │                                              │ audio_out.append(drain_audio_samples())
        │                                              │ 轉成 BgraFrame 並寫入 LatestFrameSlot
        │◀── async wakeup / cx.notify() ───────────────┤
        │                                              │ （若 UI 來不及畫，舊幀直接覆寫丟棄，絕不阻塞模擬）
  讀取最新 Arc<BgraFrame> 並繪製
```

* **關閉與 `.sav` 安全契約**：視窗關閉請求送出 `CoreCommand::Shutdown` 後，主執行緒須等待 Worker 離開迴圈並執行 `console.save_battery()` 才退出程式，確保與 [`src/window.rs`](../../src/window.rs) 相同的存檔保證。
* **`Send` 約束需先 Spike**：[`NesConsole`](../../src/nes.rs#L19-L27) 本身為單一持有者匯流排（ADR-003），但 [`AudioOut`](../../src/audio.rs#L12-L16) 內含 `rodio::OutputStream`。在 Windows 上是否能直接在 Worker Thread 內建立或跨執行緒傳遞，列為 [`adr-and-spikes.md`](adr-and-spikes.md) 的 Spike-1；若 `OutputStream` 為 `!Send`（不可跨執行緒移動），則直接在 Worker Thread 內初始化 `AudioOut`。

## 3. 像素格式邊界與 GPUI 呈現管線

### 3.1 修正 `0x00RRGGBB` → BGRA Alpha 陷阱
[`src/ppu.rs`](../../src/ppu.rs#L14-L23) 的 `NES_PALETTE` 使用 `0x00RRGGBB`（最高位元組 alpha 為 `0x00`），[`src/ppu/frame.rs`](../../src/ppu/frame.rs#L391-L394) 直接寫入 `frame_buffer: Box<[u32]>` 給 `minifb` 使用；然而 GPUI 的 `RenderImage` 預期 **BGRA** 位元組排列（在小端序 x86_64 記憶體中對應 `0xAARRGGBB`）。

若直接把原始 `u32` buffer 轉交給 GPUI 而不補 alpha，畫面會呈現全透明／全黑。架構規定**只在 `core_bridge::BgraFrame::from_nes_rgb32` 一處執行轉換**（補上 `| 0xFF00_0000` 並明確產出 `[u8; 256 * 240 * 4]` 的 BGRA buffer），所有 View 型別只接受 `BgraFrame`，從型別上杜絕誤傳原始調色盤資料。

### 3.2 呈現路徑演進
1. **Stage 1（PoC 與 MVP）**：使用 GPUI `img()` 或 `canvas()` + `RenderImage`，搭配最近鄰（nearest-neighbor）整數縮放，驗證色彩、縮放清晰度與 60.0988 Hz 幀傳輸。**注意**：每幀建立新的 `RenderImage` 會分配新的 `ImageId` 進入 GPUI sprite atlas，必須在 Spike-3 實測長跑 3,600 幀的記憶體／VRAM 回收行為（避免 atlas 快取無限膨脹）。
2. **Stage 2（效能或 CRT Shader 需求）**：若 `RenderImage` 上傳成為瓶頸，或需要掃描線／CRT shader，將 `ViewportView` 內部替換為 GPUI 原生 `surface()` / `wgpu` interop 管線；上層 layout 與 `core_bridge` 介面維持不變。

## 4. 輸入路由、Action 系統與焦點隔離

* **領域層 Action**：全部系統操作以 `gpui::actions!` 宣告語意化動作（例如 `TogglePlayPause`、`StepFrame`、`HardwareReset`、`QuickSaveState`、`QuickLoadState`、`ToggleInspector`、`OpenCommandPalette`），快捷鍵映射集中在 `keymap/`，禁止在 `views/` 直接比對按鍵字串。
* **遊戲輸入 vs UI 文字輸入衝突**：
  * 透過 GPUI `KeyContext` 區分 `EmulatorPlay` 與 `UiModalInput` 兩種上下文。
  * 當 Command Palette 或搜尋框取得焦點時，按鍵事件不會路由進 `Joypad`（避免輸入搜尋關鍵字時誤觸 `Z`/`X`/`Enter`）。
  * 當主視窗失去焦點（focus blur）時，自動向 Worker 送出 `ReleaseAllButtons`，避免玩家切換視窗後角色持續移動。

## 5. 倒金字塔約束矩陣（如何防止結構腐化）

呼應 [`README.md`](README.md#31-環境工程與-lauren-tan倒金字塔約束) 的倒金字塔，所有架構與互動紅線必須對應到具體檢核點，不靠人腦記憶：

| 約束項目 | 執行機制 | 失敗表現 |
| --- | --- | --- |
| `core_bridge` 零 GPUI 相依 | `Cargo.toml` 依賴圖隔離 | 引用任何 `gpui::*` 即編譯失敗 |
| View 不碰裸 `Vec<u32>` 調色盤緩衝 | 僅暴露 `BgraFrame` 強型別 | 無法通過型別檢查 |
| View 不直接持有可變核心狀態 | Worker 專屬所有權 + `LatestFrameSlot` | 無共享可變參照可取得 |
| 慢速 I/O 不阻塞 UI 執行緒 | ROM 載入／掃描與存檔走背景任務，模擬與音訊在 Worker 執行 | 介面不卡頓（Soak 驗證） |
| View 不寫死顏色／尺寸／按鍵字串 | `verify.ps1`（UI policy check）掃描 `views/` 裸色碼、`px(` 與裸鍵字串，強制經由 `ThemeTokens` 與 `actions!` | policy 階段失敗 |
| 全專案無 `unwrap`/`expect`/`#[allow]` | 繼承 [`Cargo.toml`](../../Cargo.toml) `[lints]` 與 [`scripts/verify.ps1`](../../scripts/verify.ps1)（若採 workspace 拆 crate，須同步擴充 `verify.ps1` 掃描根目錄） | clippy / policy 失敗 |
| 對比度、Action 狀態與可及性（AccessKit） | 單元測試計算 `ThemeTokens` WCAG 對比度；`#[gpui::test]` 驗證狀態文字、focus 順序與 Action 派發 | `cargo test` 失敗 |
| 渲染色彩與無裁切 | Headless／offscreen 截圖產物與 hash 檢查 | 視覺驗證階段失敗 |

## 6. 漸進式 MVP 路線（真實畫面優先，不做幾何假圖）

修正「先寫一套假幾何模擬器」的繞路方案，讓每個階段都能對接真實模擬輸出：

* **Phase 0（Pre-Implementation Spikes）**：完成 [`adr-and-spikes.md`](adr-and-spikes.md) 五項技術驗證，取得 `RenderImage` 幀率、atlas 記憶體與 `.exe` 無黑窗啟動實測數據，確認是否新增相依套件。
* **Phase 1（Single-Window Real-Frame MVP & Portable `.exe`）**：建立 `AppShell`、`ViewportView`（整數縮放 `256×240`）、最小控制列（Load ROM / Play-Pause / Step / Reset / Quick Save-Load）與底部狀態列；直接接上 `NesConsole`（另附一個 60.0988 Hz 移動棋盤格 `TestPatternSource`，僅供無版權 ROM 的 CI 環境跑視覺與節奏回歸），並產出可雙擊啟動的單檔 Portable `.exe`。
* **Phase 2（Modern Workspace & Inspector Dock）**：評估引入 `gpui-component` 補齊 Command Palette、ROM 圖庫（顯示 Mapper / Battery / 存檔縮圖）、拖放載入與可收合的 CPU/PPU/OAM Inspector Dock。
* **Phase 3（Shader、Installer & Cross-Platform）**：視需求評估 CRT / 像素網格 Shader（`surface()` / `wgpu` interop）、Windows 安裝包（含 `.nes` 副檔名關聯）與 macOS / Linux 平台 CI 建置。

## 7. Windows 桌面版（`.exe`）封裝與零指令啟動

目前 [`src/main.rs`](../../src/main.rs) 仍偏向命令列啟動（缺少參數會嘗試讀取當前目錄的 `rom.nes`，失敗則輸出到 `stderr` 並退出，且即時存檔寫入相對路徑 `"savestate.dat"`）。為了讓一般使用者**直接雙擊 `.exe` 即可使用、不需開啟終端機打指令**，桌面版前端須補齊以下五個設計：

### 7.1 隱藏黑色終端機視窗（GUI Subsystem）
* 在桌面前端 binary 的 `main.rs` 頂端設定：
  ```rust
  #![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
  ```
  `debug` 建置保留 console 方便開發看診斷輸出，`release` 建置雙擊 `.exe` 不會彈出黑窗。
* **錯誤呈現改走 UI**：GUI subsystem 下使用者看不到 `stderr`。所有 ROM 載入失敗（壞標頭、不支援的 mapper）、存檔失敗都必須轉成 `CoreEvent::Error` 顯示在視窗內的通知或底部診斷列；若連視窗或音訊裝置都無法建立，則寫入錯誤 log 檔並以原生錯誤提示回報，不靜默閃退。

### 7.2 零指令啟動與三種 ROM 載入入口
1. **空啟動（Zero-Arg Launch）**：雙擊 `.exe` 不帶任何參數時，直接開啟主視窗並顯示歡迎畫面／ROM 庫，**不可**因找不到 `rom.nes` 而中止程式。
2. **原生檔案選擇器**：點擊「開啟 ROM」或 `Ctrl+O` 透過 `platform/` 呼叫 Windows 原生檔案對話框（篩選 `*.nes`），優先採用 GPUI 內建的檔案選擇 API。
3. **拖放與檔案關聯相容**：支援將 `.nes` 直接拖放進主視窗載入；同時保留 `args[1]` 路徑解析，讓使用者把 `.nes` 檔拖到 `.exe` 圖示上、或在 Windows 設定 `.nes` 預設開啟程式時也能直接開機（並沿用現有 `--headless` 供測試使用）。

### 7.3 固定資料與存檔路徑（不依賴工作目錄 CWD）
雙擊捷徑、拖放開啟或透過檔案關聯啟動時，程式的當前工作目錄（CWD）不固定，因此禁止再寫入相對路徑 `"savestate.dat"`：
* **電池存檔（`.sav`）**：維持 [`Cartridge`](../../src/cartridge.rs#L34) 既有契約——放在 ROM 同目錄同名 `.sav`，確保與核心測試與既有存檔相容。
* **即時存檔（Save States）、前端設定與錯誤 Log**：固定存放在 `%APPDATA%\Rust_Nes\`（若偵測到 `<exe_dir>\portable.txt` 則改存 `<exe_dir>\data\` 以支援免安裝隨身碟模式），且每個 ROM 依檔名／雜湊區分存檔槽，避免不同遊戲互相覆蓋。

### 7.4 `.exe` 資源嵌入與散佈建置
* **Windows 資源與 Manifest**：透過前端 crate 的 `build.rs` 嵌入 `.ico` 應用程式圖示、版本資訊與 Per-Monitor V2 DPI Awareness manifest（與執行期呼叫互補，確保高 DPI 螢幕不模糊）。
* **獨立單檔釋出（Portable `.exe`）**：
  * 以 `cargo build --release` 產出桌面執行檔，確認僅連結 Windows 內建系統 DLL（如 `d3d11.dll`、`dxgi.dll`、`winmm.dll` 等），不需使用者手動安裝額外 runtime。
  * 若目標機器可能缺少 Visual C++ Redistributable（`vcruntime140.dll`），評估以 CRT 靜態連結建置（`-C target-feature=+crt-static`）並在乾淨環境實測。
* **進階安裝包（Phase 3 可選）**：先提供解壓即用的 Portable ZIP（內含單一 `.exe`）；後續有需要再以 `cargo-packager` / WiX / Inno Setup 產出安裝檔，提供開始功能表捷徑與 `.nes` 副檔名關聯。

### 7.5 雙擊桌面版驗收清單
發佈前須在**非專案根目錄的空白資料夾**（例如桌面暫存夾）直接雙擊 `.exe` 實測：
1. 不彈出黑色 console 視窗，不帶參數可穩定進入主畫面。
2. 透過「開啟 ROM」與拖放 `.nes` 皆可正常啟動並輸出畫面與音訊。
3. 執行即時存讀檔與關閉程式後，`.sav` 與存檔槽皆寫在預期路徑，空白資料夾內無多餘殘留檔案。
4. 檢查相依 DLL 清單（如 `dumpbin /dependents`），確認無開發機專屬的外部 DLL 遺漏。

## References

[1]: https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md "GPUI 官方 GitHub README"
[2]: https://gpui.rs/examples/ "GPUI 官方範例與基本概念"
[3]: https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/ "Rust 官方 2025 State of Rust Survey 結果"
