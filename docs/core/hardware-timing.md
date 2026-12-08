# 硬體時序與不變量規格

> 本文件彙整已經過 blargg 測試套件與本機單元測試驗證的時序規格與校準結果。
> 修改任何 `cpu/`、`ppu/`、`apu/`、`bus.rs`、`nes.rs` 時序前，請先讀 **§7 已驗證禁區**。

---

## 0. 時間單位與名詞

本文件與 `architecture.md` 使用的換算都在這裡定義，避免各自換算：

| 名詞 | 定義 |
|---|---|
| 1 CPU cycle | 3 PPU dots（= 1 APU cycle），[`MainBus::tick_with_dots`](../../src/bus.rs) |
| 1 scanline | 341 dots：visible 240 + post-render 1 + vblank 20 + pre-render 1 = 262 條 |
| 1 frame | 262 × 341 = 89342 dots（odd frame 少 1 dot → 89341） |
| CPU reset | 7 cycles：2 dummy read + 3 stack read + 2 vector read（`cpu_reset/registers`） |
| 4-step frame counter | 一個序列約 29830–29832 CPU cycles，依 `$4017` 寫入的 cycle 奇偶而異 |
| Power-on / reset 預跑 | frame counter 先跑 9 個 tick（`POWER_ON_FRAME_AGE`），等效於首條指令前 9–12 個 cycle 已寫入 `$4017` |

---

## 1. CPU / PPU 相位與跨 Frame 的 1-Dot 解析度

- **1 CPU cycle = 3 PPU dots = 1 APU cycle**（[`MainBus::tick_with_dots`](../../src/bus.rs)）。
- **Frame 長度**：NTSC 一幀為 262 scanline × 341 dots = **89342 PPU dots**（29780.67 CPU cycles）。
- **Odd frame skip**（[`src/ppu/frame.rs`](../../src/ppu/frame.rs)）：當 `odd_frame` 為真且渲染開啟（`(mask & 0x18) != 0`）時，pre-render line（scanline 261）的 `cycle == 339` 直接跳至 `340`，讓該幀少 1 個 dot（89341 dots），而非把 tick 吞掉。
- **為何不需 cycle-stepped CPU 就能過 dot 級測試**：
  因為 `89342 mod 3 = 2`（等價 `-1` dot），`sync_vbl` 每經過一個 frame 就會與 VBL 相對滑動 1 個 PPU dot。這也是 blargg `ppu_vbl_nmi` 等測試達成 1-dot 列解析度的原因，因此現行的 instruction-stepped 模型配合正確的邊緣取樣即可通過測試。

---

## 2. CPU 指令週期與中斷取樣

### 2.1 Instruction-stepped 模型與凍結排程

- [`CPU::step`](../../src/cpu/core.rs) 先取 opcode，再依各 handler 的 `bus.read` / `bus.write` / `bus.tick` 順序推進硬體（每次存取皆會先 tick 1 CPU cycle），最後把剩餘內部 cycle 補齊至宣告總數。
- 所有 256 個 opcode 的 bus access 形狀（read / write / idle 順序）由 `testing/schedule_table.rs` 與 `schedule_table_matches_handlers` 鎖死，改動 handler 順序時必須同步確認。

### 2.2 IRQ 準位取樣與 I Flag 可見性

- **取樣時間點**（[`src/bus.rs`](../../src/bus.rs)、[`src/nes.rs`](../../src/nes.rs)）：
  `MainBus` 在每次 tick 前記錄匯流排 IRQ 線狀態：
  - `irq_before_tick`：倒數第二個 cycle 結束時的 IRQ 線狀態（一般指令使用，`poll_delay = 0`）。
  - `irq_before_prev_tick`：再早一個 cycle 的 IRQ 線狀態；**taken 且未跨頁的分支**（[`op_branch`](../../src/cpu/ops/branch_jump.rs)）將 `poll_delay` 設為 `1`，因此分支目標指令會先執行再回應 IRQ（`cpu_interrupts_v2/5-branch_delays_irq`）。跨頁分支則維持 `poll_delay = 0`。
- **I flag 可見時機**（`CPU::poll_iflag`，[`src/cpu/core.rs`](../../src/cpu/core.rs)）：
  - `CPU::step` 在指令開始時將 `poll_iflag` 初始化為當下的 I flag。
  - **`CLI` / `SEI` / `PLP` 皆延遲一個指令生效**：`CLI`/`SEI` 在最後一個 cycle 修改 I；`PLP`（[`op_plp`](../../src/cpu/ops/stack.rs)）在取樣當下的 cycle 才把拉出的狀態寫入 P，因此三者都不更新 `poll_iflag`，取樣仍看到舊的 I flag。
  - **`RTI` / `BRK` 不延遲**：`RTI`（[`op_rti`](../../src/cpu/ops/branch_jump.rs)）提早三個 cycle 還原 P 並更新 `poll_iflag`；`BRK` 設起 I 並將 `poll_iflag` 設為 `true`。

### 2.3 NMI 邊緣鎖存與 Hijack

- **Per-dot 邊緣偵測**（[`src/ppu/frame.rs`](../../src/ppu/frame.rs)、[`src/bus.rs`](../../src/bus.rs)）：
  PPU 在每個 dot 的結尾對 `nmi_interrupt` 取樣上升緣並設為 `nmi_rise`（即使高電平只維持不到一個 CPU cycle 也能被偵測，`ppu_vbl_nmi 07-nmi_on_timing`）。`MainBus::tick_with_dots` 在每一個 CPU cycle 結尾將它鎖存至 `nmi_edge_seen`，並把上一個 cycle 邊界的值留在 `nmi_edge_seen_prev`。
- **取樣延遲**：[`MainBus::take_nmi_edge`](../../src/bus.rs) 回傳並清除 `nmi_edge_seen_prev`。若邊緣在指令最後一個 cycle 才出現，要等下一條指令結束才會被取用。
- **BRK 與 IRQ 的 NMI hijack**（[`op_brk`](../../src/cpu/ops/branch_jump.rs)、[`CPU::irq`](../../src/cpu/interrupt.rs)）：
  兩者在推入 PC 與 P 之後（c5 之後、c6 取 vector 之前）呼叫 `bus.take_nmi_edge()`。c1–c4 鎖存到的 NMI 邊緣會搶走 vector（沿用已推入的 stack frame，例如 BRK 保留 B=1）；c5 之後才出現的邊緣則留到下一條指令之後再處理（`op_brk` 設 `cpu.nmi_polled = true` 避免指令結束後重複 poll）。

---

## 3. PPU VBL / NMI 時序與 `$2002` 抑制

| 事件 | 位置（scanline, dot） | 行為與依據 |
|---|---|---|
| VBL 設定 | `(241, 1)` | 設 `status.vblank = true` 與 `vblank_just_set = true`；若 `ctrl.nmi_output` 為真，立即呼叫 `raise_nmi()`（`05-nmi_timing`）。 |
| `$2002` 同 dot 抑制 | 讀 `$2002` 時 `vblank_just_set == true` | 回傳 bit 7 = 0、清 `status.vblank`、清 `nmi_interrupt` 與 `nmi_delay`（`02-vbl_set_time`）。 |
| `$2002` 同 cycle 取消 | `MainBus::read_access` 讀 `$2002` | 若 `nmi_edge_seen` 在本 cycle 才出現（`!nmi_edge_seen_prev`），清除 `nmi_edge_seen` 以取消尚未提交的 NMI（`06-suppression`）。 |
| `$2000` 關閉 NMI | `MainBus::write` 寫 `$2000` | PPU 拉低 `nmi_interrupt`；若 `nmi_edge_seen && !nmi_edge_seen_prev && !nmi_line`，取消同 cycle 才剛拉高的未提交邊緣（`04-nmi_control`、`08-nmi_off_timing`）。 |
| `$2000` 開啟 NMI | `PPU::cpu_write(0)` | 在 `status.vblank` 為真期間 bit 7 由 0→1 時立即 `raise_nmi()`。 |
| VBL 清除 | `(261, 2)` | 清除 `vblank`、`sprite_zero_hit`、`sprite_overflow`、`nmi_interrupt`、`nmi_delay`。因 CPU 在 3-dot cycle 尾端取樣，dot 2 對應硬體可見邊界（`03-vbl_clear_time`）。 |

---

## 4. OAM DMA 與 DMC DMA

### 4.1 OAM DMA（`$4014`）

- 寫入 `$4014` 只記錄 `dma_request = Some(data)`，在當前指令結束後、中斷派發前由 [`NesConsole::step`](../../src/nes.rs) 呼叫 [`MainBus::run_dma`](../../src/bus.rs)。
- **週期數與奇偶**：`extra = ((self.cpu_cycle_count & 1) ^ 1) as u16`，總共 `513 + extra` cycles（先執行 1 或 2 個對齊 tick，再每 2 cycles 搬 1 byte，共 256 bytes）。
- **OAMADDR 語意**：從當前的 `ppu.oam_addr` 開始寫入並於 256 繞回，不改動 `oam_addr` 本身（`blargg_ppu_tests_2005/sprite_ram`）。
- **與中斷的關係**：`NesConsole::step` 在執行 `run_dma` **之前**就用 `irq_asserted_before_tick(delay)` 取樣 IRQ。寫 `$4014` 前已成立的 IRQ 在 DMA 結束後立刻派發；DMA 期間才成立的 IRQ 等下一條指令結束才認（`cpu_interrupts_v2/4-irq_and_dma`）。

### 4.2 DMC DMA

- **請求與延遲 halt**：[`APU::tick_one`](../../src/apu.rs) 若發現 DMC sample buffer 空了且仍有剩餘 byte，回傳位址並存進 `MainBus::dmc_dma_pending`。
- **只在讀取週期發生**（[`MainBus::read`](../../src/bus.rs)）：CPU 下一次進行記憶體讀取時才真正觸發 halt，**重複執行該次讀取** `1 + (cpu_cycle_count & 1)` 次（因此 `$2007` 會推進 VRAM 位址、`$4016` 會移位、`$4015` 會清 frame IRQ），再以 `peek` 讀取 sample byte 呼叫 `apu.fill_sample(byte)`，並累積 4 cycles 到 `dmc_stolen_cycles`。
- **4-cycle stall 支付**：由 [`CPU::step`](../../src/cpu/core.rs) 尾端與 [`NesConsole::step`](../../src/nes.rs) 中斷向量序列之後呼叫 `take_immediate_stolen_cycles()` 補跑 `bus.tick()`。

---

## 5. APU Frame Counter 與計時校準

相關實作集中在 [`src/apu.rs`](../../src/apu.rs)：

- **事件門檻（`FRAME_EVENTS`）**：`[7457, 14913, 22371, 29829, 14913, 29829, 29830, 29830, 37281]`（依序為 `q1..q4`, `h1`, `h2`, `irq`, `reset`, `s5_last`）。
- **奇偶寫入 jitter**：寫入 `$4017` 時依 `total_cpu_cycles & 1` 設定 `frame_step_offset`（even = `0`，odd = `-2`），odd cycle 寫入會跳過一個 APU clock，使首段序列多 2 個 tick。
- **首段相位偏移**：寫入 `$4017` 後直到第一次序列重置前（`frame_first_sequence == true`），half-frame 與序列重置加上 `shift = 2`（實際落在 `14915`、`29831`、`37283`），之後恢復名目值（`05.len_timing_mode0`、`10.len_halt_timing`）。5-step 模式在 `37281 + shift` 做最後一次 quarter+half，下一 cycle 重置。
- **Frame IRQ 獨立倒數與 3-cycle 窗口**：由於首段序列有 `+2` shift，而模式 0 的 IRQ 固定落在寫入後 `29831`（even）或 `29832`（odd）個 CPU cycle（之後每 `29830` cycle 一次），因此使用獨立的 `frame_irq_countdown`，觸發時透過 `frame_irq_arm = 2` 連續在三個 CPU cycle 拉高 `frame_interrupt`（`apu_test/4-jitter`、`6-irq_flag_timing`）。
- **同 cycle 讀寫保護**：`length_before_clock` 保存 half-frame clock 前的四聲道長度計數器，`length_clocked` 在該 APU cycle 內有效。同 cycle 讀 `$4015` 回傳 clock 前的長度（`05.len_timing_mode0`）；同 cycle 寫長度暫存器（`$4003/$4007/$400B/$400F`）若原先計數器非 0 則忽略重載（`11.len_reload_timing`）。
- **Power-on 與 Reset**：`APU::power_on` 與 `APU::rearm_frame_counter` 在執行 `$4017` 設定後，皆先預跑 `POWER_ON_FRAME_AGE = 9` 個 frame counter tick（`09.reset_timing`、`apu_reset/4017_timing`）。
- **DMC 位元計時**：[`DmcChannel::clock_timer`](../../src/apu/dmc.rs) 重載時設為 `timer_period.saturating_sub(1)`，避免多出 1 cycle 誤差（`apu_test/8-dmc_rates`）。

---

## 6. PPU 精靈評估與 MMC3 A12 濾波

- **Sprite Overflow**（[`src/ppu/sprite.rs`](../../src/ppu/sprite.rs)）：
  - Cycles `65..=256` 每 2 個 dot 讀一個 OAM byte（奇數 dot）。
  - 第 9 個符合 Y 範圍的 sprite 一被讀到就立即設 `status.sprite_overflow = true`，不再等到 dot 256（`sprite_overflow_tests/3.Timing`）。
  - 八格滿了之後繼續掃描且**不重置 `oam_eval_phase`**，使後續 sprite 的 tile/attr/X byte 被當成 Y 比對（`4.Obscure`）。
  - 掃到 OAM 位址 `>= 256` 就停止，不繞回 0（`2.Details #9`）。
- **MMC3 A12 時鐘**（[`src/ppu.rs`](../../src/ppu.rs)、[`src/ppu/frame.rs`](../../src/ppu/frame.rs)、[`src/rom/mappers/mapper4.rs`](../../src/rom/mappers/mapper4.rs)）：
  - PPU 每個 dot 依實際渲染 fetch 更新 A12（BG pattern fetch 依 `$2000` bit 4、sprite pattern fetch 依 `$2000` bit 3，337–340 dummy NT fetch 為低，其餘保持）；`$2006` 第二次寫入與 `$2007` 讀寫（含 +1/+32 位址增量前後）都會驅動 A12（`3.A12_clocking`）。
  - 低通濾波（`A12_FILTER_DOTS = 10`）將每條 scanline 8 次 sprite pattern fetch 與跨 scanline 邊界的短暫低電平收斂為單次時鐘（`4.Scanline_timing`）。
  - `Mapper4` 實作 revision B 語意，並以 `irq_pending` 閂住 IRQ 線直到 `$E000`/`$E001` 寫入清除。

---

## 7. 已驗證禁區（Do-Not-Touch）

以下改動均曾實際測試並證實會導致測試套件退步，**請勿在未重設整體時序模型前嘗試**：

1. **不要把 VBL clear 從 `(261, 2)` 改回 `(261, 1)`** → 會立刻破壞 `ppu_vbl_nmi 03-vbl_clear_time`。
2. **不要去掉 `nmi_edge_seen_prev` 的 1-cycle 鎖存延遲**（直接拿 `nmi_edge_seen`）→ 會使 `ppu_vbl_nmi 05-nmi_timing` 表格位移。
3. **不要把 `MainBus::read`/`write` 改成「先跑 2 dots → 存取 → 再補 1 dot」** → 全域平移存取點會同時破壞已校準的 `apu_test` 與 `ppu_vbl_nmi`。
4. **不要把 OAM DMA 奇偶改回 `cpu_cycle_count & 1`** 或把 `irq_asserted_before_tick` 延後 1 cycle → 會直接破壞 `cpu_interrupts_v2/4-irq_and_dma` 與 `5-branch_delays_irq`。
5. **不要把 `frame_irq_countdown` 合併回 `frame_step` 門檻** → 首段序列的 `+2` shift 會導致 `4-jitter` 與 `6-irq_flag_timing` 無法同時通過。
6. **不要改寫為錄製再回放（record-and-replay）的 pseudo cycle-stepped CPU** → PPU/APU 讀取本身有破壞性副作用（清 VBL、清 IRQ、推進 `v`），無副作用 `peek` 會讀錯狀態、真讀則會重複副作用。
