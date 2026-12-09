# Pre-UI Core Deduplication and Contract-Alignment Refactoring Plan

> Status: **Completed (Batches 1–4 all landed and verified with `pwsh -File scripts/verify.ps1 -Full`: 61 unit/contract tests + 63 ROM/golden regressions green)**
>
> Date: 2026-12-08
>
> Lifecycle: This document is a milestone refactoring plan executed prior to building the GPUI desktop frontend, kept separate in `docs/plans/` from the settled core specs in [`docs/core/`](../README.md). Kept as a historical record now that all batches have passed `scripts/verify.ps1 -Full`.

## 1. Goals and Hard Red Lines

Before starting [`Rust_UI/gpui-architecture.md`](../Rust_UI/gpui-architecture.md), eliminate genuine duplication across the core and platform layers and close contract gaps uncovered while auditing code against the docs, so the future GPUI frontend can reuse pacing, save-state serialization, and error handling directly without duplicating logic.

Every batch must obey four red lines:
1. **Preserve the save-state wire contract** ([ADR-005](../core/design-decisions.md#adr-005-versioned-save-state-format-and-single-codec)): `state_format_is_pinned` length `20917` and FNV-1a hash `12664245174736396932` must stay byte-identical.
2. **Never touch timing danger zones**: obey [`docs/core/hardware-timing.md`](../core/hardware-timing.md) §7 and `schedule_table_matches_handlers`.
3. **Respect the abstraction budget**: follow [`AGENTS.md`](../../AGENTS.md) §5—no new crates, no dynamic dispatch on the hot path, and every new abstraction must have concrete call sites.
4. **Verify each batch independently**: run `pwsh -File scripts/verify.ps1 -Full` locally with the MSVC toolchain to green before moving to the next batch.

---

## 2. Batched Refactoring Plan (Low → High Risk)

### Batch 1: APU Channel Serialization Deduplication + Atomic Save-State Loading (✅ Done)

- **Files**: `src/apu.rs`, `src/apu/{pulse,triangle,noise,dmc,envelope,sweep}.rs`, `src/nes.rs`, `src/bus.rs`, `testing/state_tests.rs`
- **Problems addressed**:
  1. `save_state()` and `restore()` in [`src/apu.rs`](../../src/apu.rs) repeated all 19 `pulse1`/`pulse2` fields 4 times and `envelope` fields 6 times.
  2. Same-cycle length-reload blocking (`length_reload_blocked`) for `$4003/$4007/$400B/$400F` in [`src/apu.rs`](../../src/apu.rs) was duplicated 4 times.
  3. `apply_state()` in [`src/nes.rs`](../../src/nes.rs) (as well as `apu.rs` and mapper `load_state`) mutated state in place while parsing, leaving half-loaded state on truncated files in violation of [`docs/core/architecture.md`](../core/architecture.md) §2.7.
  4. `apply_state()` did not resync `self.last_ppu_frame = self.bus.ppu_frame()`, and [`MainBus::mapper_load_state`](../../src/bus.rs) did not resync `self.ppu.mapper_irq = self.mapper.irq_line()`.
- **Implementation**:
  - Added module-internal `write_state(&self, out: &mut Writer)` and `read_state(reader: &mut Reader<'_>) -> Option<...>` on `Envelope`, `Sweep`, and all five APU channels while keeping the 109-byte layout unchanged.
  - Extracted a `write_length_reg` helper consolidating `$4003/$4007/$400B/$400F`.
  - Changed `NesConsole::apply_state()` to a two-phase Parse → Commit flow: parse CPU / PPU / RAM / mapper / APU into staging values first, commit atomically only if every section succeeds, and sync `last_ppu_frame` and `ppu.mapper_irq`.
- **Acceptance criteria**:
  - New unit tests feeding save blobs truncated at PPU / RAM / mapper / APU boundaries assert console state stays completely untouched, and loading across different frame numbers executes a full frame on the next `step_frame()`.
  - `pwsh -File scripts/verify.ps1 -Full` green (verifying `state_format_is_pinned`, `save_load_save_is_byte_identical`, `loaded_state_resumes_identically_on_a_fresh_console`, and `every_mapper_round_trips_its_state`).

### Batch 2: Extract `FramePacer`, Byte-Slice Save API, and Edge-Triggered Hotkeys (✅ Done)

- **Outcome**: Split `src/main.rs` into a pure entry point + [`src/window.rs`](../../src/window.rs) + [`src/pacer.rs`](../../src/pacer.rs) (with `FramePacer` and `EdgeKey` for `F2`/`F5`/`F7`), added `NesConsole::save_state_bytes` / `load_state_bytes`, converted file helpers to return `Result`, and added 3 deterministic unit tests in [`testing/pacer_tests.rs`](../../testing/pacer_tests.rs).
- **Files**: `src/main.rs`, `src/window.rs`, `src/pacer.rs`, `src/nes.rs`
- **Problems addressed**:
  1. ~~[ADR-009](../core/design-decisions.md#adr-009-audio-queue-driven-600988-hz-frame-pacing) pacing logic was hardcoded inside `src/main.rs`'s `minifb` loop~~ (extracted into `src/pacer.rs`).
  2. [`src/nes.rs`](../../src/nes.rs) called `std::fs` directly and swallowed I/O errors with `let _ =` in `save_state`/`load_state`/`save_battery`, blocking future GPUI `%APPDATA%` storage and UI error notifications.
  3. ~~`F5`/`F7` lacked edge detection~~ (unified in `src/window.rs`).
- **Implementation**:
  - Added pure in-memory APIs on `NesConsole`: `save_state_bytes(&self) -> Vec<u8>` and `load_state_bytes(&mut self, data: &[u8]) -> Result<(), String>`; file path wrappers now propagate `Result` instead of swallowing errors.
  - Added `FramePacer` unit tests verifying ±40 µs adjustments, 16.2–17.1 ms clamping, and expired-deadline resync without burst catch-up.
- **Acceptance criteria**:
  - `pwsh -File scripts/verify.ps1` green plus manual check that holding F5/F7 triggers only once.

### Batch 3: Shared 8 KiB / 64 KiB `PrgRam` Composition Type for Mappers (✅ Done)

- **Files**: `src/rom/mapper.rs`, `src/rom/mappers/{mapper0,mapper1,mapper4,mapper5,fme7}.rs`
- **Problems addressed**:
  - Five battery-backed mappers each declared their own PRG-RAM array and `battery: bool`, duplicating `battery_ram()`, `battery_ram_mut()`, and state-length validation.
- **Implementation**:
  - Defined a value type `PrgRam` encapsulating the backing buffer, `battery: bool`, and `read`/`write`/`battery_ram`/`battery_ram_mut`/`write_state`/`read_state`; composed it across all 5 mappers (5 real call sites, zero dynamic dispatch).
- **Acceptance criteria**:
  - `pwsh -File scripts/verify.ps1 -Full` green (`battery_save_round_trips`, `nrom_battery_save_round_trips`, `every_mapper_round_trips_its_state`, `state_format_is_pinned`).

### Batch 4: CPU RMW / ALU Deduplication + Remove Hot-Path `dyn CpuBus` and `panic!` (✅ Done)

- **Files**: `src/cpu/{core,decoder,addressing,interrupt,stack_flags}.rs`, `src/cpu/ops/*.rs`, `testing/interrupt_poll_tests.rs`
- **Problems addressed**:
  1. The 6502 RMW sequence (address fetch → `read_operand_rmw` → dummy write → write new value) was duplicated 12 times across [`shift_rotate.rs`](../../src/cpu/ops/shift_rotate.rs), [`memory.rs`](../../src/cpu/ops/memory.rs), and [`unofficial.rs`](../../src/cpu/ops/unofficial.rs).
  2. Binary `ADC` addition and overflow math was duplicated across [`alu.rs`](../../src/cpu/ops/alu.rs) and [`unofficial.rs`](../../src/cpu/ops/unofficial.rs); `CMP`/`CPX`/`CPY` comparison logic was duplicated 3 times.
  3. [`src/cpu/core.rs`](../../src/cpu/core.rs) and instruction handlers took `&mut dyn CpuBus` (dynamic dispatch on the hot path), contradicting [`AGENTS.md`](../../AGENTS.md) §5.
  4. [`src/cpu/core.rs`](../../src/cpu/core.rs) kept a hot-path `panic!` because `decode_opcode` returned `Option<Opcode>`, contradicting [`docs/core/architecture.md`](../core/architecture.md) §3.4.
- **Implementation**:
  - Extracted zero-cost closure helper `rmw_op` consolidating all 12 RMW instructions and guaranteeing the 6502 dummy write.
  - Extracted `adc_byte(cpu, val)` (shared by `ADC` / `SBC` / `RRA` / `ISC`) and `compare_reg(cpu, reg, val)` (shared by `CMP` / `CPX` / `CPY`).
  - Changed [`decode_opcode`](../../src/cpu/decoder.rs) to return `Opcode` directly (all 256 opcodes are defined and exhaustively checked at compile time), eliminating the hot-path `panic!`.
  - Replaced `&mut dyn CpuBus` on the CPU execution path with static generics `&mut impl CpuBus` (preserving `DummyBus` test compatibility).
- **Acceptance criteria**:
  - `pwsh -File scripts/verify.ps1 -Full` green (verifying `schedule_table_matches_handlers`, all blargg CPU/timing/interrupt suites, and golden frames).
  - Fixed the `$4020..=$FFFF` typo in [`docs/core/chr-banking.md`](../core/chr-banking.md) §3 (only `$8000..=$FFFF` triggers `refresh_chr()`).

---

## 3. Explicit Non-Goals (Anti-Over-Abstraction)

The following constructs have surface-level repetition but reflect deliberate trade-offs and were **intentionally left untouched**:

1. **`MapperVariant` + `delegate!` macro** ([ADR-002](../core/design-decisions.md#adr-002-static-dispatch-via-mappervariant-enum)): preserves static dispatch and compile-time exhaustive `match`; do not revert to `Box<dyn Mapper>`.
2. **Eight thin branch helpers in [`src/cpu/ops/branch_jump.rs`](../../src/cpu/ops/branch_jump.rs)**: already delegate to `op_branch()` in 3 lines each; macro-generating them would hurt readability and grep-ability.
3. **Hand-written `src/state.rs` codec** ([ADR-005](../core/design-decisions.md#adr-005-versioned-save-state-format-and-single-codec)): avoids adding `serde` or proc-macro dependencies while keeping legacy version branches explicit.
