use crate::bus::CpuBus;
use crate::cpu::addressing::{get_operand_address_with_page, read_operand};
use crate::cpu::core::CPU;
use crate::cpu::decoder::AddressMode;
use crate::cpu::stack_flags::update_zero_and_negative_flags;

/// Binary ADC (NES 2A03 has no BCD mode). Also shared by `SBC` (with `!m`),
/// `RRA`, and `ISC`.
pub(super) fn adc_byte(cpu: &mut CPU, m: u8) {
    let carry_in = if cpu.carry() { 1u16 } else { 0u16 };
    let sum = cpu.a as u16 + m as u16 + carry_in;
    let result = sum as u8;
    cpu.set_carry(sum > 0xFF);
    cpu.set_overflow(((!(cpu.a ^ m)) & (cpu.a ^ result) & 0x80) != 0);
    cpu.a = result;
    update_zero_and_negative_flags(cpu, cpu.a);
}

/// Compare `reg` against `value`, updating Carry, Zero and Negative flags.
/// Shared by `CMP`, `CPX`, `CPY`, and `DCP`.
pub(super) fn compare_reg(cpu: &mut CPU, reg: u8, value: u8) {
    let result = reg.wrapping_sub(value);
    update_zero_and_negative_flags(cpu, result);
    cpu.set_carry(reg >= value);
}

pub(crate) fn op_ora(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let value = read_operand(bus, &res);
    cpu.a |= value;
    update_zero_and_negative_flags(cpu, cpu.a);
    if res.page_crossed { 1 } else { 0 }
}

pub(crate) fn op_and(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let value = read_operand(bus, &res);
    cpu.a &= value;
    update_zero_and_negative_flags(cpu, cpu.a);
    if res.page_crossed { 1 } else { 0 }
}

pub(crate) fn op_eor(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let value = read_operand(bus, &res);
    cpu.a ^= value;
    update_zero_and_negative_flags(cpu, cpu.a);
    if res.page_crossed { 1 } else { 0 }
}

pub(crate) fn op_adc(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let m = read_operand(bus, &res);
    adc_byte(cpu, m);
    if res.page_crossed { 1 } else { 0 }
}

pub(crate) fn op_sbc(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let m = read_operand(bus, &res);
    adc_byte(cpu, !m);
    if res.page_crossed { 1 } else { 0 }
}

pub(crate) fn op_cmp(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let value = read_operand(bus, &res);
    compare_reg(cpu, cpu.a, value);
    if res.page_crossed { 1 } else { 0 }
}

pub(crate) fn op_cpx(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let value = read_operand(bus, &res);
    compare_reg(cpu, cpu.x, value);
    if res.page_crossed { 1 } else { 0 }
}

pub(crate) fn op_cpy(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let value = read_operand(bus, &res);
    compare_reg(cpu, cpu.y, value);
    if res.page_crossed { 1 } else { 0 }
}
