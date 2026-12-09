# Test ROM Coverage Audit (`nes-test-roms-master/`)

This document is an **audit record**, not a specification: it answers "what else outside our harness is worth testing, and which failures are genuine bugs?"
Current ground truth is the output of `pwsh -File scripts/verify.ps1 -Full`; §1–§6 preserve the sweep data and reproduction commands.

## TL;DR

| Area | Current State |
| --- | --- |
| Sweep baseline | 290 `.nes` ROMs (1,500-frame cap each): 103 PASS, 4 FAIL, 6 TIMEOUT, 168 without `$6000` protocol, 8 unsupported mappers, 1 corrupt header |
| Harness | 61 unit/contract tests + 63 ROM regressions, all green (`-Full`) |
| Fixed | 15 false-green tests (§1), MMC3 IRQ 15/18 (§4.1), sprite overflow 5/5 (§4.2), 8 reset ROMs (§5 P5), shared `$4016` strobe / open-bus controller bit / DMC halt timing (§4.3) |
| Still failing | 7 DMA-conflict ROMs (need sub-cycle DMA engine), `ppu_read_buffer` hang (§4.4), 3 MMC3 rev-A ROMs (mutually exclusive with rev-B, not a bug), legacy `cpu.nes` Error 125 |
| Next up | ① Sub-cycle DMA arbitration ② `ppu_read_buffer` root cause ③ MMC5 CHR banking / ExRAM / scanline IRQ ④ VRC6 CHR decoding (PAL and paddle as needed) |

In short: **everything testable automatically is wired into the harness; remaining failures boil down to three real gaps (DMA arbitration, `$2007` read buffer, MMC5/VRC6 completeness) plus visual tests that require human eyes.** The 8 unsupported-mapper ROMs return a clean `Result` error (`LOAD_ERR` in the sweep) instead of panicking.

---

## 1. Historical Fix: False-Green Tests (Fixed, Preserved for Reference)

Before the audit, only 8 of the 23 assertion-based ROM tests in `testing/rom_tests.rs` actually booted a ROM:

**Actually ran**: `cpu_interrupts_v2/rom_singles/2-nmi_and_brk`, `ppu_vbl_nmi/rom_singles/07`, `apu_test/rom_singles/7-dmc_basics`, `blargg_apu_2005` 07/09/10/11, and `apu_produces_audio`.

**Printed `skipping ... ROM not found` and returned Ok** (15 tests, now fixed):

| Test | Missing Path | Actual Location |
|------|--------------|-----------------|
| `instr_test_v5_passes` | `all_instrs.nes` | `instr_test-v5/all_instrs.nes` |
| `instr_test_v5_passes` | `official_only.nes` | `instr_test-v5/official_only.nes` |
| `instr_timing_passes` | `instr_timing.nes` | `instr_timing/instr_timing.nes` |
| `cpu_dummy_writes_oam_passes` | `cpu_dummy_writes_oam.nes` | `cpu_dummy_writes/cpu_dummy_writes_oam.nes` |
| `cpu_interrupts_passes` | `cpu_interrupts.nes` | `cpu_interrupts_v2/cpu_interrupts.nes` |
| `ppu_vbl_nmi_passes` | `ppu_vbl_nmi.nes` | `ppu_vbl_nmi/ppu_vbl_nmi.nes` |
| `apu_test_passes` | `apu_test.nes` | `apu_test/apu_test.nes` |
| `blargg_ppu_2005_passes` | `sprite_ram.nes` + 4 others | `blargg_ppu_tests_2005.09.15b/` |
| `sprite_hit_suite_passes` | `01.basics.nes` … 11 ROMs | `sprite_hit_tests_2005.10.05/` |

Having `if !path.is_file() { return; }` inside `assert_pass` / `assert_zero_page_result` made "missing ROM" indistinguishable from "test passed," silently hollowing out the regression net.

**Fix**: every path resolves through `rom_path()` (pointing into `nes-test-roms-master/`) and panics on missing files. Every booted ROM logs `RAN|<path>|...` so `--nocapture` provides an exact boot count. All 15 tests passed once wired up (see §3.1).

---

## 2. Sweep Tool

`testing/rom_tests.rs` includes `diag_sweep_dir`: recursively executes every `.nes` under `SWEEP_DIR`, classifies outcomes via three protocols, and prints one summary line per ROM.

```powershell
# Full sweep (400-frame cap, ~4 minutes)
$env:SWEEP_DIR='nes-test-roms-master'; $env:SWEEP_FRAMES='400'; $env:SWEEP_FILTER=''
cargo test --release diag_sweep_dir -- --ignored --nocapture

# Single suite sweep
$env:SWEEP_DIR='nes-test-roms-master'; $env:SWEEP_FILTER='mmc3'; $env:SWEEP_FRAMES='1500'
cargo test --release diag_sweep_dir -- --ignored --nocapture
```

`SWEEP_DIR` is opt-in: standard `cargo test -- --ignored` prints a single skip notice and returns immediately so the sweep never slows down regular regression runs.

Three result-detection methods:

1. **`$6000` protocol** (most modern blargg suites): `$6000` = status, `$6001-$6003` = `DE B0 61`, `$6004+` = NUL-terminated message. Status `0x00` = pass, `0x80` = running, `0x81` = press reset (the harness waits 12 frames, calls `NesConsole::reset()`, and continues).
2. **Zero-page status codes** (2005 suites): `$F0` / `$F8` = `1` means pass.
3. **On-screen nametable text** (MMC3 IRQ, `vbl_nmi_timing`, sprite overflow, etc.): interprets nametable tile indices as ASCII (`nametable_text()`), picking the most text-like of the four nametables. Example output:

   ```
   ROM|mmc3_irq_tests/1.Clocking.nes|4|NO_PROTOCOL|... screen=MMC3 IRQ COUNTER/FAILED #3
   ```

   Note: ROMs with custom font tilemaps (`dmc_tests`, `ppu_read_buffer`) cannot be read as ASCII and require visual inspection.

Output format: `ROM|<path>|<mapper>|<verdict>|<details>`, with verdicts `PASS` / `FAIL(0xNN)` / `TIMEOUT` / `NO_PROTOCOL` / `NEEDS_RESET` (still `$81` after 4 resets) / `LOAD_ERR` / `PANIC`.

---

## 3. Full Directory Results

> Reproduce the full sweep at any time using `diag_sweep_dir` (§2).

### 3.1 Passing Suites (All Wired Into Harness)

| Suite | ROMs | Result | Coverage |
|------|------|--------|----------|
| `instr_test-v5` | 16 singles + 2 suites | **All PASS** | Official + unofficial opcodes, addressing, stack, interrupts |
| `instr_test-v3` | 15 + 2 | **All PASS** | Previous generation with slightly different test matrix |
| `nes_instr_test` | 11 | **All PASS** | Early instruction suite |
| `instr_misc` | 4 + suite | **All PASS** | Dummy reads, branch wrap, `abs,X` wrap |
| `instr_timing` | 2 + suite | **All PASS** | Instruction cycle counts (including branches) |
| `cpu_interrupts_v2` | 5 + suite | **All PASS** | `CLI`/`PLP` delay, NMI/BRK/IRQ, DMA interaction with IRQ |
| `cpu_exec_space` | 2 | **All PASS** | Code execution from I/O space; PPU open bus |
| `cpu_dummy_writes` | 2 | **All PASS** | RMW dummy writes (OAM / PPU) |
| `cpu_dummy_reads` | 1 | **PASS** | Single-byte instruction dummy reads |
| `apu_test` | 8 + suite | **All PASS** | Length counters, IRQ, DMC |
| `apu_mixer` | 4 | **All PASS** | Non-linear channel mixing (long run, >1,000 frames) |
| `blargg_apu_2005.07.30` | 11 | **11 PASS** (`$F0`=1) | All 11 wired into harness (07/09/10/11 standalone; remainder via `blargg_apu_2005_singles_pass`) |
| `ppu_vbl_nmi` | 10 + suite | **All PASS** (full suite ~9,000 frames) | Per-dot VBL/NMI timing |
| `vbl_nmi_timing` | 7 | **All PASS** | Legacy VBL/NMI suite (screen text) |
| `blargg_ppu_tests_2005` | 5 | **All PASS** (`$F0`=1) | Palette RAM, power-up palette, sprite RAM, VRAM |
| `sprite_hit_tests_2005` | 11 | **All PASS** | Sprite 0 hit alignment, flip, edge cases, timing |
| `sprite_overflow_tests` | 5 | **All PASS** | Overflow flag timing and hardware byte-scan bug |
| `oam_read` | 1 | **PASS** | `$2004` reads at current OAM address |
| `ppu_open_bus` | 1 | **PASS** | PPU open bus and bit decay |
| `read_joy3` | 4 | 3 PASS (`thorough_test`, `count_errors`×2) | Controller timing + DMC read hijacking |
| `branch_timing_tests` | 3 | **All PASS** | Branch cycle counts |
| `apu_reset` | 6 | **All PASS** | Post-reset `$4015`/`$4017`/IRQ/length counter behavior |
| `cpu_reset` | 2 | **All PASS** | Warm-boot detection: `A`/`X`/`Y`/stack/RAM preserved |
| `cpu_timing_test6` | 1 | PASS (official) | Master instruction timing table |
| `blargg_nes_cpu_test5/official` | 1 | PASS | Official opcodes |

`cpu_timing_test6` and `blargg_nes_cpu_test5/cpu.nes` require pressing A/B to run unofficial opcode checks (the harness does not simulate button presses). `cpu.nes` previously stopped at `06-abs_xy Error 125` (the CPU passes all official and unofficial opcodes in `instr_test-v5/all_instrs.nes`).

### 3.2 Failing Suites (Real Bugs or Design Exclusions)

| Suite | ROMs | Result | Root Cause |
|------|------|--------|------------|
| `mmc3_irq_tests` | 6 | **5 PASS** (`5.MMC3_rev_A` fails) | Rev A/B mutually exclusive; core implements rev B |
| `mmc3_test` | 6 | **5 PASS** (`6-MMC6` fails) | Same as above |
| `mmc3_test_2` | 6 | **5 PASS** (`6-MMC3_alt` fails) | Same as above (duplicates `mmc3_test`, not wired into harness) |
| `sprdma_and_dmc_dma` | 2 | **2/2 FAIL** | OAM/DMC DMA arbitration lacks sub-cycle accuracy |
| `dmc_dma_during_read4` | 5 | 2 PASS, 1 self-check Failed, 2 informational CRC mismatches | DMC DMA request phase off by a few cycles from hardware |
| `ppu_read_buffer` | 1 | Hangs, no report | Uninvestigated (`$2007` read buffer) |
| `blargg_nes_cpu_test5/cpu.nes` | 1 | FAIL (Error 125) | Legacy `06-abs_xy` discrepancy (modern `instr_test-v5` passes 100%) |

Representative failure output:

```
sprdma_and_dmc_dma.nes          T+ Clocks 00 3765 01 3764 02 3765 ...
mmc3_test/6-MMC6.nes            Failed #3  IRQ shouldn't occur when reloading after counter normally reaches 0
```

`6-MMC6` and `6-MMC3_alt` are not bugs: they test MMC3 **revision A** semantics (IRQ fires only when `$C001` forces a reload to zero), whereas `5-MMC3` tests revision B (IRQ fires on every transition to zero). The ROM's own readme states: *"at most only one will pass on a particular emulator."*

### 3.3 Blocked on Unimplemented Features

| Suite | ROMs | Missing Feature |
|------|------|-----------------|
| `pal_apu_tests` | 10 | PAL timing (3 pass, 7 fail—expected on NTSC core) |
| `nes15-1.0.0/nes15-PAL` | 1 | PAL timing |
| `mmc5test`, `mmc5test_v2`, `exram` | 3 | Full MMC5 (`$5120-$512B` CHR banking, ExRAM, scanline IRQ) |
| `PaddleTest3`, `vaus-test` | 2 | Arkanoid paddle / VAUS controller |

### 3.4 Out of Scope (or Human-Inspection Only)

- Games and demos under `other/` (~90 ROMs): covered by golden frames / manual play, not pass/fail tests.
- `tvpassfail/tv.nes`: tests composite chroma/luma crosstalk; requires NTSC analog signal simulation.
- `volume_tests`: evaluated by ear or waveform comparison against `recordings/`.
- `full_palette`, `window5`, `240pee`, `blargg_litewall`, `scanline`, `scrolltest`: visual tests without automated pass/fail.
- `oam_stress`: sensitive to power-on CPU/PPU phase; even the reference emulator in `test_roms.xml` reports fail.
- `dmc_tests` (4 ROMs): custom font output without `$6000` protocol; manual inspection only.
- 8 ROMs using mappers 11/22/28/34: `Cartridge::from_file` returns `Err` (`LOAD_ERR`), never panics; supporting them requires implementing those mappers.

> The `testresult` field in `test_roms.xml` reflects one reference emulator, not hardware truth (e.g., it marks `oam_read` and MMC3 rev A/B as fail). Judge hardware accuracy by each ROM's own *"tested on a real NES"* readme.

---

## 4. Root Causes and Fixes

### 4.1 MMC3 IRQ: Synthetic A12 Signal (✅ Fixed, 15/18)

Previously, `compute_a12_rising()` guessed A12 from whether the BG pattern table was `$1000` and assumed sprite fetches during dots `257..=320` were always high—causing `1.Clocking`, `3.A12_clocking`, `4-scanline_timing`, and `5-MMC3` to fail.

Fix across three files:

1. **Real per-dot A12 driven by the PPU** (`src/ppu.rs`, `src/ppu/frame.rs`): updated from the true fetch schedule (BG pattern = `$2000` bit 4, sprite pattern = bit 3, NT/attribute = 0). Both the second `$2006` write and `$2007` reads/writes put `v` on the bus, including the post-access +1/+32 increment (`3.A12_clocking` items 5–6).
2. **3-M2-cycle low-pass filter** (`A12_FILTER_DOTS = 10`): A12 must stay low past the threshold before a rising edge clocks the counter. This collapses the 8 sprite pattern fetches per scanline into one clock and ignores the 8-dot gap across scanline boundaries when BG = `$1000` (`4-scanline_timing` item 12). Measured: `$2000=$08` clocks 241 times/frame; `$10` sees two edges per line and accepts one.
3. **Revision-B MMC3 counter + latched IRQ line** (`src/rom/mappers/mapper4.rs`, `src/bus.rs`): reloads when counter is 0 or `$C001` requested reload, otherwise decrements; reaching 0 sets `irq_pending` until acknowledged by `$E000`/`$E001` (added `Mapper::irq_line` so acknowledgement takes effect within the same instruction).

Result: `mmc3_irq_tests` 5/6, `mmc3_test` 5/6, `mmc3_test_2` 5/6—all 3 failures are mutually exclusive revision-A ROMs. *Kirby's Adventure* triggers one IRQ per frame (scanline 174), keeping mid-frame splits intact.

### 4.2 Sprite Overflow: Simplified ">8" Check (✅ Fixed, 5/5)

The original evaluator only set `$2002` overflow at `cycle == 256`, wrapped back to OAM index 0 after sprite 64, and omitted the hardware bug where `oam_eval_phase` stops resetting after 8 sprites are found—failing `2.Details #9`, `3.Timing #5`, `4.Obscure`, and `5.Emulator`.

Fix (rewrote `oam_evaluate` in `src/ppu/sprite.rs`):

1. **2 dots per byte**: cycles 65–256 step reads every 2 dots (in-range sprites consume 8 dots; off-screen sprites consume 2 dots).
2. **Immediate latch on the 9th in-range Y read**: no longer waits for dot 256. Measured: 9 sprites on scanline 1 latch at scanline 0, dot 129 (inside blargg `3.Timing`'s 1–2 CPU cycle window).
3. **Hardware buggy byte scan**: once 8 sprites are collected, every subsequent byte is compared as Y without resetting phase (`addr += 4`, `phase += 1`), passing all 7 subtests of `4.Obscure`.
4. **Stop at OAM end without wrapping**: fixes `2.Details #9`.

Added 4 unit tests in `testing/sprite_tests.rs` pinning exact dot positions (dots 129 / 131 / 239 and non-wrap behavior) to prevent future drift.

### 4.3 DMA Conflicts: Sprite DMA Colliding with DMC DMA (Partially Fixed)

Three genuine bugs fixed in this pass:

1. **`$4016` strobe wired only to Player 1**: hardware shares strobe across both ports; writing `$4016` previously left Player 2's shift register untouched, while `$4017` should never touch joypads (APU frame counter only).
2. **Reads past bit 8 returned `0`**: hardware floats high and returns `1` once the shift register empties—which `read_joy3`'s `read_joy_fast` relies on to terminate loops and compensate for DMC read hijacks.
3. **DMC DMA halt timing**: changed from "grab sample immediately and pad 4 cycles at instruction end" to halting on the CPU's **next read cycle** and repeating that read 1–2 times (by cycle parity), re-triggering `$2007`/`$4015`/`$4016` side effects. `read_joy3` conflict counts moved from 0 to 55/1,000 (`count_errors`) and 16/1,000 (`count_errors_fast`)—matching real hardware—while `thorough_test` passes via software compensation.

Remaining gap (`sprdma_and_dmc_dma` ×2, `dma_2007_read`, `dma_4016_read`, `double_2007_read`): these ROMs calibrate DMC requests to a **±1–2 cycle** window targeting a specific `lda $2007`/`lda $4016` read cycle. Our request period (3,424 cycles) matches, but phase is off by a few cycles, missing the 5-iteration sweep window (`dma_4016_read` now finishes and reports `Failed` with CRC `FBF7C7B1` vs. hardware `F0AB808C` instead of hanging). `sprdma`'s alternating `3765/3764` output shows that simultaneous OAM/DMC bus arbitration is not yet modeled.

Closing this requires a sub-cycle DMA engine: exact DMC request phase, 3–4 cycle halt/dummy/get transitions, and OAM DMA realignment after DMC preemption.

### 4.4 `ppu_read_buffer`: Hangs

This 157-subtest `$2007` read-buffer ROM still hasn't written `$6000` after 4,000 frames (~66 s vs. the ROM's nominal 20 s) and stays parked on its character table. Needs dedicated investigation to locate the subtest loop.

---

## 5. Recommended Priority Order

1. **P0 — Fix harness paths** ✅ Done: all paths resolve into `nes-test-roms-master/`, missing files fail, every ROM logs `RAN|`.
2. **P1 — Wire in §3.1 suites** ✅ Done: `instr_test-v5`, `instr_test-v3`, `nes_instr_test`, `instr_misc`, `instr_timing`, `cpu_interrupts_v2`, `cpu_exec_space`, `cpu_dummy_writes`, `cpu_dummy_reads`, `apu_mixer`, `blargg_apu_2005` (11), `vbl_nmi_timing`, `sprite_hit`, `blargg_ppu_tests`, `ppu_open_bus`, `oam_read`, `read_joy3`, `branch_timing_tests`, and `cpu_timing_test6` all wired and green.
3. **P2 — MMC3 IRQ** ✅ Done: per-dot PPU A12 + low-pass filter + rev-B counter; `mmc3_irq_tests` and `mmc3_test` each 5/6 (3 rev-A exclusions). *Kirby's Adventure* triggers 1 IRQ/frame (scanline 174).
4. **P3 — Sprite overflow** ✅ Done: rewrote `ppu/sprite.rs` evaluator (2 dots/byte, immediate latch on 9th sprite, buggy byte scan, no wrap), 5/5 passing + 4 unit tests pinning exact dots.
5. **P4 — DMA conflicts** (Partially done): fixed shared `$4016` strobe, open-bus joypad bit 1, and read-cycle DMC halt + repeated read (§4.3); `sprdma_and_dmc_dma` and 3 `dmc_dma_during_read4` ROMs need a sub-cycle DMA engine.
6. **P5 — New capabilities / remaining gaps**: ~~reset~~ ✅ Done (`NesConsole::reset`, 7-cycle CPU sequence, PPU/APU clear, APU `$4017` replay, MMC1/MMC3 reset, harness `$81` handling; all 8 `apu_reset`/`cpu_reset` ROMs pass). Remaining real gaps: MMC5 completeness (`$5120-$512B` CHR banking, ExRAM, scanline IRQ), VRC6 `$D000-$EFFF` CHR register decode accuracy, `ppu_read_buffer` hang root cause, and sub-cycle DMA arbitration (PAL / paddle as needed).

---

## 6. Appendix: Re-Running the Audit

```powershell
# Full directory (400-frame cap per ROM; exits early on completion)
$env:SWEEP_DIR='nes-test-roms-master'; $env:SWEEP_FRAMES='400'; $env:SWEEP_FILTER=''
cargo test --release diag_sweep_dir -- --ignored --nocapture

# Longer budget for slow suites
$env:SWEEP_DIR='nes-test-roms-master'; $env:SWEEP_FILTER='apu_mixer'; $env:SWEEP_FRAMES='1500'
```

`diag_sweep_dir` wraps every ROM in `catch_unwind`: load errors (including unsupported mappers) log `LOAD_ERR` and unexpected panics log `PANIC` without aborting the sweep. `NO_PROTOCOL` lines include nametable screen text plus zero-page `$F0`/`$F8` for quick manual review.
