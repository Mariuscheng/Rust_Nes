# Pre-UI 核心去重複與契約對齊重構計畫

> 狀態：**已完成（Batch 1～4 全數落地，並通過 `pwsh -File scripts/verify.ps1 -Full`：61 個單元／契約測試＋63 個 ROM／golden 回歸全綠）**
>
> 文件日期：2026-12-08
>
> 生命週期：此文件為進入 GPUI 前端實作前的階段性核心重構計畫，獨立收在 `docs/plans/` 與 [`docs/core/`](../README.md) 已定案規格區隔；各批次完成並通過 `scripts/verify.ps1 -Full` 後即應歸檔或移除。

## 1. 目標與硬性紅線

在開始實作 [`Rust_UI/gpui-architecture.md`](../Rust_UI/gpui-architecture.md) 前，先整理核心與平台層的真實程式碼重複，並修補「依文件稽核程式碼」發現的契約落差，讓未來的 GPUI 前端可以直接複用核心能力，不必再複製一份節奏、存檔或錯誤處理邏輯。

所有批次必須遵守以下紅線：
1. **不破壞存檔格式契約**（[ADR-005](../core/design-decisions.md#adr-005-存檔格式版本化--單一-codec)）：`state_format_is_pinned` 的長度 `20917` 與 FNV-1a `12664245174736396932` 必須維持完全一致。
2. **不觸碰時序禁區**：嚴格遵守 [`docs/core/hardware-timing.md`](../core/hardware-timing.md) §7 與 `schedule_table_matches_handlers`。
3. **遵守抽象預算**：遵循 [`AGENTS.md`](../../AGENTS.md) §5——不新增 crate、熱路徑不引入動態分派、每個新抽象須有明確呼叫點。
4. **每批獨立驗證**：任一批次完成後，皆須於本機具備 MSVC 工具鏈的環境執行 `pwsh -File scripts/verify.ps1 -Full` 全綠後才進入下一批。

---

## 2. 分批重構計畫（依風險低 → 高）

### Batch 1：APU 聲道序列化去重複 ＋ 存檔原子載入修正（✅ 已完成）

- **涉及檔案**：`src/apu.rs`、`src/apu/{pulse,triangle,noise,dmc,envelope,sweep}.rs`、`src/nes.rs`、`src/bus.rs`、`testing/state_tests.rs`
- **解決的問題**：
  1. [`src/apu.rs`](../../src/apu.rs#L555-L680) 的 `save_state()` 與 `restore()` 將 `pulse1`/`pulse2` 19 個欄位重複寫了 4 遍、`envelope` 重複寫了 6 遍。
  2. [`src/apu.rs`](../../src/apu.rs#L142-L180) 中 `$4003/$4007/$400B/$400F` 的同 cycle 長度重載保護（`length_reload_blocked`）重複 4 段。
  3. [`src/nes.rs`](../../src/nes.rs#L221-L280) 的 `apply_state()`（以及 `apu.rs` / mapper 的 `load_state`）邊解析邊就地寫入，截斷檔案會留下「載入一半」的狀態，違反 [`docs/core/architecture.md`](../core/architecture.md) §2.7。
  4. `apply_state()` 載入後未更新 `self.last_ppu_frame = self.bus.ppu_frame()`，且 [`MainBus::mapper_load_state`](../../src/bus.rs#L349-L352) 未同步 `self.ppu.mapper_irq = self.mapper.irq_line()`。
- **具體改法**：
  - 為 `Envelope`、`Sweep` 與五個聲道實作模組內 `write_state(&self, out: &mut Writer)` 與 `read_state(reader: &mut Reader<'_>) -> Option<...>`，維持 109 bytes 序列化順序完全不變。
  - 抽出 `write_length_reg` helper 收斂 `$4003/$4007/$400B/$400F`。
  - `NesConsole::apply_state()` 改為「兩階段（Parse → Commit）」：先完整解析 CPU / PPU / RAM / mapper / APU 到暫存資料，全部成功後才一次套用，並同步 `last_ppu_frame` 與 `ppu.mapper_irq`。
- **驗收條件**：
  - 新增單元測試：餵入在 PPU / RAM / mapper / APU 邊界截斷的存檔資料，斷言主機狀態完全不變；以及跨不同 frame 編號讀檔後下一次 `step_frame()` 完整執行一整幀。
  - `pwsh -File scripts/verify.ps1 -Full` 全綠（特別確認 `state_format_is_pinned`、`save_load_save_is_byte_identical`、`loaded_state_resumes_identically_on_a_fresh_console`、`every_mapper_round_trips_its_state`）。

### Batch 2：抽離 `FramePacer`、純位元組存檔 API 與按鍵邊緣偵測（✅ 已完成）

- **進度備註**：`src/main.rs` 拆分為純入口 + [`src/window.rs`](../../src/window.rs) + [`src/pacer.rs`](../../src/pacer.rs)（含 `FramePacer` 與 `F2`/`F5`/`F7` 邊緣偵測）、`NesConsole::save_state_bytes`／`load_state_bytes`、`Result` 錯誤回傳與 [`testing/pacer_tests.rs`](../../testing/pacer_tests.rs)（3 個單元測試）已全部完成。
- **涉及檔案**：`src/main.rs`、`src/window.rs`、`src/pacer.rs`、`src/nes.rs`
- **解決的問題**：
  1. ~~原 `src/main.rs` 將 [ADR-009](../core/design-decisions.md#adr-009-音訊佇列回饋的-600988-hz-畫面節奏) 寫死在 `minifb` 迴圈~~（已抽離為 `src/pacer.rs`）。
  2. [`src/nes.rs`](../../src/nes.rs#L14) 直接使用 `std::fs` 且以 `let _ =` 吞掉 `save_state`/`load_state`/`save_battery` 的 I/O 錯誤，不利未來 GPUI 依 `%APPDATA%` 存檔並顯示錯誤通知。
  3. ~~`F5`/`F7` 缺邊緣偵測~~（已移入 `src/window.rs` 統一處理）。
- **剩餘改法**：
  - 在 `NesConsole` 抽出純記憶體介面：`save_state_bytes(&self) -> Vec<u8>` 與 `load_state_bytes(&mut self, data: &[u8]) -> Result<(), StateError>`；檔案 I/O 與錯誤回報統一收歸平台層（過渡期若保留路徑包裝方法亦改回傳 `Result`）。
  - 補上 `FramePacer` 單元測試（驗證 ±40 µs 調整、16.2–17.1 ms 夾制與落後重同步不暴衝）。
- **驗收條件**：
  - `pwsh -File scripts/verify.ps1` 全綠＋手動確認 `minifb` 遊玩節奏與按住 F5/F7 只觸發一次。

### Batch 3：Mapper 8 KiB / 64 KiB `PrgRam` 組合型別（✅ 已完成）

- **涉及檔案**：`src/rom/mapper.rs`（或 `src/rom/prg_ram.rs`）、`src/rom/mappers/{mapper0,mapper1,mapper4,mapper5,fme7}.rs`
- **解決的問題**：
  - 五個支援電池存檔的 mapper 各自宣告 8 KiB PRG RAM 與 `battery: bool`，重複實作 `battery_ram()`、`battery_ram_mut()` 與存檔長度載入檢查。
- **具體改法**：
  - 定義值型別 `PrgRam`（封裝 `[u8; 8192]` 與 `battery: bool`，提供 `read`/`write`/`battery_ram`/`battery_ram_mut`/`write_state`/`read_state`），五個 mapper 以組合持有（5 個實際呼叫點、零動態分派）。
- **驗收條件**：
  - `pwsh -File scripts/verify.ps1 -Full` 全綠（確認 `battery_save_round_trips`、`nrom_battery_save_round_trips`、`every_mapper_round_trips_its_state`、`state_format_is_pinned`）。

### Batch 4：CPU RMW / ALU 去重複 ＋ 消除熱路徑 `dyn CpuBus` 與 `panic!`（✅ 已完成）

- **涉及檔案**：`src/cpu/{core,decoder,addressing,interrupt,stack_flags}.rs`、`src/cpu/ops/*.rs`、`testing/interrupt_poll_tests.rs`
- **解決的問題**：
  1. 6502 RMW 序列（取址 → `read_operand_rmw` → dummy write → 寫回新值）在 [`shift_rotate.rs`](../../src/cpu/ops/shift_rotate.rs)、[`memory.rs`](../../src/cpu/ops/memory.rs) 與 [`unofficial.rs`](../../src/cpu/ops/unofficial.rs) 重複 12 次。
  2. `ADC` 二進位加法與溢位計算在 [`alu.rs`](../../src/cpu/ops/alu.rs) 與 [`unofficial.rs`](../../src/cpu/ops/unofficial.rs) 重複；`CMP`/`CPX`/`CPY` 比較邏輯重複 3 次。
  3. [`src/cpu/core.rs`](../../src/cpu/core.rs#L67) 與全部指令 handler 使用 `&mut dyn CpuBus`（熱路徑仍有動態分派），與 [`AGENTS.md`](../../AGENTS.md) §5 宣稱不符。
  4. [`src/cpu/core.rs`](../../src/cpu/core.rs#L74-L75) 因 `decode_opcode` 回傳 `Option<Opcode>` 而在熱路徑保留 `panic!`，與 [`docs/core/architecture.md`](../core/architecture.md) §3.4 不符。
- **具體改法**：
  - 抽出零成本閉包 helper `rmw_op` 收斂 12 條 RMW 指令，保證所有 RMW 皆執行 6502 dummy write。
  - 抽出純函式 `adc_byte(cpu, val)`（共用給 `ADC` / `SBC` / `RRA` / `ISC`）與 `compare_reg(cpu, reg, val)`（共用給 `CMP` / `CPX` / `CPY`）。
  - 將 [`decode_opcode`](../../src/cpu/decoder.rs#L428-L430) 改為直接回傳 `Opcode`（256 個 opcode 皆已定義，由編譯期保證無 `None`），移除熱路徑 `panic!`。
  - 將 CPU 執行路徑的 `&mut dyn CpuBus` 改為靜態泛型 `B: CpuBus`（同時維持 `DummyBus` 測試相容）。
- **驗收條件**：
  - `pwsh -File scripts/verify.ps1 -Full` 全綠（特別確認 `schedule_table_matches_handlers`、全部 blargg CPU / timing / interrupts 套件與 golden frames）。
  - 順手修正 [`docs/core/chr-banking.md`](../core/chr-banking.md) §3 的 `$4020..=$FFFF` 描述落差（實際僅 `$8000..=$FFFF` 觸發 `refresh_chr()`）。

---

## 3. 明確不重構的界線（反過度抽象）

以下結構看似有重複，但屬於有明確代價與理由的刻意設計，**不在本次重構範圍內**：

1. **`MapperVariant` + `delegate!` 巨集**（[ADR-002](../core/design-decisions.md#adr-002-mappervariant-靜態分派)）：維持靜態分派與編譯期 `match` 窮舉，不改回 `Box<dyn Mapper>`。
2. **[`src/cpu/ops/branch_jump.rs`](../../src/cpu/ops/branch_jump.rs#L113-L183) 的 8 個薄分支函式**：皆已共用 `op_branch()`，每個僅 3 行，不套巨集以免傷害可讀性與搜尋體驗。
3. **手寫 `src/state.rs` codec**（[ADR-005](../core/design-decisions.md#adr-005-存檔格式版本化--單一-codec)）：不引入 `serde` 或 proc-macro，維持零新增依賴與可控的跨版本讀取分支。
