//! PPU pattern-memory tests.

use super::*;

/// Pattern memory is read-only on CHR-ROM cartridges: a `$2007` write into
/// `$0000-$1FFF` must be ignored instead of corrupting the tile data.
///
/// Regression: 1942 clears sprite tiles `$00`/`$01` this way (a write the
/// hardware drops), which used to blank its HUD digits — "1UP 000000" lost
/// the "1" and all six zeros.
#[test]
fn chr_rom_ignores_pattern_writes() {
    let mut ppu = PPU::new(Mirroring::HORIZONTAL);
    ppu.chr_ram[0] = 0x5A;
    ppu.chr_ram[0x1000] = 0x3C;

    ppu.chr_is_ram = false;
    ppu.internal_write(0x0000, 0x00);
    ppu.internal_write(0x1000, 0x00);
    assert_eq!(ppu.chr_ram[0], 0x5A, "CHR-ROM must ignore $0000 writes");
    assert_eq!(
        ppu.chr_ram[0x1000], 0x3C,
        "CHR-ROM must ignore $1000 writes"
    );

    ppu.chr_is_ram = true;
    ppu.internal_write(0x0000, 0x11);
    assert_eq!(ppu.chr_ram[0], 0x11, "CHR RAM must accept $0000 writes");
}

/// Reset clears the PPU's registers and latches but not its memories.
///
/// This is the property a warm boot depends on: a game that resets can find
/// its nametables, palettes, OAM and CHR-RAM contents still in place (blargg
/// `cpu_reset/ram_after_reset` covers work RAM; the PPU side is the same idea).
#[test]
fn reset_clears_registers_but_preserves_video_memory() {
    let mut ppu = PPU::new(Mirroring::VERTICAL);
    ppu.v = 0x2A55;
    ppu.t = 0x1F00;
    ppu.x = 6;
    ppu.w = true;
    ppu.ctrl.update(0x90); // NMI on, 8x16 sprites, BG at $1000
    ppu.mask = 0x1E;
    ppu.status.vblank = true;
    ppu.status.sprite_zero_hit = true;
    ppu.status.sprite_overflow = true;
    ppu.oam_addr = 0x40;
    ppu.nmi_interrupt = true;
    ppu.nmi_rise = true;
    ppu.vram[0x123] = 0xAB;
    ppu.palette[5] = 0x21;
    ppu.oam[7] = 0x77;
    ppu.chr_ram[9] = 0x5A;

    ppu.reset();

    assert_eq!((ppu.v, ppu.t, ppu.x), (0, 0, 0));
    assert!(!ppu.w);
    assert!(!ppu.ctrl.nmi_output);
    assert!(!ppu.ctrl.sprite_size);
    assert_eq!(ppu.ctrl.background_pattern_addr, 0x0000);
    assert_eq!(ppu.mask, 0);
    assert!(!ppu.status.vblank);
    assert!(!ppu.status.sprite_zero_hit);
    assert!(!ppu.status.sprite_overflow);
    assert_eq!(ppu.oam_addr, 0);
    assert!(!ppu.nmi_interrupt);
    assert!(!ppu.nmi_rise);

    // Memories and the cartridge's mirroring survive.
    assert_eq!(ppu.vram[0x123], 0xAB);
    assert_eq!(ppu.palette[5], 0x21);
    assert_eq!(ppu.oam[7], 0x77);
    assert_eq!(ppu.chr_ram[9], 0x5A);
    assert_eq!(ppu.mirroring, Mirroring::VERTICAL);
}
