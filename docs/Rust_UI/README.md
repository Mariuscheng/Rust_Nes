# Rust_UI — GPUI Desktop Emulator Frontend Concept

A blueprint for building a reusable desktop emulator UI template in Rust and GPUI, using [`NesConsole`](../../src/nes.rs) as its first real-world validation target.

> **Scope & Status Notice**: This directory holds **proposals and pre-implementation specifications**—not settled core docs (see [`docs/README.md`](../README.md) for implemented specs). Before modifying [`Cargo.toml`](../../Cargo.toml) to add `gpui`, changing crate boundaries, or editing [`docs/core/architecture.md`](../core/architecture.md), obtain explicit sign-off per [`AGENTS.md`](../../AGENTS.md) §5–§6.

## Document Map

| Document | Responsibility (Single Source of Truth) |
| --- | --- |
| [`README.md`](README.md) (this page) | Positioning, dual-density workspace layout, 2026 trends baseline, non-goals, and acceptance evidence |
| [`gpui-architecture.md`](gpui-architecture.md) | Module boundaries, 60.0988 Hz dual-thread model, `BgraFrame` boundary, input focus, inverted-pyramid constraint matrix, MVP roadmap, and Windows `.exe` packaging |
| [`adr-and-spikes.md`](adr-and-spikes.md) | 6 proposed ADRs (same 6-field format: crate split, GPUI source, threading, rendering, AI trade-off, `.exe` distribution) and 5 pre-implementation Spikes |

## 1. Positioning and Core Boundary

`Rust_UI` aims to build a modern, reusable desktop emulator frontend template without polluting the hardware emulation core—delivering a **double-click Windows `.exe` desktop app** that requires zero terminal commands: load ROMs through native dialogs or drag-and-drop, control execution (Play / Pause / Step / Reset), manage save states and battery saves, and toggle hardware debug inspectors on demand.

The template models real emulator primitives directly (ROM / Framebuffer / Audio Stream / Controller / Save State) rather than generic abstract widgets. [`NesConsole`](../../src/nes.rs) and [`Cartridge`](../../src/cartridge.rs) already provide a clean platform-independent boundary; the frontend talks to the core through a narrow bridge layer and reuses [`src/state.rs`](../../src/state.rs) instead of inventing a second save-state codec.

## 2. Use Cases and Workspace Layout

A single unified dark workspace that shifts smoothly between "Distraction-Free Play" and "Debug Workbench":

| Region | Responsibility | Default Behavior |
| --- | --- | --- |
| **Left Sidebar (Library & Controls)** | ROM list (Mapper, NTSC, `.sav` status), Run / Pause / Step / Reset, save-state slots | Collapsible during play |
| **Center Canvas (Emulator Viewport)** | 256×240 framebuffer with nearest-neighbor integer scaling; clear Running / Paused / No Signal states | Always primary |
| **Right Panel (Hardware Inspector)** | Read-only hardware snapshots (CPU registers, PPU VRAM/CHR/Palette/OAM, Mapper state) | Collapsed by default |
| **Bottom Bar (Diagnostics & Events)** | Structured errors/events, frame interval (`p50`/`p99`), audio queue depth | Collapsible / compact |
| **Command Palette (`Ctrl+K` / `Cmd+P`)** | Keyboard-first global launcher (open ROM, Reset, toggle scaling/panels, quick save/load) | On-demand overlay |

Core user loop: **Open ROM → launch 60.0988 Hz video + audio in sync → Play / Pause / Step / Reset → save/load state or open Inspector → flush `.sav` battery save automatically on exit**.

## 3. 2026 Trends Baseline and Design Implications

> Captures engineering and UX signals as of 2026-12-08; re-verify via Spikes before upgrading dependencies or starting implementation.

### 3.1 Harness Engineering and Lauren Tan's Inverted-Pyramid Constraints
2026 software engineering trends—Gartner's harness engineering / eval-driven development [1] and Lauren Tan's (`@poteto`) AI Engineer CODE 2026 talk *"All Code Is Slop (Except Mine)"*—highlight a key principle: **the codebase itself is the primary input for both humans and agents; quality cannot be maintained by piling "please don't break this" reminders into Markdown.**

Push constraints down to deterministic layers (full enforcement matrix in [`gpui-architecture.md`](gpui-architecture.md) §5):
1. **Architecture & type boundaries**: make illegal cross-layer imports or raw pixel-format misuse uncompilable.
2. **Lints & policy scans**: integrate directly into [`Cargo.toml`](../../Cargo.toml) `[lints]` and [`scripts/verify.ps1`](../../scripts/verify.ps1) (including UI token and raw-key scans).
3. **Runtime & visual verification**: "written" is not "done"—require tests, screenshots, and pacing metrics as evidence.
4. **Prose rules (thinnest layer)**: reserve prose strictly for human judgment and external facts.

### 3.2 GPUI and the Rust Desktop GUI Landscape
* **Why GPUI**: Compared with Elm-style `Iced`, immediate-mode tool-oriented `egui`, dual-licensed `Slint`, and WebView-based `Tauri 2` [2], GPUI offers hybrid immediate/retained native GPU rendering [3] without WebView IPC—ideal for a low-latency pixel viewport paired with IDE-grade debug panels. Because the core does not depend on GPUI, switching to Tauri 2 or Slint remains cheap if requirements shift toward heavy forms or mobile targets.
* **Backend & ecosystem reality**: GPUI is still pre-1.0 and closely tied to Zed's monorepo, with breaking changes between revisions, partial CSS semantics, and application-owned accessibility (AccessKit) for custom widgets [3] [4]. Native backends target DirectX 11/12 on Windows, Metal on macOS, and Blade/Vulkan on Linux, alongside community experiments in `gpui-wgpu` and `gpui_interop` / `surface()` compositing.
* **Dependency & component strategy**: In 2026, GPUI is consumed via pinned Zed git tags, `gpui-unofficial`, or community forks (`open-gpui` / `GPUI-CE`), commonly paired with `gpui-component` for Docks/Splitters, Command Palette, virtualized lists, and theme tokens. Because the [2025 State of Rust Survey](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/) (7,156 responses) still flags compile times as a top pain point [5], crate splitting should remain disciplined (see [`adr-and-spikes.md`](adr-and-spikes.md)).

### 3.3 Modern Desktop Emulator UX
Drawing from **DuckStation**, **PCSX2**, and **ares**: replace scattered modal windows with a single dark workspace; treat the `Command Palette` and keyboard shortcuts as first-class; surface clear hardware metadata in the library (Mapper, TV standard, save status) while letting chrome recede during gameplay.

## 4. Explicitly Out of Scope for v1

* Built-in AI chat sidebars, external AI endpoints, or permission settings pages (all ROMs, `.sav` files, and logs stay strictly local-first).
* Plugin marketplaces, cloud save sync, netplay, and mobile layouts.
* Free-floating multi-window docking, or replacing [`src/state.rs`](../../src/state.rs) with a second save-state format.

## 5. Verifiable Success Criteria (Closing Platform-Layer Test Gaps)

To close the "no automated platform-layer tests" gap logged in [`docs/verification/verification.md`](../verification/verification.md) §2, v1 requires **machine-verifiable evidence** across five gates:

1. **Static & policy gates**: pass [`scripts/verify.ps1`](../../scripts/verify.ps1) with UI policy rules (zero `unwrap`/`expect`, zero inline `#[allow]`, zero hardcoded colors or raw key strings in `views/`).
2. **Interaction & accessibility tests**: `#[gpui::test]` verifies `Action` dispatch, Play/Pause/Step/Reset label & icon sync, focus transitions without stuck keys, AccessKit roles, and graceful error banners on corrupt ROMs; unit tests check `ThemeTokens` WCAG contrast ratios.
3. **Visual & pixel artifacts**: automated screenshot / offscreen frame dumps confirm accurate `256×240` colors (verifying `NES_PALETTE` alpha injection), crisp integer scaling, and unclipped four-region layout.
4. **Live pacing & soak metrics**: real `NesConsole` (plus a 60.0988 Hz test-pattern source for ROM-free CI) runs ≥ 3,600 frames and outputs `frame_interval` p50 / p95 / p99, audio queue depth, and memory / Sprite Atlas trends proving zero unbounded growth.
5. **Zero-CLI double-click `.exe` check**: copy the release `.exe` into an empty folder and double-click—no black console window appears, launches cleanly with zero CLI args, loads `.nes` via file picker or drag-and-drop, and saves without depending on the current working directory (details in [`gpui-architecture.md`](gpui-architecture.md#7-windows-desktop-exe-packaging-and-zero-cli-launch)).

## Pre-Implementation Order

1. Complete all 5 Spikes in [`adr-and-spikes.md`](adr-and-spikes.md) (`Send` constraints, Windows DPI & `timeBeginPeriod(1)`, `RenderImage` 60.0988 Hz Atlas stability, automated screenshot tests, and console-free `.exe` packaging).
2. Finalize UI-ADR-001 and UI-ADR-002, then get explicit approval before adding dependencies.
3. Start Phase 1 PoC directly against real `NesConsole` + the test-pattern source; once merged to mainline, fold finalized specs into `docs/` and retire this proposal folder.

## References

[1]: https://www.gartner.com/en/newsroom/press-releases/2026-11-18-gartner-identifies-the-top-strategic-technology-trends-in-software-engineering-for-2026-and-beyond "Gartner Top Strategic Technology Trends in Software Engineering for 2026"
[2]: https://v2.tauri.app/ "Tauri 2 Official Website"
[3]: https://gpui.rs/examples/ "GPUI Official Examples & Concepts"
[4]: https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md "GPUI Official GitHub README"
[5]: https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/ "2025 State of Rust Survey Results"
