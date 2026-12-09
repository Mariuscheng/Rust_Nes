//! Joypad serial-read tests.

use super::*;

/// Put the joypad back into its power-on latch state (used by the reset test).
fn reset(joy: &mut Joypad) {
    joy.state = 0;
    joy.shift = 0;
    joy.strobe = false;
    joy.bits_read = 0;
}

#[test]
fn joypad_serial_reads() {
    let mut joy = Joypad::new();
    joy.set_button(Button::A, true);
    joy.set_button(Button::B, true);
    joy.cpu_write(1); // strobe high
    joy.cpu_write(0); // strobe low → latch

    assert_eq!(joy.cpu_read(), 1); // A
    assert_eq!(joy.cpu_read(), 1); // B
    assert_eq!(joy.cpu_read(), 0); // Select (not pressed)
}

#[test]
fn joypad_reset_clears_state() {
    let mut joy = Joypad::new();
    joy.set_button(Button::Start, true);
    reset(&mut joy);
    joy.cpu_write(1);
    joy.cpu_write(0);
    assert_eq!(joy.cpu_read(), 0);
}

#[test]
fn joypad_strobe_high_continuously_returns_a() {
    let mut joy = Joypad::new();
    joy.set_button(Button::A, true);
    joy.cpu_write(1); // strobe high → 持續 latch
    // strobe 高電位期間，每次讀取都回傳 button A 的狀態
    assert_eq!(joy.cpu_read(), 1);
    assert_eq!(joy.cpu_read(), 1);
    assert_eq!(joy.cpu_read(), 1);
}

#[test]
fn joypad_all_buttons_read_order() {
    let mut joy = Joypad::new();
    // 按下所有按鍵
    for &btn in &[
        Button::A,
        Button::B,
        Button::Select,
        Button::Start,
        Button::Up,
        Button::Down,
        Button::Left,
        Button::Right,
    ] {
        joy.set_button(btn, true);
    }
    joy.cpu_write(1);
    joy.cpu_write(0);
    // 所有 8 個 bit 都應該是 1
    for _ in 0..8 {
        assert_eq!(joy.cpu_read(), 1);
    }
    // 第 9 次讀取回傳 1：移位暫存器空了之後資料線浮高
    // （blargg `dmc_dma_during_read4/dma_4016_read` 就是靠這個行為計數）。
    assert_eq!(joy.cpu_read(), 1);
    assert_eq!(joy.cpu_read(), 1);
}
