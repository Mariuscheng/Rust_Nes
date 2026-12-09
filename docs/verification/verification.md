# Feature Verification Map

> Status: **Living document**.
> Purpose: Answer from a user's perspective: "What can this emulator do, how is each feature verified, and where is the evidence?"
> Audience: Contributors modifying behavior, reviewers checking regression risk, and anyone inspecting verification evidence directly.

How to run:

```powershell
pwsh -File scripts/verify.ps1        # 61 unit/contract tests
pwsh -File scripts/verify.ps1 -Full  # adds 63 ignored tests: ROM regressions + golden frames
```

Three status tags: **Auto** (runs on every `verify.ps1` and CI run), **ROM** (requires `-Full` and local `nes-test-roms-master/`), and **Manual** (no automated check; measured or observed by hand).

## 1. Feature → Verification → Evidence

| Feature (User Perspective) | How It Is Verified | Evidence | Status |
|---|---|---|---|
| All 256 6502 opcodes | blargg instruction suites + frozen access schedule table | `instr_test_v5_passes` (16 singles + 2 suites), `instr_test_v3_passes`, `nes_instr_test_passes`, `schedule_table_matches_handlers` | ROM / Auto |
| Instruction cycles, page-cross, dummy accesses | Timing suites + access-order unit tests | `instr_timing_passes`, `branch_timing_passes`, `cpu_timing_test6_passes`, `lda_abs_x_page_cross_reads_the_wrong_address_first` | ROM / Auto |
| Interrupts (NMI/IRQ/BRK) and `I`-flag timing | `cpu_interrupts` suite + poll unit tests | `cpu_interrupts_passes`, `cpu_interrupts_nmi_and_brk_passes`, `interrupt_poll_tests` (9 tests), `taken_branch_polls_one_cycle_early` | ROM / Auto |
| Per-dot VBL / NMI timing | `ppu_vbl_nmi` and legacy timing suite | `ppu_vbl_nmi_passes`, `ppu_vbl_nmi_on_timing_passes`, `vbl_nmi_timing_passes` | ROM |
| Background rendering (nametable / attribute / scroll) | blargg PPU 2005 + golden frames | `blargg_ppu_2005_passes`, `golden_frames_match` (*Super Mario Bros.*, *1942*, *1943* checkpoints) | ROM |
| Sprite 0 hit | `sprite_hit` suite (11 ROMs) | `sprite_hit_suite_passes` | ROM |
| Sprite overflow (incl. hardware overflow bug) | `sprite_overflow` suite + unit tests | `sprite_overflow_passes`, `overflow_latches_on_the_ninth_in_range_sprite`, `overflow_uses_the_buggy_byte_scan` | ROM / Auto |
| OAM read/write and PPU open bus | `oam_read` / `ppu_open_bus` | `oam_read_passes`, `ppu_open_bus_passes` | ROM |
| 5-channel APU (Pulse/Triangle/Noise/DMC) | `apu_test` + blargg 2005 | `apu_test_passes`, `apu_dmc_basics_passes`, `blargg_apu_2005_singles_pass` (11 ROMs), `apu_pulse_produces_samples` | ROM / Auto |
| Frame counter and write jitter | Timing suite + unit tests | `apu_irq_flag_timing_passes`, `apu_len_halt_timing_passes`, `apu_frame_counter_odd_jitter_sequence_length` | ROM / Auto |
| Non-linear audio mixing | `apu_mixer` (4 ROMs, >1,000 frames) | `apu_mixer_passes` | ROM |
| Controller input | `read_joy3` + unit tests | `read_joy3_passes`, `joypad_serial_reads`, `joypad_strobe_high_continuously_returns_a` | ROM / Auto |
| Save / Load state | Round-trip + fresh console + truncated atomicity + frame baseline sync + format pin + all 9 mappers | `save_load_save_is_byte_identical`, `loaded_state_resumes_identically_on_a_fresh_console`, `truncated_state_leaves_console_untouched`, `load_state_syncs_frame_baseline`, `state_format_is_pinned` (20,917 bytes / FNV-1a `12664245174736396932`), `every_mapper_round_trips_its_state` | Auto |
| Battery-backed saves | MMC1 / NROM round-trips | `battery_save_round_trips`, `nrom_battery_save_round_trips`, `rom_without_battery_has_no_save_path` | Auto |
| Hardware reset (warm boot) | Reset unit tests + ROMs | `reset_preserves_ram_and_reruns_the_reset_vector`, `reset_is_a_seven_cycle_sequence_that_decrements_s`, `cpu_reset_passes`, `apu_reset_passes` | Auto / ROM |
| Mapper switching (MMC1 / MMC3 / FME-7) | Unit tests + ROMs | `mmc1_control_bits_select_mirroring`, `mmc3_irq_passes`, `mmc3_scanline_counter_passes`, `chr_dirty_marks_only_the_bank_a_write_touches` | Auto / ROM |
| CHR sync (mid-frame bank switches) | Unit tests + golden frames + benchmark | `chr_refresh_only_copies_banks_a_write_can_touch`, `golden_frames_match`, *Kirby* 3.87→2.72 ms (`chr-banking.md` §5) | Auto / Manual |
| Malformed / unsupported ROM handling | Unit test | `unsupported_mapper_is_a_load_error_not_a_panic` (returns `Err`, never panics) | Auto |
| ROM compatibility audit | Sweep tool (local ROM pack) | `diag_sweep_dir`; 290-ROM audit in `test-rom-coverage.md` | Manual |
| Window / keyboard / audio device / DPI / timer | **No automated tests** | Manual verification of `window.rs` / `pacer.rs`; measurements in `core/architecture.md` §2.6 | Manual |
| Frame pacing | Pacer arithmetic unit-tested; live jitter measured manually | `pacer_tests` (3 tests: `low_audio_queue_speeds_up_and_clamps_at_min`, `high_audio_queue_slows_down_and_clamps_at_max`, `expired_deadline_resyncs_instead_of_bursting`); p50 16.62 ms, p99 18.44 ms (*Mario* 20 s, manual) | Auto / Manual |
| Audio quality | **No automated tests** | `apu_produces_audio` only checks non-zero output; perceived quality is verified by ear | Manual |

## 2. Honest Gap List

- **Platform layer** (`window.rs` / `pacer.rs` / `audio.rs`): windowing, keyboard input, DPI scaling, `timeBeginPeriod`, and live audio devices have no automated tests; behavior is verified manually.
- **Live frame pacing**: while `FramePacer::advance` arithmetic has 3 unit tests, real-world p50/p99 jitter is measured manually—regressions in OS sleep/audio-clock behavior are not caught automatically.
- **Audio quality**: judged by ear; `apu_mixer_passes` verifies mixer curves, not audible artifacts.
- **MMC5**: `$5120-$512B` CHR banking, ExRAM, and scanline IRQ are not implemented yet (see the mapper table in `README.md`).
- **DMA arbitration**: 7 ROMs including `sprdma_and_dmc_dma` require a sub-cycle DMA engine (`test-rom-coverage.md` §4.3).
- **`ppu_read_buffer`**: hangs; root cause not yet investigated (§4.4).
- **MMC3 revision A**: mutually exclusive with revision B; 3 ROMs fail by design rather than by defect.

## 3. Maintenance Rules

1. **Add a row for every new feature.** If no automated check exists, mark it **Manual** rather than omitting it—visible gaps get fixed.
2. **Turn bug reproductions into tests** and update the matching row. A failing-then-passing test is worth more than "fixed" in a commit message: the next agent only trusts red/green checks (`AGENTS.md`).
3. **Keep both maps in sync**: this file is the **feature view**, while `test-rom-coverage.md` is the **ROM view**; descriptions of the same behavior must never contradict each other.
4. This table records **how something is verified and where the evidence lives**, not implementation details—those belong in `architecture.md` and `design-decisions.md`.
