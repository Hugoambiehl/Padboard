//! The module driven as the game drives it (init, channels, input
//! callback, shutdown), with Padboard's side over TCP.

use std::ffi::{CStr, c_char, c_void};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use padboard_scs::ffi::{
    self, ChannelCallback, EventCallback, InitCommon, InputDevice, InputEvent, InputParams,
    TelemetryParams, Value,
};
use padboard_scs::{
    SESSION_DIR_ENV, scs_input_init, scs_input_shutdown, scs_telemetry_init, scs_telemetry_shutdown,
};
use padboard_scs_wire::{FromGame, INPUTS, SESSION_FILE, Session, ToGame, input_index, line};

/// What the module registered, as the game would keep it.
struct Registered {
    channels: Vec<(String, ChannelCallback, usize)>,
    events: Vec<(u32, EventCallback)>,
    device: Option<(InputDevice, Vec<String>)>,
}

// SAFETY: the device's pointers point into the module's static data.
unsafe impl Send for Registered {}

static REG: Mutex<Registered> = Mutex::new(Registered {
    channels: Vec::new(),
    events: Vec::new(),
    device: None,
});
static LOGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

unsafe extern "system" fn log(_kind: i32, message: *const c_char) {
    // SAFETY: the module passes a NUL-terminated string.
    let text = unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned();
    LOGS.lock().expect("logs").push(text);
}

unsafe extern "system" fn reg_event(event: u32, cb: EventCallback, _ctx: *mut c_void) -> i32 {
    REG.lock().expect("reg").events.push((event, cb));
    ffi::RESULT_OK
}

unsafe extern "system" fn unreg_event(_event: u32) -> i32 {
    ffi::RESULT_OK
}

unsafe extern "system" fn reg_channel(
    name: *const c_char,
    _index: u32,
    _kind: u32,
    _flags: u32,
    cb: ChannelCallback,
    ctx: *mut c_void,
) -> i32 {
    // SAFETY: the module passes a NUL-terminated name.
    let name = unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned();
    if name == "trailer.connected" {
        return ffi::RESULT_NOT_FOUND; // as a recent game would
    }
    REG.lock()
        .expect("reg")
        .channels
        .push((name, cb, ctx as usize));
    ffi::RESULT_OK
}

unsafe extern "system" fn unreg_channel(_name: *const c_char, _index: u32, _kind: u32) -> i32 {
    ffi::RESULT_OK
}

unsafe extern "system" fn reg_device(device: *const InputDevice) -> i32 {
    // SAFETY: the module's device, alive as long as the module.
    let d = unsafe { &*device };
    let names = (0..d.input_count as usize)
        .map(|i| {
            // SAFETY: `input_count` inputs with NUL-terminated names.
            unsafe { CStr::from_ptr((*d.inputs.add(i)).name) }
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    let copy = InputDevice {
        name: d.name,
        display_name: d.display_name,
        kind: d.kind,
        input_count: d.input_count,
        inputs: d.inputs,
        callback_context: d.callback_context,
        input_active_callback: d.input_active_callback,
        input_event_callback: d.input_event_callback,
    };
    REG.lock().expect("reg").device = Some((copy, names));
    ffi::RESULT_OK
}

fn common() -> InitCommon {
    InitCommon {
        game_name: c"Euro Truck Simulator 2".as_ptr(),
        game_id: c"eut2".as_ptr(),
        game_version: ffi::make_version(1, 18),
        log: Some(log),
    }
}

fn set(name: &str, value: &Value) {
    let reg = REG.lock().expect("reg");
    for (n, cb, ctx) in &reg.channels {
        if n == name {
            // SAFETY: the module's callback, with a value alive during the
            // call.
            unsafe { cb(std::ptr::null(), u32::MAX, value, *ctx as *mut c_void) };
        }
    }
}

/// One call of the input callback: the input and its state, if any.
fn poll(first_in_frame: bool) -> Option<(String, bool)> {
    let reg = REG.lock().expect("reg");
    let (device, names) = reg.device.as_ref().expect("device registered");
    let cb = device.input_event_callback.expect("callback");
    let mut event = InputEvent {
        input_index: 0,
        value: [0; 24],
    };
    let flags = if first_in_frame {
        ffi::INPUT_EVENT_FIRST_IN_FRAME
    } else {
        0
    };
    // SAFETY: the module's callback with an event to fill.
    let r = unsafe { cb(&raw mut event, flags, device.callback_context) };
    (r == ffi::RESULT_OK).then(|| {
        (
            names[event.input_index as usize].clone(),
            event.value[0] != 0,
        )
    })
}

/// The events of the next frames, until `count` came or 2 s passed.
fn frames(count: usize) -> Vec<(String, bool)> {
    let mut got = Vec::new();
    let until = Instant::now() + Duration::from_secs(2);
    while got.len() < count && Instant::now() < until {
        let mut first = true;
        while let Some(e) = poll(first) {
            got.push(e);
            first = false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    got
}

struct Padboard {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Padboard {
    fn connect(session: &Session, token: &str) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", session.port)).expect("connects");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .expect("timeout");
        let reader = BufReader::new(stream.try_clone().expect("clone"));
        let mut p = Self { stream, reader };
        p.send(&ToGame::Hello {
            token: token.into(),
            version: padboard_scs_wire::WIRE_VERSION,
        });
        p
    }

    fn send(&mut self, m: &ToGame) {
        self.stream.write_all(line(m).as_bytes()).expect("sends");
    }

    fn read(&mut self) -> Option<FromGame> {
        let mut text = String::new();
        match self.reader.read_line(&mut text) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(serde_json::from_str(&text).expect("a message")),
        }
    }

    /// States until one passes `check`.
    fn state_until(&mut self, check: impl Fn(&padboard_scs_wire::Telemetry) -> bool) {
        loop {
            match self.read() {
                Some(FromGame::State(t)) if check(&t) => return,
                Some(_) => {}
                None => panic!("no matching state"),
            }
        }
    }
}

#[test]
fn the_game_and_padboard() {
    let dir = std::env::temp_dir().join(format!("padboard-scs-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    // SAFETY: set before any other thread of this test binary reads it.
    unsafe { std::env::set_var(SESSION_DIR_ENV, &dir) };

    let telemetry = TelemetryParams {
        common: common(),
        register_for_event: Some(reg_event),
        unregister_from_event: Some(unreg_event),
        register_for_channel: Some(reg_channel),
        unregister_from_channel: Some(unreg_channel),
    };
    // SAFETY: as the game calls it.
    assert_eq!(
        unsafe { scs_telemetry_init(ffi::TELEMETRY_VERSION_1_01, &raw const telemetry) },
        ffi::RESULT_OK
    );
    let input = InputParams {
        common: common(),
        register_device: Some(reg_device),
    };
    // SAFETY: as the game calls it.
    assert_eq!(
        unsafe { scs_input_init(ffi::INPUT_VERSION_1_00, &raw const input) },
        ffi::RESULT_OK
    );
    {
        let reg = REG.lock().expect("reg");
        let (device, names) = reg.device.as_ref().expect("device");
        assert_eq!(device.kind, ffi::INPUT_DEVICE_SEMANTICAL);
        assert_eq!(names.len(), INPUTS.len());
        assert!(
            reg.channels
                .iter()
                .any(|(n, ..)| n == "trailer.0.connected")
        );
    }
    assert!(
        LOGS.lock()
            .expect("logs")
            .iter()
            .any(|l| l.contains("no channel trailer.connected")),
    );

    let path = dir.join(SESSION_FILE);
    let session: Session =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("session file")).expect("json");
    assert_eq!(session.token.len(), 64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    // A wrong token: closed, no welcome.
    let mut intruder = Padboard::connect(&session, &"0".repeat(64));
    assert!(intruder.read().is_none());

    let mut pad = Padboard::connect(&session, &session.token);
    match pad.read() {
        Some(FromGame::Welcome { game, version, .. }) => {
            assert_eq!(game, "eut2");
            assert_eq!(version, padboard_scs_wire::WIRE_VERSION);
        }
        other => panic!("{other:?}"),
    }
    pad.state_until(|_| true);

    set("truck.light.beam.low", &Value::new_bool(true));
    set("truck.speed", &Value::new_float(-5.0));
    pad.state_until(|t| t.low_beam && t.speed == 5.0);

    // A tap: down then up, in two frames.
    pad.send(&ToGame::Input {
        id: "horn".into(),
        down: true,
    });
    pad.send(&ToGame::Input {
        id: "horn".into(),
        down: false,
    });
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(poll(true), Some(("horn".into(), true)));
    assert_eq!(poll(false), None, "the up waits for the next frame");
    assert_eq!(poll(true), Some(("horn".into(), false)));
    assert_eq!(poll(false), None);

    // Unknown inputs are ignored; Padboard leaving releases what it held.
    pad.send(&ToGame::Input {
        id: "teleport".into(),
        down: true,
    });
    pad.send(&ToGame::Input {
        id: "airhorn".into(),
        down: true,
    });
    assert_eq!(frames(1), vec![("airhorn".into(), true)]);
    drop(pad);
    assert_eq!(frames(1), vec![("airhorn".into(), false)]);
    assert!(input_index("airhorn").is_some());

    // SAFETY: as the game calls them.
    scs_input_shutdown();
    assert!(path.exists(), "the telemetry side still runs");
    scs_telemetry_shutdown();
    assert!(!path.exists(), "the session file is removed");
    assert!(TcpStream::connect(("127.0.0.1", session.port)).is_err());
    std::fs::remove_dir_all(&dir).expect("clean");
}
