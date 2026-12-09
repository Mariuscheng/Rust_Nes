//! Hardware reset (`NesConsole::reset`) tests.

use super::NesConsole;
use crate::bus::BusInterface;
use crate::cartridge::Cartridge;
use std::fs;

/// 16 KiB NROM image whose program sets up registers, bumps `$0010` and spins.
///
/// The power-on and reset vectors both point at `$C000`, so the counter in work
/// RAM is the proof that the reset handler ran a second time.
fn counter_rom() -> Vec<u8> {
    let mut prg = vec![0xEAu8; 0x4000];
    let code: &[u8] = &[
        0x78, // SEI
        0xD8, // CLD
        0xA2, 0xFF, // LDX #$FF
        0x9A, // TXS            -> S = $FF
        0xA9, 0x34, // LDA #$34
        0xA2, 0x56, // LDX #$56
        0xA0, 0x78, // LDY #$78
        0xE6, 0x10, // INC $10
        0x4C, 0x0D, 0xC0, // JMP $C00D
    ];
    prg[..code.len()].copy_from_slice(code);
    // NMI, reset and IRQ vectors all point at the program.
    prg[0x3FFA..0x4000].copy_from_slice(&[0x00, 0xC0, 0x00, 0xC0, 0x00, 0xC0]);

    let mut rom = vec![0u8; 16];
    rom[0..4].copy_from_slice(b"NES\x1A");
    rom[4] = 1; // 16 KiB PRG (mirrored at $C000)
    rom[5] = 0; // CHR RAM
    rom[6] = 0x00; // mapper 0, no battery
    rom[7] = 0x00;
    rom.extend_from_slice(&prg);
    rom
}

#[test]
fn reset_preserves_ram_and_reruns_the_reset_vector() {
    let dir = std::env::temp_dir().join(format!("rust_nes_reset_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("counter.nes");
    fs::write(&path, counter_rom()).unwrap();

    let cart = Cartridge::from_file(path.to_str().unwrap()).unwrap();
    let mut console = NesConsole::from_cartridge(cart);

    for _ in 0..3 {
        console.step_frame();
    }
    assert_eq!(
        console.bus.ram_data()[0x0010],
        1,
        "the program must run at power-on"
    );
    assert_eq!(console.cpu.sp, 0xFF, "the program set S to $FF");
    assert_eq!(
        (console.cpu.a, console.cpu.x, console.cpu.y),
        (0x34, 0x56, 0x78)
    );

    // Leave recognisable video memory and register state behind.
    console.bus.ppu.vram[0x0100] = 0xAB;
    console.bus.ppu.palette[3] = 0x21;
    console.bus.ppu.oam[7] = 0x77;
    BusInterface::write(&mut console.bus, 0x2000, 0x90); // NMI on, 8x16 sprites
    BusInterface::write(&mut console.bus, 0x2001, 0x1E);
    BusInterface::write(&mut console.bus, 0x2005, 0x40);
    BusInterface::write(&mut console.bus, 0x2006, 0x20);
    BusInterface::write(&mut console.bus, 0x4015, 0x0F);
    assert!(console.bus.ppu.ctrl.nmi_output);

    console.reset();

    // CPU: the reset sequence decremented S by three, kept A/X/Y and set I.
    assert_eq!(console.cpu.sp, 0xFC, "reset must decrement S three times");
    assert_eq!(
        (console.cpu.a, console.cpu.x, console.cpu.y),
        (0x34, 0x56, 0x78),
        "reset must not touch the data registers"
    );
    assert_ne!(console.cpu.p & 0x04, 0, "reset must set the I flag");

    // Work RAM survives.
    assert_eq!(console.bus.ram_data()[0x0010], 1);

    // PPU registers are back to their power-on values...
    assert!(!console.bus.ppu.ctrl.nmi_output);
    assert_eq!(console.bus.ppu.mask, 0);
    assert_eq!(
        (
            console.bus.ppu.v,
            console.bus.ppu.t,
            console.bus.ppu.x,
            console.bus.ppu.w
        ),
        (0, 0, 0, false)
    );
    // ...but video memory is untouched.
    assert_eq!(console.bus.ppu.vram[0x0100], 0xAB);
    assert_eq!(console.bus.ppu.palette[3], 0x21);
    assert_eq!(console.bus.ppu.oam[7], 0x77);

    // $4015 reads as zero: every APU channel was disabled by the reset.
    assert_eq!(BusInterface::read(&mut console.bus, 0x4015) & 0x1F, 0x00);

    // The reset vector runs again, so the same program bumps $0010 again.
    for _ in 0..3 {
        console.step_frame();
    }
    assert_eq!(
        console.bus.ram_data()[0x0010],
        2,
        "the reset handler must run after a reset"
    );

    let _ = fs::remove_dir_all(&dir);
}
