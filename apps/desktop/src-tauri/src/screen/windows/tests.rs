//! Run by CI's Windows job (no monitor, no hardware encoder there: the
//! GPU tests use WARP, Microsoft's software card, when it has video
//! support; each test says when it is skipped).

use std::ffi::c_void;

use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_SUBRESOURCE_DATA,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};

use super::convert::Rendered;
use super::*;

fn start_mf() {
    com_init();
    // SAFETY: Media Foundation's start-up.
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }.unwrap();
}

fn output() -> (Output, mpsc::UnboundedReceiver<Option<EncodedFrame>>) {
    let (frames, received) = mpsc::unbounded_channel();
    (
        Output {
            frames,
            credits: Arc::new(AtomicUsize::new(ENCODER_AHEAD)),
            wake: std::sync::mpsc::channel().0,
            pace: Arc::new(Pace::default()),
        },
        received,
    )
}

fn small() -> StreamFormat {
    StreamFormat {
        codec: VideoCodec::H264,
        width: 320,
        height: 192,
        fps: 60,
    }
}

fn has_sps(unit: &[u8]) -> bool {
    unit.windows(4)
        .any(|w| w[..3] == [0, 0, 1] && w[3] & 0x1f == 7)
}

/// A card with video support: the real one, else WARP.
fn video_gpu() -> Option<Gpu> {
    [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP]
        .into_iter()
        .filter_map(|driver| Gpu::create(None, driver).ok())
        .find(|gpu| gpu.video)
}

/// A BGRA texture of one colour (B, G, R, A).
fn plain(
    gpu: &Gpu,
    width: u32,
    height: u32,
    bgra: [u8; 4],
) -> (ID3D11Texture2D, D3D11_TEXTURE2D_DESC) {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    let pixels = bgra.repeat((width * height) as usize);
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: pixels.as_ptr().cast::<c_void>(),
        SysMemPitch: width * 4,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    // SAFETY: `pixels` holds the whole texture and outlives the call.
    unsafe {
        gpu.device
            .CreateTexture2D(&desc, Some(&data), Some(&mut texture))
            .unwrap();
    }
    (texture.unwrap(), desc)
}

#[test]
fn the_software_encoder_makes_h264_with_parameter_sets() {
    if !equipment().software {
        eprintln!("SKIPPED: no Media Foundation H.264 encoder here");
        return;
    }
    start_mf();
    let format = small();
    let (out, mut received) = output();
    let mut encoder = Encoder::Software(Software::new(format, out).unwrap());
    let mut grey = vec![128u8; 320 * 192 * 3 / 2];
    for i in 0..20_u64 {
        // Something changes: a moving bright line.
        grey[(i as usize % 192) * 320..][..320].fill(235);
        encoder
            .encode(Rendered::Bytes(&grey), i * 16_667, i == 0)
            .unwrap();
    }
    let first = received
        .try_recv()
        .ok()
        .flatten()
        .expect("no output from the encoder");
    assert!(first.key_frame, "the first frame is a key frame");
    assert!(has_sps(&first.data), "no SPS before the first key frame");
    // The Wi-Fi bitrate, while running: taken, pictures still encoded.
    assert!(encoder.set_bitrate(3_000), "bitrate refused");
    for i in 20..30_u64 {
        encoder
            .encode(Rendered::Bytes(&grey), i * 16_667, false)
            .unwrap();
    }
}

#[test]
fn the_software_encoder_never_takes_a_short_picture() {
    if !equipment().software {
        eprintln!("SKIPPED: no Media Foundation H.264 encoder here");
        return;
    }
    start_mf();
    let (out, _received) = output();
    let mut encoder = Encoder::Software(Software::new(small(), out).unwrap());
    // An empty picture (what a pointer-only first frame gave, #20 after a
    // lock: MF_E_BUFFERTOOSMALL) is refused with its size.
    let error = encoder.encode(Rendered::Bytes(&[]), 0, false).unwrap_err();
    assert!(error.contains("0 bytes"), "{error}");
}

#[test]
fn the_gpu_converts_to_nv12_with_black_bars() {
    let Some(gpu) = video_gpu() else {
        eprintln!("SKIPPED: no card with video support here");
        return;
    };
    let format = probe();
    let mut converter = Converter::new(&gpu, format);
    if converter.kind() != "gpu" {
        eprintln!("SKIPPED: {} cannot convert BGRA to NV12", gpu.name);
        return;
    }
    let (w, h) = (format.width as usize, format.height as usize);
    // Red 1920×1080 into 1728×1080: bars of 54 rows above and below.
    for (width, height, bar) in [(1920, 1080, 54), (1280, 1024, 0)] {
        let (texture, desc) = plain(&gpu, width, height, [0, 0, 255, 255]);
        converter.take(&gpu, &texture, &desc).unwrap();
        let Rendered::Bytes(nv12) = converter.render(&gpu, None, false).unwrap() else {
            panic!("bytes asked for");
        };
        assert_eq!(nv12.len(), w * h * 3 / 2);
        let middle = nv12[(h / 2) * w + w / 2];
        assert!(
            middle.abs_diff(82) <= 3,
            "red's luma: {middle} ({}x{height})",
            width
        );
        if bar > 0 {
            let top = nv12[(bar / 2) * w + w / 2];
            assert!(top.abs_diff(16) <= 2, "the bar is black: {top}");
        } else {
            // 1280×1024 is narrower: bars on the sides.
            let side = nv12[(h / 2) * w + 4];
            assert!(side.abs_diff(16) <= 2, "the side bar is black: {side}");
        }
        // As a texture for a hardware encoder.
        assert!(matches!(
            converter.render(&gpu, Some((10, 10)), true).unwrap(),
            Rendered::Texture(_)
        ));
    }
}

#[test]
fn the_gpu_draws_the_pointer() {
    let Some(gpu) = video_gpu() else {
        eprintln!("SKIPPED: no card with video support here");
        return;
    };
    let format = probe();
    let mut converter = Converter::new(&gpu, format);
    if converter.kind() != "gpu" {
        eprintln!("SKIPPED: {} cannot convert BGRA to NV12", gpu.name);
        return;
    }
    let (texture, desc) = plain(&gpu, 1728, 1080, [0, 0, 0, 255]);
    converter.take(&gpu, &texture, &desc).unwrap();
    let Rendered::Bytes(nv12) = converter.render(&gpu, Some((500, 400)), false).unwrap() else {
        panic!("bytes asked for");
    };
    let w = 1728;
    assert!(
        nv12[400 * w + 500] > 200,
        "white centre: {}",
        nv12[400 * w + 500]
    );
    assert!(nv12[100 * w + 100] < 30, "black elsewhere");
}

#[test]
fn the_gpu_draws_the_pointer_shape_windows_gives() {
    let Some(gpu) = video_gpu() else {
        eprintln!("SKIPPED: no card with video support here");
        return;
    };
    let format = probe();
    let mut converter = Converter::new(&gpu, format);
    if converter.kind() != "gpu" {
        eprintln!("SKIPPED: {} cannot convert BGRA to NV12", gpu.name);
        return;
    }
    // A 16 × 16 monochrome pointer inverting the screen (AND and XOR
    // masks all ones), like the text cursor: white on a black screen.
    let shape = picture::PointerShape::new(1, 16, 32, 2, vec![0xFF; 64]).unwrap();
    converter.set_shape(shape);
    let (texture, desc) = plain(&gpu, 1728, 1080, [0, 0, 0, 255]);
    converter.take(&gpu, &texture, &desc).unwrap();
    // Its top-left at (500, 400); and one half off the screen.
    for (x, y) in [(500, 400), (1720, -8)] {
        let Rendered::Bytes(nv12) = converter.render(&gpu, Some((x, y)), false).unwrap() else {
            panic!("bytes asked for");
        };
        let w = 1728;
        let (cx, cy) = (
            (x + 4).clamp(0, 1727) as usize,
            (y + 12).clamp(0, 1079) as usize,
        );
        assert!(nv12[cy * w + cx] > 200, "inverted to white at ({cx}, {cy})");
        assert!(nv12[100 * w + 100] < 30, "black elsewhere");
    }
    // No dot around its top-left: the shape replaced it.
    let Rendered::Bytes(nv12) = converter.render(&gpu, Some((500, 400)), false).unwrap() else {
        panic!("bytes asked for");
    };
    assert!(
        nv12[396 * 1728 + 496] < 30,
        "nothing above-left of the shape"
    );
}

#[test]
fn a_hardware_encoder_makes_h264_from_textures() {
    let Some(gpu) = video_gpu() else {
        eprintln!("SKIPPED: no card with video support here");
        return;
    };
    start_mf();
    let format = probe();
    let mut converter = Converter::new(&gpu, format);
    let (out, mut received) = output();
    let Some(hardware) = Hardware::start(&gpu, format, &out) else {
        eprintln!("SKIPPED: no hardware H.264 encoder on {}", gpu.name);
        return;
    };
    let mut encoder = Encoder::Hardware(hardware);
    let mut sent = 0;
    let deadline = Instant::now() + Duration::from_secs(5);
    while sent < 10 && Instant::now() < deadline {
        if !encoder.ready() {
            std::thread::sleep(Duration::from_millis(2));
            continue;
        }
        let shade = 40 + sent as u8 * 20;
        let (texture, desc) = plain(&gpu, 1920, 1080, [shade, shade, shade, 255]);
        converter.take(&gpu, &texture, &desc).unwrap();
        let picture = converter.render(&gpu, None, true).unwrap();
        encoder.encode(picture, sent * 16_667, sent == 0).unwrap();
        sent += 1;
    }
    assert!(sent > 0, "the encoder never asked for a picture");
    let first = loop {
        match received.try_recv() {
            Ok(Some(frame)) => break frame,
            _ if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => panic!("no frame from {}", encoder.name()),
        }
    };
    assert!(first.key_frame && has_sps(&first.data));
    assert!(encoder.broken().is_none());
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

/// The names of the DLLs a PE file imports: (at load, delay-loaded).
fn imports(pe: &[u8]) -> (Vec<String>, Vec<String>) {
    let u16_at = |at: usize| u16::from_le_bytes([pe[at], pe[at + 1]]) as usize;
    let u32_at = |at: usize| u32::from_le_bytes(pe[at..at + 4].try_into().unwrap()) as usize;
    let header = u32_at(0x3c);
    assert_eq!(&pe[header..header + 4], b"PE\0\0");
    let sections = u16_at(header + 6);
    let optional = header + 24;
    assert_eq!(u16_at(optional), 0x20b, "PE32+");
    let directory = |index: usize| u32_at(optional + 112 + index * 8);
    let table = optional + u16_at(header + 20);
    let offset = |rva: usize| -> usize {
        (0..sections)
            .map(|i| table + i * 40)
            .find_map(|s| {
                let (va, size) = (u32_at(s + 12), u32_at(s + 8).max(u32_at(s + 16)));
                (va..va + size)
                    .contains(&rva)
                    .then(|| rva - va + u32_at(s + 20))
            })
            .expect("RVA outside the sections")
    };
    let name = |rva: usize| {
        let start = offset(rva);
        let end = start + pe[start..].iter().position(|&b| b == 0).unwrap();
        String::from_utf8_lossy(&pe[start..end]).to_ascii_lowercase()
    };
    // Import descriptors: 20 bytes, the name at 12; delay ones: 32 bytes,
    // the name at 4; both lists end with a zeroed entry.
    let list = |rva: usize, size: usize, at: usize| -> Vec<String> {
        if rva == 0 {
            return Vec::new();
        }
        let start = offset(rva);
        (0..)
            .map(|i| start + i * size)
            .take_while(|&entry| pe[entry..entry + size].iter().any(|&b| b != 0))
            .map(|entry| name(u32_at(entry + at)))
            .collect()
    };
    (list(directory(1), 20, 12), list(directory(13), 32, 4))
}

#[test]
fn media_foundation_is_delay_loaded() {
    // This test binary is linked like the app (build.rs): Padboard must
    // start on Windows N without Media Foundation.
    let pe = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let (load, delayed) = imports(&pe);
    assert!(load.iter().any(|n| n == "kernel32.dll"), "{load:?}");
    assert!(
        !load.iter().any(|n| n == "mfplat.dll"),
        "imported at load: {load:?}"
    );
    assert!(
        delayed.iter().any(|n| n == "mfplat.dll"),
        "not delay-loaded: {delayed:?}"
    );
    assert!(media_foundation(), "mfplat.dll is on this Windows");
}
