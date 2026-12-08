//! Rust_Nes — a single-threaded NES emulator.
//!
//! This file is the binary entry point: it declares the crate modules, parses
//! CLI arguments, loads the [`Cartridge`](cartridge::Cartridge), and dispatches
//! to either headless execution or [`window::run`]. Everything below `nes.rs`
//! is platform-independent and only talks through the bus.

#![expect(
    clippy::upper_case_acronyms,
    reason = "CPU/PPU/APU/OAM/CHR/PRG and the 6502 mnemonics are the NESdev vocabulary; CamelCase would break the match with the references"
)]

mod apu;
mod audio;
mod bus;
mod cartridge;
mod constants;
mod cpu;
mod joypad;
mod nes;
mod pacer;
mod ppu;
mod ram;
mod rom;
mod state;
mod window;

#[cfg(test)]
#[path = "../testing/mod.rs"]
mod tests;

use cartridge::Cartridge;
use nes::NesConsole;
use std::time::Instant;

/// Report a startup failure on stderr and exit non-zero.
///
/// A bad path, an unsupported mapper or a missing window are user-facing
/// errors, not internal invariant violations: they should read like an error
/// message, not like a panic.
fn fail(message: std::fmt::Arguments<'_>) -> ! {
    eprintln!("error: {message}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rom_path = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .cloned()
        .unwrap_or_else(|| "rom.nes".to_string());

    let headless_frames = std::env::var("HEADLESS_FRAMES")
        .ok()
        .and_then(|v| v.parse::<u64>().ok());
    let headless = headless_frames.is_some() || args.iter().any(|a| a == "--headless");

    let cart = match Cartridge::from_file(&rom_path) {
        Ok(cart) => cart,
        Err(err) => fail(format_args!("failed to load ROM '{rom_path}': {err}")),
    };

    let mut console = NesConsole::from_cartridge(cart);

    if headless {
        run_headless(&mut console, headless_frames.unwrap_or(3000));
    } else if let Err(err) = window::run(&mut console) {
        fail(format_args!("{err}"));
    }
}

fn run_headless(console: &mut NesConsole, max_frames: u64) {
    let start = Instant::now();
    for _ in 0..max_frames {
        console.step_frame();
    }
    let total = start.elapsed();
    if let Err(err) = console.save_battery() {
        eprintln!("warning: {err}");
    }
    println!(
        "Ran {} frames in {:.2?} ({:.1} fps)",
        max_frames,
        total,
        max_frames as f64 / total.as_secs_f64(),
    );
}
