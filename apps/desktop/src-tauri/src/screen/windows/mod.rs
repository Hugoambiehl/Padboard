//! The screen on Windows (#20): Desktop Duplication (DXGI) of the main
//! monitor, made into the stream's picture and encoded in H.264; touches
//! as mouse input with `SendInput` (absolute, on the virtual desktop).
//! Mirrors the main monitor until the extended screen (Virtual Display
//! Driver, step 4).
//!
//! The GPU path first: the device is made on the card showing the main
//! monitor (`capture.rs`), its video processor scales and converts to
//! NV12 (`convert.rs`), its own encoder (NVENC, Quick Sync, AMF through
//! Media Foundation, `encoder.rs`) takes the textures. Fallbacks, each
//! logged: Microsoft's software encoder (the GPU's picture read back),
//! then the conversion on the CPU (`picture.rs`). The first section 20
//! run (CPU conversion, software encoder) gave 15–19 frames/s on a video
//! for 80 % of a core.
//!
//! One thread owns the capture: it waits for the screen to change (at
//! most every `1/fps`), keeps the last picture, and lets a picture into
//! the encoder at most `fps` times a second ([`RateCap`]: the desktop is
//! composed at the fastest monitor's rate, 26.1) and only with a credit ([`ENCODER_AHEAD`], one back each time
//! the stream takes a frame), as the Linux source does. A picture held
//! back (no credit, or the hardware encoder has not asked for input)
//! waits for that, not for the screen, then the newest one goes. Where
//! the time goes is logged every second at DEBUG (`pace.rs`). A still screen
//! sends its last picture again every [`STILL`] (a key frame asked for
//! then still comes). A lost duplication (lock screen, UAC, mode change)
//! is made again until it works, the last picture repeated meanwhile, at
//! the monitor's new size if it changed.
//!
//! Not testable on the Linux development PC: the pure parts are in
//! `picture.rs` and `h264.rs`; this builds in CI's Windows job; the
//! Windows test plan (section 22) checks it on a real PC.

mod capture;
mod convert;
mod encoder;

use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use padboard_protocol::{ScreenNotice, VideoCodec};
use tokio::sync::mpsc;
use windows::Win32::Foundation::RECT;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264EncoderMFT, IMFTransform, MF_VERSION, MFSTARTUP_FULL, MFStartup,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};
use windows::core::w;

pub use self::capture::Monitor;
use self::capture::{Duplication, Gpu};
use self::convert::Converter;
use self::encoder::{Encoder, Hardware, Output, Software};
use super::pace::{self, Pace};
use super::picture::{self, Fit};
use super::rate_cap::RateCap;
use super::touch::{Button, Pointer};
use super::{ENCODER_AHEAD, EncodedFrame, FrameSource, StreamFormat};

/// Pictures in the encoder ahead of the stream: [`ENCODER_AHEAD`], or
/// `PADBOARD_SCREEN_AHEAD` (1 to 8), a test setting read once from the
/// environment, to try another GPU's encoder (Intel and AMD MFTs may
/// hold a different number of frames; Windows test plan section 23).
fn ahead() -> usize {
    static AHEAD: OnceLock<usize> = OnceLock::new();
    *AHEAD.get_or_init(|| {
        std::env::var("PADBOARD_SCREEN_AHEAD")
            .ok()
            .and_then(|v| v.trim().parse::<usize>().ok())
            .map_or(ENCODER_AHEAD, |n| n.clamp(1, 8))
    })
}

/// How often the pace of the capture is logged (DEBUG).
const PACE_EVERY: Duration = Duration::from_secs(1);

/// A still screen's last picture is sent again this often.
const STILL: Duration = Duration::from_millis(500);

/// Waits between attempts to duplicate the monitor again: doubled from
/// the first to the last.
const RETRY_FIRST: Duration = Duration::from_millis(100);
const RETRY_LAST: Duration = Duration::from_secs(1);
/// How long the captured monitor may be missing from the desktop before
/// the tablet is told (Windows test plan 26.1: Win+P « PC screen only »
/// left the tablet frozen on its last picture with no explanation).
const GONE_AFTER: Duration = Duration::from_secs(3);

/// How often a live capture of VDD's monitor checks it is still VDD's
/// own screen: a topology change that keeps the duplication alive must
/// never leave a physical monitor or a copy captured (28.4).
const VDD_CHECK_EVERY: Duration = Duration::from_secs(1);

/// Wheel units per pixel the fingers moved (120 = one notch, every 40 px).
const WHEEL_PER_PIXEL: f64 = 3.0;

/// What this PC has for the second screen, logged once at launch.
#[derive(Debug, Clone, Default)]
struct Equipment {
    /// The card showing the main monitor.
    gpu: Option<String>,
    /// Its video processor converts BGRA to NV12.
    gpu_conversion: bool,
    /// Its hardware H.264 encoders.
    hardware: Vec<String>,
    /// Microsoft's software encoder is there (not on Windows N without
    /// the Media Feature Pack).
    software: bool,
}

/// Media Foundation's DLL is there: missing from Windows N without the
/// Media Feature Pack. It is delay-loaded (`build.rs`): calling it while
/// missing would crash, so every use checks this first.
fn media_foundation() -> bool {
    static PRESENT: OnceLock<bool> = OnceLock::new();
    *PRESENT.get_or_init(|| {
        // SAFETY: loads a system DLL by name from System32 only; kept
        // loaded for the process's life.
        let loaded =
            unsafe { LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if let Err(e) = &loaded {
            tracing::warn!(error = %e, "second screen: Media Foundation is missing (Windows N without the Media Feature Pack?)");
        }
        loaded.is_ok()
    })
}

fn equipment() -> &'static Equipment {
    static EQUIPMENT: OnceLock<Equipment> = OnceLock::new();
    EQUIPMENT.get_or_init(|| {
        if !media_foundation() {
            return Equipment::default();
        }
        // COM on a thread of its own: the caller's apartment is unknown.
        let found = std::thread::spawn(|| {
            com_init();
            // SAFETY: Media Foundation's start-up, balanced by the
            // process's end.
            let _ = unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) };
            // SAFETY: COM is initialised on this thread.
            let software = unsafe {
                CoCreateInstance::<_, IMFTransform>(
                    &CLSID_MSH264EncoderMFT,
                    None,
                    CLSCTX_INPROC_SERVER,
                )
            }
            .is_ok();
            let mut found = Equipment {
                software,
                ..Equipment::default()
            };
            match Gpu::main_monitor() {
                Ok(gpu) => {
                    found.gpu_conversion = gpu.video && convert::Converter::new(&gpu, probe()).kind() == "gpu";
                    found.hardware = encoder::hardware_names(Some(&gpu));
                    found.gpu = Some(gpu.name);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "second screen: no graphics card for the main monitor");
                    found.hardware = encoder::hardware_names(None);
                }
            }
            found
        })
        .join()
        .unwrap_or_default();
        tracing::info!(
            gpu = found.gpu.as_deref().unwrap_or("?"),
            gpu_conversion = found.gpu_conversion,
            hardware = ?found.hardware,
            software = found.software,
            "second screen encoders"
        );
        found
    })
}

/// The SM-T580's format, to check what the card can do at launch.
fn probe() -> StreamFormat {
    StreamFormat {
        codec: VideoCodec::H264,
        width: 1728,
        height: 1080,
        fps: super::format::FPS,
    }
}

/// What the PC can encode: H.264 with the card's encoder or Microsoft's
/// (missing from Windows N editions without the Media Feature Pack).
#[must_use]
pub fn encoders() -> Vec<VideoCodec> {
    let found = equipment();
    if found.software || (found.gpu_conversion && !found.hardware.is_empty()) {
        vec![VideoCodec::H264]
    } else {
        Vec::new()
    }
}

fn com_init() {
    // SAFETY: plain initialisation; an already initialised thread answers
    // S_FALSE or a mode change error, both harmless here.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// Where the captured monitor is and where it lands in the picture, for
/// the pointer (changes when the duplication comes back at another size).
#[derive(Debug, Clone, Copy)]
struct Geometry {
    monitor: RECT,
    fit: Fit,
}

impl Geometry {
    fn of(duplication: &Duplication, format: StreamFormat) -> Self {
        let (w, h) = duplication.size();
        Self {
            monitor: duplication.monitor,
            fit: picture::fit(w, h, format.width, format.height),
        }
    }
}

/// The main monitor, captured and encoded on a thread of its own.
pub struct DuplicationSource {
    frames: mpsc::UnboundedReceiver<Option<EncodedFrame>>,
    credits: Arc<AtomicUsize>,
    key_frame: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    pointer: Option<std::sync::mpsc::Sender<Pointer>>,
    /// The bitrate the stream wants (kbit/s), applied by the capture loop.
    kbps: Arc<AtomicU32>,
    pace: Arc<Pace>,
    /// When a credit last came back (µs since `epoch`), and the wake-up
    /// of a capture loop waiting for it.
    epoch: Instant,
    credit_at: Arc<AtomicU64>,
    wake: std::sync::mpsc::Sender<()>,
    /// When the stream last took a frame, and when it started asking for
    /// the current one (kept across cancelled calls).
    given: Option<Instant>,
    asked: Option<Instant>,
    /// The captured monitor has been missing from the desktop for
    /// [`GONE_AFTER`] (set by the capture loop).
    gone: Arc<AtomicBool>,
}

impl std::fmt::Debug for DuplicationSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DuplicationSource").finish_non_exhaustive()
    }
}

impl DuplicationSource {
    /// Starts capturing; with `pointer`, touches move the mouse on the
    /// captured monitor.
    ///
    /// # Errors
    /// No Direct3D device, no duplication (another app holds it, a
    /// secure desktop), or no encoder.
    pub fn start(format: StreamFormat, pointer: bool, monitor: Monitor) -> Result<Self, String> {
        let credits = Arc::new(AtomicUsize::new(ahead()));
        let key_frame = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let pace = Arc::new(Pace::default());
        let kbps = Arc::new(AtomicU32::new(encoder::KBPS));
        let epoch = Instant::now();
        let credit_at = Arc::new(AtomicU64::new(0));
        let gone = Arc::new(AtomicBool::new(false));
        let (frames_tx, frames) = mpsc::unbounded_channel();
        let (ready_tx, ready) = std::sync::mpsc::channel();
        let (wake, woken) = std::sync::mpsc::channel();
        let shared = Shared {
            out: Output {
                frames: frames_tx,
                credits: Arc::clone(&credits),
                wake: wake.clone(),
                pace: Arc::clone(&pace),
            },
            key_frame: Arc::clone(&key_frame),
            stop: Arc::clone(&stop),
            kbps: Arc::clone(&kbps),
            epoch,
            credit_at: Arc::clone(&credit_at),
            monitor,
            gone: Arc::clone(&gone),
        };
        std::thread::Builder::new()
            .name("screen-capture".into())
            .spawn(move || capture_thread(format, &shared, &woken, &ready_tx))
            .map_err(|e| e.to_string())?;
        let geometry = ready
            .recv()
            .map_err(|_| "the capture thread ended".to_owned())??;
        let pointer = if pointer {
            Some(pointer_thread(geometry, format)?)
        } else {
            None
        };
        Ok(Self {
            frames,
            credits,
            key_frame,
            stop,
            pointer,
            kbps,
            pace,
            epoch,
            credit_at,
            wake,
            given: None,
            asked: None,
            gone,
        })
    }
}

impl Drop for DuplicationSource {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        tracing::info!("second screen: Windows capture stopped");
    }
}

impl FrameSource for DuplicationSource {
    fn next_frame(&mut self) -> Pin<Box<dyn Future<Output = Option<EncodedFrame>> + Send + '_>> {
        Box::pin(async move {
            let asked = *self.asked.get_or_insert_with(Instant::now);
            if let Some(given) = self.given.take() {
                pace::add_time(&self.pace.stream_gap_us, asked - given);
            }
            let frame = self.frames.recv().await.flatten()?;
            self.asked = None;
            pace::add_time(&self.pace.starved_us, asked.elapsed());
            pace::add(&self.pace.taken, 1);
            self.given = Some(Instant::now());
            self.credits.fetch_add(1, Ordering::AcqRel);
            self.credit_at
                .store(micros(self.epoch.elapsed()), Ordering::Release);
            let _ = self.wake.send(());
            Some(frame)
        })
    }

    fn request_key_frame(&mut self) {
        self.key_frame.store(true, Ordering::Release);
    }

    fn set_bitrate(&mut self, kbps: u32) {
        self.kbps.store(kbps, Ordering::Release);
    }

    fn notice(&self) -> ScreenNotice {
        if self.gone.load(Ordering::Acquire) {
            ScreenNotice::DisplayGone
        } else {
            ScreenNotice::None
        }
    }

    fn pointer(&mut self, input: Pointer) {
        if let Some(pointer) = &self.pointer {
            let _ = pointer.send(input);
        }
    }
}

fn micros(time: Duration) -> u64 {
    u64::try_from(time.as_micros()).unwrap_or(u64::MAX)
}

/// What the capture thread shares with the source.
struct Shared {
    out: Output,
    key_frame: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    /// The bitrate the stream wants (kbit/s).
    kbps: Arc<AtomicU32>,
    /// Capture times count from here.
    epoch: Instant,
    /// When a credit last came back (µs since `epoch`).
    credit_at: Arc<AtomicU64>,
    /// The monitor captured.
    monitor: Monitor,
    /// It has been missing from the desktop for [`GONE_AFTER`].
    gone: Arc<AtomicBool>,
}

impl Shared {
    fn take_credit(&self) -> bool {
        encoder::take_one(&self.out.credits)
    }
}

type Ready = std::sync::mpsc::Sender<Result<Arc<Mutex<Geometry>>, String>>;

fn capture_thread(
    format: StreamFormat,
    shared: &Shared,
    woken: &std::sync::mpsc::Receiver<()>,
    ready: &Ready,
) {
    if !media_foundation() {
        let _ = ready.send(Err(
            "Media Foundation is missing: install the Media Feature Pack (Windows N)".to_owned(),
        ));
        return;
    }
    com_init();
    // SAFETY: Media Foundation's start-up, balanced by the process's end.
    if let Err(e) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) } {
        let _ = ready.send(Err(format!("Media Foundation: {e}")));
        return;
    }
    match Pipeline::start(format, shared) {
        Ok(mut pipeline) => {
            let _ = ready.send(Ok(Arc::clone(&pipeline.geometry)));
            pipeline.run(shared, woken);
        }
        Err(e) => {
            let _ = ready.send(Err(e));
        }
    }
    let _ = shared.out.frames.send(None);
}

/// Attempts to duplicate the monitor again after it was lost.
#[derive(Debug)]
struct Retry {
    since: Instant,
    attempts: u32,
    wait: Duration,
    next: Instant,
    last_log: Instant,
}

impl Retry {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            since: now,
            attempts: 0,
            wait: RETRY_FIRST,
            next: now + RETRY_FIRST,
            last_log: now,
        }
    }

    fn failed(&mut self, error: &windows::core::Error) {
        self.attempts += 1;
        if self.attempts == 1 || self.last_log.elapsed() >= Duration::from_secs(30) {
            self.last_log = Instant::now();
            tracing::info!(
                attempts = self.attempts,
                waited_s = self.since.elapsed().as_secs(),
                error = %error,
                "second screen: screen not back yet (lock screen, UAC?), trying again"
            );
        }
        self.wait = (self.wait * 2).min(RETRY_LAST);
        self.next = Instant::now() + self.wait;
    }
}

/// The capture, its conversion and its encoder.
struct Pipeline {
    format: StreamFormat,
    monitor: Monitor,
    gpu: Gpu,
    /// `None` while lost (being made again).
    duplication: Option<Duplication>,
    retry: Retry,
    converter: Converter,
    encoder: Encoder,
    geometry: Arc<Mutex<Geometry>>,
    /// The pointer last seen (kept while the duplication is lost).
    pointer: Option<(i32, i32)>,
    /// The encoder's bitrate (kbit/s).
    kbps: u32,
    pace: Arc<Pace>,
    /// Since when the captured monitor is missing from the desktop.
    missing: Option<Instant>,
    /// When VDD's monitor was last checked ([`VDD_CHECK_EVERY`]).
    vdd_checked: Instant,
    gone: Arc<AtomicBool>,
}

/// Why a picture due to be sent waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Blocked {
    /// The stream's frame rate: too soon after the last frame.
    Rate,
    /// No credit: the stream has not taken the frames encoded before.
    Credit,
    /// The hardware encoder has not asked for input.
    Encoder,
}

impl Pipeline {
    fn start(format: StreamFormat, shared: &Shared) -> Result<Self, String> {
        let gpu = Gpu::for_monitor(&shared.monitor).map_err(|e| format!("graphics card: {e}"))?;
        let duplication =
            Duplication::new(&gpu, &shared.monitor).map_err(|e| format!("screen capture: {e}"))?;
        let converter = Converter::new(&gpu, format);
        let hardware = match converter {
            Converter::Gpu(_) => Hardware::start(&gpu, format, &shared.out),
            Converter::Cpu(_) => None,
        };
        let encoder = match hardware {
            Some(hardware) => Encoder::Hardware(hardware),
            None => Encoder::Software(
                Software::new(format, shared.out.clone())
                    .map_err(|e| format!("H.264 encoder: {e}"))?,
            ),
        };
        let geometry = Arc::new(Mutex::new(Geometry::of(&duplication, format)));
        tracing::info!(
            ?format,
            gpu = gpu.name,
            conversion = converter.kind(),
            encoder = encoder.name(),
            hardware = encoder.is_hardware(),
            ahead = ahead(),
            monitor = ?shared.monitor,
            "second screen: Windows capture started"
        );
        Ok(Self {
            format,
            monitor: shared.monitor.clone(),
            gpu,
            duplication: Some(duplication),
            retry: Retry::new(),
            converter,
            encoder,
            geometry,
            pointer: None,
            kbps: encoder::KBPS,
            pace: Arc::clone(&shared.out.pace),
            missing: None,
            vdd_checked: Instant::now(),
            gone: Arc::clone(&shared.gone),
        })
    }

    fn run(&mut self, shared: &Shared, woken: &std::sync::mpsc::Receiver<()>) {
        let frame_time = Duration::from_secs(1) / self.format.fps.max(1);
        let mut have_picture = false;
        let mut changed = false;
        let mut last_sent = Instant::now();
        // A captured picture not encoded yet, and what holds it back.
        let mut unsent = false;
        let mut blocked: Option<Blocked> = None;
        let mut cap = RateCap::new(self.format.fps);
        let mut report = Instant::now();
        while !shared.stop.load(Ordering::Acquire) {
            if report.elapsed() >= PACE_EVERY {
                let counts = self.pace.take();
                if !counts.is_idle() {
                    counts.log(report.elapsed());
                }
                report = Instant::now();
            }
            // Held back: wait for what holds it (a credit, the encoder's
            // request), then take the newest picture without waiting.
            // Waiting for the screen instead left the encoder's request
            // unanswered up to a frame time: 13.6 fps on a 60 fps video
            // (Windows test plan 23.1).
            let timeout = if blocked == Some(Blocked::Rate) {
                // Only time holds it: then the newest picture goes.
                let idle = Instant::now();
                std::thread::sleep(cap.wait(idle));
                pace::add_time(&self.pace.idle_us, idle.elapsed());
                Duration::ZERO
            } else if blocked.is_some() {
                let idle = Instant::now();
                let _ = woken.recv_timeout(frame_time);
                while woken.try_recv().is_ok() {}
                pace::add_time(&self.pace.idle_us, idle.elapsed());
                Duration::ZERO
            } else {
                frame_time
            };
            match self.capture(timeout) {
                Ok(Some(frame)) => {
                    if frame.picture {
                        if unsent {
                            match blocked {
                                Some(Blocked::Credit) => pace::add(&self.pace.skipped_credit, 1),
                                Some(Blocked::Encoder) => {
                                    pace::add(&self.pace.skipped_encoder, 1);
                                }
                                // Replaced by a newer picture before its time: expected.
                                Some(Blocked::Rate) | None => {}
                            }
                        }
                        unsent = true;
                    }
                    have_picture |= frame.picture;
                    changed |= frame.picture || frame.pointer;
                }
                Ok(None) => {}
                Err(e) => {
                    tracing::warn!(error = %e, "second screen: graphics card lost, stream ended");
                    return;
                }
            }
            if let Some(held) = self.encoder.broken() {
                if !self.software(shared, held) {
                    return;
                }
                continue;
            }
            if !have_picture || !(changed || last_sent.elapsed() >= STILL) {
                blocked = None;
                continue;
            }
            if !cap.wait(Instant::now()).is_zero() {
                blocked = Some(Blocked::Rate);
                continue;
            }
            if !self.encoder.ready() {
                blocked = Some(Blocked::Encoder);
                continue;
            }
            if !shared.take_credit() {
                blocked = Some(Blocked::Credit);
                continue;
            }
            if blocked == Some(Blocked::Credit) {
                // How long the credit that came back sat unused.
                let at =
                    shared.epoch + Duration::from_micros(shared.credit_at.load(Ordering::Acquire));
                pace::add(&self.pace.credit_late, 1);
                pace::add_time(&self.pace.credit_late_us, at.elapsed());
            }
            blocked = None;
            let kbps = shared.kbps.load(Ordering::Acquire);
            if kbps != self.kbps {
                let _ = self.encoder.set_bitrate(kbps);
                self.kbps = kbps;
            }
            let force = shared.key_frame.swap(false, Ordering::AcqRel);
            let capture_us = micros(shared.epoch.elapsed());
            let texture = self.encoder.is_hardware();
            let converting = Instant::now();
            let result = match self.converter.render(&self.gpu, self.pointer, texture) {
                Ok(picture) => {
                    pace::add_time(&self.pace.convert_us, converting.elapsed());
                    let encoding = Instant::now();
                    let result = self.encoder.encode(picture, capture_us, force);
                    pace::add_time(&self.pace.encode_us, encoding.elapsed());
                    result
                }
                Err(e) => Err(format!("conversion: {e}")),
            };
            if let Err(e) = result {
                shared.out.credits.fetch_add(1, Ordering::AcqRel);
                if self.encoder.is_hardware() {
                    tracing::warn!(error = e, "second screen: hardware encoding failed");
                    if !self.software(shared, 0) {
                        return;
                    }
                    continue;
                }
                tracing::warn!(error = e, "second screen: encoding failed");
                return;
            }
            pace::add(&self.pace.encoded, 1);
            cap.sent(Instant::now());
            unsent = false;
            changed = false;
            last_sent = Instant::now();
        }
    }

    /// Waits for the screen, or makes the lost duplication again when its
    /// time comes. `Err`: the device is gone.
    fn capture(&mut self, timeout: Duration) -> windows::core::Result<Option<capture::Frame>> {
        let frame_time = Duration::from_secs(1) / self.format.fps.max(1);
        self.check_vdd();
        let Some(duplication) = &mut self.duplication else {
            let now = Instant::now();
            if now < self.retry.next {
                std::thread::sleep((self.retry.next - now).min(frame_time));
                return Ok(None);
            }
            match Duplication::new(&self.gpu, &self.monitor) {
                Ok(duplication) => {
                    tracing::info!(
                        attempts = self.retry.attempts + 1,
                        after_ms = self.retry.since.elapsed().as_millis(),
                        "second screen: screen captured again"
                    );
                    *self.geometry.lock().unwrap_or_else(PoisonError::into_inner) =
                        Geometry::of(&duplication, self.format);
                    self.duplication = Some(duplication);
                    self.missing = None;
                    if self.gone.swap(false, Ordering::AcqRel) {
                        tracing::info!(
                            "second screen: the captured monitor is back on the desktop"
                        );
                    }
                }
                Err(e) if capture::device_lost(&e) => return Err(e),
                Err(e) => {
                    self.retry.failed(&e);
                    self.missing_check(&e);
                }
            }
            return Ok(None);
        };
        let (gpu, converter) = (&self.gpu, &mut self.converter);
        let waiting = Instant::now();
        let result = duplication.next(timeout, |texture, desc| converter.take(gpu, texture, desc));
        pace::add_time(&self.pace.acquire_us, waiting.elapsed());
        match result {
            Ok(frame) => {
                match &frame {
                    Some(frame) => {
                        pace::add(&self.pace.acquired, 1);
                        if frame.picture {
                            pace::add(&self.pace.pictures, 1);
                            pace::add(&self.pace.accumulated, u64::from(frame.accumulated));
                        }
                    }
                    None if !timeout.is_zero() => pace::add(&self.pace.timeouts, 1),
                    None => {}
                }
                self.pointer = duplication.pointer;
                if let Some(shape) = duplication.take_shape() {
                    self.converter.set_shape(shape);
                }
                Ok(frame)
            }
            Err(e) if capture::device_lost(&e) => Err(e),
            Err(e) => {
                // Lost (DXGI_ERROR_ACCESS_LOST: mode change, lock screen,
                // UAC) or unusable: never used again, made anew.
                tracing::info!(error = %e, "second screen: duplication lost, starting it again");
                self.duplication = None;
                self.retry = Retry::new();
                Ok(None)
            }
        }
    }

    /// While VDD's monitor is captured: drops the duplication when that
    /// output is no longer VDD's own screen (a copy, another monitor under
    /// its old GDI name), so it is looked up again; meanwhile the tablet
    /// keeps the last picture, then is told after [`GONE_AFTER`].
    fn check_vdd(&mut self) {
        if self.monitor != Monitor::Vdd || self.vdd_checked.elapsed() < VDD_CHECK_EVERY {
            return;
        }
        self.vdd_checked = Instant::now();
        let Some(duplication) = &self.duplication else {
            return;
        };
        let now = crate::vdd::windows::ccd::vdd_now();
        if let crate::vdd::windows::ccd::VddNow::Extended(name) = &now
            && name.eq_ignore_ascii_case(&duplication.output_name)
        {
            return;
        }
        tracing::info!(
            captured = %duplication.output_name,
            ?now,
            "second screen: the captured output is no longer VDD's own screen, looking it up again"
        );
        self.duplication = None;
        self.retry = Retry::new();
    }

    /// After a failed attempt: a monitor missing from the desktop, or
    /// VDD's copying another one (not the lock screen), for
    /// [`GONE_AFTER`] is reported to the tablet. VDD's is looked up
    /// again by its device path at each attempt ([`capture::Monitor::Vdd`]).
    fn missing_check(&mut self, e: &windows::core::Error) {
        if !capture::gone(e) {
            self.missing = None;
            return;
        }
        let since = *self.missing.get_or_insert_with(Instant::now);
        if since.elapsed() >= GONE_AFTER && !self.gone.swap(true, Ordering::AcqRel) {
            tracing::warn!(
                monitor = ?self.monitor,
                error = %e,
                "second screen: the captured monitor is no longer on the desktop or is a copy (Win+P, Settings?): telling the tablet"
            );
        }
    }

    /// Replaces the hardware encoder with the software one (the GPU's
    /// picture read back); `held` pictures it kept give their credits
    /// back. `false`: none could start.
    fn software(&mut self, shared: &Shared, held: usize) -> bool {
        shared.out.credits.fetch_add(held, Ordering::AcqRel);
        match Software::new(self.format, shared.out.clone()) {
            Ok(software) => {
                tracing::warn!(
                    from = self.encoder.name(),
                    "second screen: the software encoder takes over"
                );
                self.encoder = Encoder::Software(software);
                // It starts at the usual rate: the stream's comes next.
                self.kbps = encoder::KBPS;
                true
            }
            Err(e) => {
                tracing::warn!(error = %e, "second screen: no encoder left, stream ended");
                false
            }
        }
    }
}

/// Moves the mouse on the captured monitor with `SendInput`, on a thread
/// of its own; ends with the source.
fn pointer_thread(
    geometry: Arc<Mutex<Geometry>>,
    format: StreamFormat,
) -> Result<std::sync::mpsc::Sender<Pointer>, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Pointer>();
    std::thread::Builder::new()
        .name("screen-pointer".into())
        .spawn(move || {
            let (mut wheel, mut hwheel) = (0.0_f64, 0.0_f64);
            for input in rx {
                let Geometry { monitor, fit } =
                    *geometry.lock().unwrap_or_else(PoisonError::into_inner);
                let (flags, dx, dy, data) = match input {
                    Pointer::MoveTo { x, y } => {
                        let (sx, sy) = picture::to_screen(x, y, fit, format.width, format.height);
                        let (ax, ay) = absolute(monitor, sx, sy);
                        (
                            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
                            ax,
                            ay,
                            0,
                        )
                    }
                    Pointer::Press(Button::Left) => (MOUSEEVENTF_LEFTDOWN, 0, 0, 0),
                    Pointer::Release(Button::Left) => (MOUSEEVENTF_LEFTUP, 0, 0, 0),
                    Pointer::Press(Button::Right) => (MOUSEEVENTF_RIGHTDOWN, 0, 0, 0),
                    Pointer::Release(Button::Right) => (MOUSEEVENTF_RIGHTUP, 0, 0, 0),
                    Pointer::Scroll { dx, dy } => {
                        // The content follows the fingers: down = wheel up.
                        wheel += dy * f64::from(fit.height) * WHEEL_PER_PIXEL;
                        hwheel -= dx * f64::from(fit.width) * WHEEL_PER_PIXEL;
                        let (v, h) = (wheel.trunc(), hwheel.trunc());
                        wheel -= v;
                        hwheel -= h;
                        if v != 0.0 {
                            send(MOUSEEVENTF_WHEEL, 0, 0, v as i32 as u32);
                        }
                        if h != 0.0 {
                            send(MOUSEEVENTF_HWHEEL, 0, 0, h as i32 as u32);
                        }
                        continue;
                    }
                };
                send(flags, dx, dy, data);
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(tx)
}

/// A point of `monitor` (0 to 1) in `SendInput`'s absolute coordinates on
/// the virtual desktop (0 to 65535 across all monitors).
fn absolute(monitor: RECT, x: f64, y: f64) -> (i32, i32) {
    // SAFETY: plain metric queries.
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(2),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(2),
        )
    };
    let px = f64::from(monitor.left) + x * f64::from(monitor.right - monitor.left - 1);
    let py = f64::from(monitor.top) + y * f64::from(monitor.bottom - monitor.top - 1);
    (
        ((px - f64::from(vx)) * 65535.0 / f64::from(vw - 1)).round() as i32,
        ((py - f64::from(vy)) * 65535.0 / f64::from(vh - 1)).round() as i32,
    )
}

fn send(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: u32) {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    // SAFETY: one well-formed input.
    let sent = unsafe { SendInput(&[input], std::mem::size_of::<INPUT>() as i32) };
    if sent == 0 {
        tracing::debug!("second screen: SendInput refused (an elevated window has the focus?)");
    }
}

#[cfg(test)]
mod tests;
