//! Audio-clocked NTSC frame pacing (60.0988 Hz).
//!
//! One NES frame takes 89342 PPU dots ÷ 3 = 29780.67 CPU cycles at 1.7897725 MHz
//! (16.639 ms). [`FramePacer`] steers the per-frame period slightly based on the
//! audio output queue depth so clock drift between the emulator's nominal sample
//! rate and the hardware audio device is absorbed without changing game speed.

use std::time::{Duration, Instant};

/// One NTSC NES frame: 89342 PPU dots ÷ 3 dots per CPU cycle = 29780.67 CPU
/// cycles at 1.7897725 MHz, i.e. 16.639 ms (60.0988 Hz — not exactly 60).
const NES_FRAME_TIME: Duration = Duration::from_nanos(16_639_280);
/// Per-frame pacing correction used to steer the audio queue (±0.24 %).
const FRAME_ADJUST: Duration = Duration::from_micros(40);
/// Lower bound so drift correction never becomes visible as a speed change.
const MIN_FRAME_TIME: Duration = Duration::from_micros(16_200);
/// Upper bound so drift correction never becomes visible as a speed change.
const MAX_FRAME_TIME: Duration = Duration::from_micros(17_100);
/// How much of the wait is spent spinning instead of sleeping; `thread::sleep`
/// alone is quantized to the system timer (~1–16 ms).
const SPIN_WINDOW: Duration = Duration::from_millis(2);

/// Platform-UI-agnostic frame pacer steered by audio queue depth.
pub struct FramePacer {
    frame_time: Duration,
    next_frame: Instant,
}

impl FramePacer {
    /// Start a new pacing schedule anchored to the current instant.
    pub fn new() -> Self {
        Self::starting_at(Instant::now())
    }

    fn starting_at(start: Instant) -> Self {
        Self {
            frame_time: NES_FRAME_TIME,
            next_frame: start,
        }
    }

    /// Compute the next deadline without sleeping (deterministic core for tests).
    fn advance(
        &mut self,
        queued_frames: usize,
        target_queued_frames: usize,
        now: Instant,
    ) -> Instant {
        if queued_frames < target_queued_frames {
            self.frame_time = self
                .frame_time
                .saturating_sub(FRAME_ADJUST)
                .max(MIN_FRAME_TIME);
        } else if queued_frames > target_queued_frames {
            self.frame_time = (self.frame_time + FRAME_ADJUST).min(MAX_FRAME_TIME);
        }

        self.next_frame += self.frame_time;
        if self.next_frame < now {
            self.next_frame = now + Duration::from_millis(1);
        }
        self.next_frame
    }

    /// Steer the frame period toward `target_queued_frames` and wait until the
    /// next frame deadline.
    ///
    /// If the deadline has already passed (e.g. window drag or debugger pause),
    /// the schedule resynchronizes instead of bursting catch-up frames.
    pub fn pace(&mut self, queued_frames: usize, target_queued_frames: usize) {
        let deadline = self.advance(queued_frames, target_queued_frames, Instant::now());
        wait_until(deadline);
    }
}

/// Sleep until `deadline`, spinning the final [`SPIN_WINDOW`].
///
/// `thread::sleep` is quantized to the system timer (1 ms after
/// `timeBeginPeriod(1)`, ~15.6 ms otherwise), which is coarser than the jitter
/// that is visible as stutter; the spin covers the tail so each frame lands
/// within a few hundred microseconds of its deadline.
fn wait_until(deadline: Instant) {
    loop {
        let now = Instant::now();
        if now >= deadline {
            return;
        }
        let remain = deadline.saturating_duration_since(now);
        if remain > SPIN_WINDOW {
            std::thread::sleep(remain.saturating_sub(SPIN_WINDOW));
        } else {
            std::hint::spin_loop();
        }
    }
}

#[cfg(test)]
#[path = "../testing/pacer_tests.rs"]
mod tests;
