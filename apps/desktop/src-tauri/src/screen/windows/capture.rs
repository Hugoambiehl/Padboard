//! The captured monitor's graphics card and its Desktop Duplication: the
//! main monitor (mirror), or VDD's once attached (extended screen).
//!
//! The duplication is lost on a mode change and on the secure desktop
//! (lock screen, UAC): `DXGI_ERROR_ACCESS_LOST`, then any new one is
//! refused (`E_ACCESSDENIED`) until the user's desktop is back. The
//! capture loop drops it and makes a new one ([`Duplication::new`]) until
//! that works; the device stays (only its removal ends the stream).

use std::time::Duration;

use windows::Win32::Foundation::{E_FAIL, HMODULE, LUID, RECT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_UNKNOWN};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
    ID3D11Multithread, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_ERROR_NOT_FOUND,
    DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO, DXGI_OUTDUPL_POINTER_SHAPE_INFO,
    IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
    IDXGIResource,
};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_ACCESS_FLAGS, DESKTOP_CONTROL_FLAGS, OpenInputDesktop, SetThreadDesktop,
};
use windows::core::{Error, Interface, Result as WinResult};

use super::super::picture::PointerShape;

/// Which monitor is captured.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Monitor {
    /// The main one (at the virtual desktop's origin).
    Main,
    /// VDD's, looked up again by its device path at every attempt
    /// ([`crate::vdd::windows::ccd::vdd_now`]): its GDI name moves, and a
    /// copy of a physical monitor (« Dupliquer ») is never captured.
    Vdd,
}

/// The graphics card showing the captured monitor, and our device on it.
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub adapter: IDXGIAdapter1,
    /// Its name ("NVIDIA GeForce RTX 4060").
    pub name: String,
    pub luid: LUID,
    /// The device has video support (GPU conversion, hardware encoders).
    pub video: bool,
}

impl std::fmt::Debug for Gpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Gpu")
            .field("name", &self.name)
            .field("video", &self.video)
            .finish_non_exhaustive()
    }
}

impl Gpu {
    /// A device on the card showing the main monitor, with video support
    /// when the card has it.
    pub fn main_monitor() -> WinResult<Self> {
        Self::for_monitor(&Monitor::Main)
    }

    /// A device on the card showing `monitor`.
    pub fn for_monitor(monitor: &Monitor) -> WinResult<Self> {
        let (adapter, _, _, _) = find_output(None, monitor)?;
        let base: IDXGIAdapter = adapter.cast()?;
        Self::create(Some(&base), D3D_DRIVER_TYPE_UNKNOWN)
    }

    /// A device of `driver` on `adapter` (or the default one).
    pub fn create(adapter: Option<&IDXGIAdapter>, driver: D3D_DRIVER_TYPE) -> WinResult<Self> {
        let create =
            |flags: D3D11_CREATE_DEVICE_FLAG| -> WinResult<(ID3D11Device, ID3D11DeviceContext)> {
                let mut device = None;
                let mut context = None;
                // SAFETY: out pointers to locals, filled on success.
                unsafe {
                    D3D11CreateDevice(
                        adapter,
                        driver,
                        HMODULE::default(),
                        flags,
                        None,
                        D3D11_SDK_VERSION,
                        Some(&mut device),
                        None,
                        Some(&mut context),
                    )?;
                }
                Ok((
                    device.ok_or_else(Error::empty)?,
                    context.ok_or_else(Error::empty)?,
                ))
            };
        let (device, context, video) = match create(
            D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        ) {
            Ok((device, context)) => (device, context, true),
            Err(e) => {
                tracing::info!(error = %e, "second screen: no video support on the graphics card");
                let (device, context) = create(D3D11_CREATE_DEVICE_BGRA_SUPPORT)?;
                (device, context, false)
            }
        };
        // Hardware encoders use the device from their own threads.
        if let Ok(multithread) = context.cast::<ID3D11Multithread>() {
            // SAFETY: a plain setting on a live interface.
            let _ = unsafe { multithread.SetMultithreadProtected(true) };
        }
        let dxgi: IDXGIDevice = device.cast()?;
        // SAFETY: COM calls on live interfaces.
        let adapter: IDXGIAdapter1 = unsafe { dxgi.GetAdapter()? }.cast()?;
        // SAFETY: as above.
        let desc = unsafe { adapter.GetDesc1()? };
        let name = String::from_utf16_lossy(&desc.Description)
            .trim_end_matches('\0')
            .trim()
            .to_owned();
        Ok(Self {
            device,
            context,
            adapter,
            name,
            luid: desc.AdapterLuid,
            video,
        })
    }
}

/// `monitor`'s output and its GDI name; for [`Monitor::Main`], the
/// monitor at the virtual desktop's origin, else the first monitor on the
/// desktop. Only among `only`'s outputs when given.
fn find_output(
    only: Option<&IDXGIAdapter1>,
    monitor: &Monitor,
) -> WinResult<(IDXGIAdapter1, IDXGIOutput1, RECT, String)> {
    let vdd = match monitor {
        Monitor::Main => None,
        Monitor::Vdd => match crate::vdd::windows::ccd::vdd_now() {
            crate::vdd::windows::ccd::VddNow::Extended(name) => Some(name),
            // Told apart from the lock screen (`input desktop: …`): the
            // virtual monitor was turned off or copies another one (Win+P,
            // Settings), see [`gone`].
            crate::vdd::windows::ccd::VddNow::Copy => {
                return Err(Error::new(
                    DXGI_ERROR_NOT_FOUND,
                    "VDD's monitor is a copy of another monitor",
                ));
            }
            crate::vdd::windows::ccd::VddNow::Off => {
                return Err(Error::new(
                    DXGI_ERROR_NOT_FOUND,
                    "VDD's monitor is not on the desktop",
                ));
            }
        },
    };
    let adapters: Vec<IDXGIAdapter1> = match only {
        Some(adapter) => vec![adapter.clone()],
        None => {
            // SAFETY: COM calls on live interfaces.
            let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
            // SAFETY: as above; the list ends with an error (not found).
            (0..)
                .map_while(|i| unsafe { factory.EnumAdapters1(i) }.ok())
                .collect()
        }
    };
    let mut first = None;
    for adapter in adapters {
        // SAFETY: as above.
        for output in (0..).map_while(|i| unsafe { adapter.EnumOutputs(i) }.ok()) {
            // SAFETY: as above.
            let desc = unsafe { output.GetDesc()? };
            if !desc.AttachedToDesktop.as_bool() {
                continue;
            }
            let rect = desc.DesktopCoordinates;
            let len = desc.DeviceName.iter().position(|&c| c == 0).unwrap_or(32);
            let name = String::from_utf16_lossy(&desc.DeviceName[..len]);
            match &vdd {
                Some(vdd) if name.eq_ignore_ascii_case(vdd) => {
                    return Ok((adapter.clone(), output.cast::<IDXGIOutput1>()?, rect, name));
                }
                Some(_) => {}
                None => {
                    let found = (adapter.clone(), output.cast::<IDXGIOutput1>()?, rect, name);
                    if (rect.left, rect.top) == (0, 0) {
                        return Ok(found);
                    }
                    first.get_or_insert(found);
                }
            }
        }
    }
    first.ok_or_else(|| match vdd {
        None => Error::new(E_FAIL, "no monitor on the desktop"),
        Some(name) => Error::new(
            DXGI_ERROR_NOT_FOUND,
            format!("no output {name} (VDD's) on the desktop"),
        ),
    })
}

/// Whether `e` means the captured monitor is no longer on the desktop
/// (not the lock screen nor UAC, where it is still there).
pub fn gone(e: &Error) -> bool {
    e.code() == DXGI_ERROR_NOT_FOUND
}

/// Whether `e` means the device itself is gone (driver update, card
/// removed): nothing to start again on it.
pub fn device_lost(e: &Error) -> bool {
    e.code() == DXGI_ERROR_DEVICE_REMOVED || e.code() == DXGI_ERROR_DEVICE_RESET
}

/// Attaches this thread to the desktop receiving input (the user's, once
/// the lock screen or UAC is gone), as Microsoft's duplication sample
/// does; refused while the secure desktop is shown. A thread that cannot
/// switch (it would own a window) stays where it is and tries anyway.
fn attach_input_desktop() -> WinResult<()> {
    // SAFETY: plain calls; the handle is closed right after use (the
    // thread keeps the desktop). GENERIC_ALL as in Microsoft's sample.
    unsafe {
        let desktop = OpenInputDesktop(
            DESKTOP_CONTROL_FLAGS(0),
            false,
            DESKTOP_ACCESS_FLAGS(0x1000_0000),
        )?;
        if let Err(e) = SetThreadDesktop(desktop) {
            tracing::debug!(error = %e, "second screen: input desktop not attached");
        }
        let _ = CloseDesktop(desktop);
    }
    Ok(())
}

/// What a wait for the screen gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    /// A new picture went to the converter.
    pub picture: bool,
    /// The pointer moved or appeared / disappeared.
    pub pointer: bool,
    /// Screen updates Windows made since the last frame acquired
    /// (`AccumulatedFrames`).
    pub accumulated: u32,
}

/// Desktop Duplication of the captured monitor.
pub struct Duplication {
    duplication: IDXGIOutputDuplication,
    /// Where the monitor is on the virtual desktop.
    pub monitor: RECT,
    /// Its output's GDI name (`\\.\DISPLAY21`), as it was then.
    pub output_name: String,
    /// The pointer on the monitor (its pixels, the top-left of its
    /// shape), when visible.
    pub pointer: Option<(i32, i32)>,
    /// A shape Windows gave since [`Self::take_shape`] last ran.
    new_shape: Option<PointerShape>,
    /// A picture was taken from this duplication: until then every frame
    /// is copied (the first one may carry only a pointer update, its
    /// texture still holds the whole desktop).
    have_picture: bool,
}

impl std::fmt::Debug for Duplication {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Duplication")
            .field(
                "monitor",
                &(
                    self.monitor.left,
                    self.monitor.top,
                    self.monitor.right,
                    self.monitor.bottom,
                ),
            )
            .finish_non_exhaustive()
    }
}

impl Duplication {
    /// Duplicates `monitor`, which must be on `gpu`'s card.
    pub fn new(gpu: &Gpu, monitor: &Monitor) -> WinResult<Self> {
        if let Err(e) = attach_input_desktop() {
            // The secure desktop: DuplicateOutput would be refused too.
            return Err(Error::new(
                e.code(),
                format!("input desktop: {}", e.message()),
            ));
        }
        let (_, output, monitor, output_name) = find_output(Some(&gpu.adapter), monitor)?;
        // SAFETY: COM calls on live interfaces.
        let (duplication, rotation) = unsafe {
            let rotation = output.GetDesc()?.Rotation;
            (output.DuplicateOutput(&gpu.device)?, rotation)
        };
        // SAFETY: as above.
        let desc = unsafe { duplication.GetDesc() };
        tracing::info!(
            monitor = ?(monitor.left, monitor.top, monitor.right, monitor.bottom),
            width = desc.ModeDesc.Width,
            height = desc.ModeDesc.Height,
            format = desc.ModeDesc.Format.0,
            rotation = rotation.0,
            output = %output_name,
            in_system_memory = desc.DesktopImageInSystemMemory.as_bool(),
            "second screen: duplication started"
        );
        Ok(Self {
            duplication,
            monitor,
            output_name,
            pointer: None,
            new_shape: None,
            have_picture: false,
        })
    }

    /// The monitor's size.
    pub fn size(&self) -> (u32, u32) {
        (
            u32::try_from(self.monitor.right - self.monitor.left).unwrap_or(0),
            u32::try_from(self.monitor.bottom - self.monitor.top).unwrap_or(0),
        )
    }

    /// Waits up to `timeout` (zero: only looks) for the screen to change;
    /// a new picture is handed to `take` while acquired. `Ok(None)`:
    /// nothing changed.
    pub fn next(
        &mut self,
        timeout: Duration,
        take: impl FnOnce(&ID3D11Texture2D, &D3D11_TEXTURE2D_DESC) -> WinResult<()>,
    ) -> WinResult<Option<Frame>> {
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        let wait = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        // SAFETY: out pointers to locals.
        match unsafe {
            self.duplication
                .AcquireNextFrame(wait, &mut info, &mut resource)
        } {
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(e) => return Err(e),
            Ok(()) => {}
        }
        let mut frame = Frame {
            picture: false,
            pointer: false,
            accumulated: info.AccumulatedFrames,
        };
        if info.LastMouseUpdateTime != 0 {
            let pointer = info.PointerPosition.Visible.as_bool().then_some((
                info.PointerPosition.Position.x,
                info.PointerPosition.Position.y,
            ));
            frame.pointer = pointer != self.pointer;
            self.pointer = pointer;
        }
        if info.PointerShapeBufferSize > 0 {
            match self.pointer_shape(info.PointerShapeBufferSize) {
                Ok(Some(shape)) => {
                    frame.pointer = true;
                    self.new_shape = Some(shape);
                }
                Ok(None) => {}
                Err(e) => tracing::debug!(error = %e, "second screen: pointer shape not read"),
            }
        }
        let result = match &resource {
            Some(resource) if info.LastPresentTime != 0 || !self.have_picture => {
                self.copy(resource, take).map(|()| frame.picture = true)
            }
            _ => Ok(()),
        };
        // SAFETY: the frame acquired above.
        let released = unsafe { self.duplication.ReleaseFrame() };
        result?;
        released?;
        Ok(Some(frame))
    }

    /// The pointer's new shape, once (the converter keeps it).
    pub fn take_shape(&mut self) -> Option<PointerShape> {
        self.new_shape.take()
    }

    /// Reads the pointer's shape of the frame acquired (`size` bytes).
    fn pointer_shape(&self, size: u32) -> WinResult<Option<PointerShape>> {
        let mut data = vec![0u8; size as usize];
        let mut required = 0;
        let mut info = DXGI_OUTDUPL_POINTER_SHAPE_INFO::default();
        // SAFETY: a buffer of `size` bytes and out pointers to locals,
        // while the frame is acquired.
        unsafe {
            self.duplication.GetFramePointerShape(
                size,
                data.as_mut_ptr().cast(),
                &mut required,
                &mut info,
            )?;
        }
        data.truncate(required.min(size) as usize);
        let shape = PointerShape::new(info.Type, info.Width, info.Height, info.Pitch, data);
        tracing::debug!(
            kind = info.Type,
            width = info.Width,
            height = info.Height,
            hotspot = ?(info.HotSpot.x, info.HotSpot.y),
            used = shape.is_some(),
            "second screen: pointer shape"
        );
        Ok(shape)
    }

    fn copy(
        &mut self,
        resource: &IDXGIResource,
        take: impl FnOnce(&ID3D11Texture2D, &D3D11_TEXTURE2D_DESC) -> WinResult<()>,
    ) -> WinResult<()> {
        let texture: ID3D11Texture2D = resource.cast()?;
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: out pointer to a local.
        unsafe { texture.GetDesc(&mut desc) };
        if !self.have_picture {
            tracing::info!(
                width = desc.Width,
                height = desc.Height,
                format = desc.Format.0,
                bind = desc.BindFlags,
                "second screen: first picture"
            );
        }
        take(&texture, &desc)?;
        self.have_picture = true;
        Ok(())
    }
}
