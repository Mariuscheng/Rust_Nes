//! ROM header and mapper-selection errors.
//!
//! Only the public API is used: `Cartridge::from_file` is the boundary that
//! turns an untrusted `.nes` file into either a cartridge or a load error.

use crate::cartridge::Cartridge;
use std::fs;
use std::path::PathBuf;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rust_nes_{name}_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// iNES 1.0 header for `mapper_id`: 16 KiB PRG, CHR RAM.
fn rom_with_mapper(mapper_id: u8) -> Vec<u8> {
    let mut rom = vec![0u8; 16];
    rom[0..4].copy_from_slice(b"NES\x1A");
    rom[4] = 1; // 16 KiB PRG
    rom[5] = 0; // CHR RAM
    rom[6] = (mapper_id & 0x0F) << 4;
    rom[7] = mapper_id & 0xF0;
    rom.extend(std::iter::repeat_n(0xEAu8, 16 * 1024));
    rom
}

#[test]
fn unsupported_mapper_is_a_load_error_not_a_panic() {
    let dir = temp_dir("unsupported_mapper");
    let rom_path = dir.join("unsupported.nes");
    fs::write(&rom_path, rom_with_mapper(66)).unwrap();

    let err = Cartridge::from_file(rom_path.to_str().unwrap())
        .err()
        .expect("an unsupported mapper must return Err, not abort the process");
    assert!(
        err.contains("66"),
        "the error should name the mapper id: {err}"
    );
    assert!(
        err.contains("unsupported mapper"),
        "unexpected error text: {err}"
    );

    let _ = fs::remove_dir_all(&dir);
}
