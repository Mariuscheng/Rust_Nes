# Rust_UI — GPUI 桌面模擬器前端模板概念

使用 Rust 與 GPUI 建立桌面模擬器 UI 模板的提案藍圖，並以 [`NesConsole`](../../src/nes.rs) 作為第一個真實檢驗目標。

> **定位與邊界聲明**：本目錄收錄**提案與實作前規格**，尚未進入正式實作，不代表已定案文件（已定案規格見 [`docs/README.md`](../README.md)）。實際修改 [`Cargo.toml`](../../Cargo.toml) 新增 `gpui` 相依套件、調整 crate 邊界或改動 [`docs/core/architecture.md`](../core/architecture.md) 前，均須依 [`AGENTS.md`](../../AGENTS.md) §5–§6 先行確認。

## 文件結構

| 文件 | 職責（單一真實來源） |
| --- | --- |
| [`README.md`](README.md)（本頁） | 專案定位、雙模式視窗構成、2026 趨勢基準、不做清單與驗收證據 |
| [`gpui-architecture.md`](gpui-architecture.md) | 模組邊界、60.0988 Hz 雙執行緒模型、`BgraFrame` 邊界、輸入焦點、倒金字塔約束矩陣、MVP 路線與 Windows `.exe` 封裝 |
| [`adr-and-spikes.md`](adr-and-spikes.md) | 提案 ADR（六欄格式：Crate 邊界、GPUI 來源、執行緒、渲染、AI 取捨、`.exe` 散佈）與 5 項動工前 Spike |

## 1. 專案定位與核心邊界

`Rust_UI` 目標是在不污染硬體模擬核心的前提下，建立一套可重用的現代桌面模擬器前端模板，並以**使用者直接雙擊即可執行的 Windows `.exe` 桌面版**（免開終端機打指令）為最終交付形態：透過介面載入 ROM、控制執行（Play / Pause / Step / Reset）、管理存讀檔與電池存檔，並可按需展開硬體除錯檢查器。

本模板直接對齊真實模擬器領域（ROM / Framebuffer / Audio Stream / Controller / Save State），不從抽象的「物理案例／通用時間軸」出發。[`NesConsole`](../../src/nes.rs) 與 [`Cartridge`](../../src/cartridge.rs) 已劃出完整的平台無關邊界，前端只透過窄橋接層與核心互動，並沿用 [`src/state.rs`](../../src/state.rs) 的存檔格式，不在 UI 層重寫另一套模擬器序列化 codec。

## 2. 使用情境與視窗構成

採單一整合暗色工作區（Unified Workspace），支援在「沉浸遊玩」與「除錯工作台」兩種密度間切換：

| 區域 | 職責 | 預設行為 |
| --- | --- | --- |
| **左側欄（Library & Controls）** | ROM 清單（含 Mapper、NTSC、`.sav` 狀態）、Run / Pause / Step / Reset、存檔槽 | 遊玩時可收合 |
| **中央畫布（Emulator Viewport）** | 呈現 256×240 畫面，最近鄰整數縮放，明確區分「運行中 / 已暫停 / 無訊號」 | 常駐主區 |
| **右側面板（Hardware Inspector）** | 唯讀硬體快照（CPU 暫存器、PPU VRAM/CHR/Palette/OAM、Mapper 資訊） | 預設收合，除錯展開 |
| **底部列（Diagnostics & Event Bar）** | 結構化錯誤／事件紀錄、frame interval（p50/p99）、音訊佇列深度 | 可收合／精簡模式 |
| **Command Palette（`Ctrl+K` / `Cmd+P`）** | 鍵盤優先的全域入口（開 ROM、Reset、切換縮放／面板、快速存讀檔） | 隨按即開 |

最小核心流程：**開啟 ROM → 60.0988 Hz 影像與音訊同步啟動 → 遊玩／暫停／單步／Reset → 存讀檔或切換 Inspector → 關閉時自動寫回 `.sav` 電池存檔**。

## 3. 2026 趨勢基準與設計含意

> 記錄截至 2026-12-08 的技術與 UX 訊號；升級相依或進入實作前須透過 Spike 重驗。

### 3.1 環境工程與 Lauren Tan「倒金字塔約束」
2026 年的工程趨勢（Gartner 的 harness engineering / eval-driven development [1]，以及 Lauren Tan `@poteto` 在 AI Engineer CODE 2026 的 *〈All Code Is Slop (Except Mine)〉*）強調：**程式碼庫本身是人與 Agent 協作的主要輸入，不能靠在 Markdown 堆疊「請勿寫錯」的散文提醒維持品質。**

約束必須往確定性高的下層推進（具體落實清單見 [`gpui-architecture.md`](gpui-architecture.md) §5）：
1. **架構與型別邊界**：讓非法跨層或裸像素格式誤用無法編譯。
2. **Lint 與政策掃描**：直接接入 [`Cargo.toml`](../../Cargo.toml) `[lints]` 與 [`scripts/verify.ps1`](../../scripts/verify.ps1)（含 UI Token 與按鍵掃描）。
3. **執行期與視覺驗證**：「寫完」不算完成，須附測試、截圖與 pacing 數據證據。
4. **散文規則（最薄）**：只留人類判斷與外部事實。

### 3.2 GPUI 與 Rust 桌面 GUI 生態現況
* **為何選 GPUI**：相較 Elm 架構的 `Iced`、Immediate Mode 工具導向的 `egui`、雙授權的 `Slint` 與依賴系統 WebView 的 `Tauri 2` [2]，GPUI 以混合 immediate/retained GPU 原生自繪 [3]，免去 WebView IPC，最適合低延遲像素畫布與 IDE 等級除錯面板。若未來需求轉向重度表單或跨行動端，因核心不依賴 GPUI，仍可切往 Tauri 2 或 Slint。
* **後端與生態現實**：GPUI 仍處 pre-1.0 且與 Zed 主倉綁定，版本間可能有 breaking changes，且非完整 CSS 相容，自訂控制項的可及性（AccessKit）與平台細節由應用層負責 [3] [4]。平台後端為 Windows DirectX 11/12、macOS Metal、Linux Blade/Vulkan，社群亦推進 `wgpu` 實驗（`gpui-wgpu`）與 `gpui_interop` / `surface()` 合成。
* **依賴與元件策略**：2026 年取得 GPUI 存在 Zed git tag、`gpui-unofficial` 追蹤套件與 `open-gpui` / `GPUI-CE` 分支等路徑；元件層普遍搭配 `gpui-component` 補齊 Dock／Splitter、Command Palette、虛擬化清單與主題變數。考量 [2025 State of Rust Survey](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/)（7,156 份回覆）指出編譯時間仍是主要成本 [5]，crate 拆分應維持克制（見 [`adr-and-spikes.md`](adr-and-spikes.md)）。

### 3.3 現代桌面模擬器 UX 趨勢
參考 **DuckStation**、**PCSX2** 與 **ares** 的設計演進：以暗色單一視窗取代零散彈窗；將 `Command Palette` 與鍵盤操作視為一等公民；在遊戲庫呈現清晰硬體資訊（Mapper、制式、存檔狀態），遊玩時則讓外框退場保持純粹。

## 4. 第一版明確不做（Out of Scope）

* 產品內建 AI 聊天側欄、外部 AI 端點或權限設定頁（所有 ROM、`.sav` 與 log 採 local-first 留在本機）。
* Plugin marketplace、雲端存檔同步、網路連線對戰、行動端版面。
* 自由浮動多視窗系統，或推翻 [`src/state.rs`](../../src/state.rs) 自訂第二套模擬器存檔格式。

## 5. 可驗證的成功標準（補齊平台層測試缺口）

為補齊 [`docs/verification/verification.md`](../verification/verification.md) §2 中「平台層無自動測試」的缺口，第一版完成必須具備以下**機器可查證據**：

1. **靜態與政策閘門**：通過 [`scripts/verify.ps1`](../../scripts/verify.ps1)（含 UI 擴充規則：無 `unwrap`/`expect`、無 inline `#[allow]`、view 層禁止裸色碼與裸按鍵字串）。
2. **互動與可及性測試**：`#[gpui::test]` 驗證 `Action` 派發、Play / Pause / Step / Reset 狀態文字與圖示同步、焦點切換不卡鍵、AccessKit 語意與壞 ROM 錯誤提示不 panic；單元測試驗證 `ThemeTokens` WCAG 對比度。
3. **視覺與像素產物**：自動化截圖／offscreen frame dump 驗證 `256×240` 色彩正確（確認已補 `NES_PALETTE` alpha）、整數縮放無模糊、四區版面無裁切。
4. **實機 Pacing 與 Soak 數據**：真實 `NesConsole`（與無 ROM 環境用的 60.0988 Hz 測試圖樣源）連跑 ≥ 3,600 幀，自動輸出 `frame_interval` p50 / p95 / p99、音訊佇列深度與記憶體／Sprite Atlas 曲線，確認無持續增長。
5. **零指令雙擊 `.exe` 驗收**：將 release `.exe` 放在空白資料夾雙擊啟動，不彈出黑色 console 視窗、不帶參數可進入主畫面、能透過檔案選擇器或拖放載入 `.nes`，且存檔不依賴當前工作目錄（詳見 [`gpui-architecture.md`](gpui-architecture.md#7-windows-桌面版exe封裝與零指令啟動)）。

## 動工前順序

1. 依 [`adr-and-spikes.md`](adr-and-spikes.md) 跑完 5 項技術 Spike（`Send` 約束、Windows DPI 與 `timeBeginPeriod(1)`、`RenderImage` 60.0988 Hz Atlas 穩態、自動化截圖測試、無黑窗 `.exe` 打包）。
2. 拍板 UI-ADR-001 / UI-ADR-002 後，再向人類確認新增依賴。
3. 直接以真實 `NesConsole` 與測試圖樣源啟動 Phase 1 PoC；未來若合入主線，將定案結論收編回 `docs/` 主目錄並移除本提案目錄。

## References

[1]: https://www.gartner.com/en/newsroom/press-releases/2026-11-18-gartner-identifies-the-top-strategic-technology-trends-in-software-engineering-for-2026-and-beyond "Gartner 2026 軟體工程策略趨勢"
[2]: https://v2.tauri.app/ "Tauri 2 官方網站"
[3]: https://gpui.rs/examples/ "GPUI 官方範例與基本概念"
[4]: https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md "GPUI 官方 GitHub README"
[5]: https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/ "Rust 官方 2025 State of Rust Survey 結果"
