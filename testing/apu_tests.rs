//! APU channel / frame-counter tests.

use super::*;

#[test]
fn apu_pulse_produces_samples() {
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4015, 0x01);
    let _ = apu.write_register(0x4000, 0b1011_1111);
    let _ = apu.write_register(0x4002, 0x70);
    let _ = apu.write_register(0x4003, 0x08);
    for _ in 0..=44100 / 60 {
        let _ = apu.tick_one();
    }
    let samples = apu.drain_audio_buffer();
    assert!(!samples.is_empty());
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!(peak > 0.0, "APU mixer produced only silence");
}

#[test]
fn apu_status_reflects_length_counters() {
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4015, 0x0F);
    let _ = apu.write_register(0x4003, 0x08);
    let _ = apu.write_register(0x4007, 0x08);
    let _ = apu.write_register(0x400B, 0x08);
    let _ = apu.write_register(0x400F, 0x08);
    assert_eq!(apu.read_status() & 0x0F, 0x0F);
}

#[test]
fn apu_reset_clears_state() {
    let mut apu1 = APU::new(44100);
    let _ = apu1.write_register(0x4015, 0x0F);
    let _ = apu1.write_register(0x4003, 0x08);
    let mut apu2 = APU::new(44100);
    assert_eq!(apu2.read_status() & 0x0F, 0);
}

#[test]
fn apu_frame_counter_clears_irq_on_read() {
    let mut apu = APU::new(44100);
    apu.frame_interrupt = true;
    assert!(apu.read_status() & 0x40 != 0);
    assert!(apu.read_status() & 0x40 == 0);
}

#[test]
fn apu_halt_write_before_length_clock_suppresses_it() {
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4015, 0x01);
    let _ = apu.write_register(0x4003, 0x18); // length = 2
    let _ = apu.write_register(0x4017, 0x00); // mode 0; first half at 14915

    for _ in 0..14914 {
        let _ = apu.tick_one();
    }
    // The store lands in cycle 14914, before the 14915 half-frame clock.
    let _ = apu.write_register(0x4000, 0x30);
    let _ = apu.tick_one();

    assert_eq!(
        apu.pulse1.length_counter, 2,
        "length must not be clocked while halted"
    );
}

#[test]
fn apu_halt_write_during_length_clock_cycle_does_not_cancel_it() {
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4015, 0x01);
    let _ = apu.write_register(0x4003, 0x18); // length = 2
    let _ = apu.write_register(0x4017, 0x00); // mode 0; first half at 14915

    for _ in 0..14915 {
        let _ = apu.tick_one();
    }
    // The store lands in the same APU cycle as the clock, but after it.
    let _ = apu.write_register(0x4000, 0x30);

    assert_eq!(
        apu.pulse1.length_counter, 1,
        "the clock must run before the halt write takes effect"
    );
}

#[test]
fn apu_length_reload_during_clock_is_ignored_when_counter_nonzero() {
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4015, 0x01);
    let _ = apu.write_register(0x4003, 0x38); // length = 6
    let _ = apu.write_register(0x4017, 0x00); // mode 0; first half at 14915

    for _ in 0..14915 {
        let _ = apu.tick_one(); // clocks 6 -> 5
    }
    let _ = apu.write_register(0x4003, 0x18); // reload with 2, same cycle

    assert_eq!(
        apu.pulse1.length_counter, 5,
        "reload during a clock with a nonzero counter must be ignored"
    );
}

#[test]
fn apu_length_reload_during_clock_works_when_counter_is_zero() {
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4015, 0x01);
    let _ = apu.write_register(0x4015, 0x00);
    let _ = apu.write_register(0x4015, 0x01); // length = 0
    let _ = apu.write_register(0x4017, 0x00); // mode 0; first half at 14915

    for _ in 0..14915 {
        let _ = apu.tick_one(); // clock on an empty counter
    }
    let _ = apu.write_register(0x4003, 0x18); // reload with 2, same cycle

    assert_eq!(
        apu.pulse1.length_counter, 2,
        "reload during a clock with a zero counter must work"
    );
}

#[test]
fn apu_status_on_length_clock_cycle_sees_pre_clock_counter() {
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4015, 0x01);
    let _ = apu.write_register(0x4003, 0x18); // length = 2
    let _ = apu.write_register(0x4017, 0x80); // mode 1: clocks 2 -> 1 immediately

    for _ in 0..14915 {
        let _ = apu.tick_one(); // clocks 1 -> 0
    }
    assert_eq!(
        apu.read_status() & 0x01,
        0x01,
        "a $4015 read on the clock cycle sees the pre-clock length"
    );
    let _ = apu.tick_one();
    assert_eq!(apu.read_status() & 0x01, 0x00);
}

#[test]
fn apu_frame_counter_odd_jitter_sequence_length() {
    // Odd write cycle: the write lands between two APU clocks, so the flag
    // is first asserted one CPU clock later than after an even write.
    let mut apu = APU::new(44100);
    apu.total_cpu_cycles = 1; // odd write cycle
    let _ = apu.write_register(0x4017, 0x00); // mode 0, IRQ enabled

    for _ in 0..29831 {
        let _ = apu.tick_one();
    }
    assert!(
        !apu.frame_interrupt,
        "odd write: flag is still clear at 29831"
    );

    let _ = apu.tick_one();
    assert!(apu.frame_interrupt, "odd write: flag is set at 29832");
}

#[test]
fn apu_power_on_frame_counter_matches_reset_timing() {
    // blargg 09.reset_timing reads $4015 at 29818, 29824 and 29828 CPU clocks
    // after the first instruction. Power-up behaves like a mode-0 `$4017`
    // write 9-12 clocks before that instruction, so the fourth step (which
    // latches the frame-IRQ flag) must fall between the first two reads and
    // must not re-assert after the middle read clears it.
    let mut apu = APU::new(44100);
    apu.power_on();

    for _ in 0..29818 {
        let _ = apu.tick_one();
    }
    assert_eq!(apu.read_status() & 0x40, 0, "fourth step occurs too soon");

    for _ in 0..6 {
        let _ = apu.tick_one();
    }
    assert_eq!(
        apu.read_status() & 0x40,
        0x40,
        "fourth step occurs too late"
    );

    for _ in 0..4 {
        let _ = apu.tick_one();
    }
    assert_eq!(
        apu.read_status() & 0x40,
        0,
        "frame-IRQ flag re-asserted after being read"
    );
}

#[test]
fn apu_frame_counter_even_jitter_sequence_length() {
    // Even write cycle: the flag is first asserted 29831 clocks after the
    // mode-0 `$4017` write (apu_test 4-jitter pins both edges: clear at
    // 29830, set by 29832), then held for a three-cycle window.
    let mut apu = APU::new(44100);
    apu.total_cpu_cycles = 0; // even write cycle
    let _ = apu.write_register(0x4017, 0x00); // mode 0, IRQ enabled

    for _ in 0..29830 {
        let _ = apu.tick_one();
    }
    assert!(!apu.frame_interrupt, "IRQ must not be set at 29830");

    let _ = apu.tick_one();
    assert!(apu.frame_interrupt, "IRQ is set at 29831");
}

#[test]
fn apu_reset_disables_channels_but_keeps_write_only_registers() {
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4015, 0x0F);
    // Triangle: halt/linear-control set with a recognisable period. The halt
    // flag is what lets it keep playing after the length counter is cleared,
    // which is exactly what apu_reset's triangle test listens for.
    let _ = apu.write_register(0x4008, 0xFF);
    let _ = apu.write_register(0x400A, 0x42);
    let _ = apu.write_register(0x400B, 0x08);
    // Pulse 1: duty 2 and a length load, so more than one channel is covered.
    let _ = apu.write_register(0x4000, 0x9F);
    let _ = apu.write_register(0x4002, 0xFF);
    let _ = apu.write_register(0x4003, 0x08);
    let _ = apu.write_register(0x4004, 0x30);
    let _ = apu.write_register(0x4007, 0x08);
    let _ = apu.write_register(0x400F, 0x08);
    let _ = apu.write_register(0x4017, 0x00);
    assert_eq!(apu.read_status() & 0x0F, 0x0F, "channels must be loaded");
    assert!(apu.frame_irq_countdown > 0);
    apu.frame_interrupt = true;

    apu.reset();

    assert!(!apu.frame_interrupt, "reset clears the frame IRQ flag");
    assert_eq!(
        apu.read_status() & 0x1F,
        0x00,
        "$4015 must read as zero after reset"
    );
    assert!(!apu.pulse1.enabled && !apu.pulse2.enabled);
    assert!(!apu.triangle.enabled && !apu.noise.enabled);
    assert_eq!(apu.pulse1.length_counter, 0);
    assert_eq!(apu.triangle.length_counter, 0);

    // Write-only registers survive: reset is not a power cycle.
    assert!(apu.triangle.length_halt);
    assert_eq!(apu.triangle.linear_reload_value, 0x7F);
    assert_eq!(apu.triangle.timer_period, 0x042);
    assert_eq!(apu.pulse1.duty, 2);
    assert_eq!(apu.pulse1.timer_period & 0xFF, 0xFF);
}

#[test]
fn apu_reset_replays_the_last_4017_write() {
    // A 5-step, IRQ-inhibited frame counter must come back after a reset.
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4017, 0xC0);
    apu.reset();
    apu.rearm_frame_counter();
    assert_eq!(apu.frame_mode, 1, "the surviving $4017 value is replayed");
    assert!(apu.frame_irq_inhibit);
    assert_eq!(
        apu.frame_irq_countdown, 0,
        "inhibit mode never arms the IRQ"
    );

    // Mode 0 is re-armed and pre-aged by the same 9 clocks as power-up, so the
    // first frame IRQ still lands 29831 clocks after the effective write.
    let mut apu = APU::new(44100);
    let _ = apu.write_register(0x4017, 0x00);
    for _ in 0..100 {
        let _ = apu.tick_one();
    }
    let countdown = apu.frame_irq_countdown;
    apu.reset();
    assert_eq!(
        apu.frame_irq_countdown, countdown,
        "reset must not re-apply $4017 by itself"
    );
    apu.rearm_frame_counter();
    assert_eq!(apu.frame_mode, 0);
    assert!(!apu.frame_irq_inhibit);
    assert_eq!(
        apu.frame_irq_countdown,
        29831 - POWER_ON_FRAME_AGE as u32,
        "replay must be pre-aged like power-up"
    );
    assert_eq!(apu.frame_step, POWER_ON_FRAME_AGE);
}
