//! The captured monitor (BGRA) made into the stream's picture (NV12,
//! scaled to fit, black bars, the pointer drawn: Desktop Duplication
//! leaves it out unless Windows draws it in software).
//!
//! The pointer is drawn with its real shape (`picture::PointerShape`),
//! a dot until Windows gave one. On the GPU only the pixels under it
//! are read back, painted on the CPU and written into the canvas.
//!
//! On the GPU when the card can (`ID3D11VideoProcessor`): the picture
//! stays a texture for a hardware encoder, or is read back for the
//! software one. Else on the CPU (`picture.rs`), as before.

use std::ffi::c_void;
use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{E_NOTIMPL, RECT};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BIND_VIDEO_ENCODER, D3D11_BOX,
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEX2D_VPIV,
    D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
    D3D11_VIDEO_COLOR, D3D11_VIDEO_COLOR_0, D3D11_VIDEO_COLOR_RGBA,
    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_COLOR_SPACE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC, D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT,
    D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0, D3D11_VIDEO_PROCESSOR_STREAM,
    D3D11_VIDEO_USAGE_OPTIMAL_SPEED, D3D11_VPIV_DIMENSION_TEXTURE2D,
    D3D11_VPOV_DIMENSION_TEXTURE2D, ID3D11Texture2D, ID3D11VideoContext, ID3D11VideoDevice,
    ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessorInputView,
    ID3D11VideoProcessorOutputView,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::core::{Error, Interface, Result as WinResult};

use super::super::StreamFormat;
use super::super::picture::{self, Area, Fit, POINTER_RADIUS, PointerShape, Screen};
use super::capture::Gpu;

/// The picture to encode.
pub enum Rendered<'a> {
    /// An NV12 texture on the card (hardware encoder).
    Texture(ID3D11Texture2D),
    /// NV12 bytes, `width` × `height` then the U and V plane.
    Bytes(&'a [u8]),
}

/// Makes the stream's picture from the captured monitor.
pub enum Converter {
    Gpu(Box<GpuConverter>),
    Cpu(CpuConverter),
}

impl std::fmt::Debug for Converter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.kind())
    }
}

impl Converter {
    /// On `gpu`'s video processor when it can, else on the CPU.
    pub fn new(gpu: &Gpu, format: StreamFormat) -> Self {
        if gpu.video {
            match GpuConverter::new(gpu, format) {
                Ok(converter) => return Self::Gpu(Box::new(converter)),
                Err(e) => {
                    tracing::info!(error = %e, "second screen: no GPU conversion, on the CPU");
                }
            }
        }
        Self::Cpu(CpuConverter::new(format))
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Self::Gpu(_) => "gpu",
            Self::Cpu(_) => "cpu",
        }
    }

    /// Takes the captured `texture` (described by `desc`) as the latest
    /// picture.
    pub fn take(
        &mut self,
        gpu: &Gpu,
        texture: &ID3D11Texture2D,
        desc: &D3D11_TEXTURE2D_DESC,
    ) -> WinResult<()> {
        match self {
            Self::Gpu(converter) => converter.take(gpu, texture, desc),
            Self::Cpu(converter) => converter.take(gpu, texture, desc),
        }
    }

    /// The pointer's shape from now on.
    pub fn set_shape(&mut self, shape: PointerShape) {
        match self {
            Self::Gpu(converter) => converter.pointer.shape = Some(shape),
            Self::Cpu(converter) => converter.shape = Some(shape),
        }
    }

    /// The latest picture with the pointer at (`x`, `y`) of the monitor;
    /// as a texture when `texture` and the conversion is on the GPU.
    pub fn render(
        &mut self,
        gpu: &Gpu,
        pointer: Option<(i32, i32)>,
        texture: bool,
    ) -> WinResult<Rendered<'_>> {
        match self {
            Self::Gpu(converter) => converter.render(gpu, pointer, texture),
            Self::Cpu(converter) => Ok(Rendered::Bytes(converter.render(pointer))),
        }
    }
}

/// Black in the picture's bars (the processor converts it to Y 16).
const BLACK: D3D11_VIDEO_COLOR = D3D11_VIDEO_COLOR {
    Anonymous: D3D11_VIDEO_COLOR_0 {
        RGBA: D3D11_VIDEO_COLOR_RGBA {
            R: 0.0,
            G: 0.0,
            B: 0.0,
            A: 1.0,
        },
    },
};

/// Colour spaces as `D3D11_VIDEO_PROCESSOR_COLOR_SPACE` bits: Usage (1),
/// RGB_Range (1, 0 = full), YCbCr_Matrix (1, 0 = BT.601), YCbCr_xvYCC
/// (1), Nominal_Range (2, 1 = 16–235). Input: full range RGB. Output:
/// BT.601 limited, as the CPU path and the decoders' default.
const INPUT_SPACE: u32 = 0;
const OUTPUT_SPACE: u32 = 1 << 4;

/// The video processor and its textures for one monitor size.
struct Processor {
    source: (u32, u32),
    /// Kept alive with the views made from it.
    _enumerator: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    /// The last captured picture, without the pointer.
    clean: ID3D11Texture2D,
    /// The picture with the pointer, the processor's input.
    canvas: ID3D11Texture2D,
    canvas_view: ID3D11VideoProcessorInputView,
    /// NV12 pictures, used in turn (an encoder may still read the
    /// previous ones).
    outputs: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
    next: usize,
    /// The pointer's size in monitor pixels (the picture is scaled).
    radius: i64,
}

/// Conversion on the card's video processor.
pub struct GpuConverter {
    format: StreamFormat,
    video_device: ID3D11VideoDevice,
    video_context: ID3D11VideoContext,
    processor: Option<Processor>,
    /// For a software encoder: the picture read back.
    staging: Option<ID3D11Texture2D>,
    bytes: Vec<u8>,
    /// The bind flags NV12 textures were created with (logged once).
    logged: bool,
    pointer: PointerPainter,
}

/// The pointer's shape and what painting it on the GPU's canvas needs.
#[derive(Default)]
struct PointerPainter {
    shape: Option<PointerShape>,
    /// A BGRA staging texture for the pixels under it, and its size.
    staging: Option<(ID3D11Texture2D, (u32, u32))>,
    pixels: Vec<u8>,
}

impl PointerPainter {
    /// Paints the shape, its top-left at (`x`, `y`), on `canvas` (a copy
    /// of `clean`, `size`): the pixels under it read back from `clean`.
    ///
    /// # Safety
    /// `clean` and `canvas` are live BGRA textures of `size`.
    unsafe fn paint(
        &mut self,
        gpu: &Gpu,
        clean: &ID3D11Texture2D,
        canvas: &ID3D11Texture2D,
        size: (u32, u32),
        x: i32,
        y: i32,
    ) -> WinResult<()> {
        let Some(shape) = &self.shape else {
            return Ok(());
        };
        let (w, h) = (i64::from(size.0), i64::from(size.1));
        let left = i64::from(x).clamp(0, w);
        let top = i64::from(y).clamp(0, h);
        let right = (i64::from(x) + i64::from(shape.width)).clamp(0, w);
        let bottom = (i64::from(y) + i64::from(shape.height)).clamp(0, h);
        if left >= right || top >= bottom {
            return Ok(());
        }
        let (aw, ah) = ((right - left) as u32, (bottom - top) as u32);
        if self
            .staging
            .as_ref()
            .is_none_or(|(_, s)| s.0 < aw || s.1 < ah)
        {
            let desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                BindFlags: 0,
                ..texture_desc(
                    shape.width.max(aw),
                    shape.height.max(ah),
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    0,
                )
            };
            self.staging = Some((create_texture(gpu, &desc)?, (desc.Width, desc.Height)));
        }
        let (staging, _) = self.staging.as_ref().ok_or_else(Error::empty)?;
        let area = D3D11_BOX {
            left: left as u32,
            top: top as u32,
            front: 0,
            right: right as u32,
            bottom: bottom as u32,
            back: 1,
        };
        let row = aw as usize * 4;
        self.pixels.resize(row * ah as usize, 0);
        // SAFETY: the box lies inside `clean` (clamped above) and the
        // staging texture is at least its size; the mapping is read
        // within its row pitch and released right after; `pixels` holds
        // the box's rows for UpdateSubresource.
        unsafe {
            gpu.context
                .CopySubresourceRegion(staging, 0, 0, 0, 0, clean, 0, Some(&area));
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            gpu.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData.cast::<u8>();
            for (r, line) in self.pixels.chunks_exact_mut(row).enumerate() {
                line.copy_from_slice(std::slice::from_raw_parts(base.add(r * pitch), row));
            }
            gpu.context.Unmap(staging, 0);
            shape.paint(
                &mut Area {
                    data: &mut self.pixels,
                    x: left as i32,
                    y: top as i32,
                    width: aw,
                    height: ah,
                    stride: row,
                },
                x,
                y,
            );
            gpu.context.UpdateSubresource(
                canvas,
                0,
                Some(&area),
                self.pixels.as_ptr().cast::<c_void>(),
                row as u32,
                0,
            );
        }
        Ok(())
    }
}

fn texture_desc(width: u32, height: u32, format: DXGI_FORMAT, bind: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    }
}

fn create_texture(gpu: &Gpu, desc: &D3D11_TEXTURE2D_DESC) -> WinResult<ID3D11Texture2D> {
    let mut texture = None;
    // SAFETY: out pointer to a local.
    unsafe { gpu.device.CreateTexture2D(desc, None, Some(&mut texture))? };
    texture.ok_or_else(Error::empty)
}

impl GpuConverter {
    /// Checks that the card converts BGRA to NV12 at this size (a 1080p
    /// monitor stands in for the real one, known at the first picture).
    fn new(gpu: &Gpu, format: StreamFormat) -> WinResult<Self> {
        let video_device: ID3D11VideoDevice = gpu.device.cast()?;
        let video_context: ID3D11VideoContext = gpu.context.cast()?;
        let mut converter = Self {
            format,
            video_device,
            video_context,
            processor: None,
            staging: None,
            bytes: Vec::new(),
            logged: false,
            pointer: PointerPainter::default(),
        };
        converter.processor = Some(converter.processor_for(gpu, 1920, 1080)?);
        Ok(converter)
    }

    fn processor_for(&mut self, gpu: &Gpu, width: u32, height: u32) -> WinResult<Processor> {
        let (w, h, fps) = (
            self.format.width,
            self.format.height,
            self.format.fps.max(1),
        );
        let rate = DXGI_RATIONAL {
            Numerator: fps,
            Denominator: 1,
        };
        let content = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: width,
            InputHeight: height,
            OutputFrameRate: rate,
            OutputWidth: w,
            OutputHeight: h,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        };
        let fit = picture::fit(width, height, w, h);
        // SAFETY: COM calls on live interfaces with valid descriptions.
        unsafe {
            let enumerator = self.video_device.CreateVideoProcessorEnumerator(&content)?;
            let input = enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_B8G8R8A8_UNORM)?;
            let output = enumerator.CheckVideoProcessorFormat(DXGI_FORMAT_NV12)?;
            if input & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT.0 as u32 == 0
                || output & D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT.0 as u32 == 0
            {
                return Err(Error::new(
                    E_NOTIMPL,
                    "the video processor cannot convert BGRA to NV12",
                ));
            }
            let processor = self.video_device.CreateVideoProcessor(&enumerator, 0)?;
            let bgra = texture_desc(
                width,
                height,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            );
            let clean = create_texture(gpu, &bgra)?;
            let canvas = create_texture(gpu, &bgra)?;
            let input_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPIV {
                        MipSlice: 0,
                        ArraySlice: 0,
                    },
                },
            };
            let mut canvas_view = None;
            self.video_device.CreateVideoProcessorInputView(
                &canvas,
                &enumerator,
                &input_desc,
                Some(&mut canvas_view),
            )?;
            let canvas_view = canvas_view.ok_or_else(Error::empty)?;
            let output_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            };
            // Encoders may want textures marked for them; not every
            // driver takes that flag.
            let mut bind = (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32;
            let mut outputs = Vec::new();
            for _ in 0..super::tuning().ahead + 2 {
                let texture = match create_texture(gpu, &texture_desc(w, h, DXGI_FORMAT_NV12, bind))
                {
                    Ok(texture) => texture,
                    Err(_) if bind != D3D11_BIND_RENDER_TARGET.0 as u32 => {
                        bind = D3D11_BIND_RENDER_TARGET.0 as u32;
                        create_texture(gpu, &texture_desc(w, h, DXGI_FORMAT_NV12, bind))?
                    }
                    Err(e) => return Err(e),
                };
                let mut view = None;
                self.video_device.CreateVideoProcessorOutputView(
                    &texture,
                    &enumerator,
                    &output_desc,
                    Some(&mut view),
                )?;
                outputs.push((texture, view.ok_or_else(Error::empty)?));
            }
            if !self.logged {
                self.logged = true;
                tracing::info!(bind, "second screen: NV12 textures for the encoder");
            }
            let vc = &self.video_context;
            let whole = RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            };
            let placed = RECT {
                left: fit.x as i32,
                top: fit.y as i32,
                right: (fit.x + fit.width) as i32,
                bottom: (fit.y + fit.height) as i32,
            };
            let target = RECT {
                left: 0,
                top: 0,
                right: w as i32,
                bottom: h as i32,
            };
            vc.VideoProcessorSetStreamFrameFormat(
                &processor,
                0,
                D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            );
            vc.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
            vc.VideoProcessorSetStreamSourceRect(&processor, 0, true, Some(&whole));
            vc.VideoProcessorSetStreamDestRect(&processor, 0, true, Some(&placed));
            vc.VideoProcessorSetOutputTargetRect(&processor, true, Some(&target));
            vc.VideoProcessorSetOutputBackgroundColor(&processor, false, &BLACK);
            vc.VideoProcessorSetStreamColorSpace(
                &processor,
                0,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                    _bitfield: INPUT_SPACE,
                },
            );
            vc.VideoProcessorSetOutputColorSpace(
                &processor,
                &D3D11_VIDEO_PROCESSOR_COLOR_SPACE {
                    _bitfield: OUTPUT_SPACE,
                },
            );
            let radius = (POINTER_RADIUS * i64::from(width) / i64::from(fit.width.max(1)))
                .max(POINTER_RADIUS);
            Ok(Processor {
                source: (width, height),
                _enumerator: enumerator,
                processor,
                clean,
                canvas,
                canvas_view,
                outputs,
                next: 0,
                radius,
            })
        }
    }

    fn take(
        &mut self,
        gpu: &Gpu,
        texture: &ID3D11Texture2D,
        desc: &D3D11_TEXTURE2D_DESC,
    ) -> WinResult<()> {
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(Error::new(
                E_NOTIMPL,
                format!("captured format {} is not BGRA", desc.Format.0),
            ));
        }
        let size = (desc.Width, desc.Height);
        if self.processor.as_ref().is_none_or(|p| p.source != size) {
            tracing::info!(?size, "second screen: GPU conversion for this monitor size");
            self.processor = None;
            self.processor = Some(self.processor_for(gpu, desc.Width, desc.Height)?);
        }
        let processor = self.processor.as_ref().ok_or_else(Error::empty)?;
        // SAFETY: same size and format (checked above).
        unsafe { gpu.context.CopyResource(&processor.clean, texture) };
        Ok(())
    }

    fn render(
        &mut self,
        gpu: &Gpu,
        pointer: Option<(i32, i32)>,
        texture: bool,
    ) -> WinResult<Rendered<'_>> {
        let processor = self.processor.as_mut().ok_or_else(Error::empty)?;
        let (width, height) = processor.source;
        // SAFETY: COM calls on live interfaces; each row written lies
        // inside the canvas (clipped) and its data outlives the call.
        unsafe {
            gpu.context
                .CopyResource(&processor.canvas, &processor.clean);
            match pointer {
                Some((x, y)) if self.pointer.shape.is_some() => {
                    self.pointer.paint(
                        gpu,
                        &processor.clean,
                        &processor.canvas,
                        (width, height),
                        x,
                        y,
                    )?;
                }
                Some((x, y)) => draw_pointer_rows(
                    gpu,
                    &processor.canvas,
                    (width, height),
                    processor.radius,
                    x,
                    y,
                ),
                None => {}
            }
            let (output, view) = &processor.outputs[processor.next];
            processor.next = (processor.next + 1) % processor.outputs.len();
            let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
                Enable: true.into(),
                pInputSurface: ManuallyDrop::new(Some(processor.canvas_view.clone())),
                ..Default::default()
            };
            let result = self.video_context.VideoProcessorBlt(
                &processor.processor,
                view,
                0,
                std::slice::from_ref(&stream),
            );
            ManuallyDrop::drop(&mut stream.pInputSurface);
            result?;
            let output = output.clone();
            if texture {
                return Ok(Rendered::Texture(output));
            }
            self.read_back(gpu, &output)?;
        }
        Ok(Rendered::Bytes(&self.bytes))
    }

    /// Copies the NV12 `texture` into `bytes` (for a software encoder).
    fn read_back(&mut self, gpu: &Gpu, texture: &ID3D11Texture2D) -> WinResult<()> {
        let (w, h) = (self.format.width as usize, self.format.height as usize);
        if self.staging.is_none() {
            let desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                BindFlags: 0,
                ..texture_desc(self.format.width, self.format.height, DXGI_FORMAT_NV12, 0)
            };
            self.staging = Some(create_texture(gpu, &desc)?);
        }
        let staging = self.staging.as_ref().ok_or_else(Error::empty)?;
        self.bytes.resize(w * h * 3 / 2, 0);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: an NV12 staging texture of the picture's size: `h` rows
        // of luma then `h / 2` of chroma, each `RowPitch` apart, mapped
        // until Unmap.
        unsafe {
            gpu.context.CopyResource(staging, texture);
            gpu.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData.cast::<u8>();
            for row in 0..h + h / 2 {
                let line = std::slice::from_raw_parts(base.add(row * pitch), w);
                self.bytes[row * w..][..w].copy_from_slice(line);
            }
            gpu.context.Unmap(staging, 0);
        }
        Ok(())
    }
}

/// Paints the pointer on the BGRA `canvas` (`size`), row by row.
///
/// # Safety
/// `canvas` is a live BGRA texture of `size`.
unsafe fn draw_pointer_rows(
    gpu: &Gpu,
    canvas: &ID3D11Texture2D,
    size: (u32, u32),
    radius: i64,
    x: i32,
    y: i32,
) {
    let (w, h) = (i64::from(size.0), i64::from(size.1));
    for row in picture::pointer_rows(radius) {
        let py = i64::from(y) + row.dy;
        if py < 0 || py >= h {
            continue;
        }
        let start = i64::from(x) + row.dx;
        let first = start.max(0);
        let end = (start + row.white.len() as i64).min(w);
        if first >= end {
            continue;
        }
        let pixels: Vec<u32> = row.white[(first - start) as usize..(end - start) as usize]
            .iter()
            .map(|&white| if white { 0xFFFF_FFFF } else { 0xFF00_0000 })
            .collect();
        let area = D3D11_BOX {
            left: first as u32,
            top: py as u32,
            front: 0,
            right: end as u32,
            bottom: py as u32 + 1,
            back: 1,
        };
        // SAFETY: the box is inside the canvas; `pixels` holds its one row.
        unsafe {
            gpu.context.UpdateSubresource(
                canvas,
                0,
                Some(&area),
                pixels.as_ptr().cast::<c_void>(),
                (pixels.len() * 4) as u32,
                0,
            );
        }
    }
}

/// Conversion on the CPU (`picture.rs`): the monitor is copied to
/// system memory, the pointer painted on it, then scaled and converted.
pub struct CpuConverter {
    format: StreamFormat,
    staging: Option<(ID3D11Texture2D, (u32, u32))>,
    fit: Fit,
    source: (u32, u32),
    /// The last captured picture, BGRA rows of `source.0 * 4` bytes.
    bgra: Vec<u8>,
    nv12: Vec<u8>,
    shape: Option<PointerShape>,
    /// The pixels under the pointer, put back after the conversion.
    under: Vec<u8>,
}

impl CpuConverter {
    fn new(format: StreamFormat) -> Self {
        Self {
            format,
            staging: None,
            fit: picture::fit(0, 0, format.width, format.height),
            source: (0, 0),
            bgra: Vec::new(),
            nv12: Vec::new(),
            shape: None,
            under: Vec::new(),
        }
    }

    fn take(
        &mut self,
        gpu: &Gpu,
        texture: &ID3D11Texture2D,
        desc: &D3D11_TEXTURE2D_DESC,
    ) -> WinResult<()> {
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err(Error::new(
                E_NOTIMPL,
                format!("captured format {} is not BGRA", desc.Format.0),
            ));
        }
        let size = (desc.Width, desc.Height);
        if self.staging.as_ref().is_none_or(|(_, s)| *s != size) {
            let staging_desc = D3D11_TEXTURE2D_DESC {
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                BindFlags: 0,
                MiscFlags: 0,
                ..*desc
            };
            self.staging = Some((create_texture(gpu, &staging_desc)?, size));
            self.source = size;
            self.fit = picture::fit(size.0, size.1, self.format.width, self.format.height);
        }
        let (staging, _) = self.staging.as_ref().ok_or_else(Error::empty)?;
        let row = desc.Width as usize * 4;
        self.bgra.resize(row * desc.Height as usize, 0);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: same size and format (the staging copy of `desc`); the
        // mapping is read row by row within its pitch and released right
        // after.
        unsafe {
            gpu.context.CopyResource(staging, texture);
            gpu.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let pitch = mapped.RowPitch as usize;
            let base = mapped.pData.cast::<u8>();
            for (r, line) in self.bgra.chunks_exact_mut(row).enumerate() {
                line.copy_from_slice(std::slice::from_raw_parts(base.add(r * pitch), row));
            }
            gpu.context.Unmap(staging, 0);
        }
        Ok(())
    }

    fn convert(&mut self) {
        let (width, height) = self.source;
        picture::bgra_to_nv12(
            Screen {
                data: &self.bgra,
                width,
                height,
                stride: width as usize * 4,
            },
            self.format.width,
            self.format.height,
            self.fit,
            &mut self.nv12,
        );
    }

    fn render(&mut self, pointer: Option<(i32, i32)>) -> &[u8] {
        let (width, height) = self.source;
        let row = width as usize * 4;
        match (pointer, &self.shape) {
            (Some((x, y)), Some(shape)) => {
                // Painted on the captured picture, then put back.
                let left = x.clamp(0, width as i32) as usize;
                let right = (x + shape.width as i32).clamp(0, width as i32) as usize;
                let top = y.clamp(0, height as i32) as usize;
                let bottom = (y + shape.height as i32).clamp(0, height as i32) as usize;
                let span = (left * 4)..(right * 4);
                self.under.clear();
                for r in top..bottom {
                    self.under
                        .extend_from_slice(&self.bgra[r * row..][span.clone()]);
                }
                shape.paint(
                    &mut Area {
                        data: &mut self.bgra,
                        x: 0,
                        y: 0,
                        width,
                        height,
                        stride: row,
                    },
                    x,
                    y,
                );
                self.convert();
                let saved = span.len();
                if saved > 0 {
                    for (r, line) in (top..bottom).zip(self.under.chunks_exact(saved)) {
                        self.bgra[r * row..][span.clone()].copy_from_slice(line);
                    }
                }
            }
            (Some((x, y)), None) => {
                self.convert();
                let (sw, sh) = (i64::from(width.max(1)), i64::from(height.max(1)));
                let px = i64::from(self.fit.x) + i64::from(x) * i64::from(self.fit.width) / sw;
                let py = i64::from(self.fit.y) + i64::from(y) * i64::from(self.fit.height) / sh;
                picture::draw_pointer(
                    &mut self.nv12,
                    self.format.width,
                    self.format.height,
                    px,
                    py,
                );
            }
            (None, _) => self.convert(),
        }
        &self.nv12
    }
}
