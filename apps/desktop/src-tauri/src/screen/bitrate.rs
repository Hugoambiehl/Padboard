//! The bitrate of a stream (`docs/design/second-screen.md`, section 4).
//! USB keeps [`USB_KBPS`]. Over Wi-Fi the stream starts at 8 Mbit/s
//! and steps down (8 → 5 → 3) when the tablet has not taken every frame
//! for more than a second. It steps back up slowly, and more slowly
//! each time a step up brought the losses back. Pure; the stream calls
//! [`Adaptive::second`] once a second with what [`Misses`] counted.

use std::time::{Duration, Instant};

/// Bitrate over USB (40 Mbit/s passed without loss in the prototype).
pub const USB_KBPS: u32 = 12_000;

/// The Wi-Fi steps, the first one at the start.
pub const WIFI_KBPS: [u32; 3] = [8_000, 5_000, 3_000];

/// Lossy seconds in a row before stepping down ("more than a second").
const LOSSY_SECONDS: u32 = 2;
/// Seconds not judged after a change: the encoder takes the new rate
/// and the frames already in flight drain.
const SETTLE_SECONDS: u32 = 2;
/// Clean seconds in a row before stepping up, at first…
const UP_AFTER: u32 = 10;
/// … doubled each time a step up is followed by a step down within
/// [`PROBE_SECONDS`], up to this.
const UP_AFTER_MAX: u32 = 80;
const PROBE_SECONDS: u32 = 10;

/// A second is lossy when at least a tenth of its frames were missed.
fn lossy(missed: u32, fps: u32) -> bool {
    missed > 0 && u64::from(missed) * 10 >= u64::from(fps.max(1))
}

/// The Wi-Fi bitrate, decided second by second.
#[derive(Debug, Clone)]
pub struct Adaptive {
    /// Index in [`WIFI_KBPS`].
    level: usize,
    lossy_run: u32,
    clean_run: u32,
    /// Seconds left before judging again.
    settle: u32,
    /// Clean seconds needed to step up now.
    up_after: u32,
    /// Seconds since the last step up, while it is on probation.
    since_up: Option<u32>,
}

impl Default for Adaptive {
    fn default() -> Self {
        Self {
            level: 0,
            lossy_run: 0,
            clean_run: 0,
            settle: 0,
            up_after: UP_AFTER,
            since_up: None,
        }
    }
}

impl Adaptive {
    /// The bitrate now, in kbit/s.
    #[must_use]
    pub fn kbps(&self) -> u32 {
        WIFI_KBPS[self.level]
    }

    /// One second went by, with `missed` frames of `fps` not taken by
    /// the tablet. Returns the new bitrate when it changes.
    pub fn second(&mut self, missed: u32, fps: u32) -> Option<u32> {
        if let Some(since) = &mut self.since_up {
            *since += 1;
            if *since > PROBE_SECONDS {
                // The step up held: the next one waits the usual time.
                self.since_up = None;
                self.up_after = UP_AFTER;
            }
        }
        if self.settle > 0 {
            self.settle -= 1;
            return None;
        }
        if lossy(missed, fps) {
            self.lossy_run += 1;
            self.clean_run = 0;
        } else {
            self.clean_run += 1;
            self.lossy_run = 0;
        }
        if self.lossy_run >= LOSSY_SECONDS && self.level + 1 < WIFI_KBPS.len() {
            self.level += 1;
            if self.since_up.take().is_some() {
                self.up_after = (self.up_after * 2).min(UP_AFTER_MAX);
            }
            return Some(self.changed());
        }
        if self.clean_run >= self.up_after && self.level > 0 {
            self.level -= 1;
            self.since_up = Some(0);
            return Some(self.changed());
        }
        None
    }

    fn changed(&mut self) -> u32 {
        self.lossy_run = 0;
        self.clean_run = 0;
        self.settle = SETTLE_SECONDS;
        self.kbps()
    }
}

/// Frames the tablet could not take: while the flow's window is full
/// (frames sent and not acknowledged), every whole frame time is one
/// picture that waited at the source and was replaced by a newer one.
/// A shorter wait misses nothing (the next picture was not due yet).
/// An estimate: a still screen sends nothing, so the window is not full
/// for long.
#[derive(Debug, Clone)]
pub struct Misses {
    frame: Duration,
    /// Since when the window is full, and the frames already counted
    /// for that wait.
    full_since: Option<Instant>,
    counted: u32,
    missed: u32,
}

impl Misses {
    #[must_use]
    pub fn new(fps: u32) -> Self {
        Self {
            frame: Duration::from_secs(1) / fps.max(1),
            full_since: None,
            counted: 0,
            missed: 0,
        }
    }

    /// The window just became full.
    pub fn full(&mut self, now: Instant) {
        if self.full_since.is_none() {
            self.full_since = Some(now);
            self.counted = 0;
        }
    }

    /// The window has room again.
    pub fn freed(&mut self, now: Instant) {
        self.count(now);
        self.full_since = None;
    }

    /// The frames missed since the last call (a wait still going on
    /// counts up to `now`).
    pub fn take(&mut self, now: Instant) -> u32 {
        self.count(now);
        std::mem::take(&mut self.missed)
    }

    fn count(&mut self, now: Instant) {
        let Some(since) = self.full_since else {
            return;
        };
        let frames =
            now.saturating_duration_since(since).as_micros() / self.frame.as_micros().max(1);
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        self.missed = self
            .missed
            .saturating_add(frames.saturating_sub(self.counted));
        self.counted = frames.max(self.counted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FPS: u32 = 60;

    /// Feeds seconds of `missed` frames; the changes, by second (from 1).
    fn run(rate: &mut Adaptive, seconds: &[u32]) -> Vec<(usize, u32)> {
        seconds
            .iter()
            .enumerate()
            .filter_map(|(i, &missed)| rate.second(missed, FPS).map(|k| (i + 1, k)))
            .collect()
    }

    #[test]
    fn starts_at_8_mbits_and_stays_there_without_losses() {
        let mut rate = Adaptive::default();
        assert_eq!(rate.kbps(), 8_000);
        assert!(run(&mut rate, &[0; 120]).is_empty());
        assert_eq!(rate.kbps(), 8_000);
    }

    #[test]
    fn one_lossy_second_is_not_enough() {
        let mut rate = Adaptive::default();
        assert!(run(&mut rate, &[30, 0, 30, 0, 30, 0]).is_empty());
    }

    #[test]
    fn a_few_missed_frames_are_not_losses() {
        // 5 of 60 (under a tenth), second after second.
        let mut rate = Adaptive::default();
        assert!(run(&mut rate, &[5; 30]).is_empty());
    }

    #[test]
    fn steps_down_to_3_mbits_after_settling_each_time() {
        let mut rate = Adaptive::default();
        // Lossy all along: down after 2 s, 2 s to settle, 2 s more…
        let changes = run(&mut rate, &[20; 12]);
        assert_eq!(changes, vec![(2, 5_000), (6, 3_000)]);
        // … and never below the last step.
        assert_eq!(rate.kbps(), 3_000);
    }

    #[test]
    fn steps_back_up_slowly() {
        let mut rate = Adaptive::default();
        assert_eq!(run(&mut rate, &[20, 20]), vec![(2, 5_000)]);
        // 2 s settling, then 10 clean seconds.
        let changes = run(&mut rate, &[0; 12]);
        assert_eq!(changes, vec![(12, 8_000)]);
        // Never above the first step.
        assert!(run(&mut rate, &[0; 60]).is_empty());
    }

    #[test]
    fn a_step_up_that_brings_losses_back_waits_twice_as_long_next_time() {
        let mut rate = Adaptive::default();
        run(&mut rate, &[20, 20]);
        assert_eq!(run(&mut rate, &[0; 12]), vec![(12, 8_000)]);
        // Losses again 2 s after settling: back down.
        assert_eq!(run(&mut rate, &[0, 0, 20, 20]), vec![(4, 5_000)]);
        // Now 20 clean seconds are needed.
        let changes = run(&mut rate, &[0; 22]);
        assert_eq!(changes, vec![(22, 8_000)]);
        // Lost again: 40, then capped at 80.
        run(&mut rate, &[0, 0, 20, 20]);
        assert_eq!(run(&mut rate, &[0; 42]), vec![(42, 8_000)]);
        run(&mut rate, &[0, 0, 20, 20]);
        assert_eq!(run(&mut rate, &[0; 82]), vec![(82, 8_000)]);
        run(&mut rate, &[0, 0, 20, 20]);
        assert_eq!(run(&mut rate, &[0; 82]), vec![(82, 8_000)]);
    }

    #[test]
    fn a_step_up_that_holds_resets_the_wait() {
        let mut rate = Adaptive::default();
        run(&mut rate, &[20, 20]);
        run(&mut rate, &[0; 12]);
        run(&mut rate, &[0, 0, 20, 20]);
        assert_eq!(run(&mut rate, &[0; 22]), vec![(22, 8_000)]);
        // Held past the probation: losses later go down…
        run(&mut rate, &[0; 15]);
        assert_eq!(run(&mut rate, &[20, 20]), vec![(2, 5_000)]);
        // … and the way up is 10 s again.
        assert_eq!(run(&mut rate, &[0; 12]), vec![(12, 8_000)]);
    }

    #[test]
    fn short_waits_miss_nothing() {
        let start = Instant::now();
        let mut misses = Misses::new(FPS);
        // Full for 10 ms (under 16.7) fifty times.
        for i in 0..50 {
            let at = start + Duration::from_millis(20 * i);
            misses.full(at);
            misses.freed(at + Duration::from_millis(10));
        }
        assert_eq!(misses.take(start + Duration::from_secs(1)), 0);
    }

    #[test]
    fn each_whole_frame_time_full_is_one_miss() {
        let start = Instant::now();
        let mut misses = Misses::new(FPS);
        misses.full(start);
        misses.freed(start + Duration::from_millis(50)); // 3 frame times
        misses.full(start + Duration::from_millis(100));
        misses.full(start + Duration::from_millis(110)); // already full
        misses.freed(start + Duration::from_millis(135)); // 2
        assert_eq!(misses.take(start + Duration::from_secs(1)), 5);
        assert_eq!(misses.take(start + Duration::from_secs(2)), 0);
    }

    #[test]
    fn a_wait_across_seconds_is_counted_once() {
        let start = Instant::now();
        let mut misses = Misses::new(FPS);
        misses.full(start);
        assert_eq!(misses.take(start + Duration::from_millis(500)), 30);
        misses.freed(start + Duration::from_millis(1000));
        assert_eq!(misses.take(start + Duration::from_millis(1000)), 30);
    }
}
