//! The stream's frame rate as a ceiling (Windows capture): Desktop
//! Duplication hands over a new picture at the rate the desktop is
//! composed, which follows the fastest monitor. Windows test plan 26.1:
//! VDD's 60 Hz monitor next to a 180 Hz main one gave up to 118 pictures
//! encoded a second (94 fps in the stream's log), more than the tablet
//! shows. (Linux: GStreamer's `max-framerate` does the same.)

use std::time::{Duration, Instant};

/// Lets at most one frame through per frame time, on a steady grid.
#[derive(Debug, Clone)]
pub struct RateCap {
    frame: Duration,
    /// When the next frame may go; `None` before the first.
    next: Option<Instant>,
}

impl RateCap {
    #[must_use]
    pub fn new(fps: u32) -> Self {
        Self {
            frame: Duration::from_secs(1) / fps.max(1),
            next: None,
        }
    }

    /// How long until a frame may go (zero: now).
    #[must_use]
    pub fn wait(&self, now: Instant) -> Duration {
        self.next
            .map_or(Duration::ZERO, |next| next.saturating_duration_since(now))
    }

    /// A frame went at `now`. On time or a little late, the next one is
    /// due a frame time after this one's due time, so late pictures do not
    /// lower the rate; more than a frame time late (after a pause), the
    /// next one may go at once: a second never holds more than `fps + 1`
    /// frames.
    pub fn sent(&mut self, now: Instant) {
        self.next = Some(match self.next {
            Some(next) => (next + self.frame).max(now),
            None => now + self.frame,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pictures every 1/180 s (a 180 Hz desktop), each sent as soon as
    /// the cap allows: 60 a second, not 180.
    #[test]
    fn a_fast_desktop_is_capped_at_the_streams_rate() {
        let start = Instant::now();
        let mut cap = RateCap::new(60);
        let mut sent = Vec::new();
        for i in 0..180u32 {
            let now = start + Duration::from_secs(1) * i / 180;
            if cap.wait(now).is_zero() {
                cap.sent(now);
                sent.push(now);
            }
        }
        assert!((59..=61).contains(&sent.len()), "{}", sent.len());
        // Never two within a frame time but for rounding.
        for pair in sent.windows(2) {
            assert!(pair[1] - pair[0] >= Duration::from_millis(16), "{pair:?}");
        }
    }

    #[test]
    fn waits_the_rest_of_the_frame_then_keeps_the_grid() {
        let start = Instant::now();
        let mut cap = RateCap::new(50); // 20 ms
        assert_eq!(cap.wait(start), Duration::ZERO);
        cap.sent(start);
        assert_eq!(
            cap.wait(start + Duration::from_millis(5)),
            Duration::from_millis(15)
        );
        // Sent 3 ms late: the next one is still due at 40 ms.
        cap.sent(start + Duration::from_millis(23));
        assert_eq!(
            cap.wait(start + Duration::from_millis(30)),
            Duration::from_millis(10)
        );
    }

    #[test]
    fn after_a_pause_the_next_frame_goes_at_once() {
        let start = Instant::now();
        let mut cap = RateCap::new(60);
        cap.sent(start);
        let later = start + Duration::from_secs(2);
        assert_eq!(cap.wait(later), Duration::ZERO);
        cap.sent(later);
        assert_eq!(cap.wait(later), Duration::ZERO);
        cap.sent(later);
        assert!(cap.wait(later) > Duration::from_millis(15));
    }
}
