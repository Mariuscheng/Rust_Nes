use super::rmw_op;
use crate::bus::CpuBus;
use crate::cpu::core::CPU;
use crate::cpu::decoder::AddressMode;
use crate::cpu::stack_flags::update_zero_and_negative_flags;

fn shift_or_rotate(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
    op: impl FnOnce(&mut CPU, u8) -> u8,
) -> u8 {
    let result = if mode == AddressMode::Accumulator {
        cpu.a = op(cpu, cpu.a);
        cpu.a
    } else {
        rmw_op(cpu, bus, mode, current_pc, op)
    };
    update_zero_and_negative_flags(cpu, result);
    0
}

pub(crate) fn op_asl(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    shift_or_rotate(cpu, bus, mode, current_pc, |cpu, v| {
        cpu.set_carry((v & 0x80) != 0);
        v << 1
    })
}

pub(crate) fn op_lsr(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    shift_or_rotate(cpu, bus, mode, current_pc, |cpu, v| {
        cpu.set_carry((v & 0x01) != 0);
        v >> 1
    })
}

pub(crate) fn op_rol(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    shift_or_rotate(cpu, bus, mode, current_pc, |cpu, v| {
        let old_carry = u8::from(cpu.carry());
        cpu.set_carry((v & 0x80) != 0);
        (v << 1) | old_carry
    })
}

pub(crate) fn op_ror(
    cpu: &mut CPU,
    bus: &mut impl CpuBus,
    mode: AddressMode,
    current_pc: u16,
) -> u8 {
    shift_or_rotate(cpu, bus, mode, current_pc, |cpu, v| {
        let old_carry = if cpu.carry() { 0x80 } else { 0 };
        cpu.set_carry((v & 0x01) != 0);
        (v >> 1) | old_carry
    })
}
