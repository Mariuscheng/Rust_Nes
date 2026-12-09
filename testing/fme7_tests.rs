//! FME-7 CHR bank-dirty tracking tests.

use super::*;

fn mapper() -> Fme7 {
    Fme7::new(vec![0u8; 0x8000], vec![0u8; 16 * 1024], false, false)
}

#[test]
fn chr_dirty_marks_only_the_bank_a_write_touches() {
    let mut m = mapper();
    assert_eq!(
        m.take_chr_dirty_blocks(),
        0xFF,
        "boot refresh must copy all of CHR"
    );

    // Command 3 selects CHR 1 KiB block 3 — and nothing else.
    m.write_prg(0x8000, 3);
    assert_eq!(m.take_chr_dirty_blocks(), 0, "latch alone moves no banks");
    m.write_prg(0xA000, 9);
    assert_eq!(m.take_chr_dirty_blocks(), 1 << 3);

    // IRQ latch / control commands leave the pattern table alone.
    m.write_prg(0x8000, 9);
    m.write_prg(0xA000, 0x20);
    m.write_prg(0x8000, 0x0B);
    m.write_prg(0xA000, 0x01);
    assert_eq!(m.take_chr_dirty_blocks(), 0);
}
