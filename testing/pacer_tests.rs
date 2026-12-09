//! Unit tests for the audio-clocked NTSC frame pacer (`src/pacer.rs`).

use super::{FRAME_ADJUST, FramePacer, MAX_FRAME_TIME, MIN_FRAME_TIME, NES_FRAME_TIME};
use std::time::{Duration, Instant};

#[test]
fn low_audio_queue_speeds_up_and_clamps_at_min() {
    let t0 = Instant::now();
    let mut pacer = FramePacer::starting_at(t0);

    let d1 = pacer.advance(1, 3, t0);
    assert_eq!(
        d1.saturating_duration_since(t0),
        NES_FRAME_TIME.saturating_sub(FRAME_ADJUST)
    );

    for _ in 0..50 {
        let _ = pacer.advance(0, 3, t0);
    }
    assert_eq!(pacer.frame_time, MIN_FRAME_TIME);
}

#[test]
fn high_audio_queue_slows_down_and_clamps_at_max() {
    let t0 = Instant::now();
    let mut pacer = FramePacer::starting_at(t0);

    let d1 = pacer.advance(5, 3, t0);
    assert_eq!(
        d1.saturating_duration_since(t0),
        NES_FRAME_TIME + FRAME_ADJUST
    );

    for _ in 0..50 {
        let _ = pacer.advance(6, 3, t0);
    }
    assert_eq!(pacer.frame_time, MAX_FRAME_TIME);
}

#[test]
fn expired_deadline_resyncs_instead_of_bursting() {
    let t0 = Instant::now();
    let mut pacer = FramePacer::starting_at(t0);

    let stalled_now = t0 + Duration::from_millis(200);
    let deadline = pacer.advance(3, 3, stalled_now);
    assert_eq!(deadline, stalled_now + Duration::from_millis(1));
}
