# Rust_Nes 技術文件索引

本目錄只保留**已定案的架構、決策、硬體時序規格與已知相容性缺口**；歷史重構草稿不留在此處。
程式碼風格與品質閘門契約見專案根目錄 [`AGENTS.md`](../AGENTS.md)。

閱讀路徑：**根 README → 本頁 → `architecture.md` → `design-decisions.md`**（面試官 5 分鐘版）。
要動手改程式時，先看 `hardware-timing.md` §7 的禁區。

| 文件 | 內容 | 何時需要看 |
|---|---|---|
| [`architecture.md`](architecture.md) | 模組分層、執行模型、存檔格式、已定案取捨、常見修改 SOP | 要新增 mapper、指令、改動模組邊界或存檔格式時 |
| [`design-decisions.md`](design-decisions.md) | 7 條核心決策：選項、否決原因、代價、驗證方式 | 想推翻某個機制、code review、或面試官問「為什麼這樣設計」時 |
| [`verification.md`](verification.md) | 使用者視角的功能 → 驗證方式 → 證據，以及誠實的缺口清單 | 要確認「這個功能怎麼驗」、或 review 只想看證據時 |
| [`hardware-timing.md`](hardware-timing.md) | 時間單位、CPU/PPU/APU/DMA/MMC3 已驗證時序與禁區 | 改任何時序前（先看 §7 禁區） |
| [`chr-banking.md`](chr-banking.md) | `PPU::chr_ram` 副本機制、dirty block mask 約定與效能實測 | 要修改 PPU pattern 讀取、或補完 MMC5 / VRC6 CHR banking 時 |
| [`test-rom-coverage.md`](test-rom-coverage.md) | `nes-test-roms-master/` 回歸覆蓋率、掃描工具與剩餘已知缺口 | 要擴充測試覆蓋、或挑下一個硬體相容性缺口來修時 |

## 驗證基準

本機完整驗證以 `scripts/verify.ps1` 為準：

```powershell
pwsh -File scripts/verify.ps1        # fmt + clippy + policy + 單元測試
pwsh -File scripts/verify.ps1 -Full  # 加上 ignored ROM 回歸與 golden frames
```
