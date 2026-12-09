# Hardware Timing and Invariant Specification

> This document consolidates timing specifications and calibration results verified against the blargg test suites and local unit tests.
> Before editing any timing code in `cpu/`, `ppu/`, `apu/`, `bus.rs`, or `nes.rs`, read **§7 Verified Do-Not-Touch Zones** first.

---

## 0. Time Units and Terminology

All unit conversions shared by this specification and `architecture.md` are defined here once:

| Term | Definition |
|---|---|
| 1 CPU cycle | 3 PPU dots (= 1 APU cycle), [`MainBus::tick_with_dots`](../../src/bus.rs) |
| 1 scanline | 341 dots; 262 scanlines per frame (240 visible + 1 post-render + 20 vblank + 1 pre-render) |
| 1 frame | 262 × 341 = 89,342 dots (odd frames skip 1 dot → 89,341) |
| CPU reset | 7 cycles: 2 dummy reads + 3 stack reads + 2 vector reads (`cpu_reset/registers`) |
| 4-step frame counter | ~29,830–29,832 CPU cycles per sequence, depending on `$4017` write cycle parity |
| Power-on / reset pre-run | Frame counter pre-ticks 9 cycles (`POWER_ON_FRAME_AGE`), equivalent to `$4017` written 9–12 cycles before the first instruction |

---

## 1. CPU/PPU Phase and Cross-Frame 1-Dot Resolution

- **1 CPU cycle = 3 PPU dots = 1 APU cycle** ([`MainBus::tick_with_dots`](../../src/bus.rs)).
- **Frame length**: an NTSC frame is 262 scanlines × 341 dots = **89,342 PPU dots** (29,780.67 CPU cycles).
- **Odd frame skip** ([`src/ppu/frame.rs`](../../src/ppu/frame.rs)): when `odd_frame` is true and rendering is enabled (`(mask & 0x18) != 0`), pre-render line (scanline 261) jumps directly from `cycle == 339` to `340`, shortening the frame by 1 dot (89,341 dots) without dropping a tick.
- **Why dot-level tests pass without a cycle-stepped CPU**:
  Because `89342 mod 3 = 2` (equivalent to `−1` dot), `sync_vbl` slides by 1 PPU dot relative to VBL on every frame. That phase drift is how blargg's `ppu_vbl_nmi` achieves 1-dot table resolution—so the instruction-stepped CPU paired with accurate edge sampling passes every row.

---

## 2. CPU Instruction Cycles and Interrupt Polling

### 2.1 Instruction-Stepped Model and Frozen Schedule

- [`CPU::step`](../../src/cpu/core.rs) fetches the opcode, executes `bus.read` / `bus.write` / `bus.tick` in hardware cycle order (each bus access ticks 1 CPU cycle before performing I/O), and pads any remaining internal cycles up to the declared instruction total.
- All 256 opcode bus-access shapes (read / write / idle sequences) are frozen by `testing/schedule_table.rs` and verified by `schedule_table_matches_handlers`. Any change to handler access order must be verified against this table.

### 2.2 IRQ Level Sampling and `I`-Flag Visibility

- **Sampling point** ([`src/bus.rs`](../../src/bus.rs), [`src/nes.rs`](../../src/nes.rs)):
  `MainBus` snapshots the bus IRQ line before each tick:
  - `irq_before_tick`: IRQ line state at the end of the penultimate cycle (used by normal instructions, `poll_delay = 0`).
  - `irq_before_prev_tick`: IRQ state one cycle earlier. **Taken branches that do not cross a page boundary** ([`op_branch`](../../src/cpu/ops/branch_jump.rs)) set `poll_delay = 1`, allowing the branch target instruction to execute before servicing IRQ (`cpu_interrupts_v2/5-branch_delays_irq`). Page-crossing taken branches keep `poll_delay = 0`.
- **`I`-flag visibility** (`CPU::poll_iflag`, [`src/cpu/core.rs`](../../src/cpu/core.rs)):
  - `CPU::step` initializes `poll_iflag` to the current `I` flag at instruction start.
  - **`CLI` / `SEI` / `PLP` all take effect one instruction later**: `CLI`/`SEI` update `I` on the final cycle, and `PLP` ([`op_plp`](../../src/cpu/ops/stack.rs)) writes the popped status register on the poll cycle itself—none of them mutate `poll_iflag`, so interrupt polling still sees the old `I` flag.
  - **`RTI` / `BRK` take effect immediately**: `RTI` ([`op_rti`](../../src/cpu/ops/branch_jump.rs)) restores `P` three cycles early and updates `poll_iflag`; `BRK` sets `I` and sets `poll_iflag = true`.

### 2.3 NMI Edge Latching and Hijacking

- **Per-dot edge detection** ([`src/ppu/frame.rs`](../../src/ppu/frame.rs), [`src/bus.rs`](../../src/bus.rs)):
  At the end of every dot, the PPU detects a rising edge on `nmi_interrupt` and sets `nmi_rise` (catching pulses shorter than a single CPU cycle, required by `ppu_vbl_nmi 07-nmi_on_timing`). At the end of each CPU cycle, `MainBus::tick_with_dots` latches it into `nmi_edge_seen` while keeping the previous cycle's latched value in `nmi_edge_seen_prev`.
- **Polling delay**: [`MainBus::take_nmi_edge`](../../src/bus.rs) returns and clears `nmi_edge_seen_prev`. An edge arriving on an instruction's final cycle waits until the next instruction completes.
- **NMI hijacking of `BRK` and IRQ** ([`op_brk`](../../src/cpu/ops/branch_jump.rs), [`CPU::irq`](../../src/cpu/interrupt.rs)):
  Both call `bus.take_nmi_edge()` after pushing `PC` and `P` (after cycle 5, before fetching the vector on cycle 6). An NMI edge latched on cycles 1–4 hijacks the vector while reusing the pushed stack frame (e.g., `BRK` preserves `B = 1`); an edge appearing on cycle 5 or later is deferred until after the next instruction (`op_brk` sets `cpu.nmi_polled = true` to prevent double-polling at instruction end).

---

## 3. PPU VBL / NMI Timing and `$2002` Suppression

| Event | Position (scanline, dot) | Behavior and Test Basis |
|---|---|---|
| VBL set | `(241, 1)` | Sets `status.vblank = true` and `vblank_just_set = true`; if `ctrl.nmi_output` is set, calls `raise_nmi()` immediately (`05-nmi_timing`). |
| `$2002` same-dot suppression | `$2002` read while `vblank_just_set == true` | Returns bit 7 = 0, clears `status.vblank`, clears `nmi_interrupt` and `nmi_delay` (`02-vbl_set_time`). |
| `$2002` same-cycle cancel | `MainBus::read_access` reading `$2002` | If `nmi_edge_seen` rose on this cycle (`!nmi_edge_seen_prev`), clears `nmi_edge_seen` to cancel the uncommitted NMI (`06-suppression`). |
| `$2000` disables NMI | `MainBus::write` writing `$2000` | PPU drops `nmi_interrupt`; if `nmi_edge_seen && !nmi_edge_seen_prev && !nmi_line`, cancels the uncommitted edge raised in the same cycle (`04-nmi_control`, `08-nmi_off_timing`). |
| `$2000` enables NMI | `PPU::cpu_write(0)` | When bit 7 transitions 0→1 while `status.vblank` is true, calls `raise_nmi()` immediately. |
| VBL clear | `(261, 2)` | Clears `vblank`, `sprite_zero_hit`, `sprite_overflow`, `nmi_interrupt`, and `nmi_delay`. Because the CPU samples at the end of a 3-dot cycle, dot 2 matches the hardware-visible boundary (`03-vbl_clear_time`). |

---

## 4. OAM DMA and DMC DMA

### 4.1 OAM DMA (`$4014`)

- Writing `$4014` only records `dma_request = Some(data)`. After the current instruction finishes—and before interrupt dispatch—[`NesConsole::step`](../../src/nes.rs) executes [`MainBus::run_dma`](../../src/bus.rs).
- **Cycle count and parity**: `extra = ((self.cpu_cycle_count & 1) ^ 1) as u16`, totaling `513 + extra` cycles (1 or 2 alignment ticks, then 256 bytes at 2 cycles/byte).
- **`OAMADDR` semantics**: writes start at the current `ppu.oam_addr` and wrap modulo 256 without modifying `oam_addr` itself (`blargg_ppu_tests_2005/sprite_ram`).
- **Interaction with interrupts**: `NesConsole::step` polls IRQ via `irq_asserted_before_tick(delay)` **before** running `run_dma`. An IRQ already asserted before `$4014` dispatches right after DMA finishes; an IRQ asserted during DMA waits until the next instruction completes (`cpu_interrupts_v2/4-irq_and_dma`).

### 4.2 DMC DMA

- **Request and deferred halt**: when [`APU::tick_one`](../../src/apu.rs) finds the DMC sample buffer empty with bytes remaining, it returns the sample address and stores it in `MainBus::dmc_dma_pending`.
- **Triggers only on read cycles** ([`MainBus::read`](../../src/bus.rs)): on the CPU's next memory read, DMA halts the CPU and **repeats that read** `1 + (cpu_cycle_count & 1)` times (so `$2007` advances VRAM address, `$4016` shifts the controller, and `$4015` clears frame IRQ), fetches the sample byte via `peek` into `apu.fill_sample(byte)`, and adds 4 cycles to `dmc_stolen_cycles`.
- **Paying the 4-cycle stall**: [`CPU::step`](../../src/cpu/core.rs) at instruction end and [`NesConsole::step`](../../src/nes.rs) after interrupt vector sequences call `take_immediate_stolen_cycles()` to tick the bus for the stolen cycles.

---

## 5. APU Frame Counter and Timing Calibration

Implemented in [`src/apu.rs`](../../src/apu.rs):

- **Event thresholds (`FRAME_EVENTS`)**: `[7457, 14913, 22371, 29829, 14913, 29829, 29830, 29830, 37281]` (representing `q1..q4`, `h1`, `h2`, `irq`, `reset`, and `s5_last`).
- **Write parity jitter**: writing `$4017` sets `frame_step_offset` based on `total_cpu_cycles & 1` (even = `0`, odd = `−2`); an odd-cycle write skips one APU clock, adding 2 ticks to the first sequence.
- **First-sequence phase shift**: after writing `$4017` until the first sequence reset (`frame_first_sequence == true`), half-frame clocks and sequence resets apply `shift = 2` (landing at `14915`, `29831`, `37283`) before returning to nominal thresholds (`05.len_timing_mode0`, `10.len_halt_timing`). In 5-step mode, the final quarter+half clock fires at `37281 + shift` and resets on the next cycle.
- **Dedicated Frame IRQ countdown and 3-cycle window**: because the first sequence shifts by `+2` while mode-0 IRQ strictly fires `29831` (even) or `29832` (odd) CPU cycles after the write (then every `29830` cycles), a separate `frame_irq_countdown` tracks IRQ timing and asserts `frame_interrupt` across three consecutive CPU cycles via `frame_irq_arm = 2` (`apu_test/4-jitter`, `6-irq_flag_timing`).
- **Same-cycle read/write guards**: `length_before_clock` captures all four length counters before a half-frame clock, with `length_clocked` active for that APU cycle. A same-cycle `$4015` read returns pre-clock lengths (`05.len_timing_mode0`), and a same-cycle write to a length register (`$4003`/`$4007`/`$400B`/`$400F`) ignores the reload if the counter was previously non-zero (`11.len_reload_timing`).
- **Power-on and reset**: both `APU::power_on` and `APU::rearm_frame_counter` pre-run `POWER_ON_FRAME_AGE = 9` frame-counter ticks after applying `$4017` (`09.reset_timing`, `apu_reset/4017_timing`).
- **DMC bit timer**: [`DmcChannel::clock_timer`](../../src/apu/dmc.rs) reloads with `timer_period.saturating_sub(1)` to avoid a 1-cycle off-by-one drift (`apu_test/8-dmc_rates`).

---

## 6. PPU Sprite Evaluation and MMC3 A12 Filtering

- **Sprite overflow** ([`src/ppu/sprite.rs`](../../src/ppu/sprite.rs)):
  - During cycles `65..=256`, one OAM byte is read every 2 dots (odd dots).
  - As soon as the 9th in-range sprite is detected, `status.sprite_overflow = true` is set immediately rather than waiting until dot 256 (`sprite_overflow_tests/3.Timing`).
  - Once 8 sprites are found, evaluation continues **without resetting `oam_eval_phase`**, causing subsequent tile/attribute/X bytes to be misread as Y coordinates (hardware bug tested by `4.Obscure`).
  - Evaluation stops once the OAM address reaches `>= 256` without wrapping to 0 (`2.Details #9`).
- **MMC3 A12 clocking** ([`src/ppu.rs`](../../src/ppu.rs), [`src/ppu/frame.rs`](../../src/ppu/frame.rs), [`src/rom/mappers/mapper4.rs`](../../src/rom/mappers/mapper4.rs)):
  - Each dot updates A12 from actual render fetches (BG pattern fetch follows `$2000` bit 4, sprite pattern fetch follows `$2000` bit 3, dummy NT fetches on dots 337–340 pull low, other dots hold). Both the second `$2006` write and `$2007` reads/writes (before and after +1/+32 increment) also drive A12 (`3.A12_clocking`).
  - Low-pass filtering (`A12_FILTER_DOTS = 10`) collapses the 8 sprite pattern fetches per scanline and brief cross-scanline dips into a single clock (`4.Scanline_timing`).
  - `Mapper4` implements revision-B semantics and latches the IRQ line via `irq_pending` until cleared by `$E000`/`$E001`.

---

## 7. Verified Do-Not-Touch Zones

Each change below has been empirically tested and proven to regress the test suite. **Do not attempt any of these without redesigning the entire timing model**:

1. **Do not move VBL clear from `(261, 2)` back to `(261, 1)`** → immediately breaks `ppu_vbl_nmi 03-vbl_clear_time`.
2. **Do not remove the 1-cycle latch delay of `nmi_edge_seen_prev`** (reading `nmi_edge_seen` directly) → shifts the entire `ppu_vbl_nmi 05-nmi_timing` table.
3. **Do not change `MainBus::read`/`write` to "run 2 dots → access → run 1 dot"** → shifting the global access point breaks both calibrated `apu_test` and `ppu_vbl_nmi`.
4. **Do not change OAM DMA parity back to `cpu_cycle_count & 1`** or delay `irq_asserted_before_tick` by 1 cycle → immediately breaks `cpu_interrupts_v2/4-irq_and_dma` and `5-branch_delays_irq`.
5. **Do not merge `frame_irq_countdown` back into `frame_step` thresholds** → the first-sequence `+2` shift makes it impossible for `4-jitter` and `6-irq_flag_timing` to pass simultaneously.
6. **Do not rewrite the CPU into a record-and-replay pseudo cycle-stepped loop** → PPU/APU reads have destructive side effects (clearing VBL/IRQ, advancing `v`); side-effect-free `peek` reads wrong state, while real reads execute side effects twice.
