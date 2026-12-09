//! Sprite pattern-bank and OAM-evaluation tests.

use super::sprite_pattern_bank;
use crate::ppu::PPU;
use crate::rom::Mirroring;

#[test]
fn eight_by_eight_sprites_follow_ppuctrl() {
    // PPUCTRL bit 3 picks the table for every sprite.
    assert_eq!(sprite_pattern_bank(8, 0x00, 0x0000), 0x0000);
    assert_eq!(sprite_pattern_bank(8, 0x00, 0x1000), 0x1000);
    assert_eq!(sprite_pattern_bank(8, 0xFE, 0x0000), 0x0000);
    assert_eq!(sprite_pattern_bank(8, 0xFF, 0x1000), 0x1000);
}

#[test]
fn eight_by_sixteen_sprites_ignore_ppuctrl() {
    // Hardware ignores PPUCTRL bit 3 here: the tile index's low bit selects
    // the bank, so one sprite may span both 4 KiB tables.
    assert_eq!(sprite_pattern_bank(16, 0x00, 0x1000), 0x0000);
    assert_eq!(sprite_pattern_bank(16, 0x01, 0x0000), 0x1000);
    assert_eq!(sprite_pattern_bank(16, 0x02, 0x1000), 0x0000);
    assert_eq!(sprite_pattern_bank(16, 0x03, 0x0000), 0x1000);
    assert_eq!(sprite_pattern_bank(16, 0xFE, 0x1000), 0x0000);
    assert_eq!(sprite_pattern_bank(16, 0xFF, 0x0000), 0x1000);
}

/// Runs one rendered line and returns the dot at which the sprite overflow flag
/// was first set, if any.
fn overflow_dot_on_line(ppu: &mut PPU, scanline: u16) -> Option<u16> {
    ppu.scanline = scanline;
    ppu.cycle = 0;
    for dot in 0..341 {
        ppu.tick(1);
        if ppu.status.sprite_overflow {
            return Some(dot);
        }
    }
    None
}

fn ppu_with_sprites() -> PPU {
    let mut ppu = PPU::new(Mirroring::HORIZONTAL);
    ppu.mask = 0x18; // show background and sprites
    ppu.oam = [0xF8; 256];
    ppu
}

#[test]
fn overflow_latches_on_the_ninth_in_range_sprite() {
    // blargg `3.Timing` cases 4/5: nine sprites sitting on scanline 1 make the
    // flag appear at dot 129 of line 0, the read of the ninth sprite's Y byte.
    let mut ppu = ppu_with_sprites();
    for i in 0..9 {
        ppu.oam[i * 4] = 0; // Y = 0 -> covers scanline 1
    }
    assert_eq!(overflow_dot_on_line(&mut ppu, 0), Some(129));
}

#[test]
fn overflow_uses_the_buggy_byte_scan() {
    // blargg `4.Obscure` test 2: eight sprites on the line, the ninth off
    // screen, and the *second* byte of the tenth holding an in-range Y. The
    // phase is not reset, so that byte is compared as a Y coordinate.
    let mut ppu = ppu_with_sprites();
    for i in 0..8 {
        ppu.oam[i * 4] = 128;
    }
    ppu.oam[37] = 128; // sprite 9, tile byte
    assert_eq!(overflow_dot_on_line(&mut ppu, 128), Some(131));
}

#[test]
fn overflow_scan_stops_at_the_last_sprite() {
    // blargg `2.Details` test 9: 64 sprites, one per scanline step, so no line
    // ever holds nine and the evaluator must not wrap around past sprite 63.
    let mut ppu = ppu_with_sprites();
    for i in 0..64 {
        ppu.oam[i * 4] = i as u8;
    }
    for line in [8u16, 20, 40, 63] {
        assert_eq!(overflow_dot_on_line(&mut ppu, line), None, "line {line}");
        ppu.status.sprite_overflow = false;
    }
}

#[test]
fn overflow_scan_reaches_the_tail_of_oam() {
    // blargg `3.Timing` cases 11/12: the ninth candidate is the X byte of
    // sprite 63, which the buggy scan only reaches after walking the rest of
    // OAM two dots at a time.
    let mut ppu = ppu_with_sprites();
    for i in 0..8 {
        ppu.oam[i * 4] = 0;
    }
    ppu.oam[255] = 0; // sprite 63, X byte
    assert_eq!(overflow_dot_on_line(&mut ppu, 0), Some(239));
}
