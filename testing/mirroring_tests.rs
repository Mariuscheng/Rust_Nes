//! Mirroring tests: MMC1 exposes its control-register mirroring, the PPU maps
//! all four nametable modes, and the bus keeps `ppu.mirroring` in sync after
//! mapper register writes.

use crate::apu::APU;
use crate::bus::{BusInterface, MainBus};
use crate::joypad::Joypad;
use crate::ppu::PPU;
use crate::ram::Ram;
use crate::rom::Mirroring;
use crate::rom::mapper::Mapper;
use crate::rom::mappers::{Mapper1, MapperVariant};

/// MMC1 serial write: five bits, LSB first, to $8000 (control register).
fn write_mmc1_control(mapper: &mut Mapper1, value: u8) {
    for bit in 0..5 {
        mapper.write_prg(0x8000, (value >> bit) & 1);
    }
}

fn mmc1() -> Mapper1 {
    Mapper1::new(
        vec![0u8; 32 * 1024],
        Vec::new(),
        Mirroring::HORIZONTAL,
        false,
    )
}

fn bus_with(mapper: MapperVariant) -> MainBus {
    MainBus::new(
        mapper,
        Ram::new(),
        PPU::new(Mirroring::HORIZONTAL),
        Joypad::new(),
        Joypad::new(),
        APU::new(44_100),
    )
}

#[test]
fn mmc1_control_bits_select_mirroring() {
    let mut mapper = mmc1();
    assert_eq!(mapper.mirroring(), Some(Mirroring::HORIZONTAL));

    for (value, expected) in [
        (0x0E, Mirroring::VERTICAL),
        (0x0F, Mirroring::HORIZONTAL),
        (0x0C, Mirroring::OneScreenLower),
        (0x0D, Mirroring::OneScreenUpper),
    ] {
        write_mmc1_control(&mut mapper, value);
        assert_eq!(mapper.mirroring(), Some(expected), "control {value:#04X}");
    }
}

#[test]
fn control_write_updates_the_ppu_through_the_bus() {
    let mut bus = bus_with(MapperVariant::Mapper1(mmc1()));
    assert_eq!(bus.ppu.mirroring, Mirroring::HORIZONTAL);

    // The same five writes Mega Man 2 uses when it switches to vertical
    // mirroring for its menu/password screens.
    for bit in 0..5 {
        BusInterface::write(&mut bus, 0x8000, (0x0E >> bit) & 1);
    }
    assert_eq!(bus.ppu.mirroring, Mirroring::VERTICAL);
}

#[test]
fn ppu_maps_every_nametable_mode() {
    let mut ppu = PPU::new(Mirroring::HORIZONTAL);
    let map = |ppu: &PPU, addr: u16| ppu.mirror_nametable_addr(addr);

    // Horizontal: NT0/NT1 share a page, NT2/NT3 share the other.
    assert_eq!(map(&ppu, 0x2000), map(&ppu, 0x2400));
    assert_eq!(map(&ppu, 0x2800), map(&ppu, 0x2C00));
    assert_ne!(map(&ppu, 0x2000), map(&ppu, 0x2800));

    // Vertical: NT0/NT2 share, NT1/NT3 share.
    ppu.mirroring = Mirroring::VERTICAL;
    assert_eq!(map(&ppu, 0x2000), map(&ppu, 0x2800));
    assert_eq!(map(&ppu, 0x2400), map(&ppu, 0x2C00));
    assert_ne!(map(&ppu, 0x2000), map(&ppu, 0x2400));

    // One-screen: all four logical nametables land on one physical page.
    ppu.mirroring = Mirroring::OneScreenLower;
    for addr in [0x2000, 0x2400, 0x2800, 0x2C00] {
        assert_eq!(map(&ppu, addr), 0);
    }

    ppu.mirroring = Mirroring::OneScreenUpper;
    for addr in [0x2000, 0x2400, 0x2800, 0x2C00] {
        assert_eq!(map(&ppu, addr), 0x400);
    }
}
