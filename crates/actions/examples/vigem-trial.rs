//! ViGEmBus trial (#41, Windows test plan section 37): before any
//! Padboard code, check that the ViGEmBus driver installed on this PC
//! takes a virtual Xbox 360 pad and that Windows and games see it.
//!
//! Never part of Padboard: not in the installer, not in a release. CI
//! builds it only when asked (`vigem-trial.yml`, run by hand).
//!
//! Talks to the driver itself (`DeviceIoControl`), written from the
//! interface described in ViGEmClient's public header
//! `include/ViGEm/km/BusShared.h` (MIT); no ViGEm code is copied.
//!
//! ```text
//! vigem-trial.exe [--seconds N]
//! ```
//!
//! Finds the bus, checks its interface version, plugs a pad, waits for
//! it, finds its XInput slot, then presses A (250 ms every 2 s) for N
//! seconds (default 60) and checks that XInput reads each press. Then
//! unplugs it and checks that the slot is free. The last line is
//! `TRIAL OK` or `TRIAL FAILED: <why>`. Closing the window before the
//! end must remove the pad too (the bus unplugs the pads of a closed
//! handle).

#[cfg(windows)]
fn main() {
    let mut seconds = 60u64;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.next().and_then(|v| v.parse().ok())) {
            ("--seconds", Some(n)) => seconds = n,
            _ => {
                eprintln!("usage: vigem-trial.exe [--seconds N]");
                std::process::exit(2);
            }
        }
    }
    match trial::run(seconds) {
        Ok(()) => println!("TRIAL OK"),
        Err(why) => {
            println!("TRIAL FAILED: {why}");
            std::process::exit(1);
        }
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("vigem-trial runs on Windows only (ViGEmBus is a Windows driver)");
    std::process::exit(1);
}

#[cfg(windows)]
mod trial {
    use std::ffi::c_void;
    use std::time::{Duration, Instant};

    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
        SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    };
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, ERROR_IO_PENDING, ERROR_SUCCESS, GENERIC_READ,
        GENERIC_WRITE, HANDLE, WAIT_OBJECT_0,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_NO_BUFFERING, FILE_FLAG_OVERLAPPED,
        FILE_FLAG_WRITE_THROUGH, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::{
        CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::UI::Input::XboxController::{XINPUT_STATE, XInputGetState};
    use windows::core::{GUID, PCWSTR};

    /// `GUID_DEVINTERFACE_BUSENUM_VIGEM`.
    const BUS: GUID = GUID::from_u128(0x96E42B22_F5E9_42F8_B043_ED0F932F014F);
    /// `VIGEM_COMMON_VERSION`: the interface this tool speaks.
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
    /// Microsoft's Xbox 360 pad, what ViGEmClient reports by default.
    const VENDOR_ID: u16 = 0x045E;
    const PRODUCT_ID: u16 = 0x028E;
    /// `XUSB_GAMEPAD_A`, also XInput's `XINPUT_GAMEPAD_A`.
    const BUTTON_A: u16 = 0x1000;
    /// Serial numbers tried for our pad (ViGEmClient tries from 1 up).
    const SERIALS: std::ops::RangeInclusive<u32> = 1..=16;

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
    #[derive(Clone, Copy, Default)]
    struct XusbReport {
        buttons: u16,
        left_trigger: u8,
        right_trigger: u8,
        thumb_lx: i16,
        thumb_ly: i16,
        thumb_rx: i16,
        thumb_ry: i16,
    }

    #[repr(C)]
    struct SubmitReport {
        size: u32,
        serial: u32,
        report: XusbReport,
    }

    // The driver checks `Size` against its own structures: no packing
    // pragma in BusShared.h, natural alignment.
    const _: () = assert!(size_of::<Versioned>() == 8);
    const _: () = assert!(size_of::<PlugIn>() == 16);
    const _: () = assert!(size_of::<XusbReport>() == 12);
    const _: () = assert!(size_of::<SubmitReport>() == 20);

    fn size<T>() -> u32 {
        u32::try_from(size_of::<T>()).expect("small structure")
    }

    fn describe(e: &windows::core::Error) -> String {
        format!("{} (0x{:08X})", e.message().trim(), e.code().0)
    }

    /// The bus device, opened like ViGEmClient opens it.
    struct Bus(HANDLE);

    impl Drop for Bus {
        fn drop(&mut self) {
            // SAFETY: our own handle, closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    impl Bus {
        fn open() -> Result<Self, String> {
            let paths = bus_paths()?;
            println!("bus interfaces found: {}", paths.len());
            let Some(path) = paths.first() else {
                return Err(
                    "no ViGEmBus device: the driver is not installed or not running".into(),
                );
            };
            println!("bus: {}", String::from_utf16_lossy(&path[..path.len() - 1]));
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
            .map_err(|e| format!("cannot open the bus: {}", describe(&e)))?;
            Ok(Self(handle))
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
            // SAFETY: `input` and `overlapped` outlive the request: it
            // is either finished or cancelled and waited for below.
            let result = unsafe {
                let sent = DeviceIoControl(
                    self.0,
                    code,
                    Some(std::ptr::from_ref(input).cast::<c_void>()),
                    size::<T>(),
                    None,
                    0,
                    None,
                    Some(&mut overlapped),
                );
                match sent {
                    Err(e) if e.code() != ERROR_IO_PENDING.to_hresult() => Err(e),
                    _ => {
                        let millis = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
                        if WaitForSingleObject(event, millis) != WAIT_OBJECT_0 {
                            let _ = CancelIoEx(self.0, Some(&overlapped));
                        }
                        GetOverlappedResult(self.0, &overlapped, &mut transferred, true)
                    }
                }
            };
            // SAFETY: the event created above, no longer waited on.
            let _ = unsafe { CloseHandle(event) };
            result
        }

        fn submit(&self, serial: u32, report: XusbReport) -> windows::core::Result<()> {
            let request = SubmitReport {
                size: size::<SubmitReport>(),
                serial,
                report,
            };
            self.ioctl(XUSB_SUBMIT_REPORT, &request, Duration::from_secs(2))
        }
    }

    /// Device paths (NUL-terminated) of every present ViGEmBus interface.
    fn bus_paths() -> Result<Vec<Vec<u16>>, String> {
        // SAFETY: the list is destroyed below; buffers are sized from
        // the driver's answer and 8-byte aligned (`u64`).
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
                if SetupDiEnumDeviceInterfaces(set, None, &BUS, index, &mut data).is_err() {
                    break;
                }
                let mut required = 0u32;
                let _ = SetupDiGetDeviceInterfaceDetailW(
                    set,
                    &data,
                    None,
                    0,
                    Some(&mut required),
                    None,
                );
                let mut buffer = vec![0u64; (required as usize).div_ceil(8).max(1)];
                let detail = buffer
                    .as_mut_ptr()
                    .cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                (*detail).cbSize = size::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                if let Err(e) =
                    SetupDiGetDeviceInterfaceDetailW(set, &data, Some(detail), required, None, None)
                {
                    println!("interface {index}: no path ({})", describe(&e));
                    continue;
                }
                let start = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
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

    /// XInput slots (0–3) with a pad, and their buttons.
    fn xinput() -> [Option<u16>; 4] {
        std::array::from_fn(|slot| {
            let mut state = XINPUT_STATE::default();
            // SAFETY: `state` is a valid XINPUT_STATE.
            let status = unsafe { XInputGetState(slot as u32, &mut state) };
            (status == ERROR_SUCCESS.0).then_some(state.Gamepad.wButtons.0)
        })
    }

    fn show_slots(slots: &[Option<u16>; 4]) -> String {
        let used: Vec<String> = (0..4)
            .filter(|&s| slots[s].is_some())
            .map(|s| s.to_string())
            .collect();
        if used.is_empty() {
            "none".into()
        } else {
            used.join(", ")
        }
    }

    pub fn run(seconds: u64) -> Result<(), String> {
        let before = xinput();
        println!("XInput slots in use before: {}", show_slots(&before));
        let bus = Bus::open()?;

        let version = Versioned {
            size: size::<Versioned>(),
            value: INTERFACE_VERSION,
        };
        bus.ioctl(CHECK_VERSION, &version, Duration::from_secs(5))
            .map_err(|e| {
                format!(
                    "the bus refused interface version {INTERFACE_VERSION}: {}",
                    describe(&e)
                )
            })?;
        println!("interface version {INTERFACE_VERSION}: accepted");

        let serial = plug(&bus)?;
        let result = exercise(&bus, serial, &before, seconds);
        let unplug = Versioned {
            size: size::<Versioned>(),
            value: serial,
        };
        match bus.ioctl(UNPLUG_TARGET, &unplug, Duration::from_secs(5)) {
            Ok(()) => println!("pad {serial} unplugged"),
            Err(e) => {
                let why = format!("cannot unplug pad {serial}: {}", describe(&e));
                return Err(result
                    .err()
                    .map_or(why.clone(), |first| format!("{first}; {why}")));
            }
        }
        result?;

        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let now = xinput();
            if now
                .iter()
                .zip(&before)
                .all(|(a, b)| a.is_some() == b.is_some())
            {
                println!("XInput slots in use after: {}", show_slots(&now));
                return Ok(());
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "XInput still shows the pad 3 s after unplugging (slots: {})",
                    show_slots(&now)
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn plug(bus: &Bus) -> Result<u32, String> {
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
                println!("serial {serial}: refused ({last})");
                continue;
            }
            println!("pad plugged as serial {serial}, waiting until it is ready…");
            let started = Instant::now();
            let ready = Versioned {
                size: size::<Versioned>(),
                value: serial,
            };
            return match bus.ioctl(WAIT_DEVICE_READY, &ready, Duration::from_secs(15)) {
                Ok(()) => {
                    println!("pad ready after {} ms", started.elapsed().as_millis());
                    Ok(serial)
                }
                // Drivers before 1.17 do not know this request.
                Err(e) if e.code() == ERROR_INVALID_PARAMETER.to_hresult() => {
                    println!("the bus does not know WAIT_DEVICE_READY (driver before 1.17?)");
                    Ok(serial)
                }
                Err(e) => {
                    let unplug = Versioned {
                        size: size::<Versioned>(),
                        value: serial,
                    };
                    let _ = bus.ioctl(UNPLUG_TARGET, &unplug, Duration::from_secs(5));
                    Err(format!("the pad never became ready: {}", describe(&e)))
                }
            };
        }
        Err(format!("no serial number accepted (last: {last})"))
    }

    fn exercise(
        bus: &Bus,
        serial: u32,
        before: &[Option<u16>; 4],
        seconds: u64,
    ) -> Result<(), String> {
        bus.submit(serial, XusbReport::default())
            .map_err(|e| format!("first report refused: {}", describe(&e)))?;

        let deadline = Instant::now() + Duration::from_secs(5);
        let slot = loop {
            let now = xinput();
            if let Some(slot) = (0..4).find(|&s| now[s].is_some() && before[s].is_none()) {
                break slot;
            }
            if Instant::now() > deadline {
                return Err(format!(
                    "no new XInput slot 5 s after plugging (slots in use: {})",
                    show_slots(&now)
                ));
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        println!("XInput sees the pad in slot {slot} (player {})", slot + 1);
        println!(
            "pressing A for 250 ms every 2 s for {seconds} s: open joy.cpl or a game now \
             (closing this window removes the pad)"
        );

        let end = Instant::now() + Duration::from_secs(seconds);
        let (mut presses, mut seen) = (0u32, 0u32);
        while Instant::now() < end {
            let down = XusbReport {
                buttons: BUTTON_A,
                ..Default::default()
            };
            bus.submit(serial, down)
                .map_err(|e| format!("report {presses} refused: {}", describe(&e)))?;
            std::thread::sleep(Duration::from_millis(100));
            let read = xinput()[slot];
            presses += 1;
            if read.is_some_and(|b| b & BUTTON_A != 0) {
                seen += 1;
            } else {
                println!("press {presses}: XInput did not read A down ({read:?})");
            }
            std::thread::sleep(Duration::from_millis(150));
            bus.submit(serial, XusbReport::default())
                .map_err(|e| format!("release {presses} refused: {}", describe(&e)))?;
            if presses % 5 == 0 {
                println!("{presses} presses, {seen} read by XInput");
            }
            std::thread::sleep(Duration::from_millis(1750));
        }
        println!("{presses} presses, {seen} read by XInput");
        if seen < presses {
            return Err(format!("XInput read A down {seen} times out of {presses}"));
        }
        Ok(())
    }
}
