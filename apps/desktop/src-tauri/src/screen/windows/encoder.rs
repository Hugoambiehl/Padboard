//! H.264 encoders of Media Foundation: the card's own (NVENC, Quick
//! Sync, AMF: asynchronous MFTs fed with the GPU's NV12 textures) when
//! there is one, else Microsoft's software encoder (synchronous, fed with
//! bytes). Both: low latency, CBR, a key frame every 2 s or when asked;
//! `h264.rs` repeats SPS / PPS before key frames.
//!
//! Encoded frames go straight to the stream's channel: from the capture
//! thread (software) or from the hardware encoder's event thread.

use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use windows::Win32::Foundation::VARIANT_TRUE;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264EncoderMFT, CODECAPI_AVEncCommonMeanBitRate, CODECAPI_AVEncCommonRateControlMode,
    CODECAPI_AVEncMPVGOPSize, CODECAPI_AVEncVideoForceKeyFrame, CODECAPI_AVLowLatencyMode,
    ICodecAPI, IMF2DBuffer, IMFActivate, IMFAttributes, IMFDXGIDeviceManager,
    IMFMediaEventGenerator, IMFMediaType, IMFSample, IMFShutdown, IMFTransform,
    MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS, METransformHaveOutput, METransformNeedInput,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY,
    MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE,
    MF_MT_MPEG_SEQUENCE_HEADER, MF_MT_MPEG2_PROFILE, MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE,
    MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_YUV_MATRIX, MF_SA_D3D11_AWARE, MF_TRANSFORM_ASYNC,
    MF_TRANSFORM_ASYNC_UNLOCK, MFCreateAttributes, MFCreateDXGIDeviceManager,
    MFCreateDXGISurfaceBuffer, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFMediaType_Video, MFNominalRange_16_235, MFSampleExtension_CleanPoint,
    MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_ADAPTER_LUID, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_FRIENDLY_NAME_Attribute, MFT_INPUT_STREAM_INFO,
    MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
    MFT_MESSAGE_NOTIFY_END_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_INFO,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, MFTEnum2, MFTEnumEx,
    MFVideoFormat_H264, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
    MFVideoTransferMatrix_BT601, eAVEncCommonRateControlMode_CBR, eAVEncH264VProfile_Main,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_UI4};
use windows::core::{GUID, Interface, Result as WinResult};

use super::super::h264::ParameterSets;
use super::super::pace::Pace;
use super::super::{EncodedFrame, StreamFormat};
use super::capture::Gpu;
use super::convert::Rendered;

/// The bitrate an encoder starts with (over Wi-Fi the stream sets its
/// own right away: [`Encoder::set_bitrate`]).
pub const KBPS: u32 = super::super::bitrate::USB_KBPS;

/// A hardware encoder that took a picture and gave nothing back for this
/// long is given up (the software one takes over).
const STALLED: Duration = Duration::from_secs(1);

/// Where encoded frames go, and the credits the stream gives back.
#[derive(Debug, Clone)]
pub struct Output {
    pub frames: mpsc::UnboundedSender<Option<EncodedFrame>>,
    pub credits: Arc<AtomicUsize>,
    /// Wakes the capture loop when the hardware encoder asks for input.
    pub wake: std::sync::mpsc::Sender<()>,
    /// The hardware encoder's input → output times.
    pub pace: Arc<Pace>,
}

/// One of the encoders.
pub enum Encoder {
    Software(Software),
    Hardware(Hardware),
}

impl std::fmt::Debug for Encoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl Encoder {
    pub fn name(&self) -> &str {
        match self {
            Self::Software(_) => "Microsoft H.264 (software)",
            Self::Hardware(h) => &h.name,
        }
    }

    pub fn is_hardware(&self) -> bool {
        matches!(self, Self::Hardware(_))
    }

    /// It can take a picture now (a hardware encoder asks for each one).
    pub fn ready(&self) -> bool {
        match self {
            Self::Software(_) => true,
            Self::Hardware(h) => h.state.need_input.load(Ordering::Acquire) > 0,
        }
    }

    /// A hardware encoder failed or stopped giving frames: the pictures
    /// it holds (their credits) are given back to the caller.
    pub fn broken(&self) -> Option<usize> {
        match self {
            Self::Software(_) => None,
            Self::Hardware(h) => h.broken(),
        }
    }

    /// The bitrate from the next picture on (both encoders take it while
    /// running); a refusal is logged and the encoder keeps its rate
    /// (`false`).
    pub fn set_bitrate(&self, kbps: u32) -> bool {
        let codec = match self {
            Self::Software(s) => &s.codec,
            Self::Hardware(h) => &h.codec,
        };
        // SAFETY: a setting on a live interface.
        match unsafe {
            codec.SetValue(
                &CODECAPI_AVEncCommonMeanBitRate,
                &variant_u32(kbps.saturating_mul(1000)),
            )
        } {
            Ok(()) => {
                tracing::debug!(
                    kbps,
                    encoder = self.name(),
                    "second screen: encoder bitrate"
                );
                true
            }
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    kbps,
                    encoder = self.name(),
                    "second screen: the encoder refused a new bitrate"
                );
                false
            }
        }
    }

    /// Encodes `picture`, captured at `capture_us`; `key_frame` forces one.
    ///
    /// # Errors
    /// The encoder refused it (with what it was given, for the logs).
    pub fn encode(
        &mut self,
        picture: Rendered<'_>,
        capture_us: u64,
        key_frame: bool,
    ) -> Result<(), String> {
        match (self, picture) {
            (Self::Software(s), Rendered::Bytes(bytes)) => s.encode(bytes, capture_us, key_frame),
            (Self::Hardware(h), Rendered::Texture(texture)) => h
                .encode(&texture, capture_us, key_frame)
                .map_err(|e| format!("hardware encoder: {e}")),
            _ => Err("the picture does not suit this encoder".to_owned()),
        }
    }
}

fn pack(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

fn unpack(value: u64) -> (u32, u32) {
    ((value >> 32) as u32, value as u32)
}

pub fn variant_u32(value: u32) -> VARIANT {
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

/// A video media type of `subtype` at the stream's size and rate.
fn video_type(format: StreamFormat, subtype: &GUID) -> WinResult<IMFMediaType> {
    let (w, h, fps) = (format.width, format.height, format.fps.max(1));
    // SAFETY: COM calls on a new media type.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        kind.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h))?;
        kind.SetUINT64(&MF_MT_FRAME_RATE, pack(fps, 1))?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        // BT.601 limited range, as the conversions make it.
        kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT601.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(kind)
    }
}

fn subtype_name(subtype: GUID) -> String {
    if subtype == MFVideoFormat_NV12 {
        "NV12".to_owned()
    } else if subtype == MFVideoFormat_H264 {
        "H264".to_owned()
    } else {
        format!("{subtype:?}")
    }
}

/// A media type for the logs: subtype, size, rate.
fn describe(kind: &IMFMediaType) -> String {
    // SAFETY: reads on a live media type.
    unsafe {
        let subtype = kind
            .GetGUID(&MF_MT_SUBTYPE)
            .map_or_else(|e| format!("? ({e})"), subtype_name);
        let (w, h) = kind
            .GetUINT64(&MF_MT_FRAME_SIZE)
            .map(unpack)
            .unwrap_or((0, 0));
        let (n, d) = kind
            .GetUINT64(&MF_MT_FRAME_RATE)
            .map(unpack)
            .unwrap_or((0, 0));
        format!("{subtype} {w}x{h} @ {n}/{d}")
    }
}

/// Sets the output type (H.264), then the input type (NV12): the
/// encoder lists its inputs from its output.
///
/// # Safety
/// `transform` is a live encoder on this thread's apartment.
unsafe fn set_types(transform: &IMFTransform, format: StreamFormat) -> WinResult<()> {
    let output = video_type(format, &MFVideoFormat_H264)?;
    // SAFETY: COM calls on live interfaces.
    unsafe {
        output.SetUINT32(&MF_MT_AVG_BITRATE, KBPS * 1000)?;
        output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Main.0 as u32)?;
        transform.SetOutputType(0, &output, 0)?;
        transform.SetInputType(0, &video_type(format, &MFVideoFormat_NV12)?, 0)
    }
}

/// Low latency, CBR, a key frame every 2 s (a refused one is logged).
fn configure(codec: &ICodecAPI, fps: u32) {
    for (api, value, what) in [
        (&CODECAPI_AVLowLatencyMode, variant_true(), "low latency"),
        (
            &CODECAPI_AVEncCommonRateControlMode,
            variant_u32(eAVEncCommonRateControlMode_CBR.0 as u32),
            "CBR",
        ),
        (&CODECAPI_AVEncMPVGOPSize, variant_u32(fps * 2), "GOP"),
    ] {
        // SAFETY: a setting on a live interface.
        if let Err(e) = unsafe { codec.SetValue(api, &value) } {
            tracing::warn!(error = %e, setting = what, "second screen: the encoder refused a setting");
        }
    }
}

/// The negotiated types and buffer sizes, logged at each start (#20: the
/// MF_E_BUFFERTOOSMALL seen after a lock).
///
/// # Safety
/// `transform` is a live encoder with its types set.
unsafe fn log_types(transform: &IMFTransform, name: &str) -> MFT_OUTPUT_STREAM_INFO {
    // SAFETY: reads on a live interface.
    unsafe {
        let input = transform
            .GetInputCurrentType(0)
            .map_or_else(|e| e.to_string(), |t| describe(&t));
        let output = transform
            .GetOutputCurrentType(0)
            .map_or_else(|e| e.to_string(), |t| describe(&t));
        let mut input_info = MFT_INPUT_STREAM_INFO::default();
        let _ = transform.GetInputStreamInfo(0, &mut input_info);
        let output_info = transform.GetOutputStreamInfo(0).unwrap_or_default();
        tracing::info!(
            encoder = name,
            input,
            output,
            input_size = input_info.cbSize,
            input_alignment = input_info.cbAlignment,
            output_size = output_info.cbSize,
            output_alignment = output_info.cbAlignment,
            output_flags = output_info.dwFlags,
            "second screen: encoder ready"
        );
        output_info
    }
}

/// Takes what the encoder has ready; `Ok(None)` when it needs more input.
/// A changed output type is taken as offered.
///
/// # Safety
/// `transform` is a live encoder; `info` its output stream's.
unsafe fn take_output(
    transform: &IMFTransform,
    info: &mut MFT_OUTPUT_STREAM_INFO,
    minimum: u32,
) -> WinResult<Option<(Vec<u8>, bool, i64)>> {
    loop {
        let provided = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) != 0;
        // SAFETY: COM calls on live interfaces; the output buffer's
        // sample and events are taken back (released) after the call.
        unsafe {
            let target: Option<IMFSample> = if provided {
                None
            } else {
                let sample = MFCreateSample()?;
                sample.AddBuffer(&MFCreateMemoryBuffer(info.cbSize.max(minimum))?)?;
                Some(sample)
            };
            let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(target),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            }];
            let mut status = 0;
            let result = transform.ProcessOutput(0, &mut buffers, &mut status);
            let produced = ManuallyDrop::take(&mut buffers[0].pSample);
            drop(ManuallyDrop::take(&mut buffers[0].pEvents));
            match result {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let offered = transform.GetOutputAvailableType(0, 0)?;
                    tracing::info!(
                        output = describe(&offered),
                        "second screen: encoder output changed"
                    );
                    transform.SetOutputType(0, &offered, 0)?;
                    *info = transform.GetOutputStreamInfo(0)?;
                    continue;
                }
                Err(e) => return Err(e),
                Ok(()) => {}
            }
            let Some(produced) = produced else {
                return Ok(None);
            };
            let key = produced
                .GetUINT32(&MFSampleExtension_CleanPoint)
                .unwrap_or(0)
                != 0;
            let time = produced.GetSampleTime().unwrap_or(0);
            let contiguous = produced.ConvertToContiguousBuffer()?;
            let mut bytes = std::ptr::null_mut();
            let mut size = 0;
            contiguous.Lock(&mut bytes, None, Some(&mut size))?;
            let unit = std::slice::from_raw_parts(bytes, size as usize).to_vec();
            contiguous.Unlock()?;
            return Ok(Some((unit, key, time)));
        }
    }
}

/// The parameter sets the encoder announced in its output type.
///
/// # Safety
/// `transform` is a live encoder with its types set.
unsafe fn announced_sets(transform: &IMFTransform) -> ParameterSets {
    let mut sets = ParameterSets::default();
    // SAFETY: reads on a live interface into a buffer of the blob's size.
    unsafe {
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
    }
    sets
}

/// Takes one from `count` unless it is 0; whether it did.
pub fn take_one(count: &AtomicUsize) -> bool {
    let mut current = count.load(Ordering::Acquire);
    while current > 0 {
        match count.compare_exchange_weak(current, current - 1, Ordering::AcqRel, Ordering::Acquire)
        {
            Ok(_) => return true,
            Err(now) => current = now,
        }
    }
    false
}

fn sample_time(capture_us: u64) -> i64 {
    i64::try_from(capture_us)
        .unwrap_or(i64::MAX)
        .saturating_mul(10)
}

/// Microsoft's software H.264 encoder (synchronous, on the capture
/// thread).
pub struct Software {
    transform: IMFTransform,
    codec: ICodecAPI,
    output: MFT_OUTPUT_STREAM_INFO,
    sets: ParameterSets,
    frame_100ns: i64,
    /// An NV12 picture's size in bytes.
    picture: usize,
    out: Output,
}

impl Software {
    /// # Errors
    /// No encoder (Windows N without the Media Feature Pack) or it refused
    /// the format.
    pub fn new(format: StreamFormat, out: Output) -> WinResult<Self> {
        let fps = format.fps.max(1);
        // SAFETY: COM calls on live interfaces, on the thread that owns them.
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER)?;
            set_types(&transform, format)?;
            let codec: ICodecAPI = transform.cast()?;
            configure(&codec, fps);
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let sets = announced_sets(&transform);
            let output = log_types(&transform, "software");
            Ok(Self {
                transform,
                codec,
                output,
                sets,
                frame_100ns: 10_000_000 / i64::from(fps),
                picture: format.width as usize * format.height as usize * 3 / 2,
                out,
            })
        }
    }

    /// Encodes one NV12 picture; what comes out goes to the stream (no
    /// output: the credit comes back at once).
    fn encode(&mut self, nv12: &[u8], capture_us: u64, key_frame: bool) -> Result<(), String> {
        if nv12.len() != self.picture {
            // Never an empty or partial sample (MF_E_BUFFERTOOSMALL).
            return Err(format!(
                "picture of {} bytes, the encoder takes {}",
                nv12.len(),
                self.picture
            ));
        }
        let length = u32::try_from(nv12.len()).unwrap_or(u32::MAX);
        let (output_size, output_flags) = (self.output.cbSize.max(length), self.output.dwFlags);
        let context = |step: &str, e: windows::core::Error| {
            format!(
                "{step}: {e} (input {length} bytes, output buffer {output_size} bytes, flags {output_flags:#x})"
            )
        };
        let mut produced = 0;
        // SAFETY: COM calls on live interfaces; the buffer is locked and
        // unlocked around a plain copy within its length.
        unsafe {
            if key_frame {
                let _ = self
                    .codec
                    .SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &variant_u32(1));
            }
            let input = (|| -> WinResult<IMFSample> {
                let buffer = MFCreateMemoryBuffer(length)?;
                let mut data = std::ptr::null_mut();
                buffer.Lock(&mut data, None, None)?;
                std::ptr::copy_nonoverlapping(nv12.as_ptr(), data, nv12.len());
                buffer.Unlock()?;
                buffer.SetCurrentLength(length)?;
                let sample = MFCreateSample()?;
                sample.AddBuffer(&buffer)?;
                sample.SetSampleTime(sample_time(capture_us))?;
                sample.SetSampleDuration(self.frame_100ns)?;
                Ok(sample)
            })()
            .map_err(|e| context("input sample", e))?;
            self.transform
                .ProcessInput(0, &input, 0)
                .map_err(|e| context("ProcessInput", e))?;
            while let Some((unit, key, _)) = take_output(&self.transform, &mut self.output, length)
                .map_err(|e| context("ProcessOutput", e))?
            {
                produced += 1;
                let frame = EncodedFrame {
                    data: self.sets.complete(unit, key),
                    key_frame: key,
                    capture_us,
                    encoded_at: Instant::now(),
                };
                if self.out.frames.send(Some(frame)).is_err() {
                    return Ok(());
                }
            }
        }
        if produced == 0 {
            // Kept inside the encoder: its credit comes back now.
            self.out.credits.fetch_add(1, Ordering::AcqRel);
        }
        Ok(())
    }
}

/// What the hardware encoder's event thread shares.
#[derive(Debug)]
struct HardwareState {
    /// Pictures the encoder asked for and has not had yet.
    need_input: AtomicUsize,
    /// Pictures given and not out yet.
    in_flight: AtomicUsize,
    /// The last time the encoder gave a frame (or took the first one).
    last_output: Mutex<Instant>,
    failed: AtomicBool,
    /// The encoder is being shut down: an output that fails meanwhile
    /// (`E_UNEXPECTED` from NVENC, Windows test plan 24.3) is no failure.
    stopping: AtomicBool,
    /// Sample times of the pictures given, and when (for its latency).
    inputs: Mutex<VecDeque<(i64, Instant)>>,
}

/// Inputs remembered for the latency at most (older ones are dropped).
const INPUTS_KEPT: usize = 16;

/// A COM object used from the event thread: asynchronous MFTs are called
/// from any thread (Media Foundation's own work queues do).
struct Agile<T>(T);
// SAFETY: see above; only asynchronous, free-threaded MFTs are sent.
unsafe impl<T> Send for Agile<T> {}

/// The card's encoder: an asynchronous MFT, its events read by a thread
/// of its own (which takes the frames out and sends them).
pub struct Hardware {
    name: String,
    activate: IMFActivate,
    transform: IMFTransform,
    codec: ICodecAPI,
    /// Kept alive while the encoder uses the device.
    _manager: IMFDXGIDeviceManager,
    state: Arc<HardwareState>,
    events: Option<std::thread::JoinHandle<()>>,
    frame_100ns: i64,
}

/// The hardware H.264 encoders of `gpu`'s card (or any card), best first.
fn hardware_activates(gpu: Option<&Gpu>) -> WinResult<Vec<IMFActivate>> {
    let input = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_NV12,
    };
    let output = MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: MFVideoFormat_H264,
    };
    let flags = MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER;
    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: out pointers to locals; the list is CoTaskMem-allocated, each
    // entry is taken (owned) then the list freed.
    unsafe {
        match gpu {
            Some(gpu) => {
                let mut attributes: Option<IMFAttributes> = None;
                MFCreateAttributes(&mut attributes, 1)?;
                let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
                let luid = gpu.luid;
                let bytes = std::slice::from_raw_parts(
                    std::ptr::from_ref(&luid).cast::<u8>(),
                    std::mem::size_of_val(&luid),
                );
                attributes.SetBlob(&MFT_ENUM_ADAPTER_LUID, bytes)?;
                MFTEnum2(
                    MFT_CATEGORY_VIDEO_ENCODER,
                    flags,
                    Some(&input),
                    Some(&output),
                    &attributes,
                    &mut list,
                    &mut count,
                )?;
            }
            None => MFTEnumEx(
                MFT_CATEGORY_VIDEO_ENCODER,
                flags,
                Some(&input),
                Some(&output),
                &mut list,
                &mut count,
            )?,
        }
        if list.is_null() {
            return Ok(Vec::new());
        }
        let activates = (0..count as usize)
            .filter_map(|i| std::ptr::read(list.add(i)))
            .collect();
        CoTaskMemFree(Some(list.cast_const().cast()));
        Ok(activates)
    }
}

fn friendly_name(activate: &IMFActivate) -> String {
    // SAFETY: reads into a buffer of the string's length (+ its NUL).
    unsafe {
        let Ok(length) = activate.GetStringLength(&MFT_FRIENDLY_NAME_Attribute) else {
            return "hardware H.264 encoder".to_owned();
        };
        let mut name = vec![0u16; length as usize + 1];
        if activate
            .GetString(&MFT_FRIENDLY_NAME_Attribute, &mut name, None)
            .is_err()
        {
            return "hardware H.264 encoder".to_owned();
        }
        String::from_utf16_lossy(&name[..length as usize])
    }
}

/// The names of the hardware H.264 encoders (of `gpu`'s card, or of any).
pub fn hardware_names(gpu: Option<&Gpu>) -> Vec<String> {
    hardware_activates(gpu)
        .map(|list| list.iter().map(friendly_name).collect())
        .unwrap_or_default()
}

impl Hardware {
    /// The first of the card's encoders that starts, fed with its
    /// textures; `None` when none does (each failure logged).
    pub fn start(gpu: &Gpu, format: StreamFormat, out: &Output) -> Option<Self> {
        let activates = match hardware_activates(Some(gpu)) {
            Ok(list) => list,
            Err(e) => {
                tracing::info!(error = %e, "second screen: hardware encoders not listed");
                return None;
            }
        };
        if activates.is_empty() {
            tracing::info!(
                gpu = gpu.name,
                "second screen: no hardware H.264 encoder on this card"
            );
        }
        for activate in activates {
            let name = friendly_name(&activate);
            match Self::start_one(gpu, format, out, activate, &name) {
                Ok(encoder) => return Some(encoder),
                Err(e) => {
                    tracing::warn!(encoder = name, error = %e, "second screen: hardware encoder refused");
                }
            }
        }
        None
    }

    fn start_one(
        gpu: &Gpu,
        format: StreamFormat,
        out: &Output,
        activate: IMFActivate,
        name: &str,
    ) -> WinResult<Self> {
        let fps = format.fps.max(1);
        // SAFETY: COM calls on live interfaces; the device manager is kept
        // alive as long as the encoder (a field).
        unsafe {
            let transform: IMFTransform = activate.ActivateObject()?;
            let attributes = transform.GetAttributes()?;
            if attributes.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) == 0 {
                return Err(windows::core::Error::new(
                    windows::Win32::Foundation::E_NOTIMPL,
                    "not an asynchronous encoder",
                ));
            }
            attributes.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            if attributes.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0) == 0 {
                return Err(windows::core::Error::new(
                    windows::Win32::Foundation::E_NOTIMPL,
                    "does not take Direct3D 11 textures",
                ));
            }
            let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            let mut token = 0;
            let mut manager: Option<IMFDXGIDeviceManager> = None;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.ok_or_else(windows::core::Error::empty)?;
            manager.ResetDevice(&gpu.device, token)?;
            transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
            set_types(&transform, format)?;
            let codec: ICodecAPI = transform.cast()?;
            configure(&codec, fps);
            let generator: IMFMediaEventGenerator = transform.cast()?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
            let sets = announced_sets(&transform);
            let info = log_types(&transform, name);
            let state = Arc::new(HardwareState {
                need_input: AtomicUsize::new(0),
                in_flight: AtomicUsize::new(0),
                last_output: Mutex::new(Instant::now()),
                failed: AtomicBool::new(false),
                stopping: AtomicBool::new(false),
                inputs: Mutex::new(VecDeque::new()),
            });
            let thread = {
                let state = Arc::clone(&state);
                let out = out.clone();
                let objects = Agile((generator, transform.clone()));
                std::thread::Builder::new()
                    .name("screen-encoder".into())
                    .spawn(move || {
                        let objects = objects;
                        let (generator, transform) = &objects.0;
                        events(generator, transform, info, sets, &state, &out);
                    })
                    .map_err(|e| {
                        windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e.to_string())
                    })?
            };
            Ok(Self {
                name: name.to_owned(),
                activate,
                transform,
                codec,
                _manager: manager,
                state,
                events: Some(thread),
                frame_100ns: 10_000_000 / i64::from(fps),
            })
        }
    }

    fn encode(
        &mut self,
        texture: &ID3D11Texture2D,
        capture_us: u64,
        key_frame: bool,
    ) -> WinResult<()> {
        // SAFETY: COM calls on live interfaces; the texture stays alive in
        // the sample until the encoder lets it go.
        unsafe {
            if key_frame {
                let _ = self
                    .codec
                    .SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &variant_u32(1));
            }
            let buffer = MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, texture, 0, false)?;
            if let Ok(planar) = buffer.cast::<IMF2DBuffer>() {
                buffer.SetCurrentLength(planar.GetContiguousLength()?)?;
            }
            let sample = MFCreateSample()?;
            sample.AddBuffer(&buffer)?;
            sample.SetSampleTime(sample_time(capture_us))?;
            sample.SetSampleDuration(self.frame_100ns)?;
            {
                let mut inputs = self
                    .state
                    .inputs
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if inputs.len() >= INPUTS_KEPT {
                    inputs.pop_front();
                }
                inputs.push_back((sample_time(capture_us), Instant::now()));
            }
            take_one(&self.state.need_input);
            if self.state.in_flight.fetch_add(1, Ordering::AcqRel) == 0 {
                *self
                    .state
                    .last_output
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = Instant::now();
            }
            self.transform.ProcessInput(0, &sample, 0)
        }
    }

    fn broken(&self) -> Option<usize> {
        let in_flight = self.state.in_flight.load(Ordering::Acquire);
        let since = self
            .state
            .last_output
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed();
        if self.state.failed.load(Ordering::Acquire) {
            return Some(in_flight);
        }
        if in_flight > 0 && since > STALLED {
            tracing::warn!(
                encoder = self.name,
                in_flight,
                "second screen: the hardware encoder stopped giving frames"
            );
            return Some(in_flight);
        }
        None
    }
}

impl Drop for Hardware {
    fn drop(&mut self) {
        // The event thread may be taking a frame out right now.
        self.state.stopping.store(true, Ordering::Release);
        // SAFETY: COM calls on live interfaces; shutting the MFT down
        // ends its event thread's wait (MF_E_SHUTDOWN).
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            match self.transform.cast::<IMFShutdown>() {
                Ok(shutdown) => {
                    let _ = shutdown.Shutdown();
                    if let Some(thread) = self.events.take() {
                        let _ = thread.join();
                    }
                }
                Err(_) => tracing::warn!(
                    encoder = self.name,
                    "second screen: the hardware encoder cannot be shut down; its thread is left"
                ),
            }
            let _ = self.activate.ShutdownObject();
        }
    }
}

/// Counts the latency of the frame of sample `time` (inputs before it
/// gave no frame: forgotten).
fn latency(state: &HardwareState, time: i64, pace: &Pace) {
    let mut inputs = state.inputs.lock().unwrap_or_else(PoisonError::into_inner);
    while let Some(&(input, at)) = inputs.front() {
        if input > time {
            break;
        }
        inputs.pop_front();
        if input == time {
            pace.output(at.elapsed());
            break;
        }
    }
}

/// The hardware encoder's events until it is shut down: its requests for
/// input counted, its frames sent to the stream.
fn events(
    generator: &IMFMediaEventGenerator,
    transform: &IMFTransform,
    mut info: MFT_OUTPUT_STREAM_INFO,
    mut sets: ParameterSets,
    state: &HardwareState,
    out: &Output,
) {
    loop {
        // SAFETY: COM calls on live interfaces (asynchronous MFT).
        let event = match unsafe { generator.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)) } {
            Ok(event) => event,
            Err(e) => {
                tracing::debug!(error = %e, "second screen: hardware encoder events ended");
                return;
            }
        };
        // SAFETY: as above.
        let kind = unsafe { event.GetType() }.unwrap_or(0);
        if kind == METransformNeedInput.0 as u32 {
            state.need_input.fetch_add(1, Ordering::AcqRel);
            let _ = out.wake.send(());
        } else if kind == METransformHaveOutput.0 as u32 {
            // SAFETY: as above.
            match unsafe { take_output(transform, &mut info, 0) } {
                Ok(Some((unit, key, time))) => {
                    take_one(&state.in_flight);
                    latency(state, time, &out.pace);
                    *state
                        .last_output
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner) = Instant::now();
                    let frame = EncodedFrame {
                        data: sets.complete(unit, key),
                        key_frame: key,
                        capture_us: u64::try_from(time / 10).unwrap_or(0),
                        encoded_at: Instant::now(),
                    };
                    if out.frames.send(Some(frame)).is_err() {
                        return;
                    }
                }
                Ok(None) => {}
                Err(e) if state.stopping.load(Ordering::Acquire) => {
                    tracing::debug!(error = %e, "second screen: hardware encoder output ended by the stop");
                    return;
                }
                Err(e) => {
                    tracing::warn!(error = %e, "second screen: hardware encoder output failed");
                    state.failed.store(true, Ordering::Release);
                    return;
                }
            }
        }
    }
}
