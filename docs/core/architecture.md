# Rust_Nes Architecture and Coding Conventions

This document describes the emulator's layering, how a CPU instruction flows through every hardware component, and the Rust conventions used across the codebase. The goal is straightforward: put new features in the right file, write them in the right shape, and ensure every change is verifiable.

## 1. Layering and Module Map

The project is a single binary crate structured strictly top-down. **Upper layers may depend on lower layers; lower layers never know upper layers exist.**

| Layer | File(s) | Responsibility |
|-------|---------|----------------|
| Entry | `main.rs` | Module declarations, CLI parsing (ROM path / `--headless`), startup error reporting, and headless loop. |
| Platform | `window.rs` | Desktop window (`minifb`), 2× integer scaling, keyboard & hotkeys (F2/F5/F7), Windows DPI & timer resolution. |
| Platform | `pacer.rs` | 60.0988 Hz audio-feedback frame pacer (`FramePacer`, sleep + spin wait, and lag resync). |
| Platform | `audio.rs` | `rodio` output queue and sample-rate conversion. |
| Console | `nes.rs` | `NesConsole`: wires CPU/PPU/APU/bus, drives `step`/`step_frame`, handles save/load state. |
| Bus | `bus.rs` | `MainBus`: memory map, PPU register I/O, OAM DMA, DMC sample fetches, NMI/IRQ line sampling. |
| Processor | `cpu/` | 6502 core: opcode decoding, addressing modes, instruction ops, interrupt entry. |
| Graphics | `ppu/` | PPU: registers, VRAM/OAM/palettes, per-dot rendering pipeline. |
| Audio | `apu/` | APU: frame counter, five channels, mixer. |
| Cartridge | `rom/` | iNES parsing, `Mapper` trait, shared `PrgRam`, and nine mapper implementations. |
| Peripherals | `ram.rs`, `joypad.rs`, `cartridge.rs` | 2 KiB work RAM (with mirroring), controller shift register, cartridge black-box wrapper. |
| Constants | `constants.rs`, `apu/constants.rs` | Interrupt vectors, framebuffer dimensions, frame counter & DMC period tables. |

`cartridge.rs` is the sole cartridge boundary: `NesConsole` receives a `Cartridge` and never reads `.nes` files directly; all mapper differences are encapsulated inside `rom/`.

Time units (frame / scanline / dot, reset length) are defined once in [`hardware-timing.md`](hardware-timing.md) §0.

## 2. Execution Model

### 2.1 Lifecycle of a CPU Instruction

```
NesConsole::step()
├─ CPU::step(&mut bus)                     // Execute one instruction, return cycle count
│   ├─ decoder: u8 -> Opcode (instruction + addressing mode + base cycles)
│   ├─ ops/*: issue bus.read / bus.write in hardware cycle order
│   └─ fill remaining internal cycles with bus.tick()
├─ OAM DMA ($4014 queues request; runs 513/514 cycles after instruction completes)
├─ Interrupt dispatch (NMI edge takes priority, then IRQ)
└─ DMC DMA 4-cycle stall (accumulated in stolen cycles, paid after instruction or interrupt sequence)
```

DMC DMA itself fires on the next **read** cycle: `MainBus::read` ticks first, and if the APU has requested a sample byte, repeats that read (1 or 2 times depending on cycle parity) before fetching the sample. Repeated reads carry full hardware side effects, so `$2007` advances VRAM address again and `$4016` shifts an extra bit—matching what `read_joy3` and `dmc_dma_during_read4` test.

`CPU::step` is **instruction-stepped**: the order of bus accesses inside each handler matches hardware cycle order, and the delta between declared cycle count and actual bus accesses is padded with idle bus ticks. This model passes every timing test in the suite while keeping instruction handlers readable as straight-line dataflow rather than cycle-level state machines.

### 2.2 Bus: 1 CPU Cycle = 3 PPU Dots

Every `MainBus::read`/`write` calls `BusInterface::tick` (`tick_with_dots(3)`), so each CPU bus access advances exactly 3 PPU dots and 1 APU cycle:

```
MainBus::tick_with_dots(3)
├─ Snapshot IRQ line state (for penultimate-cycle polling)
├─ PPU::tick(3)      // Per-dot: scanline/cycle, VBL, NMI line, BG/sprite pipeline
├─ APU::tick_one()   // Frame counter + channels; requests DMC sample from bus when needed
└─ Sample NMI line and latch rising edges
```

The PPU is the only component that operates in dots; both CPU and APU advance in 3-dot steps. **Never** assume dot-level timing outside the PPU.

The same tick drives the cartridge's scanline counter: on every dot, the PPU updates address line A12 according to the actual fetch schedule (BG pattern fetches use `$2000` bit 4, sprite pattern fetches use bit 3, nametable/attribute fetches pull A12 low), while CPU `$2006`/`$2007` accesses put `v` on the bus. The PPU applies a low-pass filter (`A12_FILTER_DOTS = 10` dots, spanning the 3-M2-cycle threshold) to collapse the eight sprite pattern fetches per scanline into a single clock. Each CPU cycle, `MainBus` feeds accumulated rising edges to `Mapper::tick_mapper_irq`, where MMC3 clocks its counter with revision-B semantics and latches IRQ until acknowledged via `$E000`/`$E001` (blargg `mmc3_irq_tests`, `mmc3_test`).

### 2.3 Interrupt Model

- **NMI is edge-triggered**: whenever the PPU raises NMI it sets `nmi_rise`; the bus latches it into `nmi_edge_seen` on each CPU cycle, and the CPU polls on the instruction's penultimate cycle before dispatching at instruction end. Consequently, a `$2002` read can suppress an edge within the same CPU cycle, but cannot cancel an already-latched edge.
- **IRQ is level-triggered**: the bus snapshots IRQ state before each tick (`irq_before_tick`), and the CPU uses `poll_delay` to select which cycle to sample. `poll_iflag` captures the `I` flag visible at poll time, so `CLI`/`SEI`/`PLP` take effect with a one-instruction delay (`PLP` writes the popped `P` on the poll cycle itself), whereas `RTI`/`BRK` update `poll_iflag` eagerly with no delay.
- **`BRK` polls NMI directly** (`cpu/ops/branch_jump.rs`) and decides on cycle 5 whether NMI hijacks the vector; the IRQ entry sequence performs the same poll after pushing status (`cpu/interrupt.rs`), allowing NMI to hijack during the first 4 cycles.

Timing comments must cite the exact test ROM and table row (e.g., `ppu_vbl_nmi 07-nmi_on_timing`, `cpu_interrupts 3-nmi_and_irq`).

### 2.4 Cartridge and Mappers

`rom.rs` parses iNES / NES 2.0 headers, and `rom/mappers.rs` uses the `MapperVariant` enum plus a `delegate!` macro for static dispatch (no `Box<dyn Mapper>` vtable or lifetime overhead). Default methods on the `Mapper` trait implement hardware-sensible no-ops, so new mappers only override what differs. CHR bank switches recopy only affected 1 KiB blocks via `take_chr_dirty_blocks()`. Nametable mirroring is also owned by the mapper: MMC1/MMC3/VRC6 can switch mirroring at runtime, and `MainBus` syncs `ppu.mirroring` after mapper register writes (including MMC1 one-screen lower/upper modes).

Battery-backed saves are managed centrally by `Cartridge`: mappers with PRG-RAM (NROM, MMC1, MMC3, MMC5, FME-7) share the `PrgRam` type and expose it via `battery_ram()` / `battery_ram_mut()`. `Cartridge::from_file` loads `<rom>.sav` on startup, and the platform layer calls `NesConsole::save_battery()` periodically and on exit. Individual mappers know nothing about file paths or save formats.

### 2.5 Hardware Reset and Warm Boot

`NesConsole::reset()` models the hardware `/RESET` pin—not reloading the ROM:

- **CPU**: `CPU::reset` executes the full 7-cycle sequence—2 dummy reads (`PC`, `PC+1`), 3 stack *reads* (`$0100|S`, `|S-1`, `|S-2`, read-only without writing), decrementing `S` by 3, setting `I`, and fetching the reset vector from `$FFFC`/`$FFFD`. `A`/`X`/`Y`, the decimal flag, and stack RAM remain intact so games can distinguish cold boot from warm boot (`cpu_reset/registers` expects `A=$34 X=$56 Y=$78 P=$FF S=$0F`).
- **PPU**: `PPU::reset` clears `ctrl`, `mask`, `status`, `v`, `t`, `x`, `w`, `oam_addr`, and the NMI line; VRAM, palettes, OAM, CHR, and frame/scanline counters stay untouched (rendering stops, memory is preserved).
- **APU**: `APU::reset` behaves like writing `$00` to `$4015`—disables all channels, clears length counters, and clears frame/DMC IRQs. Write-only registers (duty, period, halt, sweep, DMC address) persist, so a halted triangle channel keeps playing (`apu_reset`). Afterward, `APU::rearm_frame_counter` replays the last `$4017` write and pre-runs 9 cycles, matching power-up (`apu_reset/4017_timing`).
- **Mappers**: `Mapper::reset` defaults to no-op; only MMC1 (shift register + `control = $0C`) and MMC3 (bank/IRQ registers) override it. MMC1's control register determines which bank holds the reset vector, and MMC3's IRQ must be cleared before the game reinitializes.
- **Preserved**: 2 KiB work RAM, PRG-RAM (including battery save), VRAM/palettes/OAM, and already-queued audio samples. Reset neither reloads `.sav` nor clears frame baselines beyond `last_ppu_frame`.

In the test harness, writing `0x81` to `$6000` requests a reset: `run_until_result` waits 12 frames (>100 ms), invokes `NesConsole::reset()`, and ignores residual `$81` values for the next 30 frames to prevent double-triggering.

### 2.6 Platform Frame Pacing (`window.rs` / `pacer.rs`)

An NTSC NES frame is not 60.0 Hz: 89,342 PPU dots ÷ 3 = 29,780.67 CPU cycles, which at 1.7897725 MHz equals 16.639 ms (**60.0988 Hz**). Because each `step_frame()` produces one NES frame, the platform layer paces itself:

- **Audio is the master clock**: `Sink::len()` reports the number of queued per-frame audio buffers, targeting 3 buffers (~33 ms buffered + 1 playing). Each frame, `FramePacer::advance` nudges the frame period by ±40 µs (±0.24%, clamped to 16.2–17.1 ms) based on queue depth to absorb minor drift between the host audio clock and nominal 44,100 Hz. Game speed stays accurate; only hardware clock skew is compensated.
- **Never block on audio writes**: older `AudioOut::append` looped `while sink.len() > 2 { sleep(1ms) }`. On Windows, `Sleep(1)` has coarse ~1–16 ms granularity and `len()` only drops when a full 16.6 ms buffer drains, producing alternating 19–22 ms and 2 ms frame times (measured p50 = 19.4 ms). `append` now never sleeps; it only drops samples as an emergency valve if the queue exceeds 6 buffers.
- **Sleep + short spin**: `wait_until()` sleeps for `remain - 2 ms` and spins for the final 2 ms. On Windows, `timeBeginPeriod(1)` (`winmm`) lowers OS timer granularity to 1 ms. Pure sleep jitter (~0.9–1.7 ms) exceeds visible stutter thresholds.
- **Resync on stall**: if `next_frame` is already in the past (e.g., dragging the window or hitting a debugger breakpoint), reset the deadline to `now + 1 ms` instead of burst-catching up.
- **Measured (Super Mario Bros., 20 s)**: p50 = 16.62 ms, p99 = 18.44 ms, max = 20.45 ms, audio queue steady at 2–4 buffers, ~29% of one CPU core (compared to p50 = 19.41 ms, p90 = 21.09 ms, and periodic 1.9 ms bursts before the fix).
- **No vsync in `minifb`**: this project pins `minifb 0.24`, and upstream through 0.29 still lacks vsync (`WindowOptions` has no vsync field, `set_target_fps()` is sleep throttling, and the Windows backend uses GDI `StretchDIBits` without waiting for vblank). The 60.0 Hz vs. 60.0988 Hz mismatch causes DWM to repeat one frame roughly every 10 seconds—a refresh-rate delta, not a pacing bug.

### 2.7 Save-State Format

Save states are a single binary blob serialized exclusively through `Writer`/`Reader` in `src/state.rs`. Callers only read/write fields; bounds errors return `Option`, so truncated files never panic and never leave half-loaded state (loading decodes everything into a staging struct and applies atomically).

| Section | Contents |
|---------|----------|
| `version` (1 byte) | Currently `0x04` |
| CPU | `a, x, y, pc, sp, p` |
| PPU | `v/t/x/w`, `scanline/cycle/frame`, `odd_frame`, `read_buffer`, `oam_addr`, OAM (256 B), VRAM (2 KiB), palette (32 B), CHR (8 KiB) |
| PPU registers | `ctrl, status, mask` (since `0x04`) |
| RAM | 2 KiB (`bus.rs::ram_data`) |
| Mapper | `u32` length + mapper-specific payload |
| APU | `u32` length + payload (109 bytes) |

Version history and backward compatibility:

| Version | Change | Load Behavior |
|---------|--------|---------------|
| `0x01` | CPU + PPU only | Return immediately after reading PPU |
| `0x02` | Added RAM + deprecated 8,192-byte WRAM | `reader.skip(8192)` |
| `0x03` | Removed deprecated WRAM; added mapper & APU sections | Standard |
| `0x04` | Appended `ctrl/status/mask` to PPU section | `version < 0x04` leaves registers unchanged |

`0x04` is essential: without `PPUMASK` in the save state, relaunching the emulator and pressing F7 produces a solid black screen because rendering starts disabled until the game rewrites `$2001`. That bug is only caught by loading a state onto a **freshly booted** console (`testing/state_tests.rs::loaded_state_resumes_identically_on_a_fresh_console`); loading back into the same running console masks the bug because the registers are still populated.

Four rules for changing the save format:

1. Any change to field order or byte length must bump the version byte and keep legacy load branches so older saves still load.
2. Update `(length, FNV-1a)` in `testing/state_tests.rs::state_format_is_pinned`. This is the only check that catches a writer and reader drifting together—round-trip tests stay symmetric even when the wire format silently changes.
3. Mapper payloads have no independent version tag; changing a mapper payload changes the outer format.
4. Any written field that is never read back will immediately fail `save_load_save_is_byte_identical`.

### 2.8 Settled Architectural Trade-Offs (Do Not Overturn)

These four core boundaries are settled. **Do not** overturn them for "generality" or rewrites. Full rationale, rejected alternatives, and costs are documented in [`design-decisions.md`](design-decisions.md); hardware timing danger zones live in [`hardware-timing.md`](hardware-timing.md) §7.

- **Instruction-stepped CPU + `schedule_table`** (ADR-001): do not rewrite into a micro-op state machine or record-and-replay loop.
- **`MapperVariant` enum static dispatch** (ADR-002): do not switch back to `Box<dyn Mapper>`.
- **Single-owner bus without `RefCell`** (ADR-003): do not introduce shared interior mutability.
- **CHR refresh-on-write + dirty mask** (ADR-004): do not convert to PPU fetch-through-mapper (mechanics and benchmarks in [`chr-banking.md`](chr-banking.md)).

## 3. Rust Coding Conventions

### 3.1 Modules and Visibility

- One concept per file. Use modern Rust module layout (`foo.rs` + `foo/`), not `mod.rs` (`testing/mod.rs` is the sole exception for test aggregation).
- Private by default; make items `pub` only when needed across modules. Prefer `pub(crate)` or `pub(super)` inside the crate.
- Tests live in `testing/`: `src/main.rs` mounts `#[cfg(test)] #[path = "../testing/mod.rs"] mod tests;` (covering `battery_tests`, `frame_tests`, `interrupt_poll_tests`, `mirroring_tests`, `pacer_tests`, `rom_header_tests`, `schedule_tests`, and `state_tests`); `src/nes.rs` mounts `rom_tests.rs` and `reset_tests.rs` via `#[path]` so ROM tests can read private bus state (`$6000` PRG-RAM, PPU OAM) without exposing test-only accessors in production APIs. Other modules mount their own `*_tests.rs` the same way to inspect private fields.
- `src/` contains zero inline test modules: save-state round-trips, format pinning, and all 9 mapper tests live in `testing/`. The 61 ROM-free unit/contract tests run in CI; the 63 ROM/golden regression tests are marked `#[ignore]` for local runs.
- Platform I/O is restricted to `main.rs`, `window.rs`, `pacer.rs`, and `audio.rs`. Everything from `nes.rs` down touches no windows, keyboards, audio devices, or file dialogs.
- Test-only diagnostic fields (e.g., PPU `split_hit`, `row_x`, `a12_log`) are gated behind `#[cfg(test)]` and compiled out of release builds.

### 3.2 Naming

- Types: `CamelCase`; functions/variables: `snake_case`; constants: `SCREAMING_SNAKE_CASE`.
- Keep hardware acronyms uppercase: `CPU`, `PPU`, `APU`, `DMA`, `OAM`, `CHR`, `PRG`, `NMI`, `IRQ`, `VBL`; write hardware registers in `$2002` notation.
- Lead function names with verbs: `read_prg`, `write_prg`, `raise_nmi`, `take_nmi_edge`, `step_frame`. Prefix booleans with `is_`, `has_`, or `can_`.
- Consistent verb semantics across modules: timing advancement uses `step`/`tick`, bus accesses use `read`/`write`, and read-and-clear operations use `take_*`.

### 3.3 State and Constants

- Centralize hardware constants in `constants.rs` and `apu/constants.rs` instead of scattering magic numbers; single-site small constants may stay local if named.
- Match NESdev Wiki field names (`v`, `t`, `x`, `w`, frame counter steps) so code maps directly to hardware specs without mental translation.
- Minimize mutable state scope: prefer local variables over struct fields; add fields only when state must persist across cycles or modules.

### 3.4 Error Handling

- Use `Result` for file/ROM I/O and unsupported mapper IDs (`Cartridge::from_file` returns `Err`). On startup failure, `main.rs` prints the error to stderr and exits non-zero without panicking—ROMs are untrusted input, not programmer bugs.
- Never panic on the CPU/PPU/APU hot path; treat unimplemented hardware behavior as documented no-ops.
- Reserve `debug_assert!` for internal invariants (cycle budgets, index bounds), never user input validation.

### 3.5 Single Source of Truth for Rules

Executable rules for comments, lints, exception syntax (`#[expect(lint, reason)]`), and commit hygiene live in [`AGENTS.md`](../../AGENTS.md). This section only documents structural conventions for writing code in this repo. Adding or relaxing rules is a contract change—never edit docs alone.

## 4. Common Modification Workflows

### Adding or Fixing a CPU Instruction

1. `cpu/decoder.rs`: map opcode → instruction, addressing mode, and base cycle count.
2. `cpu/ops/`: express cycle order through `bus.read`/`bus.write` sequence; place extra `bus.tick()` calls at the hardware-accurate cycle rather than dumping them at the end.
3. `testing/schedule_tests.rs`: run `regenerate_schedule_table` to update `testing/schedule_table.rs`, then verify with `schedule_table_matches_handlers`.
4. Run `cargo test --release` plus `instr_timing` / `all_instrs`.

### Adding a Mapper

1. Implement `Mapper` in `rom/mappers/<name>.rs` (overriding only non-default behavior; compose `PrgRam` if the mapper has PRG-RAM).
2. Register the variant in `MapperVariant` and `delegate!` inside `rom/mappers.rs`.
3. Map the iNES mapper ID in `rom.rs`.
4. Add unit/round-trip coverage in `testing/<name>_tests.rs` and `testing/state_tests.rs`, plus ROM regressions in `rom_tests.rs` where available.

### Fixing PPU Timing

1. Reproduce with a single ROM in `testing/rom_tests.rs` (adding a temporary `diag_*` test if dot/cycle logs are needed).
2. Edit `ppu/frame.rs` (per-dot pipeline) or `ppu.rs` (register behavior), changing one phase at a time.
3. Verification order: target ROM → full blargg PPU suite → golden frames.
4. Only run `REGEN_GOLDEN=1` when visual output is expected to change, and explain why in the commit message.

### Fixing APU Timing

- `apu.rs` owns the frame counter and mixer; individual channels live in `pulse.rs`, `triangle.rs`, `noise.rs`, and `dmc.rs`.
- DMC sample fetches are supplied by `MainBus::clock_apu`, and the 4-cycle stall is paid in `CPU::step`; always check the DMC subtests in `apu_test` when modifying either side.

## 5. Testing Strategy

Four layers: unit & contract tests (`testing/*_tests.rs`, covering save-state round-trips, format pinning, mapper symmetry, and `FramePacer`, run automatically in CI), ROM regressions (`testing/rom_tests.rs`, marked `#[ignore]`, failing on missing files), visual regression (`testing/frame_tests.rs` golden hashes), and CI static gates (`fmt` / `clippy` / policy scans).

```bash
pwsh -File scripts/verify.ps1        # fmt + clippy + policy + 61 unit/contract tests
pwsh -File scripts/verify.ps1 -Full  # adds 63 ROM regressions & golden frames
```

Bug-fix order is always: **failing test first → minimal fix → full suite + golden frames green**. Running `cargo test` right after cloning executes all 61 fast tests; the 63 local ROM tests are marked `#[ignore]`. See [`test-rom-coverage.md`](../verification/test-rom-coverage.md) for current coverage and gaps, and [`design-decisions.md`](design-decisions.md#adr-010-public-testing-unit-tests-and-local-only-roms) for the CI vs. local split.

## 6. Terminology and Time Units

Consolidated in [`hardware-timing.md`](hardware-timing.md) §0 so hardware facts and danger zones live in one place.
