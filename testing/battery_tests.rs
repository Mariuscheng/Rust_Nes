//! Battery-save round-trip tests.

use crate::cartridge::Cartridge;
use crate::nes::NesConsole;
use std::fs;
use std::path::PathBuf;

/// Minimal MMC1 ROM: 32 KiB PRG, CHR RAM, battery bit set in the header.
fn mmc1_battery_rom() -> Vec<u8> {
    let mut rom = vec![0u8; 16];
    rom[0..4].copy_from_slice(b"NES\x1A");
    rom[4] = 2; // 32 KiB PRG
    rom[5] = 0; // CHR RAM
    rom[6] = 0x12; // mapper 1 (low nibble in flags6 bits 4-7) + battery (bit 1)
    rom[7] = 0x00;
    rom.extend(std::iter::repeat_n(0xEAu8, 32 * 1024));
    rom
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rust_nes_{name}_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn battery_save_round_trips() {
    let dir = temp_dir("battery");
    let rom_path = dir.join("game.nes");
    let sav_path = dir.join("game.sav");
    fs::write(&rom_path, mmc1_battery_rom()).unwrap();
    fs::write(&sav_path, [0xA5u8; 8192]).unwrap();

    // Boot: `<rom>.sav` is copied into the mapper's PRG RAM.
    let mut cart = Cartridge::from_file(rom_path.to_str().unwrap()).unwrap();
    assert_eq!(cart.battery_path(), Some(sav_path.as_path()));
    assert!(
        cart.mapper
            .battery_ram()
            .expect("battery mapper must expose PRG RAM")
            .iter()
            .all(|&b| b == 0xA5)
    );

    // Change RAM, then let the platform layer persist it on exit.
    cart.mapper.battery_ram_mut().unwrap().fill(0x5A);
    let console = NesConsole::from_cartridge(cart);
    console.save_battery().unwrap();

    assert_eq!(fs::read(&sav_path).unwrap(), vec![0x5A; 8192]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rom_without_battery_has_no_save_path() {
    let dir = temp_dir("no_battery");
    let rom_path = dir.join("game.nes");
    let mut rom = mmc1_battery_rom();
    rom[6] = 0x10; // same mapper, battery bit clear
    fs::write(&rom_path, rom).unwrap();

    let cart = Cartridge::from_file(rom_path.to_str().unwrap()).unwrap();
    assert!(cart.battery_path().is_none());
    assert!(cart.mapper.battery_ram().is_none());

    let _ = fs::remove_dir_all(&dir);
}

/// Minimal NROM ROM: 16 KiB PRG (mirrored), CHR RAM, battery bit set.
fn nrom_battery_rom() -> Vec<u8> {
    let mut rom = vec![0u8; 16];
    rom[0..4].copy_from_slice(b"NES\x1A");
    rom[4] = 1; // 16 KiB PRG
    rom[5] = 0; // CHR RAM
    rom[6] = 0x02; // mapper 0 + battery
    rom[7] = 0x00;
    rom.extend(std::iter::repeat_n(0xEAu8, 16 * 1024));
    rom
}

#[test]
fn nrom_battery_save_round_trips() {
    let dir = temp_dir("nrom_battery");
    let rom_path = dir.join("nrom.nes");
    let sav_path = dir.join("nrom.sav");
    fs::write(&rom_path, nrom_battery_rom()).unwrap();
    fs::write(&sav_path, [0x3Cu8; 8192]).unwrap();

    // The save lands in NROM's $6000-$7FFF PRG RAM.
    let mut cart = Cartridge::from_file(rom_path.to_str().unwrap()).unwrap();
    assert_eq!(cart.battery_path(), Some(sav_path.as_path()));
    assert_eq!(cart.mapper.read_prg(0x6000), 0x3C);
    assert!(
        cart.mapper
            .battery_ram()
            .expect("battery NROM must expose PRG RAM")
            .iter()
            .all(|&b| b == 0x3C)
    );

    // CPU writes and platform writes both go through the same PRG RAM.
    cart.mapper.write_prg(0x6000, 0x99);
    assert_eq!(cart.mapper.read_prg(0x6000), 0x99);
    cart.mapper.battery_ram_mut().unwrap().fill(0x77);

    let console = NesConsole::from_cartridge(cart);
    console.save_battery().unwrap();
    assert_eq!(fs::read(&sav_path).unwrap(), vec![0x77; 8192]);

    let _ = fs::remove_dir_all(&dir);
}
