# Rust_UI Proposed ADRs and Pre-Implementation Spikes

> Status: **All proposed / pending Spike validation** (not yet implemented or finalized)
>
> Follows the same six-field format as [`docs/core/design-decisions.md`](../core/design-decisions.md): **Status / Context / Options / Decision & Rationale / Trade-offs / Verification**.

| # | Decision | Status | One-Line Trade-Off |
| --- | --- | --- | --- |
| [UI-001](#ui-adr-001-workspace-integration-boundary-and-crate-split) | Frontend isolation boundary (Workspace Crate vs. Feature) | Pending decision | Avoiding a crate split trades compile isolation for single-crate simplicity |
| [UI-002](#ui-adr-002-gpui-dependency-source-and-component-library-selection) | GPUI source and `gpui-component` selection | Pending Spike | Pinning one upstream/fork branch requires manual pre-1.0 upgrades |
| [UI-003](#ui-adr-003-audio-clocked-600988-hz-worker-and-bounded-overwrite-slot) | 60.0988 Hz audio-clocked worker + bounded overwrite slot | Proposed | UI may occasionally skip painting a frame (without slowing gameplay or audio) |
| [UI-004](#ui-adr-004-stage-1-rendering-via-bgraframe-and-renderimage) | Start with `BgraFrame` + `RenderImage`; upgrade to GPU Surface if metrics demand | Pending Spike | One CPU `0x00RRGGBB` → BGRA conversion + atlas upload per frame |
| [UI-005](#ui-adr-005-defer-in-product-ai-ui-and-prioritize-verification-loops) | Defer in-product AI UI; build test & screenshot verification loops first | Proposed | No natural-language diagnostic sidebar in v1 |
| [UI-006](#ui-adr-006-portable-single-file-windows-exe-first) | Ship console-free single-file Portable `.exe` first on Windows | Proposed | No installer or automatic `.nes` file association in v1 |

---

## UI-ADR-001: Workspace Integration Boundary and Crate Split

- **Status**: Pending decision (requires human approval per [`AGENTS.md`](../../AGENTS.md) §6 before implementation)
- **Context**: [`Cargo.toml`](../../Cargo.toml) is currently a single binary crate (`minifb` + `rodio`). [`AGENTS.md`](../../AGENTS.md) §5 forbids adding unapproved crates, and [ADR-008](../core/design-decisions.md#adr-008-platform-independent-core-boundary-and-cartridge-black-box) keeps platform I/O out of the core, while GPUI brings a heavy dependency tree and compile footprint.
- **Options**:
  1. Convert to a Cargo Workspace: expose the emulator core as a shared crate (or minimal root `lib` boundary) and place the GPUI frontend in a separate member crate (e.g., `crates/nes-gpui`) so default core builds never compile GPUI.
  2. Keep a single crate and gate GPUI behind a Cargo feature (`--features gpui-ui`).
  3. Maintain a separate repository referencing this repo by path.
- **Decision & Rationale**: Pending approval (leaning toward Option 1). A separate member crate keeps daily [`scripts/verify.ps1`](../../scripts/verify.ps1) core checks and blargg ROM runs fast without linking GPUI. Option 2 still couples heavy UI deps into the root `Cargo.toml`; Option 3 creates cross-repo version-sync friction.
- **Trade-offs**: Option 1 requires exposing a minimal `lib.rs` or extracting core modules, changing the "no `lib.rs`" fact in [`AGENTS.md`](../../AGENTS.md) §7—so explicit sign-off is mandatory.
- **Verification**: Core `scripts/verify.ps1 -Full` build and runtime stay unchanged after adding GPUI; `core_bridge` passes `cargo check` with zero `gpui` dependencies.

## UI-ADR-002: GPUI Dependency Source and Component Library Selection

- **Status**: Pending Spike
- **Context**: GPUI is pre-1.0 and hosted inside Zed's monorepo. In 2026, consumers choose among pinned Zed git tags, `gpui-unofficial`, and community forks (`open-gpui` / `GPUI-CE`), while hand-building desktop scrollbars, docks, and a Command Palette from scratch is expensive.
- **Options**:
  1. Pin a Zed git tag or `gpui-unofficial` + `gpui-component` (locked via `Cargo.lock`).
  2. Use a community fork (`open-gpui` / `GPUI-CE`) + minimal custom widgets.
  3. Avoid component libraries and hand-build everything with raw GPUI `div()` / `canvas()`.
- **Decision & Rationale**: Pending Spike-2 Windows 11 build/stability benchmarks (leaning toward Option 1). Leveraging upstream Zed fixes and `gpui-component` avoids reinventing standard desktop chrome; Options 2 and 3 carry fork-divergence or widget-engineering overhead.
- **Trade-offs**: Tracking Zed upstream entails periodic API migration work, and `gpui-component` adds a larger dependency tree.
- **Verification**: Clean Windows `cargo build` succeeds, opens a window, receives keyboard events, and renders monospace + Unicode fonts cleanly.

## UI-ADR-003: Audio-Clocked 60.0988 Hz Worker and Bounded Overwrite Slot

- **Status**: Proposed
- **Context**: Authentic NES runs at 60.0988 Hz, and [`src/pacer.rs`](../../src/pacer.rs) follows [ADR-009](../core/design-decisions.md#adr-009-audio-queue-driven-600988-hz-frame-pacing) by nudging frame periods from [`AudioOut::TARGET_QUEUED_FRAMES`](../../src/audio.rs). GPUI's main loop is subject to OS compositing, VSync, and Windows modal drag loops.
- **Options**:
  1. Run `NesConsole::step_frame()` and `AudioOut` on a dedicated worker thread, publishing `Arc<BgraFrame>` through a single-slot overwrite buffer and waking the UI via `cx.notify()`.
  2. Drive `step_frame()` from a timer on GPUI's UI thread.
- **Decision & Rationale**: Chose Option 1. Decoupling emulation and audio pacing from the OS UI loop prevents window dragging or 60.0 Hz VSync from skewing 60.0988 Hz timing; Option 2 stalls whenever Windows enters a modal message loop.
- **Trade-offs**: On fixed 60.0 Hz displays or while dragging the window, the UI occasionally skips painting an intermediate frame.
- **Verification**: Over 3,600 frames with 5 window drags, worker `frame_interval` stays at p50 ≈ 16.64 ms without hitting `MAX_QUEUED_FRAMES` or starving audio.

## UI-ADR-004: Stage-1 Rendering via BgraFrame and RenderImage

- **Status**: Pending Spike
- **Context**: [`src/ppu.rs`](../../src/ppu.rs) outputs `0x00RRGGBB` (`0x00` alpha), while GPUI's `RenderImage` expects BGRA and allocates a sprite-atlas entry per `ImageId`.
- **Options**:
  1. Stage 1 converts pixels centrally in `core_bridge` into `BgraFrame` (`0xFF` alpha) and displays via `RenderImage`; upgrade to `surface()` / `wgpu` interop only if measurements show a bottleneck or CRT shaders are needed.
  2. Build a custom DirectX 11 / `wgpu` texture pipeline via `gpui_interop` from day one.
- **Decision & Rationale**: Validate Option 1 first; switch directly to Option 2 if Spike-3 exposes upload overhead or atlas reclamation issues. Minimizes cross-platform complexity until real profiling justifies native GPU interop.
- **Trade-offs**: Option 1 performs one 256×240 (61,440-pixel) RGB→BGRA + alpha conversion and CPU→GPU upload per frame.
- **Verification**: Spike-3 measures per-frame conversion + paint time and 3,600-frame steady-state RAM / VRAM usage.

## UI-ADR-005: Defer In-Product AI UI and Prioritize Verification Loops

- **Status**: Proposed
- **Context**: Designing AI chat panels and external-endpoint permissions prematurely distracts from emulator fundamentals; per Lauren Tan's inverted pyramid, harness engineering and automated UI verification come before speculative in-product AI chrome.
- **Options**:
  1. Focus v1 on a verifiable UI architecture (type boundaries, token lints, screenshot checks, pacing metrics) with zero in-product AI UI.
  2. Reserve an AI sidebar, model settings page, and permission toggles in v1.
- **Decision & Rationale**: Chose Option 1. Keeps v1 tightly scoped on a working, tested emulator frontend instead of speculative UI complexity (rejecting Option 2).
- **Trade-offs**: No built-in natural-language debugger in v1; can be layered later on top of the read-only `Inspector` snapshot if ever warranted.
- **Verification**: UI surface stays focused on gameplay and hardware inspection with zero un-wired placeholder panels.

## UI-ADR-006: Portable Single-File Windows .exe First

- **Status**: Proposed
- **Context**: End users want to download and double-click to play without opening PowerShell to run `cargo run -- "rom.nes"`. Today's `src/main.rs` spawns a console window, has no file picker, and writes saves to relative `savestate.dat`.
- **Options**:
  1. Enable `windows_subsystem = "windows"` in release, embed `.ico` + DPI manifest via `build.rs`, support zero-arg launch + native file dialog / drag-and-drop + `%APPDATA%` (with portable mode) paths, and ship a single-file Portable `.exe` ZIP first; defer installers and `.nes` file associations to Phase 3.
  2. Build a WiX / MSIX / Inno Setup installer and registry file associations in Phase 1.
  3. Keep CLI startup wrapped in a `.bat` launcher.
- **Decision & Rationale**: Chose Option 1. Delivers an instant double-click experience with minimal packaging overhead; Option 2 adds premature installer/registry maintenance, while Option 3 still flashes a console window and handles paths poorly.
- **Trade-offs**: v1 does not auto-create Start Menu shortcuts or register `.nes` extensions (users can still drop `.nes` files onto the window or assign default-app manually).
- **Verification**: Spike-5 and [`gpui-architecture.md`](gpui-architecture.md#75-double-click-desktop-acceptance-checklist) pass from an empty folder, and `dumpbin /dependents` shows zero missing non-system DLLs.

---

## Pre-Implementation Spike Checklist (All Must Yield Measurements Before Phase 1)

| Spike | Question to Answer | Exit Criteria (Measurements or Screenshots Required) |
| --- | --- | --- |
| **Spike-1: `Send` & Audio Thread** | Can `NesConsole` and `AudioOut` (`rodio::OutputStream`) safely live on or move to the worker thread on Windows? | Confirm `NesConsole: Send`; determine whether `AudioOut` moves into or initializes inside the worker thread cleanly. |
| **Spike-2: Windows GPUI Baseline** | Does the chosen GPUI + `gpui-component` combo build cleanly on Windows 11 and coexist with DPI awareness and `timeBeginPeriod(1)`? | Open a real window rendering crisp 1:1 physical pixels (unblurred first scanline) and record exact crate source/version. |
| **Spike-3: 60.0988 Hz `RenderImage` Soak** | Does pushing `256×240` `BgraFrame`s at 60.0988 Hz cause GPUI Sprite Atlas RAM/VRAM leaks or high CPU usage? | Run 3,600 frames (60 s) with flat memory trend; record per-frame convert + render CPU time and achieved FPS. |
| **Spike-4: Automated Tests & Screenshots** | Can `#[gpui::test]` and offscreen/window screenshots run automatically inside `scripts/verify.ps1`? | Execute an Action-state test suite with zero manual clicks and output an inspectable/hashable rendered PNG. |
| **Spike-5: Console-Free Portable `.exe`** | With `windows_subsystem = "windows"` and embedded `.ico` / DPI manifest, does double-clicking the `.exe` from an empty folder work without a console window? | Launches cleanly from an empty folder with no console window, opens `.nes` via native picker, and shows zero missing non-system DLLs. |
