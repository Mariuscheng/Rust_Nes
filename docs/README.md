# Rust_Nes 技術文件索引

本目錄依性質細分為四個子資料夾：**核心已定案規格（`core/`）**、**驗證與覆蓋度（`verification/`）**、**進行中重構計畫（`plans/`）** 與 **GPUI 桌面前端提案（`Rust_UI/`）**。
程式碼風格與品質閘門契約見專案根目錄 [`AGENTS.md`](../AGENTS.md)。

閱讀路徑：**根 README → 本頁 → [`core/architecture.md`](core/architecture.md) → [`core/design-decisions.md`](core/design-decisions.md)**（面試官 5 分鐘版）。
要動手改核心時序時，先看 [`core/hardware-timing.md`](core/hardware-timing.md) §7 的禁區。

## 核心規格與決策（`core/`）

| 文件 | 內容 | 何時需要看 |
|---|---|---|
| [`core/architecture.md`](core/architecture.md) | 模組分層、執行模型、存檔格式、已定案取捨、常見修改 SOP | 要新增 mapper、指令、改動模組邊界或存檔格式時 |
| [`core/design-decisions.md`](core/design-decisions.md) | 10 條核心決策：選項、決定與理由、代價、驗證方式 | 想推翻某個機制、code review、或面試官問「為什麼這樣設計」時 |
| [`core/hardware-timing.md`](core/hardware-timing.md) | 時間單位、CPU/PPU/APU/DMA/MMC3 已驗證時序與禁區 | 改任何時序前（先看 §7 禁區） |
| [`core/chr-banking.md`](core/chr-banking.md) | `PPU::chr_ram` 副本機制、dirty block mask 約定與效能實測 | 要修改 PPU pattern 讀取、或補完 MMC5 / VRC6 CHR banking 時 |

## 驗證與審計（`verification/`）

| 文件 | 內容 | 何時需要看 |
|---|---|---|
| [`verification/verification.md`](verification/verification.md) | 使用者視角的功能 → 驗證方式 → 證據，以及誠實的缺口清單 | 要確認「這個功能怎麼驗」、或 review 只想看證據時 |
| [`verification/test-rom-coverage.md`](verification/test-rom-coverage.md) | `nes-test-roms-master/` 回歸覆蓋率、掃描工具與剩餘已知缺口 | 要擴充測試覆蓋、或挑下一個硬體相容性缺口來修時 |

## 計畫與提案（`plans/`、`Rust_UI/`）

| 文件 | 內容 | 性質 |
|---|---|---|
| [`plans/pre-refactoring-plan.md`](plans/pre-refactoring-plan.md) | 核心去重複與契約對齊分批重構計畫（Batch 1～4） | 進行中計畫（完成後歸檔或移除） |
| [`Rust_UI/README.md`](Rust_UI/README.md) | GPUI 桌面模擬器前端模板概念、架構、`.exe` 封裝與 Spike 清單 | 前端提案藍圖（尚未進入實作） |

## 驗證基準

本機完整驗證以 `scripts/verify.ps1` 為準：

```powershell
pwsh -File scripts/verify.ps1        # fmt + clippy + policy + 單元測試
pwsh -File scripts/verify.ps1 -Full  # 加上 ignored ROM 回歸與 golden frames
```
