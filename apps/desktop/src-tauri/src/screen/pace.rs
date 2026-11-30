//! Where a stream's time goes, counted by the Windows source's threads
//! (capture, encoder events, the stream asking for frames) and logged
//! once a second at DEBUG (*second screen pace*): how many pictures
//! Desktop Duplication gave, how long each step took, the pictures
//! dropped and why. Pure, tested on every platform.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Counters of the current second; durations in µs.
#[derive(Debug, Default)]
pub struct Pace {
    /// `AcquireNextFrame` returned a frame (picture or pointer only).
    pub acquired: AtomicU64,
    /// … with a new picture (`LastPresentTime` set).
    pub pictures: AtomicU64,
    /// Sum of their `AccumulatedFrames`: screen updates Windows made.
    pub accumulated: AtomicU64,
    /// `AcquireNextFrame` waited its whole timeout.
    pub timeouts: AtomicU64,
    /// Time blocked in `AcquireNextFrame`.
    pub acquire_us: AtomicU64,
    /// Time blocked waiting for a credit or the encoder instead.
    pub idle_us: AtomicU64,
    /// Pictures given to the encoder.
    pub encoded: AtomicU64,
    /// Time in the conversion (CPU side; the GPU's work is queued).
    pub convert_us: AtomicU64,
    /// Time in the encoder's call.
    pub encode_us: AtomicU64,
    /// Pictures replaced by a newer one before being encoded, while no
    /// credit was left (the stream had not taken the earlier frames).
    pub skipped_credit: AtomicU64,
    /// … while the hardware encoder had not asked for input.
    pub skipped_encoder: AtomicU64,
    /// Pictures that waited after a credit came back (the capture loop
    /// was elsewhere), and how long.
    pub credit_late: AtomicU64,
    pub credit_late_us: AtomicU64,
    /// Frames out of the hardware encoder, its input → output times.
    pub outputs: AtomicU64,
    pub latency_us: AtomicU64,
    pub latency_max_us: AtomicU64,
    /// Frames the stream took, the time between giving one and asking
    /// for the next (sending, then the tablet's acks), and the time it
    /// waited for an encoded frame.
    pub taken: AtomicU64,
    pub stream_gap_us: AtomicU64,
    pub starved_us: AtomicU64,
}

/// Adds `n` to `counter`.
pub fn add(counter: &AtomicU64, n: u64) {
    counter.fetch_add(n, Ordering::Relaxed);
}

/// Adds `time` (µs) to `counter`.
pub fn add_time(counter: &AtomicU64, time: Duration) {
    add(counter, micros(time));
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

impl Pace {
    /// One hardware encoder output, `latency` after its input.
    pub fn output(&self, latency: Duration) {
        add(&self.outputs, 1);
        add_time(&self.latency_us, latency);
        self.latency_max_us
            .fetch_max(micros(latency), Ordering::Relaxed);
    }

    /// The counts so far, starting a new second.
    pub fn take(&self) -> Report {
        let t = |c: &AtomicU64| c.swap(0, Ordering::Relaxed);
        Report {
            acquired: t(&self.acquired),
            pictures: t(&self.pictures),
            accumulated: t(&self.accumulated),
            timeouts: t(&self.timeouts),
            acquire_us: t(&self.acquire_us),
            idle_us: t(&self.idle_us),
            encoded: t(&self.encoded),
            convert_us: t(&self.convert_us),
            encode_us: t(&self.encode_us),
            skipped_credit: t(&self.skipped_credit),
            skipped_encoder: t(&self.skipped_encoder),
            credit_late: t(&self.credit_late),
            credit_late_us: t(&self.credit_late_us),
            outputs: t(&self.outputs),
            latency_us: t(&self.latency_us),
            latency_max_us: t(&self.latency_max_us),
            taken: t(&self.taken),
            stream_gap_us: t(&self.stream_gap_us),
            starved_us: t(&self.starved_us),
        }
    }
}

/// One second's counts (see [`Pace`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Report {
    pub acquired: u64,
    pub pictures: u64,
    pub accumulated: u64,
    pub timeouts: u64,
    pub acquire_us: u64,
    pub idle_us: u64,
    pub encoded: u64,
    pub convert_us: u64,
    pub encode_us: u64,
    pub skipped_credit: u64,
    pub skipped_encoder: u64,
    pub credit_late: u64,
    pub credit_late_us: u64,
    pub outputs: u64,
    pub latency_us: u64,
    pub latency_max_us: u64,
    pub taken: u64,
    pub stream_gap_us: u64,
    pub starved_us: u64,
}

/// `us` in ms, one decimal, for the log.
fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

/// The mean of `total_us` over `n`, in ms.
fn mean(total_us: u64, n: u64) -> String {
    ms(total_us.checked_div(n).unwrap_or(0))
}

impl Report {
    /// Nothing happened (a still screen with nothing sent): not logged.
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.pictures == 0 && self.encoded == 0 && self.taken == 0
    }

    /// The log line; `window` is how long the counts ran.
    pub fn log(&self, window: Duration) {
        tracing::debug!(
            window_ms = window.as_millis(),
            acquired = self.acquired,
            pictures = self.pictures,
            accumulated = self.accumulated,
            timeouts = self.timeouts,
            acquire_wait_ms = ms(self.acquire_us),
            idle_wait_ms = ms(self.idle_us),
            encoded = self.encoded,
            convert_avg_ms = mean(self.convert_us, self.encoded),
            encode_avg_ms = mean(self.encode_us, self.encoded),
            skipped_no_credit = self.skipped_credit,
            skipped_encoder_busy = self.skipped_encoder,
            credit_late = self.credit_late,
            credit_late_avg_ms = mean(self.credit_late_us, self.credit_late),
            encoder_out = self.outputs,
            encoder_latency_avg_ms = mean(self.latency_us, self.outputs),
            encoder_latency_max_ms = ms(self.latency_max_us),
            taken = self.taken,
            stream_gap_ms = ms(self.stream_gap_us),
            stream_starved_ms = ms(self.starved_us),
            "second screen pace"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_is_counted_then_started_afresh() {
        let pace = Pace::default();
        add(&pace.pictures, 2);
        add_time(&pace.acquire_us, Duration::from_millis(3));
        pace.output(Duration::from_millis(4));
        pace.output(Duration::from_millis(9));
        let report = pace.take();
        assert_eq!(report.pictures, 2);
        assert_eq!(report.acquire_us, 3000);
        assert_eq!((report.outputs, report.latency_us), (2, 13_000));
        assert_eq!(report.latency_max_us, 9000);
        assert!(!report.is_idle());
        // Taken: the next second starts from zero.
        assert_eq!(pace.take(), Report::default());
        assert!(Report::default().is_idle());
    }

    #[test]
    fn means_never_divide_by_zero() {
        assert_eq!(mean(5000, 0), "0.0");
        assert_eq!(mean(5000, 2), "2.5");
        assert_eq!(ms(16_667), "16.7");
    }
}
