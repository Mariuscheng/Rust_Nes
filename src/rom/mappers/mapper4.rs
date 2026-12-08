//! Mapper 4 — MMC3, including the A12 scanline IRQ counter.

use super::{Mapper, Mirroring, PrgRam};
use crate::state::{Reader, Writer};

pub struct Mapper4 {
    prg_rom: Vec<u8>,
    chr_rom: Vec<u8>,
    mirroring: Mirroring,
    bank_select: u8,
    bank_regs: [u8; 8],
    prg_mode: u8,
    chr_mode: u8,
    irq_latch: u8,
    irq_counter: u8,
    irq_enable: bool,
    irq_reload: bool,
    /// IRQ line latched by the counter. Stays asserted until the game
    /// acknowledges it by writing $E000/$E001.
    irq_pending: bool,
    prg_ram: PrgRam,
    /// Bit i set = 1 KiB CHR block i may have changed (see `take_chr_dirty_blocks`).
    /// Starts at 0xFF so the boot-time refresh copies all of CHR.
    chr_dirty: u8,
}

impl Mapper4 {
    /// IRQ state for the local harness: (enabled, counter, latch, pending).
    #[cfg(test)]
    pub fn irq_debug(&self) -> (bool, u8, u8, bool) {
        (
            self.irq_enable,
            self.irq_counter,
            self.irq_latch,
            self.irq_pending,
        )
    }

    pub fn new(prg_rom: Vec<u8>, chr_rom: Vec<u8>, mirroring: Mirroring, battery: bool) -> Self {
        Self {
            prg_rom,
            chr_rom,
            mirroring,
            bank_select: 0,
            bank_regs: [0; 8],
            prg_mode: 0,
            chr_mode: 0,
            irq_latch: 0,
            irq_counter: 0,
            irq_enable: false,
            irq_reload: false,
            irq_pending: false,
            prg_ram: PrgRam::new_8k(battery),
            chr_dirty: 0xFF,
        }
    }
}

impl Mapper for Mapper4 {
    /// MMC3 reset: bank select and all bank/IRQ registers return to their
    /// power-on values, so a stale enabled counter cannot fire an IRQ before
    /// the game re-programs the mapper. Mirroring follows the game's own
    /// $A000 write and is left alone here.
    fn reset(&mut self) {
        self.bank_select = 0;
        self.bank_regs = [0; 8];
        self.prg_mode = 0;
        self.chr_mode = 0;
        self.irq_latch = 0;
        self.irq_counter = 0;
        self.irq_enable = false;
        self.irq_reload = false;
        self.irq_pending = false;
        // Force a full CHR refresh: the PPU's CHR RAM may hold banks the new
        // reset handler never maps again.
        self.chr_dirty = 0xFF;
    }

    fn read_prg(&self, addr: u16) -> u8 {
        match addr {
            0x6000..=0x7FFF => self.prg_ram.read(addr),
            0x8000..=0xFFFF => {
                let banks = self.prg_rom.len() / 0x2000;
                if banks == 0 {
                    return 0;
                }
                let bank_idx: usize = match addr {
                    0x8000..=0x9FFF => {
                        if self.prg_mode == 0 {
                            (self.bank_regs[6] as usize) % banks
                        } else {
                            banks.saturating_sub(2)
                        }
                    }
                    0xA000..=0xBFFF => (self.bank_regs[7] as usize) % banks,
                    0xC000..=0xDFFF => {
                        if self.prg_mode == 0 {
                            banks.saturating_sub(2)
                        } else {
                            (self.bank_regs[6] as usize) % banks
                        }
                    }
                    0xE000..=0xFFFF => banks.saturating_sub(1),
                    _ => 0,
                };
                self.prg_rom
                    .get(bank_idx * 0x2000 + (addr as usize % 0x2000))
                    .copied()
                    .unwrap_or(0)
            }
            _ => 0,
        }
    }

    fn read_chr(&self, addr: u16) -> u8 {
        let data = &self.chr_rom;
        let banks = data.len() / 0x400;
        if banks == 0 {
            return 0;
        }
        let bank1k: usize = if self.chr_mode == 0 {
            match addr {
                0x0000..=0x03FF => ((self.bank_regs[0] & 0xFE) as usize) % banks,
                0x0400..=0x07FF => ((self.bank_regs[0] & 0xFE) as usize + 1) % banks,
                0x0800..=0x0BFF => ((self.bank_regs[1] & 0xFE) as usize) % banks,
                0x0C00..=0x0FFF => ((self.bank_regs[1] & 0xFE) as usize + 1) % banks,
                0x1000..=0x13FF => (self.bank_regs[2] as usize) % banks,
                0x1400..=0x17FF => (self.bank_regs[3] as usize) % banks,
                0x1800..=0x1BFF => (self.bank_regs[4] as usize) % banks,
                0x1C00..=0x1FFF => (self.bank_regs[5] as usize) % banks,
                _ => 0,
            }
        } else {
            match addr {
                0x0000..=0x03FF => (self.bank_regs[2] as usize) % banks,
                0x0400..=0x07FF => (self.bank_regs[3] as usize) % banks,
                0x0800..=0x0BFF => (self.bank_regs[4] as usize) % banks,
                0x0C00..=0x0FFF => (self.bank_regs[5] as usize) % banks,
                0x1000..=0x13FF => ((self.bank_regs[0] & 0xFE) as usize) % banks,
                0x1400..=0x17FF => ((self.bank_regs[0] & 0xFE) as usize + 1) % banks,
                0x1800..=0x1BFF => ((self.bank_regs[1] & 0xFE) as usize) % banks,
                0x1C00..=0x1FFF => ((self.bank_regs[1] & 0xFE) as usize + 1) % banks,
                _ => 0,
            }
        };
        data.get(bank1k * 0x400 + (addr as usize % 0x400))
            .copied()
            .unwrap_or(0)
    }

    fn write_prg(&mut self, addr: u16, data: u8) {
        match addr {
            0x6000..=0x7FFF => {
                self.prg_ram.write(addr, data);
            }
            0x8000..=0x9FFF => {
                if addr & 0x0001 == 0 {
                    let chr_mode = (data >> 7) & 1;
                    if chr_mode != self.chr_mode {
                        // The two 4 KiB windows swap, so every 1 KiB block remaps.
                        self.chr_dirty = 0xFF;
                    }
                    self.bank_select = data & 0x07;
                    self.prg_mode = (data >> 6) & 1;
                    self.chr_mode = chr_mode;
                } else {
                    self.bank_regs[self.bank_select as usize] = data;
                    // R0/R1 drive one 4 KiB half of the pattern table and R2..R5
                    // the other; chr_mode decides which half is where.
                    let half = if self.bank_select <= 1 {
                        if self.chr_mode == 0 { 0x0F } else { 0xF0 }
                    } else if self.chr_mode == 0 {
                        0xF0
                    } else {
                        0x0F
                    };
                    self.chr_dirty |= half;
                }
            }
            0xA000..=0xBFFF => {
                if addr & 0x0001 == 0 {
                    self.mirroring = if data & 0x01 != 0 {
                        Mirroring::HORIZONTAL
                    } else {
                        Mirroring::VERTICAL
                    };
                }
            }
            0xC000..=0xDFFF => {
                if addr & 0x0001 == 0 {
                    self.irq_latch = data;
                } else {
                    // $C001: the next A12 edge reloads from the latch instead
                    // of decrementing.
                    self.irq_reload = true;
                }
            }
            0xE000..=0xFFFF => {
                // $E000 disables the IRQ, $E001 enables it; either write also
                // acknowledges a pending IRQ.
                self.irq_enable = addr & 0x0001 != 0;
                self.irq_pending = false;
            }
            _ => {}
        }
    }

    fn has_chr_ram(&self) -> bool {
        self.chr_rom.is_empty()
    }

    fn mirroring(&self) -> Option<Mirroring> {
        Some(self.mirroring)
    }

    fn battery_ram(&self) -> Option<&[u8]> {
        self.prg_ram.battery_ram()
    }

    fn battery_ram_mut(&mut self) -> Option<&mut [u8]> {
        self.prg_ram.battery_ram_mut()
    }

    fn take_chr_dirty_blocks(&mut self) -> u8 {
        std::mem::take(&mut self.chr_dirty)
    }

    fn tick_mapper_irq(&mut self) -> bool {
        // Revision B behaviour (blargg `6.MMC3_rev_B`): reload when the counter
        // is zero or a $C001 write asked for it, otherwise decrement; the IRQ
        // line is asserted whenever the counter lands on zero. Revision A
        // differs only in when that zero check runs, and no emulator can satisfy
        // both ROMs at once.
        if self.irq_counter == 0 || self.irq_reload {
            self.irq_counter = self.irq_latch;
        } else {
            self.irq_counter -= 1;
        }
        self.irq_reload = false;
        if self.irq_counter == 0 && self.irq_enable {
            self.irq_pending = true;
        }
        self.irq_pending
    }

    fn irq_line(&self) -> bool {
        self.irq_pending
    }

    fn save_state(&self) -> Vec<u8> {
        let mut out = Writer::new();
        out.u8(self.bank_select);
        out.bytes(&self.bank_regs);
        out.u8(self.prg_mode);
        out.u8(self.chr_mode);
        out.u8(self.irq_latch);
        out.u8(self.irq_counter);
        out.bool(self.irq_enable);
        out.bool(self.irq_reload);
        out.bool(self.irq_pending);
        self.prg_ram.write_state(&mut out);
        out.finish()
    }

    fn load_state(&mut self, data: &[u8]) -> Option<()> {
        let mut reader = Reader::new(data);
        let bank_select = reader.u8()?;
        let bank_regs = reader.array()?;
        let prg_mode = reader.u8()?;
        let chr_mode = reader.u8()?;
        let irq_latch = reader.u8()?;
        let irq_counter = reader.u8()?;
        let irq_enable = reader.bool()?;
        let irq_reload = reader.bool()?;
        let irq_pending = reader.bool()?;
        let prg_ram = self.prg_ram.read_optional_slice(&mut reader)?;
        self.bank_select = bank_select;
        self.bank_regs = bank_regs;
        self.prg_mode = prg_mode;
        self.chr_mode = chr_mode;
        self.irq_latch = irq_latch;
        self.irq_counter = irq_counter;
        self.irq_enable = irq_enable;
        self.irq_reload = irq_reload;
        self.irq_pending = irq_pending;
        if let Some(ram) = prg_ram {
            self.prg_ram.load_slice(ram);
        }
        self.chr_dirty = 0xFF;
        Some(())
    }
}
