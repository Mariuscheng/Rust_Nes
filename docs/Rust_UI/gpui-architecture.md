# GPUI Template Architecture and Rust_Nes Integration Design

> Version: 0.2 Draft
>
> Date: 2026-12-08
>
> Status: Design proposal (pending Spike validation before finalizing; does not describe existing code)

## 1. Module Boundaries and Restrained Splitting

Following the abstraction budget in [`AGENTS.md`](../../AGENTS.md) §5 and compile-time feedback from the [2025 State of Rust Survey](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/), Phase 1 **avoids prematurely shattering the repo into 4–5 abstract crates** and never builds a second persistence layer competing with [`src/state.rs`](../../src/state.rs).

The target architecture keeps exactly two crisp responsibilities (mounted as either a workspace member crate or a feature-gated module; see UI-ADR-001 in [`adr-and-spikes.md`](adr-and-spikes.md)):

```text
core_bridge (zero GPUI dependencies)
├─ EmulatorCore / NesAdapter  // Wraps NesConsole (from_cartridge, step_frame, reset, save_state, etc.)
├─ CoreCommand / CoreEvent    // Bounded commands and structured events (errors, save/load results, pacing metrics)
├─ BgraFrame                  // Strongly typed 256×240 BGRA frame (alpha = 0xFF injected once)
└─ LatestFrameSlot            // Single-writer overwrite slot (never exposes a Mutex to UI views)

gpui_frontend (encapsulates GPUI and gpui-component)
├─ theme/tokens.rs            // Sole location allowed to define colors, font sizes, spacing, and radii
├─ keymap/actions.rs          // All semantic actions (actions!) and KeyContext focus rules
├─ views/
│   ├─ app_shell.rs           // Unified window shell, Command Palette, collapse controls
│   ├─ library_sidebar.rs     // ROM list, playback controls, save-state slots
│   ├─ viewport.rs            // Framebuffer presenter (RenderImage / canvas, ready for surface upgrade)
│   ├─ inspector_dock.rs      // Read-only CPU / PPU / Mapper diagnostics dock
│   └─ diagnostics_bar.rs     // Structured event log + p50/p99/audio queue metrics
└─ platform/                  // File dialogs, drag-and-drop, app data paths, Win32 GUI subsystem / DPI / timeBeginPeriod(1)
```

**Boundary rules**:
* `core_bridge` **must not** depend on any `gpui` types (`Entity`, `Context`, `Render`, `Window`); the core builds and tests cleanly in pure Rust / headless mode.
* UI persistence stores **frontend preferences only** (window geometry, ROM directories, key bindings, scale factor, theme choice). All NES game state belongs exclusively to [`NesConsole::save_state`](../../src/nes.rs) / `load_state` ([`src/state.rs`](../../src/state.rs) codec) and `save_battery()`.

## 2. Threading and the 60.0988 Hz Audio-Clock Model

[`docs/core/architecture.md`](../core/architecture.md) §2.6 and [`src/pacer.rs`](../../src/pacer.rs) establish two non-negotiable hardware facts:
1. Authentic NTSC NES runs at **60.0988 Hz** (`NES_FRAME_TIME = 16.639 ms`), relying on [`AudioOut::TARGET_QUEUED_FRAMES`](../../src/audio.rs) (target 3 buffers) to nudge frame intervals and absorb drift between nominal 44,100 Hz and real audio hardware.
2. Dragging a Windows window blocks inside the OS modal message loop, and a 60.0 Hz display VSync does not match 60.0988 Hz—**never run `NesConsole::step_frame()` on the GPUI UI/render thread or lock emulation to VSync.**

Accordingly, emulation and rendering split across two threads connected by a one-way overwrite slot:

```text
[GPUI Main / Render Thread]                  [Emulation + Audio Worker Thread]
  User input / Action                          Maintains 60.0988 Hz pacing (±40 µs nudge)
        │                                              │
        ├── bounded channel (CoreCommand) ────────────▶│ Handles input, Pause/Step/Reset/SaveState
        │                                              │ console.step_frame()
        │                                              │ audio_out.append(drain_audio_samples())
        │                                              │ Converts to BgraFrame -> writes LatestFrameSlot
        │◀── async wakeup / cx.notify() ───────────────┤
        │                                              │ (If UI falls behind, old frames overwrite; never blocks emulation)
  Reads latest Arc<BgraFrame> and paints
```

* **Shutdown & `.sav` contract**: when the window closes, the main thread sends `CoreCommand::Shutdown` and joins the worker until it exits its loop and runs `console.save_battery()`, matching [`src/window.rs`](../../src/window.rs)'s persistence guarantee.
* **Verify `Send` via Spike first**: [`NesConsole`](../../src/nes.rs) is a single-owner bus (ADR-003), while [`AudioOut`](../../src/audio.rs) owns `rodio::OutputStream`. Whether `AudioOut` can cross threads or must be constructed directly on the worker thread on Windows is verified in Spike-1 ([`adr-and-spikes.md`](adr-and-spikes.md)); if `OutputStream` is `!Send`, construct `AudioOut` directly inside the worker thread.

## 3. Pixel Format Boundary and GPUI Presentation Pipeline

### 3.1 Eliminating the `0x00RRGGBB` → BGRA Alpha Trap
`NES_PALETTE` in [`src/ppu.rs`](../../src/ppu.rs) uses `0x00RRGGBB` (top alpha byte is `0x00`), which [`src/ppu/frame.rs`](../../src/ppu/frame.rs) writes directly into `frame_buffer: Box<[u32]>` for `minifb`. GPUI's `RenderImage`, however, expects **BGRA** byte order (`0xAARRGGBB` on little-endian x86_64).

Passing raw `u32` pixels directly to GPUI without setting alpha renders a completely transparent / black screen. Conversion happens in **exactly one place**: `core_bridge::BgraFrame::from_nes_rgb32` (applying `| 0xFF00_0000` and producing an explicit `[u8; 256 * 240 * 4]` BGRA buffer). Views accept only `BgraFrame`, making raw palette misuse a compile error.

### 3.2 Presentation Path Evolution
1. **Stage 1 (PoC & MVP)**: render `BgraFrame` via GPUI `img()` or `canvas()` + `RenderImage` with nearest-neighbor integer scaling to validate colors, crispness, and 60.0988 Hz delivery. **Caution**: creating a fresh `RenderImage` every frame allocates a new `ImageId` in GPUI's sprite atlas; Spike-3 must soak-test 3,600 frames to confirm bounded memory / VRAM reclamation.
2. **Stage 2 (Performance or CRT Shaders)**: if `RenderImage` uploads become a bottleneck or scanline/CRT shaders are desired, swap the internals of `ViewportView` to GPUI native `surface()` / `wgpu` interop without changing outer layouts or `core_bridge`.

## 4. Input Routing, Actions, and Focus Isolation

* **Domain-level Actions**: declare every operation semantically via `gpui::actions!` (`TogglePlayPause`, `StepFrame`, `HardwareReset`, `QuickSaveState`, `QuickLoadState`, `ToggleInspector`, `OpenCommandPalette`). Centralize shortcut bindings in `keymap/` and forbid raw key-string checks inside `views/`.
* **Separating gameplay input from UI text entry**:
  * Use GPUI `KeyContext` to separate `EmulatorPlay` from `UiModalInput`.
  * While the Command Palette or a search field has focus, keystrokes never reach `Joypad` (typing a search query won't accidentally press `Z`/`X`/`Enter` in-game).
  * On window focus blur, automatically dispatch `ReleaseAllButtons` to the worker so characters never get stuck walking after Alt-Tab.

## 5. Inverted-Pyramid Constraint Matrix (Preventing Structural Rot)

Implementing the inverted pyramid from [`README.md`](README.md#31-harness-engineering-and-lauren-tans-inverted-pyramid-constraints), every architectural rule maps to a concrete check rather than memory:

| Constraint | Enforcement Mechanism | Failure Signal |
| --- | --- | --- |
| Zero GPUI deps in `core_bridge` | `Cargo.toml` dependency graph isolation | Importing `gpui::*` fails compilation |
| Views never touch raw `Vec<u32>` buffers | Only strongly typed `BgraFrame` is exposed | Compile-time type error |
| Views never hold mutable core state | Worker-exclusive ownership + `LatestFrameSlot` | No `&mut` reference reachable |
| Slow I/O never blocks UI thread | ROM scan/load and saves run on background tasks; emulation + audio run on worker | Smooth UI verified in soak run |
| No hardcoded colors, sizes, or raw key strings in views | `verify.ps1` UI policy scan flags raw hex colors, `px(`, and raw key strings in `views/`, requiring `ThemeTokens` and `actions!` | Policy gate failure |
| Zero `unwrap`/`expect`/`#[allow]` repo-wide | Inherit [`Cargo.toml`](../../Cargo.toml) `[lints]` and [`scripts/verify.ps1`](../../scripts/verify.ps1) (extend scan roots if workspace crates are added) | Clippy / policy failure |
| Contrast, Action state, and accessibility (AccessKit) | Unit tests compute `ThemeTokens` WCAG contrast; `#[gpui::test]` checks status labels, focus order, and `Action` dispatch | `cargo test` failure |
| Accurate colors and unclipped layout | Headless / offscreen screenshot artifacts + hash checks | Visual verification failure |

## 6. Incremental MVP Roadmap (Real Frames First, No Fake Geometry)

Skip throwaway fake-geometry mockups—connect every milestone to real emulator output:

* **Phase 0 (Pre-Implementation Spikes)**: complete all 5 Spikes in [`adr-and-spikes.md`](adr-and-spikes.md) to collect real measurements on `RenderImage` frame rate, sprite-atlas memory, and console-free `.exe` launch before approving new crates.
* **Phase 1 (Single-Window Real-Frame MVP & Portable `.exe`)**: build `AppShell`, `ViewportView` (integer-scaled `256×240`), minimal control strip (Load ROM / Play-Pause / Step / Reset / Quick Save-Load), and bottom status bar wired directly to `NesConsole` (plus a 60.0988 Hz moving-checkerboard `TestPatternSource` strictly for ROM-free CI visual/pacing tests), producing a double-click single-file Portable `.exe`.
* **Phase 2 (Modern Workspace & Inspector Dock)**: evaluate `gpui-component` for Command Palette, ROM Library (Mapper / Battery / state thumbnails), drag-and-drop loading, and a collapsible CPU/PPU/OAM Inspector Dock.
* **Phase 3 (Shaders, Installer & Cross-Platform)**: evaluate CRT / pixel-grid shaders (`surface()` / `wgpu` interop), Windows installer (with `.nes` file association), and macOS / Linux CI builds.

## 7. Windows Desktop .exe Packaging and Zero-CLI Launch

Today's [`src/main.rs`](../../src/main.rs) is CLI-oriented (with no arguments it tries to open `rom.nes` in the current directory, prints errors to `stderr` on failure, and writes quick saves to relative `"savestate.dat"`). To deliver a **double-click `.exe` with zero terminal commands**, the desktop frontend adds five capabilities:

### 7.1 Hide the Console Window (GUI Subsystem)
* Add to the top of the desktop frontend binary's `main.rs`:
  ```rust
  #![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
  ```
  Debug builds keep the console for diagnostics; release builds launch cleanly without popping up a black terminal window.
* **Route errors to the UI**: `stderr` is invisible under the GUI subsystem. Convert all ROM load errors (corrupt header, unsupported mapper) and save failures into `CoreEvent::Error` banners/log entries; if even window or audio initialization fails, write a crash log file and show a native error dialog instead of exiting silently.

### 7.2 Zero-CLI Launch and Three ROM Entry Points
1. **Zero-Arg Launch**: double-clicking the `.exe` with no arguments opens the main window with a welcome screen / ROM library—**never** aborting because `rom.nes` is missing.
2. **Native File Picker**: clicking "Open ROM" or pressing `Ctrl+O` opens the Windows native file dialog (`*.nes` filter) via `platform/`, preferring GPUI's built-in file prompt API.
3. **Drag-and-Drop and File Association**: allow dropping `.nes` files directly onto the window while keeping `args[1]` path handling so dropping a `.nes` onto the `.exe` icon or setting a Windows default-app association boots the ROM immediately (preserving `--headless` for automated tests).

### 7.3 Deterministic Data & Save Paths (No CWD Dependency)
When launched via shortcut, drag-and-drop, or file association, the current working directory (CWD) is unpredictable—never write to relative `"savestate.dat"`:
* **Battery saves (`.sav`)**: preserve [`Cartridge`](../../src/cartridge.rs)'s existing contract—sidecar `<rom>.sav` next to the ROM file for full compatibility with core tests and existing saves.
* **Save states, frontend prefs, and error logs**: store under `%APPDATA%\Rust_Nes\` (switching to `<exe_dir>\data\` when `<exe_dir>\portable.txt` is present for USB/portable installs), keying save slots by ROM name/hash so games never overwrite one another.

### 7.4 `.exe` Resource Embedding and Distribution
* **Windows resources & manifest**: use the frontend crate's `build.rs` to embed an `.ico` app icon, version metadata, and a Per-Monitor V2 DPI Awareness manifest (complementing runtime calls so HiDPI displays stay razor sharp).
* **Standalone Portable `.exe`**:
  * Build with `cargo build --release` and verify it links only built-in Windows system DLLs (`d3d11.dll`, `dxgi.dll`, `winmm.dll`, etc.) with no extra runtime installation required.
  * If target machines might lack the Visual C++ Redistributable (`vcruntime140.dll`), evaluate static CRT linking (`-C target-feature=+crt-static`) and test on a clean machine.
* **Installer (Phase 3 optional)**: ship a ready-to-run Portable ZIP first (single `.exe`); optionally add `cargo-packager` / WiX / Inno Setup later for Start Menu shortcuts and `.nes` file associations.

### 7.5 Double-Click Desktop Acceptance Checklist
Before shipping, copy the release `.exe` into an **empty folder outside the repo** (e.g., a temporary Desktop folder) and double-click it:
1. No black console window flashes; launches cleanly into the main window with zero arguments.
2. Loading a `.nes` via both "Open ROM" and drag-and-drop produces video and audio smoothly.
3. Quick save/load and closing the app write `.sav` and save slots to the expected paths, leaving zero stray files inside the empty folder.
4. Inspect `dumpbin /dependents` to confirm zero missing non-system developer DLLs.

## References

[1]: https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md "GPUI Official GitHub README"
[2]: https://gpui.rs/examples/ "GPUI Official Examples & Concepts"
[3]: https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results/ "2025 State of Rust Survey Results"
