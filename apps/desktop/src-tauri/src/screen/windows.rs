//! The screen on Windows (#20): Desktop Duplication (DXGI) of the main
//! monitor, made into the stream's picture on the CPU (`picture.rs`:
//! scaled to fit, NV12, the pointer drawn), encoded in H.264 by Media
//! Foundation's encoder (software, synchronous, low latency mode, CBR);
//! touches as mouse input with `SendInput` (absolute, on the virtual
//! desktop). Mirrors the main monitor until the extended screen (Virtual
//! Display Driver, step 4).
//!
//! One thread owns the COM objects: it captures when the screen changes
//! (at most every `1/fps`), keeps the last picture, and lets a picture
//! into the encoder only with a credit ([`ENCODER_AHEAD`], one back each
//! time the stream takes a frame), as the Linux source does. A still
//! screen sends its last picture again every [`STILL`] (a key frame asked
//! for then still comes).
//!
//! Not testable on the Linux development PC: the pure parts are in
//! `picture.rs` and `h264.rs`; this builds in CI's Windows job; the
//! Windows test plan (section 20) checks it on a real PC.

use std::future::Future;
use std::mem::ManuallyDrop;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use padboard_protocol::VideoCodec;
use tokio::sync::mpsc;
use windows::Win32::Foundation::{HMODULE, RECT, VARIANT_TRUE};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, IDXGIDevice,
    IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264EncoderMFT, CODECAPI_AVEncCommonRateControlMode, CODECAPI_AVEncMPVGOPSize,
    CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFMediaType,
    IMFSample, IMFTransform, MF_E_TRANSFORM_NEED_MORE_INPUT, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MPEG_SEQUENCE_HEADER,
    MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_VERSION, MFCreateMediaType,
    MFCreateMemoryBuffer, MFCreateSample, MFMediaType_Video, MFSTARTUP_FULL,
    MFSampleExtension_CleanPoint, MFStartup, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_INFO,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFVideoFormat_H264, MFVideoFormat_NV12,
    MFVideoInterlace_Progressive, eAVEncCommonRateControlMode_CBR, eAVEncH264VProfile_Main,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_UI4};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSE_EVENT_FLAGS, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};
use windows::core::{Interface, Result as WinResult};

use super::h264::ParameterSets;
use super::picture::{self, Fit, Screen};
use super::touch::{Button, Pointer};
use super::{ENCODER_AHEAD, EncodedFrame, FrameSource, StreamFormat};

/// Bitrate over USB (as on Linux).
const KBPS: u32 = 12_000;

/// A still screen's last picture is sent again this often.
const STILL: Duration = Duration::from_millis(500);

/// Wheel units per pixel the fingers moved (120 = one notch, every 40 px).
const WHEEL_PER_PIXEL: f64 = 3.0;

/// What the PC can encode: H.264 when Media Foundation's encoder is
/// there (missing from Windows N editions without the Media Feature
/// Pack).
#[must_use]
pub fn encoders() -> Vec<VideoCodec> {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    let available = *AVAILABLE.get_or_init(|| {
        // COM on a thread of its own: the caller's apartment is unknown.
        std::thread::spawn(|| {
            com_init();
            // SAFETY: COM is initialised on this thread.
            unsafe {
                CoCreateInstance::<_, IMFTransform>(
                    &CLSID_MSH264EncoderMFT,
                    None,
                    CLSCTX_INPROC_SERVER,
                )
            }
            .is_ok()
        })
        .join()
        .unwrap_or(false)
    });
    if available {
        vec![VideoCodec::H264]
    } else {
        Vec::new()
    }
}

/// What to install when [`encoders`] is empty.
#[must_use]
pub fn missing() -> Vec<&'static str> {
    vec!["Media Feature Pack (Windows N)"]
}

fn com_init() {
    // SAFETY: plain initialisation; an already initialised thread answers
    // S_FALSE or a mode change error, both harmless here.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// The main monitor, captured and encoded on a thread of its own.
pub struct DuplicationSource {
    frames: mpsc::UnboundedReceiver<Option<EncodedFrame>>,
    credits: Arc<AtomicUsize>,
    key_frame: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    pointer: Option<std::sync::mpsc::Sender<Pointer>>,
}

impl DuplicationSource {
    /// Starts capturing; with `pointer`, touches move the mouse on the
    /// captured monitor.
    ///
    /// # Errors
    /// No Direct3D device, no duplication (another app holds it, a
    /// secure desktop), or no encoder.
    pub fn start(format: StreamFormat, pointer: bool) -> Result<Self, String> {
        let credits = Arc::new(AtomicUsize::new(ENCODER_AHEAD));
        let key_frame = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (frames_tx, frames) = mpsc::unbounded_channel();
        let (ready_tx, ready) = std::sync::mpsc::channel::<Result<(RECT, Fit), String>>();
        let shared = Shared {
            credits: Arc::clone(&credits),
            key_frame: Arc::clone(&key_frame),
            stop: Arc::clone(&stop),
            frames: frames_tx,
        };
        std::thread::Builder::new()
            .name("screen-capture".into())
            .spawn(move || capture_loop(format, &shared, &ready_tx))
            .map_err(|e| e.to_string())?;
        let (monitor, fit) = ready
            .recv()
            .map_err(|_| "the capture thread ended".to_owned())??;
        let pointer = if pointer {
            Some(pointer_thread(monitor, fit, format)?)
        } else {
            None
        };
        tracing::info!(
            ?format,
            pointer = pointer.is_some(),
            "second screen: Windows capture started"
        );
        Ok(Self {
            frames,
            credits,
            key_frame,
            stop,
            pointer,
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
            let frame = self.frames.recv().await.flatten()?;
            self.credits.fetch_add(1, Ordering::AcqRel);
            Some(frame)
        })
    }

    fn request_key_frame(&mut self) {
        self.key_frame.store(true, Ordering::Release);
    }

    fn pointer(&mut self, input: Pointer) {
        if let Some(pointer) = &self.pointer {
            let _ = pointer.send(input);
        }
    }
}

/// What the capture thread shares with the source.
struct Shared {
    credits: Arc<AtomicUsize>,
    key_frame: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    frames: mpsc::UnboundedSender<Option<EncodedFrame>>,
}

impl Shared {
    fn take_credit(&self) -> bool {
        let mut current = self.credits.load(Ordering::Acquire);
        loop {
            if current == 0 {
                return false;
            }
            match self.credits.compare_exchange_weak(
                current,
                current - 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(now) => current = now,
            }
        }
    }
}

fn capture_loop(
    format: StreamFormat,
    shared: &Shared,
    ready: &std::sync::mpsc::Sender<Result<(RECT, Fit), String>>,
) {
    com_init();
    // SAFETY: Media Foundation's start-up, balanced by the process's end.
    if let Err(e) = unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) } {
        let _ = ready.send(Err(format!("Media Foundation: {e}")));
        return;
    }
    let mut capture = match Capture::new() {
        Ok(capture) => capture,
        Err(e) => {
            let _ = ready.send(Err(format!("screen capture: {e}")));
            return;
        }
    };
    let mut encoder = match Encoder::new(format) {
        Ok(encoder) => encoder,
        Err(e) => {
            let _ = ready.send(Err(format!("H.264 encoder: {e}")));
            return;
        }
    };
    let fit = picture::fit(capture.width, capture.height, format.width, format.height);
    let _ = ready.send(Ok((capture.monitor, fit)));

    let started = Instant::now();
    let frame_time = Duration::from_secs(1) / format.fps.max(1);
    let mut nv12 = Vec::new();
    let mut have_picture = false;
    let mut changed = false;
    let mut last_sent = Instant::now();
    while !shared.stop.load(Ordering::Acquire) {
        match capture.next(frame_time, |screen| {
            picture::bgra_to_nv12(screen, format.width, format.height, fit, &mut nv12);
        }) {
            Ok(Some(_)) => {
                have_picture = true;
                changed = true;
            }
            Ok(None) => {}
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                // Mode change, secure desktop (UAC, lock screen): again.
                tracing::info!("second screen: duplication lost, starting it again");
                std::thread::sleep(Duration::from_millis(200));
                match Capture::new() {
                    Ok(again) => capture = again,
                    Err(e) => {
                        tracing::debug!(error = %e, "second screen: duplication not back yet")
                    }
                }
                continue;
            }
            Err(e) => {
                tracing::warn!(error = %e, "second screen: capture failed");
                break;
            }
        }
        if !have_picture || !(changed || last_sent.elapsed() >= STILL) || !shared.take_credit() {
            continue;
        }
        let mut frame = nv12.clone();
        if let Some((x, y)) = capture.pointer {
            let px = i64::from(fit.x)
                + i64::from(x) * i64::from(fit.width) / i64::from(capture.width.max(1));
            let py = i64::from(fit.y)
                + i64::from(y) * i64::from(fit.height) / i64::from(capture.height.max(1));
            picture::draw_pointer(&mut frame, format.width, format.height, px, py);
        }
        let force = shared.key_frame.swap(false, Ordering::AcqRel);
        let capture_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        match encoder.encode(&frame, capture_us, force) {
            Ok(units) => {
                if units.is_empty() {
                    // Kept inside the encoder: its credit comes back now.
                    shared.credits.fetch_add(1, Ordering::AcqRel);
                }
                for (data, key_frame) in units {
                    let encoded = EncodedFrame {
                        key_frame,
                        capture_us,
                        encoded_at: std::time::Instant::now(),
                        data,
                    };
                    if shared.frames.send(Some(encoded)).is_err() {
                        return;
                    }
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "second screen: encoding failed");
                break;
            }
        }
        changed = false;
        last_sent = Instant::now();
    }
    let _ = shared.frames.send(None);
}

/// Desktop Duplication of the main monitor.
struct Capture {
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    duplication: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    width: u32,
    height: u32,
    /// Where the monitor is on the virtual desktop.
    monitor: RECT,
    /// The pointer on the monitor, when visible.
    pointer: Option<(i32, i32)>,
}

impl Capture {
    fn new() -> WinResult<Self> {
        let mut device = None;
        let mut context = None;
        // SAFETY: out pointers to locals, filled on success.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
        }
        let device: ID3D11Device = device.ok_or_else(windows::core::Error::empty)?;
        let context = context.ok_or_else(windows::core::Error::empty)?;
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: COM calls on live interfaces.
        let (duplication, monitor) = unsafe {
            let adapter = dxgi.GetAdapter()?;
            // Output 0: the main monitor (the extended screen comes with VDD).
            let output = adapter.EnumOutputs(0)?;
            let monitor = output.GetDesc()?.DesktopCoordinates;
            let output: IDXGIOutput1 = output.cast()?;
            (output.DuplicateOutput(&device)?, monitor)
        };
        let width = u32::try_from(monitor.right - monitor.left).unwrap_or(0);
        let height = u32::try_from(monitor.bottom - monitor.top).unwrap_or(0);
        Ok(Self {
            context,
            device,
            duplication,
            staging: None,
            width,
            height,
            monitor,
            pointer: None,
        })
    }

    /// The next picture within `timeout`, handed to `convert` while
    /// mapped; `Ok(None)` when the screen did not change.
    fn next(
        &mut self,
        timeout: Duration,
        convert: impl FnOnce(Screen<'_>),
    ) -> WinResult<Option<()>> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        let wait = u32::try_from(timeout.as_millis())
            .unwrap_or(u32::MAX)
            .max(1);
        // SAFETY: out pointers to locals.
        match unsafe {
            self.duplication
                .AcquireNextFrame(wait, &mut info, &mut resource)
        } {
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        if info.LastMouseUpdateTime != 0 {
            self.pointer = info.PointerPosition.Visible.as_bool().then_some((
                info.PointerPosition.Position.x,
                info.PointerPosition.Position.y,
            ));
        }
        let result = if info.LastPresentTime == 0 {
            // Only the pointer moved: the same picture, a new pointer.
            Ok(Some(()))
        } else {
            self.copy(resource.as_ref(), convert)
        };
        // SAFETY: the frame acquired above.
        unsafe { self.duplication.ReleaseFrame()? };
        result
    }

    fn copy(
        &mut self,
        resource: Option<&IDXGIResource>,
        convert: impl FnOnce(Screen<'_>),
    ) -> WinResult<Option<()>> {
        let texture: ID3D11Texture2D = resource.ok_or_else(windows::core::Error::empty)?.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: out pointer to a local.
        unsafe { texture.GetDesc(&mut desc) };
        if self.staging.is_none() {
            let staging_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                BindFlags: 0,
                MiscFlags: 0,
                ..desc
            };
            let mut staging = None;
            // SAFETY: out pointer to a local.
            unsafe {
                self.device
                    .CreateTexture2D(&staging_desc, None, Some(&mut staging))?
            };
            self.staging = staging;
        }
        let staging = self
            .staging
            .as_ref()
            .ok_or_else(windows::core::Error::empty)?;
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: same size and format (the staging copy of `desc`); the
        // mapping is read within its row pitch and released right after.
        unsafe {
            self.context.CopyResource(staging, &texture);
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let stride = mapped.RowPitch as usize;
            let data = std::slice::from_raw_parts(
                mapped.pData.cast::<u8>(),
                stride * desc.Height as usize,
            );
            convert(Screen {
                data,
                width: desc.Width,
                height: desc.Height,
                stride,
            });
            self.context.Unmap(staging, 0);
        }
        Ok(Some(()))
    }
}

/// Media Foundation's H.264 encoder (software, synchronous).
struct Encoder {
    transform: IMFTransform,
    codec: ICodecAPI,
    output: MFT_OUTPUT_STREAM_INFO,
    sets: ParameterSets,
    frame_100ns: i64,
}

fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

fn variant_u32(value: u32) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: a plain VT_UI4 value in a zeroed VARIANT (nothing to free).
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_UI4;
        inner.Anonymous.ulVal = value;
    }
    variant
}

fn variant_true() -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: a plain VT_BOOL value in a zeroed VARIANT (nothing to free).
    unsafe {
        let inner = &mut *variant.Anonymous.Anonymous;
        inner.vt = VT_BOOL;
        inner.Anonymous.boolVal = VARIANT_TRUE;
    }
    variant
}

impl Encoder {
    fn new(format: StreamFormat) -> WinResult<Self> {
        let (w, h, fps) = (format.width, format.height, format.fps.max(1));
        // SAFETY: COM calls on live interfaces, on the thread that owns them.
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            let video = |subtype| -> WinResult<IMFMediaType> {
                let kind = MFCreateMediaType()?;
                kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
                kind.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h))?;
                kind.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
                kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
                kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
                Ok(kind)
            };
            // The output type first: the encoder lists inputs from it.
            let output = video(&MFVideoFormat_H264)?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, KBPS * 1000)?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
            transform.SetOutputType(0, &output, 0)?;
            transform.SetInputType(0, &video(&MFVideoFormat_NV12)?, 0)?;
            let codec: ICodecAPI = transform.cast()?;
            for (api, value, what) in [
                (&CODECAPI_AVLowLatencyMode, variant_true(), "low latency"),
                (
                    &CODECAPI_AVEncCommonRateControlMode,
                    variant_u32(eAVEncCommonRateControlMode_CBR.0 as u32),
                    "CBR",
                ),
                (&CODECAPI_AVEncMPVGOPSize, variant_u32(fps * 2), "GOP"),
            ] {
                if let Err(e) = codec.SetValue(api, &value) {
                    tracing::warn!(error = %e, setting = what, "second screen: the encoder refused a setting");
                }
            }
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let mut sets = ParameterSets::default();
            if let Ok(current) = transform.GetOutputCurrentType(0)
                && let Ok(size) = current.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)
            {
                let mut header = vec![0u8; size as usize];
                if current
                    .GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut header, None)
                    .is_ok()
                {
                    sets.remember(&header);
                }
            }
            let output = transform.GetOutputStreamInfo(0)?;
            Ok(Self {
                transform,
                codec,
                output,
                sets,
                frame_100ns: 10_000_000 / i64::from(fps),
            })
        }
    }

    /// Encodes one NV12 picture; the access units that came out, each
    /// with whether it is a key frame.
    fn encode(
        &mut self,
        nv12: &[u8],
        capture_us: u64,
        key_frame: bool,
    ) -> WinResult<Vec<(Vec<u8>, bool)>> {
        let mut out = Vec::new();
        // SAFETY: COM calls on live interfaces; buffers locked and
        // unlocked around plain copies within their lengths.
        unsafe {
            if key_frame {
                let _ = self
                    .codec
                    .SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &variant_u32(1));
            }
            let length = u32::try_from(nv12.len()).unwrap_or(u32::MAX);
            let buffer = MFCreateMemoryBuffer(length)?;
            let mut data = std::ptr::null_mut();
            buffer.Lock(&mut data, None, None)?;
            std::ptr::copy_nonoverlapping(nv12.as_ptr(), data, nv12.len());
            buffer.Unlock()?;
            buffer.SetCurrentLength(length)?;
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(
                i64::try_from(capture_us)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(10),
            )?;
            sample.SetSampleDuration(self.frame_100ns)?;
            self.transform.ProcessInput(0, &sample, 0)?;
            loop {
                let provided =
                    self.output.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
                let target: Option<IMFSample> = if provided {
                    None
                } else {
                    let sample = MFCreateSample()?;
                    sample.AddBuffer(&MFCreateMemoryBuffer(self.output.cbSize.max(length))?)?;
                    Some(sample)
                };
                let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                    dwStreamID: 0,
                    pSample: ManuallyDrop::new(target),
                    dwStatus: 0,
                    pEvents: ManuallyDrop::new(None),
                }];
                let mut status = 0;
                let result = self.transform.ProcessOutput(0, &mut buffers, &mut status);
                let produced = ManuallyDrop::take(&mut buffers[0].pSample);
                drop(ManuallyDrop::take(&mut buffers[0].pEvents));
                match result {
                    Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                    Err(e) => return Err(e),
                    Ok(()) => {}
                }
                let Some(produced) = produced else { break };
                let key = produced
                    .GetUINT32(&MFSampleExtension_CleanPoint)
                    .unwrap_or(0)
                    != 0;
                let contiguous = produced.ConvertToContiguousBuffer()?;
                let mut bytes = std::ptr::null_mut();
                let mut size = 0;
                contiguous.Lock(&mut bytes, None, Some(&mut size))?;
                let unit = std::slice::from_raw_parts(bytes, size as usize).to_vec();
                contiguous.Unlock()?;
                out.push((self.sets.complete(unit, key), key));
            }
        }
        Ok(out)
    }
}

/// Moves the mouse on the captured monitor with `SendInput`, on a thread
/// of its own; ends with the source.
fn pointer_thread(
    monitor: RECT,
    fit: Fit,
    format: StreamFormat,
) -> Result<std::sync::mpsc::Sender<Pointer>, String> {
    let (tx, rx) = std::sync::mpsc::channel::<Pointer>();
    std::thread::Builder::new()
        .name("screen-pointer".into())
        .spawn(move || {
            let (mut wheel, mut hwheel) = (0.0_f64, 0.0_f64);
            for input in rx {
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
mod tests {
    use super::*;

    /// Media Foundation's encoder (when this Windows has it: CI's Windows
    /// runner may not): a key frame first, with its parameter sets.
    #[test]
    fn the_encoder_makes_h264_with_parameter_sets() {
        if encoders().is_empty() {
            eprintln!("SKIPPED: no Media Foundation H.264 encoder here");
            return;
        }
        com_init();
        // SAFETY: Media Foundation's start-up.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.unwrap();
        let format = StreamFormat {
            codec: VideoCodec::H264,
            width: 320,
            height: 192,
            fps: 60,
        };
        let mut encoder = Encoder::new(format).unwrap();
        let mut grey = vec![128u8; 320 * 192 * 3 / 2];
        let mut units = Vec::new();
        for i in 0..20_u64 {
            // Something changes: a moving bright line.
            grey[(i as usize % 192) * 320..][..320].fill(235);
            units.extend(encoder.encode(&grey, i * 16_667, i == 0).unwrap());
        }
        let (first, key) = units.first().expect("no output from the encoder");
        assert!(key, "the first frame is a key frame");
        assert!(
            first
                .windows(4)
                .any(|w| w[..3] == [0, 0, 1] && w[3] & 0x1f == 7),
            "no SPS before the first key frame"
        );
    }

    #[test]
    fn the_virtual_desktop_spans_0_to_65535() {
        // The whole virtual desktop as one monitor: corners at 0 and 65535.
        // SAFETY: plain metric queries.
        let monitor = unsafe {
            RECT {
                left: GetSystemMetrics(SM_XVIRTUALSCREEN),
                top: GetSystemMetrics(SM_YVIRTUALSCREEN),
                right: GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN),
                bottom: GetSystemMetrics(SM_YVIRTUALSCREEN) + GetSystemMetrics(SM_CYVIRTUALSCREEN),
            }
        };
        if monitor.right - monitor.left < 2 {
            eprintln!("SKIPPED: no desktop here");
            return;
        }
        assert_eq!(absolute(monitor, 0.0, 0.0), (0, 0));
        assert_eq!(absolute(monitor, 1.0, 1.0), (65535, 65535));
    }
}
