use super::rmw_op;
use crate::bus::CpuBus;
use crate::cpu::addressing::{get_operand_address_with_page, read_operand};
use crate::cpu::core::CPU;
use crate::cpu::decoder::AddressMode;
use crate::cpu::stack_flags::update_zero_and_negative_flags;

pub(crate) fn op_bit(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
    let value = read_operand(bus, &res);
    cpu.set_zero((value & cpu.a) == 0);
    cpu.set_negative((value & 0x80) != 0);
    cpu.set_overflow((value & 0x40) != 0);
    if res.page_crossed { 1 } else { 0 }
}

pub(crate) fn op_dec(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let dec_value = rmw_op(cpu, bus, mode, current_pc, |_, v| v.wrapping_sub(1));
    update_zero_and_negative_flags(cpu, dec_value);
    0
}

pub(crate) fn op_inc(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    let inc_value = rmw_op(cpu, bus, mode, current_pc, |_, v| v.wrapping_add(1));
    update_zero_and_negative_flags(cpu, inc_value);
    0
}

pub(crate) fn op_nop(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    match mode {
        AddressMode::Implied => 0,
        AddressMode::Immediate => {
            bus.read(current_pc.wrapping_add(1));
            0
        }
        _ => {
            let res = get_operand_address_with_page(cpu, &mode, bus, current_pc.wrapping_add(1));
            read_operand(bus, &res);
            if res.page_crossed { 1 } else { 0 }
        }
    }
}
