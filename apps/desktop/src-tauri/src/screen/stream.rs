//! The loop of a stream connection: frames out while the flow allows,
//! acknowledgements and key frame requests in.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use padboard_protocol::{ScreenNotice, StreamFrame};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::Instant;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use super::Job;
use super::bitrate::{Adaptive, Misses};
use super::flow::Flow;

/// No acknowledgement for this long with frames in flight: the tablet is
/// gone or stuck, the stream ends.
pub const STALL: Duration = Duration::from_secs(10);

/// Why a stream ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamEnd {
    /// Stopped on purpose (PC, tablet, or replaced).
    Stopped,
    /// The tablet closed the connection, or it broke.
    Closed,
    /// The source ended (capture lost, encoder failed).
    SourceEnded,
    /// No acknowledgement for [`STALL`].
    Stalled,
}

/// Frames between two lines of statistics in the log.
const REPORT_EVERY: usize = 300;

/// Send → ack times of the last frames, for the log: what the tablet adds
/// to the encoding (transfer, decode, display).
#[derive(Debug, Default)]
struct Stats {
    sent: std::collections::HashMap<u64, Instant>,
    rtt_ms: Vec<f64>,
    /// Encoded → sent: how long frames waited for the network.
    wait_ms: Vec<f64>,
    since: Option<Instant>,
}

impl Stats {
    fn sent(&mut self, capture_us: u64, encoded_at: std::time::Instant) {
        self.since.get_or_insert_with(Instant::now);
        self.sent.insert(capture_us, Instant::now());
        self.wait_ms
            .push(encoded_at.elapsed().as_secs_f64() * 1000.0);
    }

    fn acked(&mut self, capture_us: u64) {
        let Some(at) = self.sent.remove(&capture_us) else {
            return;
        };
        // Frames skipped by the decoder are never acked: forget older ones.
        self.sent.retain(|&t, _| t > capture_us);
        self.rtt_ms.push(at.elapsed().as_secs_f64() * 1000.0);
        if self.rtt_ms.len() < REPORT_EVERY {
            return;
        }
        let seconds = self.since.map_or(1.0, |s| s.elapsed().as_secs_f64());
        let mut rtt = std::mem::take(&mut self.rtt_ms);
        let mut wait = std::mem::take(&mut self.wait_ms);
        let pick = |v: &mut Vec<f64>, q: f64| {
            v.sort_by(f64::total_cmp);
            v.get(((v.len().max(1) - 1) as f64 * q) as usize)
                .copied()
                .unwrap_or_default()
        };
        tracing::info!(
            fps = format!("{:.1}", REPORT_EVERY as f64 / seconds),
            ack_p50_ms = format!("{:.1}", pick(&mut rtt, 0.5)),
            ack_p90_ms = format!("{:.1}", pick(&mut rtt, 0.9)),
            wait_p50_ms = format!("{:.1}", pick(&mut wait, 0.5)),
            wait_p90_ms = format!("{:.1}", pick(&mut wait, 0.9)),
            "second screen stream"
        );
        self.since = Some(Instant::now());
    }
}

/// Touches between two lines of statistics in the log.
const TOUCH_REPORT_EVERY: usize = 100;

/// How old the tablet's touches were when they arrived (tablet: from the
/// touch to its message; the network's share is half a ping).
#[derive(Debug, Default)]
struct TouchStats {
    age_us: Vec<u32>,
}

impl TouchStats {
    fn touched(&mut self, age_us: u32) {
        self.age_us.push(age_us);
        if self.age_us.len() < TOUCH_REPORT_EVERY {
            return;
        }
        let mut ages = std::mem::take(&mut self.age_us);
        ages.sort_unstable();
        let pick = |q: f64| f64::from(ages[((ages.len() - 1) as f64 * q) as usize]) / 1000.0;
        tracing::info!(
            tablet_p50_ms = format!("{:.1}", pick(0.5)),
            tablet_p90_ms = format!("{:.1}", pick(0.9)),
            "second screen touches"
        );
    }
}

/// Serves `job` on `ws` until it ends; over Wi-Fi the bitrate adapts
/// to the link ([`super::bitrate`]).
pub async fn serve<S>(ws: &mut WebSocketStream<S>, mut job: Job, wifi: bool) -> StreamEnd
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let end = run(ws, &mut job, wifi).await;
    // A button still held by a drag is released, whatever ended it.
    for input in job.gestures.release_all() {
        job.source.pointer(input);
    }
    end
}

async fn run<S>(ws: &mut WebSocketStream<S>, job: &mut Job, wifi: bool) -> StreamEnd
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut touches = TouchStats::default();
    let mut flow = Flow::default();
    let fps = job.format.fps;
    let mut misses = Misses::new(fps);
    let mut rate = wifi.then(Adaptive::default);
    if let Some(rate) = &rate {
        job.source.set_bitrate(rate.kbps());
        tracing::info!(kbps = rate.kbps(), "second screen: Wi-Fi bitrate");
    }
    let mut second = tokio::time::interval(Duration::from_secs(1));
    second.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut stats = Stats::default();
    let mut notice = ScreenNotice::None;
    let mut last_progress = Instant::now();
    loop {
        if *job.stop.borrow() {
            let _ = ws.close(None).await;
            return StreamEnd::Stopped;
        }
        let stall_deadline = last_progress + STALL;
        tokio::select! {
            changed = job.stop.changed() => {
                if changed.is_err() || *job.stop.borrow() {
                    let _ = ws.close(None).await;
                    return StreamEnd::Stopped;
                }
            }
            message = ws.next() => match message {
                Some(Ok(WsMessage::Binary(bytes))) => match StreamFrame::decode(&bytes) {
                    Ok(StreamFrame::Ack { capture_us, .. }) => {
                        flow.acked(capture_us);
                        if flow.can_send() {
                            misses.freed(std::time::Instant::now());
                        }
                        stats.acked(capture_us);
                        last_progress = Instant::now();
                    }
                    Ok(StreamFrame::KeyFrameRequest) => job.source.request_key_frame(),
                    Ok(StreamFrame::Touch { action, finger, x, y, age_us }) => {
                        touches.touched(age_us);
                        for input in job.gestures.touch(action, finger, x, y, std::time::Instant::now()) {
                            job.source.pointer(input);
                        }
                    }
                    // A video frame or a notice from the tablet, or a kind
                    // from a newer tablet: ignored.
                    Ok(StreamFrame::Video { .. } | StreamFrame::Notice { .. }) | Err(_) => {}
                },
                Some(Ok(WsMessage::Close(_)) | Err(_)) | None => return StreamEnd::Closed,
                Some(Ok(_)) => {}
            },
            frame = job.source.next_frame(), if flow.can_send() => {
                let Some(frame) = frame else {
                    let _ = ws.close(None).await;
                    return StreamEnd::SourceEnded;
                };
                let bytes = StreamFrame::Video {
                    key_frame: frame.key_frame,
                    capture_us: frame.capture_us,
                    data: &frame.data,
                }
                .encode();
                if ws.send(WsMessage::binary(bytes)).await.is_err() {
                    return StreamEnd::Closed;
                }
                if flow.in_flight() == 0 {
                    last_progress = Instant::now();
                }
                flow.sent(frame.capture_us);
                if !flow.can_send() {
                    misses.full(std::time::Instant::now());
                }
                stats.sent(frame.capture_us, frame.encoded_at);
            }
            _ = second.tick() => {
                let missed = misses.take(std::time::Instant::now());
                if let Some(kbps) = rate.as_mut().and_then(|r| r.second(missed, fps)) {
                    tracing::info!(kbps, missed, "second screen: Wi-Fi bitrate changed");
                    job.source.set_bitrate(kbps);
                }
                let now = job.source.notice();
                if now != notice {
                    tracing::info!(notice = ?now, "second screen: notice to the tablet");
                    let bytes = StreamFrame::Notice { notice: now }.encode();
                    if ws.send(WsMessage::binary(bytes)).await.is_err() {
                        return StreamEnd::Closed;
                    }
                    notice = now;
                }
            }
            () = sleep_until_opt(job.gestures.deadline()), if job.gestures.deadline().is_some() => {
                for input in job.gestures.tick(std::time::Instant::now()) {
                    job.source.pointer(input);
                }
            }
            () = tokio::time::sleep_until(stall_deadline), if flow.in_flight() > 0 => {
                let _ = ws.close(None).await;
                return StreamEnd::Stalled;
            }
        }
    }
}

async fn sleep_until_opt(deadline: Option<std::time::Instant>) {
    if let Some(deadline) = deadline {
        tokio::time::sleep_until(deadline.into()).await;
    }
}
