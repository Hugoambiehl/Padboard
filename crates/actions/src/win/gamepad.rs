//! Virtual game controller on Windows (#41): an Xbox 360 pad plugged into
//! the ViGEmBus driver (BSD-3-Clause, installed on request by the desktop
//! app, never shipped with Padboard).
//!
//! Talks to the driver itself (`DeviceIoControl`), written from the
//! interface of ViGEmClient's public header `BusShared.h` (MIT); no ViGEm
//! code is copied. Checked on the test PC with the trial tool first
//! (`examples/vigem-trial.rs`, Windows test plan section 37).
//!
//! Made at the first gamepad action, like on Linux (a controller always
//! there would show up in every game). The bus unplugs the pads of a
//! handle that closes: Padboard never leaves one behind, even killed.

use std::collections::BTreeSet;
use std::ffi::c_void;
use std::time::Duration;

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_INVALID_PARAMETER, ERROR_IO_PENDING, ERROR_SUCCESS, GENERIC_READ,
    GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_NO_BUFFERING, FILE_FLAG_OVERLAPPED,
    FILE_FLAG_WRITE_THROUGH, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{GUID, PCWSTR, w};

use crate::xusb::{XusbReport, report};
use crate::{ActionError, GamepadButton, GamepadDriver};

/// `GUID_DEVINTERFACE_BUSENUM_VIGEM`.
const BUS: GUID = GUID::from_u128(0x96E4_2B22_F5E9_42F8_B043_ED0F_932F_014F);
/// `VIGEM_COMMON_VERSION`: the interface spoken here.
const INTERFACE_VERSION: u32 = 0x0001;

/// `CTL_CODE(FILE_DEVICE_BUS_EXTENDER, 0x801 + index, METHOD_BUFFERED,
/// FILE_WRITE_DATA)`.
const fn write_ioctl(index: u32) -> u32 {
    const FILE_DEVICE_BUS_EXTENDER: u32 = 0x2A;
    const FILE_WRITE_DATA: u32 = 2;
    (FILE_DEVICE_BUS_EXTENDER << 16) | (FILE_WRITE_DATA << 14) | ((0x801 + index) << 2)
}
const PLUGIN_TARGET: u32 = write_ioctl(0x000);
const UNPLUG_TARGET: u32 = write_ioctl(0x001);
const CHECK_VERSION: u32 = write_ioctl(0x002);
const WAIT_DEVICE_READY: u32 = write_ioctl(0x003);
const XUSB_SUBMIT_REPORT: u32 = write_ioctl(0x201);

/// `Xbox360Wired` in `VIGEM_TARGET_TYPE`.
const XBOX_360_WIRED: i32 = 0;
/// Microsoft's wired Xbox 360 pad, as on Linux: games know it.
const VENDOR_ID: u16 = 0x045E;
const PRODUCT_ID: u16 = 0x028E;
/// Serial numbers tried (ViGEmClient tries from 1 up): another program's
/// pads hold some.
const SERIALS: std::ops::RangeInclusive<u32> = 1..=16;
/// Time for XInput and games to notice the new pad (the trial saw it in
/// XInput within a few hundred milliseconds).
const PAD_SETTLE: Duration = Duration::from_millis(300);

#[repr(C)]
struct Versioned {
    size: u32,
    value: u32,
}

#[repr(C)]
struct PlugIn {
    size: u32,
    serial: u32,
    target_type: i32,
    vendor_id: u16,
    product_id: u16,
}

#[repr(C)]
struct SubmitReport {
    size: u32,
    serial: u32,
    report: XusbReport,
}

// The driver checks `Size` against its own structures.
const _: () = assert!(size_of::<Versioned>() == 8);
const _: () = assert!(size_of::<PlugIn>() == 16);
const _: () = assert!(size_of::<SubmitReport>() == 20);

fn size<T>() -> u32 {
    u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
}

fn describe(e: &windows::core::Error) -> String {
    format!("{} (0x{:08X})", e.message().trim(), e.code().0)
}

/// Is the ViGEmBus driver installed and running (its bus interface
/// present)? Read by the desktop app for the library and its card.
#[must_use]
pub fn bus_present() -> bool {
    bus_paths().is_ok_and(|paths| !paths.is_empty())
}

/// Is ViGEmBus's service marked for deletion (`DeleteFlag` = 1, written
/// by the service manager when a service still in use is deleted)? Its
/// bus then keeps running until the next restart. Readable by every
/// account.
#[must_use]
pub fn service_marked_for_deletion() -> bool {
    let mut value = 0u32;
    let mut size = size::<u32>();
    // SAFETY: a DWORD buffer and its size.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SYSTEM\\CurrentControlSet\\Services\\ViGEmBus"),
            w!("DeleteFlag"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    result == ERROR_SUCCESS && value == 1
}

/// Device paths (NUL-terminated) of every present ViGEmBus interface.
fn bus_paths() -> Result<Vec<Vec<u16>>, String> {
    // SAFETY: the list is destroyed below; buffers are sized from the
    // driver's answer and 8-byte aligned (`u64`).
    unsafe {
        let set = SetupDiGetClassDevsW(
            Some(&BUS),
            PCWSTR::null(),
            None,
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
        .map_err(|e| format!("SetupDiGetClassDevs: {}", describe(&e)))?;
        let mut paths = Vec::new();
        for index in 0.. {
            let mut data = SP_DEVICE_INTERFACE_DATA {
                cbSize: size::<SP_DEVICE_INTERFACE_DATA>(),
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &BUS, index, &raw mut data).is_err() {
                break;
            }
            let mut required = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(
                set,
                &raw const data,
                None,
                0,
                Some(&raw mut required),
                None,
            );
            let mut buffer = vec![0u64; (required as usize).div_ceil(8).max(1)];
            let detail = buffer
                .as_mut_ptr()
                .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            if SetupDiGetDeviceInterfaceDetailW(
                set,
                &raw const data,
                Some(detail),
                required,
                None,
                None,
            )
            .is_err()
            {
                continue;
            }
            let start = (&raw const (*detail).DevicePath).cast::<u16>();
            let mut len = 0;
            while *start.add(len) != 0 {
                len += 1;
            }
            paths.push(std::slice::from_raw_parts(start, len + 1).to_vec());
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        Ok(paths)
    }
}

/// The bus, opened like ViGEmClient opens it. The raw handle is kept as
/// an integer: `HANDLE` is not `Send`, the executor is shared.
#[derive(Debug)]
struct Bus(isize);

impl Bus {
    fn handle(&self) -> HANDLE {
        HANDLE(self.0 as *mut c_void)
    }

    fn open() -> Result<Self, ActionError> {
        let paths = bus_paths().map_err(ActionError::Failed)?;
        let Some(path) = paths.first() else {
            return Err(ActionError::GamepadDriver(GamepadDriver::Missing));
        };
        // SAFETY: a NUL-terminated path; the handle is owned by `Bus`.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL
                    | FILE_FLAG_NO_BUFFERING
                    | FILE_FLAG_WRITE_THROUGH
                    | FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .map_err(|e| ActionError::Failed(format!("cannot open ViGEmBus: {}", describe(&e))))?;
        Ok(Self(handle.0 as isize))
    }

    /// One request, waited for at most `timeout`.
    fn ioctl<T>(&self, code: u32, input: &T, timeout: Duration) -> windows::core::Result<()> {
        // SAFETY: an unnamed auto-reset event, closed below.
        let event = unsafe { CreateEventW(None, false, false, PCWSTR::null()) }?;
        let mut overlapped = OVERLAPPED {
            hEvent: event,
            ..Default::default()
        };
        let mut transferred = 0u32;
        let handle = self.handle();
        // SAFETY: `input` and `overlapped` outlive the request: it is
        // either finished or cancelled and waited for below.
        let result = unsafe {
            let sent = DeviceIoControl(
                handle,
                code,
                Some(std::ptr::from_ref(input).cast::<c_void>()),
                size::<T>(),
                None,
                0,
                None,
                Some(&raw mut overlapped),
            );
            match sent {
                Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => Err(e),
                _ => {
                    let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
                    if WaitForSingleObject(event, millis) != WAIT_OBJECT_0 {
                        let _ = CancelIoEx(handle, Some(&raw const overlapped));
                    }
                    GetOverlappedResult(handle, &raw const overlapped, &raw mut transferred, true)
                }
            }
        };
        // SAFETY: the event created above, no longer waited on.
        let _ = unsafe { CloseHandle(event) };
        result
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        // SAFETY: our own handle, closed once (the bus then unplugs its pads).
        let _ = unsafe { CloseHandle(self.handle()) };
    }
}

/// The virtual pad and which buttons are down.
#[derive(Debug)]
pub struct Gamepad {
    bus: Bus,
    serial: u32,
    down: BTreeSet<GamepadButton>,
}

impl Gamepad {
    /// Plugs a pad into the bus and waits until Windows has it.
    ///
    /// # Errors
    /// [`ActionError::GamepadDriver`] without the driver or while its
    /// removal waits for a restart, [`ActionError::Failed`] if the bus
    /// refuses.
    pub fn create() -> Result<Self, ActionError> {
        if let state @ GamepadDriver::RestartPending = crate::gamepad_driver() {
            return Err(ActionError::GamepadDriver(state));
        }
        let bus = Bus::open()?;
        let version = Versioned {
            size: size::<Versioned>(),
            value: INTERFACE_VERSION,
        };
        bus.ioctl(CHECK_VERSION, &version, Duration::from_secs(5))
            .map_err(|e| {
                ActionError::Failed(format!(
                    "ViGEmBus refused interface version {INTERFACE_VERSION}: {}",
                    describe(&e)
                ))
            })?;
        let serial = plug(&bus)?;
        let pad = Self {
            bus,
            serial,
            down: BTreeSet::new(),
        };
        pad.submit()?;
        std::thread::sleep(PAD_SETTLE);
        tracing::info!(serial, "ViGEmBus virtual game controller plugged in");
        Ok(pad)
    }

    /// # Errors
    /// [`ActionError::Failed`] if the bus refuses the report (driver gone).
    pub fn set(&mut self, button: GamepadButton, pressed: bool) -> Result<(), ActionError> {
        if pressed {
            self.down.insert(button);
        } else {
            self.down.remove(&button);
        }
        self.submit()
    }

    fn submit(&self) -> Result<(), ActionError> {
        let request = SubmitReport {
            size: size::<SubmitReport>(),
            serial: self.serial,
            report: report(&self.down),
        };
        self.bus
            .ioctl(XUSB_SUBMIT_REPORT, &request, Duration::from_secs(2))
            .map_err(|e| {
                ActionError::Failed(format!("ViGEmBus refused the report: {}", describe(&e)))
            })
    }
}

impl Drop for Gamepad {
    fn drop(&mut self) {
        let unplug = Versioned {
            size: size::<Versioned>(),
            value: self.serial,
        };
        match self
            .bus
            .ioctl(UNPLUG_TARGET, &unplug, Duration::from_secs(2))
        {
            Ok(()) => tracing::info!(serial = self.serial, "virtual game controller unplugged"),
            // Closing the handle unplugs it anyway.
            Err(e) => tracing::warn!(serial = self.serial, "unplug: {}", describe(&e)),
        }
    }
}

/// Plugs a pad under the first free serial number and waits until ready.
fn plug(bus: &Bus) -> Result<u32, ActionError> {
    let mut last = String::new();
    for serial in SERIALS {
        let request = PlugIn {
            size: size::<PlugIn>(),
            serial,
            target_type: XBOX_360_WIRED,
            vendor_id: VENDOR_ID,
            product_id: PRODUCT_ID,
        };
        if let Err(e) = bus.ioctl(PLUGIN_TARGET, &request, Duration::from_secs(10)) {
            last = describe(&e);
            continue;
        }
        let ready = Versioned {
            size: size::<Versioned>(),
            value: serial,
        };
        return match bus.ioctl(WAIT_DEVICE_READY, &ready, Duration::from_secs(15)) {
            Ok(()) => Ok(serial),
            // Drivers before 1.17 do not know this request.
            Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => Ok(serial),
            Err(e) => {
                let unplug = Versioned {
                    size: size::<Versioned>(),
                    value: serial,
                };
                let _ = bus.ioctl(UNPLUG_TARGET, &unplug, Duration::from_secs(5));
                Err(ActionError::Failed(format!(
                    "the virtual game controller never became ready: {}",
                    describe(&e)
                )))
            }
        };
    }
    Err(ActionError::Failed(format!(
        "ViGEmBus accepted no serial number for a new pad (last: {last})"
    )))
}
