//! Desktop window frontend (`minifb`), keyboard input and Windows platform setup.
//!
//! Owns the interactive loop, integer nearest-neighbor scaling, audio output
//! handoff, hotkey edge detection and periodic battery-RAM autosave.

use crate::audio::AudioOut;
use crate::constants::DEFAULT_SAMPLE_RATE;
use crate::joypad::Button;
use crate::nes::NesConsole;
use crate::pacer::FramePacer;
use minifb::{Key, Window, WindowOptions};
use std::time::{Duration, Instant};

const NES_WIDTH: usize = 256;
const NES_HEIGHT: usize = 240;
/// Integer nearest-neighbor scale factor. Creating the window at the exact
/// scaled pixel size prevents OS/GDI resampling from smearing the top scanline.
const SCALE: usize = 2;
const WIN_W: usize = NES_WIDTH * SCALE;
const WIN_H: usize = NES_HEIGHT * SCALE;
/// Autosave interval for battery-backed cartridge RAM.
const BATTERY_AUTOSAVE_INTERVAL: Duration = Duration::from_secs(30);
const DEFAULT_SAVESTATE_PATH: &str = "savestate.dat";

/// Rising-edge detector for front-panel hotkeys so holding a key triggers once.
#[derive(Default)]
struct EdgeKey {
    held: bool,
}

impl EdgeKey {
    fn trigger(&mut self, down: bool) -> bool {
        let fired = down && !self.held;
        self.held = down;
        fired
    }
}

/// Open the desktop window and run the emulator until closed or Escape is pressed.
pub fn run(console: &mut NesConsole) -> Result<(), String> {
    #[cfg(windows)]
    {
        enable_dpi_awareness();
        raise_timer_resolution();
    }

    let mut frame_buf = vec![0u32; NES_WIDTH * NES_HEIGHT];
    let mut scaled = vec![0u32; WIN_W * WIN_H];

    let mut window = Window::new(
        "NES Emulator - Rust_Nes",
        WIN_W,
        WIN_H,
        WindowOptions::default(),
    )
    .map_err(|err| format!("cannot open a window: {err}"))?;

    let audio_out = AudioOut::new(DEFAULT_SAMPLE_RATE);
    let mut pacer = FramePacer::new();
    let mut last_battery_save = Instant::now();
    let mut save_key = EdgeKey::default();
    let mut load_key = EdgeKey::default();
    let mut reset_key = EdgeKey::default();

    while window.is_open() && !window.is_key_down(Key::Escape) {
        poll_input(console, &window);

        console.step_frame();

        let samples = console.drain_audio_samples();
        audio_out.append(samples);

        console.read_frame_buffer(&mut frame_buf);
        upscale_nearest(&frame_buf, &mut scaled);
        if window.update_with_buffer(&scaled, WIN_W, WIN_H).is_err() {
            break;
        }

        if save_key.trigger(window.is_key_down(Key::F5))
            && let Err(err) = console.save_state(DEFAULT_SAVESTATE_PATH)
        {
            eprintln!("warning: {err}");
        }
        if load_key.trigger(window.is_key_down(Key::F7))
            && let Err(err) = console.load_state(DEFAULT_SAVESTATE_PATH)
        {
            eprintln!("warning: {err}");
        }
        if reset_key.trigger(window.is_key_down(Key::F2)) {
            console.reset();
        }

        if last_battery_save.elapsed() >= BATTERY_AUTOSAVE_INTERVAL {
            if let Err(err) = console.save_battery() {
                eprintln!("warning: {err}");
            }
            last_battery_save = Instant::now();
        }

        pacer.pace(audio_out.queued_frames(), AudioOut::TARGET_QUEUED_FRAMES);
    }

    if let Err(err) = console.save_battery() {
        eprintln!("warning: {err}");
    }
    Ok(())
}

/// Nearest-neighbor 2× upscale from 256×240 into the window buffer.
fn upscale_nearest(src: &[u32], dst: &mut [u32]) {
    for y in 0..WIN_H {
        let src_row = &src[(y / SCALE) * NES_WIDTH..(y / SCALE) * NES_WIDTH + NES_WIDTH];
        let dst_row = &mut dst[y * WIN_W..(y + 1) * WIN_W];
        for (x, px) in dst_row.iter_mut().enumerate() {
            *px = src_row[x / SCALE];
        }
    }
}

fn poll_input(console: &mut NesConsole, window: &Window) {
    console.set_button(Button::A, window.is_key_down(Key::Z));
    console.set_button(Button::B, window.is_key_down(Key::X));
    console.set_button(Button::Start, window.is_key_down(Key::Enter));
    console.set_button(Button::Select, window.is_key_down(Key::RightShift));
    console.set_button(Button::Up, window.is_key_down(Key::Up));
    console.set_button(Button::Down, window.is_key_down(Key::Down));
    console.set_button(Button::Left, window.is_key_down(Key::Left));
    console.set_button(Button::Right, window.is_key_down(Key::Right));
}

/// Ask the Windows timer for 1 ms resolution.
///
/// Without it `Sleep` is quantized to the ~15.6 ms system tick, which is longer
/// than one NES frame. The audio stack normally requests this too, but the
/// frame pacer should not depend on that.
#[cfg(windows)]
fn raise_timer_resolution() {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn timeBeginPeriod(period: u32) -> u32;
    }
    // SAFETY: `timeBeginPeriod` is a plain Win32 call with no pointer arguments
    // and no preconditions beyond a valid period; it is safe from any thread and
    // the returned status is discarded.
    unsafe {
        let _ = timeBeginPeriod(1);
    }
}

/// Opt into per-monitor DPI awareness so the window is blitted 1:1 instead of
/// being stretched by the OS (the stretch is what produced a pale first line).
#[cfg(windows)]
fn enable_dpi_awareness() {
    const PER_MONITOR_AWARE_V2: isize = -4;
    unsafe extern "system" {
        fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    }
    // SAFETY: the function only reads an integer context value and returns a
    // status code; a failure (older Windows) leaves DPI awareness unchanged,
    // which the rest of the code already tolerates.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2);
    }
}
