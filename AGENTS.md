# AGENTS.md — Rust_Nes Development Contract

This file is a shared engineering contract for both agents and humans—not a style essay.
Mechanically checkable rules live in exactly three places: `[lints]` in `Cargo.toml`, `clippy.toml`, and `scripts/verify.ps1`.
This document only explains **why** those rules exist and **which judgments cannot be delegated to tools**.

## 0. Precedence

1. This file > `.github/skills/*` > any model's default "best practices."
2. If this file conflicts with lint configuration → the lint config wins; report the discrepancy to the human instead of editing lint settings yourself.
3. Anything not explicitly permitted here is not automatically allowed. The red lines in §6 override "getting the task done."

## 1. Definition of Done

- A change is done when `pwsh -File scripts/verify.ps1` exits 0 (zero formatting diffs, zero warnings, zero policy violations, all tests passing). When changing user-visible behavior, update the corresponding row in `docs/verification/verification.md`.
- CI (GitHub Actions) runs formatting, clippy, policy scans, and the 61 fast unit/contract tests. `nes-test-roms-master/`, `scripts/`, and `tools/` are not pushed to git, and the 63 ROM regressions are marked `#[ignore]` for local `-Full` runs. **Passing CI is not enough when modifying hardware behavior—a local `-Full` pass is required.**
- Any change to observable behavior in `cpu/`, `ppu/`, `apu/`, `bus.rs`, or `rom/mappers/` → run `-Full` (the full blargg suite + golden frames).
- Never claim "done" without running verification; never dismiss a test failure as "unrelated to this change"—report it.

## 2. Hard Gates: Checks Instead of Comments

| Check | Enforced By | Comment It Replaces |
| --- | --- | --- |
| Consistent formatting | `cargo fmt --all -- --check` | "Please keep formatting clean" |
| Static analysis | `cargo clippy --all-targets -- -D warnings` | "Be careful here" / "This should be fine" |
| No crash-on-error | `clippy::unwrap_used` / `expect_used` = deny | "This can't fail, trust me" |
| Exceptions need reasons | `clippy::allow_attributes_without_reason` = deny | "Why we broke the rule here" |
| `unsafe` needs proof | `clippy::undocumented_unsafe_blocks` = deny | The only allowed `// SAFETY:` |
| No unfinished stubs | `clippy::todo` / `unimplemented` / `dbg_macro` = deny | "Fill in later" / "Print for debugging" |
| Ignored tests need reasons | `clippy::ignore_without_reason` = deny | "Disable this test for now" |
| No large stack buffers | `clippy::large_stack_arrays` = deny | "Stack array is fine here" |
| No unchecked time subtraction | `clippy::unchecked_time_subtraction` = deny | "Won't underflow here" |
| No inline suppression | `scripts/verify.ps1` scans for `#[allow(` | "Turn off this lint for now" |
| No lingering markers | `scripts/verify.ps1` scans for `TODO/FIXME/HACK/XXX` | "Handle later" |
| Comments only decrease | Comment ratchet: `verify.ps1` & CI compare against `.github/comment-baseline.txt` | "Leave a comment now, refactor later" |

Change rules in config files, never by adding reminders to docs. Adding or relaxing a rule is a contract change (§4).

## 3. Comment Policy

Only three kinds of comments are allowed:

1. `///` and `//!` contract doc comments: invariants, units, panic conditions, observable behavior, and external source citations.
2. `// SAFETY:` comments (required by `undocumented_unsafe_blocks`): explain why the call's safety preconditions hold.
3. Doc comments citing verifiable external facts (NESdev wiki articles, blargg test names, ROM names).

Forbidden: narrating what code is doing, defensive reminders, ASCII divider banners, commented-out code, and `TODO`/`FIXME` markers.

Before writing a comment, ask in order:

- a. Can the type system express it? → Use a newtype, `const` generic, or `enum` to make invalid states unrepresentable.
- b. Can a lint express it? → Propose a rule change (§4) instead of writing "Do not...".
- c. Can a test express it? → Add a test in `testing/`; the test name is the documentation.
- d. Is it an external hardware fact? → Write a doc comment with a citation.
- e. None of the above? → Delete the comment, or rewrite the code until intent is self-evident.

Existing comments are not cleaned up retroactively. Whenever you edit a function, bring comments inside that function into compliance (promote to doc comment or remove); do not refactor untouched code solely to clean up comments.

## 4. Exception Process

- The only allowed form is `#[expect(lint, reason = "...")]`. Both `#[allow]` and `#![allow]` are forbidden.
- `reason` must state **why it cannot be refactored**, not "why we're skipping it right now."
- One exception covers one lint at one site. Crate-level or module-level exceptions require human approval (current example: hardware acronyms in `src/main.rs`).
- Why `expect` over `allow`: once the lint stops firing, `unfulfilled_lint_expectations` errors out—exceptions self-expire instead of rotting.
- Changing lint settings in `Cargo.toml` or `clippy.toml` is a contract change: it requires explicit human approval and must be in a separate commit from code changes.

## 5. Anti-Slop Structural Rules (Judgment-Based, Not Lintable)

- **Abstraction budget**: a new trait, generic parameter, or `Box<dyn>` requires at least two real call sites or a crate boundary. Do not add abstractions "for the future."
- **Hot path**: `step_frame`, bus reads/writes, PPU dots, and APU ticks must not introduce dynamic dispatch, `Rc<RefCell<_>>`, or per-cycle allocations/clones.
- **Dependencies**: do not add new crates (`minifb` and `rodio` are settled). Ask first if a new dependency is needed.
- **Diff discipline**: one concern per change; do not reorder untouched files; do not drive-by reformat or rename unrelated symbols.
- Do not delete comments documenting external hardware facts unless you have evidence that the fact is no longer true.
- New behavior requires tests in `testing/` (`#[cfg(test)]`). Never change existing expected values (especially golden frames) just to turn tests green.

## 6. Red Lines: Stop and Ask, Never Decide Autonomously

- Changing lint configs, adding `#[expect]`, adding dependencies, or changing public behavior / hardware timing.
- A lint conflicting with hardware semantics (e.g., `arithmetic_side_effects` is the wrong tool for wrapping 8-bit arithmetic).
- A test failure that looks "unrelated to this change," or needing to change expected values in `testing/` to pass.
- Deleting existing external-fact comments, or modifying architectural descriptions in `docs/core/architecture.md`.

## 7. Project Facts (Do Not Re-Derive)

- Single binary crate, no `lib.rs`. Platform layers live in `src/main.rs`, `src/window.rs`, `src/pacer.rs`, and `src/audio.rs`; everything at `nes.rs` and below is platform-independent.
- Tests live in `testing/` (standard `#[cfg(test)]`; `cargo test` runs 61 unit/contract tests directly). The ROM suite is marked `#[ignore]` and requires `--release`.
- `testing/rom_tests.rs` is mounted via `#[cfg(test)]` inside `src/nes.rs` (to inspect private bus state) and is automatically covered by `clippy.toml` test exemptions—no extra `#[expect]` needed.
- Domain acronyms stay uppercase (`CPU`, `PPU`, `APU`, `OAM`, `CHR`, `PRG`), justified via a crate-level `#[expect]`.
- The save-state format is defined by `Writer`/`Reader` in `src/state.rs`; byte 0 is the version tag (currently `0x04`). Changing field order or byte length requires bumping the version, updating `(len, hash)` in `testing/state_tests.rs::state_format_is_pinned`, and keeping the legacy load branch.
- All save-state paths (`nes.rs`, `apu.rs`, and all 9 mappers) go through `src/state.rs`'s `Writer`/`Reader`. Mapper payloads have no independent version tag; changing their field order breaks old saves, so keep order intact or bump the outer version.
- `testing/state_tests.rs::every_mapper_round_trips_its_state` verifies save/load symmetry for every mapper; it asserts first that the poke actually mutated a serialized field so the test can never silently become a no-op.
- Knowledge sources: NESdev Wiki, blargg test ROMs (`nes-test-roms-master/`), and `docs/core/architecture.md`.

## 8. Maintaining This Contract

- New rules must be green on the day they land. Clean the baseline before enabling a gate: enabling `deny(unwrap, expect)` in one shot once triggered 123 warnings (119 in tests), which would drown the codebase in `#[expect]`.
- Every new rule must answer: "Which comment or class of slop does this replace?" If it cannot, do not add it.
- Lints intentionally left off because they fight emulator semantics: `arithmetic_side_effects`, `indexing_slicing`, and the `pedantic` cast group. Express intent with types (`Wrapping<u8>`, newtypes) instead of weakening lints or stacking exceptions.
- Audited and explicitly rejected in 2026-11 (do not re-propose): full `clippy::pedantic` (852 hits: `cast_lossless` 264, `unreadable_literal` 128—underscores make NES hex addresses harder to read, `semicolon_if_nothing_returned` 84, `bool_to_int_with_if` 68); full `clippy::restriction` (6,364 hits: `implicit_return` 792, `arbitrary_source_item_ordering` 629, `missing_docs_in_private_items` 508 conflicts with §3, `single_call_fn` 223); individually rejected `cast_possible_truncation` (75—`u16 -> u8` low-byte extraction is intentional address semantics) and `struct_excessive_bools` (16—hardware registers are bit collections).
