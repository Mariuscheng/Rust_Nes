# Architecture Decision Records (ADR)

> Status: **All implemented** (backed by production code and tests, not proposals)
> Purpose: Record the options considered, rejected alternatives, and trade-offs behind each core mechanism so future edits and code reviews have clear criteria.
> Audience: Contributors modifying core behavior, and engineers reviewing "why wasn't it built the other way?"
> This page records decisions only; step-by-step mechanics live in [`architecture.md`](architecture.md) and hardware timing facts in [`hardware-timing.md`](hardware-timing.md).

Fixed six-field format: **Status / Context / Options / Decision & Rationale / Trade-offs / Verification**. A decision without trade-offs is not worth recording.

| # | Decision | Status | One-Line Trade-Off |
|---|---|---|---|
| [001](#adr-001-instruction-stepped-cpu-and-frozen-schedule-table) | Instruction-stepped CPU + frozen schedule table | Accepted | Bus access order is hand-authored per opcode |
| [002](#adr-002-static-dispatch-via-mappervariant-enum) | Static dispatch via `MapperVariant` enum | Accepted | Adding a mapper touches three places |
| [003](#adr-003-single-owner-bus-without-refcell) | Single-owner bus (no `RefCell`) | Accepted | Mappers cannot mutate PPU directly → requires ADR-004 |
| [004](#adr-004-chr-refresh-on-write-with-dirty-block-mask) | CHR refresh-on-write + dirty block mask | Accepted | Extra 8 KiB CHR mirror + sync contract |
| [005](#adr-005-versioned-save-state-format-and-single-codec) | Versioned save-state format + single codec | Accepted | Manual field ordering; format changes require version bump |
| [006](#adr-006-local-only-test-harness-and-lint-only-ci) | Local-only test harness, lint-only CI | Superseded by ADR-010 | Zero behavioral tests in CI (now 61 public fast tests) |
| [007](#adr-007-enforcing-rules-with-lints-over-comments) | Enforcing rules with lints over comments | Accepted | 383 legacy `//` comments remain under a 453 ratchet cap |
| [008](#adr-008-platform-independent-core-boundary-and-cartridge-black-box) | Platform-independent core boundary + `Cartridge` black box | Accepted | Frontends must pull frames, audio, and drive input themselves |
| [009](#adr-009-audio-queue-driven-600988-hz-frame-pacing) | Audio-queue-driven 60.0988 Hz frame pacing | Accepted | ~1 repeated frame every 10 s on 60 Hz monitors; OS timing is profiled manually |
| [010](#adr-010-public-testing-unit-tests-and-local-only-roms) | Public `testing/` unit tests (remove `local_harness`), local-only ROMs | Accepted | 63 ROM regressions still require local ROM pack via `--ignored` |

---

## ADR-001: Instruction-Stepped CPU and Frozen Schedule Table

- **Status**: Accepted (do-not-touch zone, see `hardware-timing.md` §7 item 6)
- **Context**: The emulator needs to pass 1-dot resolution tests like `ppu_vbl_nmi` without paying the complexity and runtime overhead of a micro-op state machine.
- **Options**:
  1. Instruction-stepped: each handler calls `bus.read`/`bus.write` in hardware cycle order (each access ticks 1 CPU cycle first), pads remaining internal cycles at the end, and freezes all 256 opcode access shapes in `testing/schedule_table.rs`.
  2. Micro-op / master-clock state machine: one explicit state per cycle.
  3. Record-and-replay: record accesses via `peek`, then replay without side effects.
- **Decision & Rationale**: Chose Option 1. Handlers read as straight-line dataflow and pass every timing suite. Rejected Option 2 to avoid per-cycle state-machine bloat and overhead. Rejected Option 3 on hard hardware grounds: PPU/APU reads have destructive side effects (clearing VBL/IRQ, incrementing `v`), so side-effect-free `peek` reads stale state while real reads duplicate side effects.
- **Trade-offs**: Access order in each handler is hand-authored and requires re-running `regenerate_schedule_table` when changed. Cross-frame 1-dot resolution relies on `89342 mod 3 = 2` phase sliding rather than cycle-stepped execution (see `hardware-timing.md` §1).
- **Verification**: `schedule_table_matches_handlers` (all 256 opcodes); blargg `instr_timing` and `ppu_vbl_nmi` pass 100%.

## ADR-002: Static Dispatch via MapperVariant Enum

- **Status**: Accepted
- **Context**: Nine mappers exist, and `read_prg`/`read_chr` execute on every CPU cycle and every PPU fetch.
- **Options**:
  1. `enum MapperVariant` + `delegate!` macro (expands to a compile-time `match`).
  2. `Box<dyn Mapper>` (dynamic dispatch).
  3. Generic monomorphization (one `NesConsole<M>` type per mapper).
- **Decision & Rationale**: Chose Option 1. Eliminates vtables on the hot path while keeping exhaustiveness compiler-checked. Rejected Option 2 to avoid dynamic dispatch and lifetime infection in the hot loop. Rejected Option 3 because propagating a generic mapper parameter through `NesConsole` infects tests and platform code.
- **Trade-offs**: Adding a mapper requires updating three sites (`MapperVariant`, `delegate!`, and the iNES ID match in `rom.rs`).
- **Verification**: Zero `dyn` in `src/`; save/load round-trip tests for all 9 mappers; omitting any of the three sites is a compile error (exhaustive `match`).

## ADR-003: Single-Owner Bus Without RefCell

- **Status**: Accepted
- **Context**: CPU, PPU, APU, and mappers all depend on one another's state (CPU reads PPU registers, PPU reads CHR, mappers drive the IRQ line).
- **Options**:
  1. `MainBus` directly owns PPU, APU, RAM, and mapper, exposing only `&mut self`.
  2. Shared mutability via `Rc<RefCell<...>>` (letting PPU call the mapper directly).
  3. Event queue / message passing.
- **Decision & Rationale**: Chose Option 1. Rust's compile-time borrow checker enforces exclusive mutable ownership with zero runtime borrow-check overhead and zero risk of `BorrowMutError` panics. Rejected Option 2 to avoid `Rc<RefCell<_>>` overhead and hot-path panics. Rejected Option 3 because it breaks lockstep CPU/PPU/APU per-cycle timing.
- **Trade-offs**: No re-entrant callbacks during a borrow. Most visibly, the PPU cannot fetch CHR bytes directly from the mapper and instead owns a local mirror synced on write—directly motivating ADR-004.
- **Verification**: Proven at compile time by the borrow checker; zero panic paths in production (`unwrap_used`/`expect_used` denied).

## ADR-004: CHR Refresh-on-Write with Dirty Block Mask

- **Status**: Accepted (full deep-dive in [`chr-banking.md`](chr-banking.md))
- **Context**: Because the PPU holds an 8 KiB CHR mirror (consequence of ADR-003), mapper bank switches make that mirror stale.
- **Options**:
  1. Fetch-through: query the mapper directly during PPU rendering (`ChrSource`).
  2. Refresh-on-write: copy updated CHR banks into `ppu.chr_ram` immediately upon mapper writes.
  3. Copy once at startup (initial implementation).
- **Decision & Rationale**: Chose Option 2 paired with `take_chr_dirty_blocks()` for 1 KiB granularity. Updating immediately on write supports mid-frame bank switches cleanly. Rejected Option 1 based on empirical evidence: **the Super Mario Bros. title logo vanished** for an unresolved reason, and an architecture that regresses golden frames costs far more than a targeted copy. Rejected Option 3 because games like MMC3 switch CHR banks mid-frame.
- **Trade-offs**: Extra 8 KiB buffer; mappers are responsible for dirty-block masks (defaulting safely to `0xFF`, so forgetting an override only slows down copies rather than breaking correctness).
- **Verification**: `chr_refresh_only_copies_banks_a_write_can_touch`, FME-7 block unit test, unchanged golden frames; MMC3 benchmark on *Kirby's Adventure* improved 3.87 → 2.72 ms/frame (−29%, release, headless, 1,200 frames).

## ADR-005: Versioned Save-State Format and Single Codec

- **Status**: Accepted
- **Context**: Save-state code was previously duplicated with hand-rolled byte offsets across `nes.rs`, `apu.rs`, and individual mappers (`apu::load_state` grew to 347 lines), and **PPU `ctrl`/`status`/`mask` were never serialized**, causing a solid black frame when pressing F7 after a fresh restart.
- **Options**:
  1. Third-party serialization crates (`serde` + `bincode`).
  2. Hand-written `Writer`/`Reader` (`src/state.rs`) + version header byte + format pin test.
  3. Keep per-module ad-hoc serialization.
- **Decision & Rationale**: Chose Option 2. A single codec eliminates manual offset math and truncation panics, while format pinning catches symmetric writer/reader drift immediately. Rejected Option 1 to avoid adding crates (`AGENTS.md` §5), especially since cross-version migrations would still need manual logic. Rejected Option 3 after it produced 347 lines of fragile loader code and silent missing-field bugs like `PPUMASK`.
- **Trade-offs**: Field order is maintained manually; any wire-format change requires bumping the version byte and preserving legacy load branches (currently `0x01`–`0x04`).
- **Verification**: `save_load_save_is_byte_identical`, `loaded_state_resumes_identically_on_a_fresh_console` (reloading into the same console misses omitted fields), `state_format_is_pinned` (length `20917`, FNV-1a `12664245174736396932`), atomic load tests, and round-trip tests for all 9 mappers.

## ADR-006: Local-Only Test Harness and Lint-Only CI

- **Status**: Superseded by [ADR-010](#adr-010-public-testing-unit-tests-and-local-only-roms) (originally hid all of `testing/` to avoid committing third-party ROMs; in practice the ROM-free unit/contract tests do not need ROMs, so `local_harness` was removed and CI now runs all 61 fast tests directly)
- **Context**: `testing/` depended on `nes-test-roms-master/` (copyright and repo size) and inspected private `NesConsole` bus state, making the whole directory unsuitable to commit at the time.
- **Options**:
  1. Commit everything and run full ROM suites in CI.
  2. Keep the harness local; run only `fmt`, `clippy`, policy scans, and build in CI.
  3. Move only tests that need no private state into `src/` (briefly ran 4 tests in CI).
- **Decision & Rationale**: Originally chose Option 2 to avoid publishing copyrighted ROMs while retaining private-field test access. Rejected Option 1 for copyright/size reasons. Option 3 was tried briefly and reverted to keep test files out of `src/`.
- **Trade-offs**: **CI ran zero behavioral tests.** A green CI badge proved compilation, formatting, and lints, not emulator correctness—requiring local `scripts/verify.ps1 -Full` runs.
- **Verification**: Local suite passed; CI workflow ran `fmt`, `clippy`, 3 policy scans, and `cargo test` (0 tests) until superseded by ADR-010.

## ADR-007: Enforcing Rules with Lints Over Comments

- **Status**: Accepted (execution details in [`AGENTS.md`](../../AGENTS.md))
- **Context**: "Please don't write X" prose rules rot quickly; both agents and humans naturally take the path of least resistance (deleting comments or slapping on `#[allow]`).
- **Options**:
  1. Rely on human code review for style discipline.
  2. Encode rules as compiler lints (`[lints]` in `Cargo.toml`) + a single self-expiring exception form (`#[expect(lint, reason)]`) + policy scans for non-lintable rules.
  3. Write stricter prose guidelines.
- **Decision & Rationale**: Chose Option 2. Enforcing rules via the compiler and CI scripts prevents silent drift, and `#[expect]` automatically fails via `unfulfilled_lint_expectations` once an exception is no longer needed. Rejected Options 1 and 3 because prose guidelines and manual review decay over time.
- **Trade-offs**: Every new rule must be green on day one to avoid an avalanche of exceptions (enabling `deny(unwrap, expect)` at once previously triggered 123 warnings, 119 in tests); `#[expect]` still requires human review of the reason; **`src/` currently contains 383 plain `//` comments** (decorative banners removed; remaining comments mostly cite hardware facts and test ROMs). The comment ratchet in `verify.ps1` and CI enforces a strict downward-only cap via `.github/comment-baseline.txt` (currently 453).
- **Verification**: All six stages of `scripts/verify.ps1` (`fmt`, `clippy`, 3 policy scans, tests). Full `clippy::pedantic` (852 hits) and `clippy::restriction` (6,364 hits) were audited and explicitly rejected with rationale in `AGENTS.md` §8.

## ADR-008: Platform-Independent Core Boundary and Cartridge Black Box

- **Status**: Accepted (layering details in [`architecture.md`](architecture.md) §1, §2.4)
- **Context**: The emulator serves four consumers simultaneously: the `minifb` desktop window, `--headless` mode, the test harness (`testing/`), and a planned desktop UI frontend (GPUI). Mixing windowing, keyboard polling, audio devices, or iNES parsing into the core would couple every frontend and cause duplicated logic.
- **Options**:
  1. Restrict platform I/O to `main.rs`, `window.rs`, `pacer.rs`, and `audio.rs`. `NesConsole` (`nes.rs`) accepts only a `Cartridge` black box and exposes `step_frame`, `read_frame_buffer`, `drain_audio_samples`, `set_button`, `reset`, `save_state`/`load_state` (plus byte-slice variants), and `save_battery`.
  2. Have `NesConsole` own the window/audio sinks or accept ROM file paths directly.
  3. Inject window/audio/input traits into `NesConsole`.
- **Decision & Rationale**: Chose Option 1. A pull-based, unidirectional API lets `minifb`, `--headless`, 134 ROM regressions, and a future GPUI frontend share the exact same core with zero changes, while centralizing iNES parsing and `.sav` battery persistence in `Cartridge`. Rejected Option 2 because it couples platform deps into the core and breaks headless testing. Rejected Option 3 because inverting control adds gratuitous traits and lifetimes (violating `AGENTS.md` §5 abstraction budget).
- **Trade-offs**: Each frontend owns its own main loop, scaling, input polling, and periodic `save_battery()` calls; the core never pushes UI or audio events.
- **Verification**: `--headless` mode and all 61 + 63 tests run without creating a window or audio device; verified by `battery_save_round_trips` and `unsupported_mapper_is_a_load_error_not_a_panic`.

## ADR-009: Audio-Queue-Driven 60.0988 Hz Frame Pacing

- **Status**: Accepted (mechanics and measurements in [`architecture.md`](architecture.md) §2.6; planned GPUI dual-thread handoff in [`Rust_UI/adr-and-spikes.md`](../Rust_UI/adr-and-spikes.md#ui-adr-003-audio-clocked-600988-hz-worker-and-bounded-overwrite-slot))
- **Context**: Authentic NTSC NES runs at 60.0988 Hz (16.639 ms/frame), and real audio hardware exhibits slight clock skew relative to nominal 44,100 Hz. Blocking inside `AudioOut::append` (`while sink.len() > 2 { sleep(1ms) }`) collided with coarse Windows sleep timers and 16.6 ms buffer drains, creating severe frame-time jitter.
- **Options**:
  1. Nudge the frame period by ±40 µs/frame (clamped to 16.2–17.1 ms) based on audio queue depth (`TARGET_QUEUED_FRAMES = 3`), paired with `timeBeginPeriod(1)` and sleep + 2 ms spin. `AudioOut::append` never blocks (dropping samples only above 6 queued frames as an emergency valve), and stalls resync immediately without burst catch-up.
  2. Keep blocking sleep inside audio writes.
  3. Lock pacing to the monitor's 60.0 Hz VSync.
- **Decision & Rationale**: Chose Option 1. Treating the audio device as the clock while delegating waiting to a fine-grained pacer absorbs clock drift without altering game speed or introducing stutter. Rejected Option 2 because it measured p50 = 19.41 ms, p90 = 21.09 ms, and periodic 1.9 ms bursts. Rejected Option 3 because `minifb` has no vsync and locking a 60.0988 Hz system to 60.0 Hz starves audio buffers and causes crackling.
- **Trade-offs**: The 60.0 Hz vs. 60.0988 Hz delta causes DWM to repeat ~1 frame every 10 seconds; the final 2 ms spin uses modest CPU (~29% of one core). While `FramePacer::advance` arithmetic is unit-tested (`testing/pacer_tests.rs`), end-to-end OS timer and audio-clock drift pacing is still verified via manual profiling (noted in [`verification.md`](../verification/verification.md) §2).
- **Verification**: 20-second *Super Mario Bros.* profile: p50 = 16.62 ms, p99 = 18.44 ms, max = 20.45 ms (down from p50 = 19.41 ms, p90 = 21.09 ms), with the audio queue steady at 2–4 buffers; 3 deterministic unit tests in `testing/pacer_tests.rs`.

## ADR-010: Public `testing/` Unit Tests and Local-Only ROMs

- **Status**: Accepted (supersedes [ADR-006](#adr-006-local-only-test-harness-and-lint-only-ci))
- **Context**: ADR-006 hid the entire `testing/` tree behind a `local_harness` Cargo feature, leaving CI at 0 tests and forcing `--features local_harness` into local commands and docs. Yet the 61 unit/contract tests in `testing/` require zero copyrighted ROMs—only the 63 `#[ignore]` ROM/golden tests depend on `nes-test-roms-master/`.
- **Options**:
  1. Remove the `local_harness` feature, switch everything to standard `#[cfg(test)]`, commit `testing/*.rs` and `testing/golden_frames.txt` (keeping `nes-test-roms-master/`, `*.nes`, `testing/scripts/`, and third-party readmes gitignored), and run `cargo test` directly in CI.
  2. Keep `local_harness` and ADR-006 with 0 behavioral tests in CI.
  3. Delete module-mounted test hooks in `src/` and rewrite tests as external black-box `tests/` integration tests.
- **Decision & Rationale**: Chose Option 1. Anyone cloning the repo—and GitHub Actions—can run all 61 core contract tests (save-state pin, atomic load, 9-mapper round-trips, 256-opcode schedule table, interrupt polling, `FramePacer`) via plain `cargo test`, without infringing ROM copyrights or sacrificing private-field test access. Rejected Option 2 to eliminate CI's behavioral blind spot. Rejected Option 3 because black-box `tests/` would force exposing internal bus/CPU/PPU fields or creating a `lib.rs` solely for tests.
- **Trade-offs**: The 63 ROM-dependent regression tests remain `#[ignore]` and do not run in CI; modifying hardware timing still requires a local `scripts/verify.ps1 -Full` run.
- **Verification**: Zero `local_harness` references in `Cargo.toml` or `src/`; `cargo clippy --all-targets -- -D warnings` and `.github/workflows/verify.yml` (`cargo test --locked`) cover all 61 fast tests.

---

## Maintenance Rules

1. When adding an ADR, write **rejected alternatives** and **trade-offs** first; if you cannot articulate them, the decision is not mature enough to record.
2. Never delete a superseded ADR—change its status to `Superseded by ADR-00N` and preserve the historical context.
3. Only cite numbers that were actually measured; otherwise write "unmeasured."
