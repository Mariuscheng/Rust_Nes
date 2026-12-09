# 🎮 Rust_Nes — NES Emulator

[![verify](https://github.com/Mariuscheng/Rust_Nes/actions/workflows/verify.yml/badge.svg)](https://github.com/Mariuscheng/Rust_Nes/actions/workflows/verify.yml)
[![Rust](https://img.shields.io/badge/rust-edition%202024-orange.svg)](https://www.rust-lang.org/)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

![Super Mario Bros. 1-1 rendered live by the emulator](docs/demo.gif)

*No copyrighted ROMs are distributed in this repo; the GIF is captured directly from the emulator's live framebuffer.*

A from-scratch NES emulator written in Rust: 6502 CPU (all 256 opcodes, including unofficial instructions), cycle-accurate PPU and APU, and 9 mappers. `unsafe` appears only in two Win32 FFI calls inside `window.rs`; the hot path contains zero dynamic dispatch and zero `Rc<RefCell<_>>`.

**Engineering Highlights**

- **Rules live in the compiler, not in prose**: `unwrap`, `expect`, `todo`, and unjustified `#[allow]` are denied via lints; exceptions require `#[expect(lint, reason)]`. One command (`scripts/verify.ps1`) runs `fmt`, `clippy`, policy scans, and 61 unit/contract tests.
- **Save states are a versioned contract**: a single `Writer`/`Reader` codec, versioned header byte, atomic load on truncated/corrupt input, byte-identical round-trips, fresh-console continuation, and a pinned `(length, hash)` check—changing the format without bumping the version fails immediately ([ADR-005](docs/core/design-decisions.md)).
- **Traceable design decisions**: 10 core ADRs document the options considered, rationale, trade-offs, and verification criteria ([`docs/core/design-decisions.md`](docs/core/design-decisions.md)).
- **Measured compatibility**: 63 ROM regression tests (booting 134 ROMs) and a 290-ROM sweep audit with root-cause notes for every failure ([`docs/verification/test-rom-coverage.md`](docs/verification/test-rom-coverage.md)).

## ✨ Features

- **6502 CPU Core** — All 56 official instructions plus unofficial opcodes, including cycle-accurate page-crossing penalties.
- **PPU Graphics** — Nametable rendering, attribute tables, CHR-ROM/RAM, and hardware sprites (8×8 and 8×16).
- **APU Audio** — All 5 channels (Pulse 1/2, Triangle, Noise, DMC) with frame counter, envelope, and sweep units.
- **Real-Time Audio Output** — 44,100 Hz playback via `rodio` with a high-pass filter and low-latency queue control.
- **Smooth Frame Pacing** — Runs at authentic NTSC 60.0988 Hz using audio-queue depth feedback (sleep + short spin) instead of blocking audio writes, eliminating 2 ms / 20 ms frame-time jitter.
- **Controller Input** — Full NES joypad emulation mapped to the keyboard.
- **Save / Load State** — Instant save states (F5 save / F7 load, edge-triggered) with raw-byte serialization and atomic rollback so corrupt files never clobber live emulator state.
- **Hardware Reset** — Authentic reset (F2): runs the 7-cycle CPU reset sequence and resets PPU/APU registers while preserving work RAM, VRAM, palettes, OAM, and cartridge PRG-RAM (required by warm-boot detection, multicart menus, and in-game soft resets).
- **Battery-Backed Saves** — Persistent `.sav` files alongside the ROM for NROM, MMC1, MMC3, MMC5, and FME-7: loaded on startup, autosaved every 30 seconds, and flushed on exit.
- **Headless Mode** — Windowless execution for automated testing and benchmarking.
- **Mapper Support** — NROM (0), MMC1 (1), UxROM (2), CNROM (3), MMC3 (4), MMC5 (5), AxROM (7), VRC6 (24/26), and FME-7 (69).

## 📊 Verification & Metrics

| Metric | Result | Source |
| --- | --- | --- |
| Unit / contract tests | 61 (save round-trip & atomic load, format pin, 9 mappers, `FramePacer`) | `scripts/verify.ps1` |
| ROM regressions | 63 tests, 134 ROMs booted | `scripts/verify.ps1 -Full` |
| ROM sweep audit | 290 ROMs: 103 PASS, 4 FAIL, 6 TIMEOUT, 168 without `$6000` protocol | [`test-rom-coverage.md`](docs/verification/test-rom-coverage.md) |
| Frame pacing (Mario, 20 s) | p50 16.62 ms, p99 18.44 ms, ~29% single core (`FramePacer` unit-tested) | [`architecture.md`](docs/core/architecture.md) §2.6 |
| MMC3 CHR sync (Kirby) | 3.87 → 2.72 ms/frame (−29%) | [`chr-banking.md`](docs/core/chr-banking.md) §5 |
| CI | `fmt` + `clippy` + 3 policy scans + 61 unit/contract tests; ROM suite runs locally ([ADR-010](docs/core/design-decisions.md)) | `.github/workflows/verify.yml` |

Known gaps: sub-cycle DMA arbitration, `ppu_read_buffer` stall, and MMC5 CHR banking / ExRAM / scanline IRQ—full breakdown and root causes in [`test-rom-coverage.md`](docs/verification/test-rom-coverage.md).

## 🎮 Controls

| NES Button | Key |
|------------|-----|
| A          | Z |
| B          | X |
| Start      | Enter |
| Select     | Right Shift |
| D-Pad (↑ ↓ ← →) | Arrow keys |

Hotkeys: **F5** Save state, **F7** Load state, **F2** Hardware reset (same as the console's front-panel reset button).

## 🚀 Quick Start

### Requirements

- **Rust 1.100.0+** (stable, `edition = "2024"`, see `rust-version` in `Cargo.toml`)
- Windows / macOS / Linux

### Build & Run

```bash
# Clone the repository
git clone https://github.com/Mariuscheng/Rust_Nes.git
cd Rust_Nes

# Build in release mode for full speed
cargo build --release

# Run (loads rom.nes by default)
cargo run --release

# Run a specific ROM
cargo run --release -- "path/to/rom.nes"

# Headless mode (no window; run N frames and exit)
HEADLESS_FRAMES=180 cargo run --release -- "path/to/rom.nes"
```

## 📁 Project Structure

```
src/
├── main.rs           # Entry point (CLI / headless / window dispatch)
├── window.rs         # Desktop window (minifb), input polling, hotkeys, Win32 DPI/timer
├── pacer.rs          # 60.0988 Hz audio-feedback frame pacer (FramePacer)
├── nes.rs            # NesConsole: wires components, step/step_frame, save/load state
├── state.rs          # Save-state Writer/Reader (single serialization codec)
├── bus.rs            # Main bus, memory map, DMA, NMI/IRQ lines
├── cpu.rs            # CPU module root
│   ├── core.rs       # 6502 core (registers, instruction dispatch, cycle budget)
│   ├── decoder.rs    # Exhaustive opcode decoder (u8 -> Opcode)
│   ├── addressing.rs # Addressing modes (with page-cross detection)
│   ├── interrupt.rs  # NMI/IRQ/BRK entry & NMI hijacking
│   └── ops/          # Instruction implementations (ALU, branches, stack, unofficial...)
├── ppu.rs            # PPU core (registers, VRAM, OAM, palettes)
│   ├── frame.rs      # Per-dot rendering pipeline
│   ├── registers.rs  # PPU register bit definitions
│   └── sprite.rs     # OAM evaluation and sprite initialization
├── apu.rs            # APU root (frame counter, mixer)
│   └── pulse/triangle/noise/dmc/sweep/envelope/constants.rs
├── audio.rs          # Real-time audio output (rodio)
├── rom.rs            # iNES parser + mapper dispatch (including shared PrgRam)
│   └── mappers/      # 9 mapper implementations
├── cartridge.rs      # Cartridge black-box wrapper
├── ram.rs            # 2 KiB internal work RAM (with mirroring)
└── joypad.rs         # NES controller (strobe latch + serial shift)
```

Local debug/verification scripts and copyrighted test ROMs (`scripts/`, `tools/`, `nes-test-roms-master/`) are gitignored; the 61 unit/contract tests in `testing/` are committed and run directly in CI. `docs/` is organized into `core/`, `verification/`, `plans/`, and `Rust_UI/` (a GPUI desktop frontend blueprint), indexed at [`docs/README.md`](docs/README.md): [architecture](docs/core/architecture.md), [design-decisions](docs/core/design-decisions.md), [verification](docs/verification/verification.md), [hardware-timing](docs/core/hardware-timing.md), [chr-banking](docs/core/chr-banking.md), [test-rom-coverage](docs/verification/test-rom-coverage.md), and [Rust_UI](docs/Rust_UI/README.md). The `src/` tree above is the entire production codebase.

## 🧪 Running Tests

All tests (unit tests, save-state round-trips, blargg ROM regressions, and golden frame hashes) live under `testing/` and are compiled only under `#[cfg(test)]`—zero test code enters release binaries. The 61 ROM-free unit/contract tests run directly via `cargo test` and CI; the 63 ROM/golden tests that require `nes-test-roms-master/` are marked `#[ignore]` for local execution:

```bash
# 61 unit/contract tests (interrupt polling, schedule table, battery save, reset, mirroring,
# bus/PPU/APU/joypad/mapper, sprite evaluation, FramePacer, save-state round-trip & atomic load, ROM headers)
cargo test

# ROM regressions + golden frames (63 tests, 134 ROMs booted, ~31s, requires local ROM pack)
cargo test --release -- --ignored
```

Files in `testing/` (`mod.rs`, `*_tests.rs`, `rom_tests.rs`, `frame_tests.rs`, `golden_frames.txt`) are mounted via `#[path]` from `src/main.rs` and individual modules under `#[cfg(test)]`, allowing unit tests to inspect private hardware state without leaking test code into production builds.

Every ROM regression path points into `nes-test-roms-master/`, and **missing files fail the test** (no silent skip-and-pass). Each booted ROM prints a `RAN|` line so runs can be audited with `--nocapture`. `diag_sweep_dir` is an opt-in coverage sweep: when `SWEEP_DIR` is unset it prints a single notice and exits without slowing down the regression suite.

Current local harness status (**61 unit tests + 63 ROM/golden tests, 0 failures**):

| Suite | Result |
|------|------|
| Instructions: `instr_test-v5` (16 singles + 2 combined), `instr_test-v3` (15 + 2), `nes_instr_test` (11), `instr_misc` (4 + combined) | All pass |
| Timing: `instr_timing` (incl. branches), `branch_timing_tests` (3), `cpu_timing_test6` | All pass |
| Interrupts: `cpu_interrupts_v2` (5 singles + combined) | 6/6 |
| CPU Bus: `cpu_dummy_writes` (2), `cpu_dummy_reads`, `cpu_exec_space` (2) | All pass |
| PPU: `ppu_vbl_nmi` (10 + combined), `vbl_nmi_timing` (7), `blargg_ppu_tests_2005` (5), `sprite_hit_tests_2005` (11), `sprite_overflow_tests` (5), `ppu_open_bus`, `oam_read` | All pass |
| Mappers: `mmc3_irq_tests` (5), `mmc3_test` (5) | 15/18 (3 rev-A ROMs mutually exclusive by hardware design) |
| APU: `apu_test` (8 + combined), `blargg_apu_2005.07.30` (11), `apu_mixer` (4) | All pass |
| Reset: `apu_reset` (6), `cpu_reset` (2) | 8/8 (harness asserts reset on `$81`) |
| Joypad: `read_joy3` (`count_errors`, `count_errors_fast`, `thorough_test`) | 3/3 |
| Golden frames (Super Mario Bros., 1942, 1943) | 8/8 frame hashes match |

To regenerate golden frame hashes:

```bash
# PowerShell
$env:REGEN_GOLDEN=1; cargo test --release -- --ignored golden_frames
# bash
REGEN_GOLDEN=1 cargo test --release -- --ignored golden_frames
```

## 🏗️ Architecture Overview

See [`docs/core/architecture.md`](docs/core/architecture.md) for full module layering, data flow, and Rust conventions. Component highlights:

### CPU (6502)
- Registers: `A`, `X`, `Y`, `PC`, `SP`, `P` (status)
- Full official + unofficial opcode coverage (`SLO`, `RLA`, `SRE`, `RRA`, `SAX`, `LAX`, `DCP`, `ISC`, `ANC`, `ALR`, `ARR`, `AXS`, `KIL`)
- Cycle-accurate page-cross detection (for DMC DMA synchronization)

### PPU (Picture Processing Unit)
- 256×240 software renderer
- 4 nametables + attribute tables
- 64 hardware sprites via OAM
- Vertical / horizontal / single-screen / four-screen mirroring
- Full NMI generation

### APU (Audio Processing Unit)
- Pulse 1/2: programmable duty cycle, sweep, envelope
- Triangle: linear counter
- Noise: programmable LFSR
- DMC: delta modulation sample playback
- Frame Counter: 4-step and 5-step modes
- Integer sample-rate accumulator (zero floating-point drift)
- High-pass filter (HPF, 20 Hz cutoff)

## 🗺️ Supported Mappers

| Mapper | Status |
|--------|--------|
| NROM (0) | ✅ |
| MMC1 (1) | ✅ |
| UxROM (2) | ✅ |
| CNROM (3) | ✅ |
| MMC3 (4) | ✅ Hardware-accurate IRQ; CHR banks sync immediately on mapper write via dirty 1 KiB block tracking (mid-frame bank switches work) |
| MMC5 (5) | ⚠️ Partial: linear PRG/CHR mapping; `$5120-$512B` CHR banking, ExRAM, and scanline IRQ not yet implemented |
| AxROM (7) | ✅ |
| VRC6 (24/26) | ✅ |
| FME-7 (69) | ✅ |

CHR sync trade-off: mapper writes synchronize into the PPU's 8 KiB CHR mirror immediately, recopying only dirty 1 KiB blocks so mid-frame bank switches take effect on the very next tile fetch (verified with *Kirby's Adventure*).

## ⚠️ Known Limitations

- **MMC5 is partial** (see mapper table above): `$5120-$512B` CHR banking, ExRAM, and scanline IRQ are not implemented yet.
- **MMC3 Revision A vs. B**: A12 edge detection and the IRQ counter follow hardware behavior (per-dot PPU address bus, `$2006`/`$2007` access, 3-M2-cycle low-pass filter, rev-B reload semantics). Because **rev-A and rev-B define zero-reload timing incompatibly**, `5.MMC3_rev_A`, `6-MMC6`, and `6-MMC3_alt` are expected failures while the other 15 MMC3 ROMs pass.
- **DMC DMA sub-cycle arbitration**: DMC DMA halts the CPU on its next read cycle and repeats the read (re-triggering `$2007`/`$4015`/`$4016` side effects), so `read_joy3` conflict counts match hardware. Sub-cycle DMA phase and OAM/DMC arbitration are not yet exact, so `sprdma_and_dmc_dma`, `dma_2007_read`, `dma_4016_read`, and `double_2007_read` do not yet match hardware.
- **Reset scope**: `NesConsole::reset` runs the 7-cycle CPU reset sequence, clears PPU/APU registers, and replays the last `$4017` write. On the mapper side, MMC1 (shift register / control) and MMC3 (bank / IRQ registers) reset; other mappers assume the game's reset handler rewrites banks. Work RAM, VRAM, OAM, palettes, and PRG-RAM are preserved.
- **No vsync**: this project uses `minifb 0.24` (and upstream through 0.29 still lacks vsync—`WindowOptions` has no vsync field, `set_target_fps()` is sleep-based throttling, and the Windows backend uses GDI `StretchDIBits` without waiting for vblank). DWM composites frames at the monitor's refresh rate. Because NTSC NES runs at 60.0988 Hz vs. a 60.000 Hz display, roughly one frame every ~10 seconds is duplicated (standard for audio-clocked emulators without dynamic resampling). Dragging the window pauses the loop inside Windows' modal message loop; audio briefly drops and pacing catches up automatically upon release.
- **NTSC only**: PAL-timed ROMs (`pal_apu_tests`, `nes15-PAL`) are out of scope.
- **Local ROM pack**: the 63 regression tests referencing `nes-test-roms-master/` are marked `#[ignore]` and require placing the test ROMs locally before running `cargo test --release -- --ignored`.
- **Local scripts**: debug/verification scripts (`tools/`, `scripts/`) stay local; `docs/` holds architecture, hardware timing, and verification documentation.

## 📝 License

Licensed under the MIT License — see [LICENSE](LICENSE). Copyright (c) 2026 Cheng Marius.

## 🙏 References

- [NESdev Wiki](https://www.nesdev.org/wiki/Nesdev_Wiki)
- [6502 Instruction Reference](https://www.masswerk.at/6502/6502_instruction_set.html)
- [NES APU Reference](https://www.nesdev.org/wiki/APU)
