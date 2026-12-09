//! Padboard's game module for Euro Truck Simulator 2 and American Truck
//! Simulator (#93), built on the SCS SDK 1.17 (MIT).
//!
//! Installed by Padboard in the game's `plugins` folder, it reads the
//! truck through the telemetry API and registers a *semantical* input
//! device: its inputs are the game's own controls (`horn`, `light`…), so
//! the player binds nothing. It talks to Padboard over `127.0.0.1`
//! ([`link`], [`padboard_scs_wire`]).
//!
//! Every function the game calls catches panics (unwinding into the game
//! would end it) and does no input / output beyond short locks.

use std::ffi::{CStr, CString, c_char, c_void};
use std::net::{Ipv4Addr, TcpListener};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;

use padboard_scs_wire::{INPUTS, SESSION_FILE, Session, Telemetry, line};

pub mod ffi;
pub mod link;

use ffi::{
    Configuration, DeviceInput, InputDevice, InputEvent, InputParams, LogFn, NamedValue,
    TelemetryParams, Value,
};
use link::Shared;

/// Overrides where the session file goes (tests): by default the game's
/// `plugins` folder, beside the module.
pub const SESSION_DIR_ENV: &str = "PADBOARD_SCS_SESSION_DIR";

const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The module while the game runs: started by the first of
/// `scs_telemetry_init` / `scs_input_init`, stopped by the last shutdown.
struct Running {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
    session: Option<(PathBuf, String)>,
    telemetry: bool,
    input: bool,
    log: Option<LogFn>,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn running() -> MutexGuard<'static, Option<Running>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn shared() -> Option<Arc<Shared>> {
    running().as_ref().map(|r| Arc::clone(&r.shared))
}

/// Runs a function the game called, never letting a panic out.
fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

fn game_log(log: Option<LogFn>, kind: i32, message: &str) {
    let (Some(log), Ok(text)) = (log, CString::new(format!("[padboard] {message}"))) else {
        return;
    };
    // SAFETY: the game's own log function, called on its thread with a
    // NUL-terminated string that outlives the call.
    unsafe { log(kind, text.as_ptr()) };
}

/// Writes the link thread's messages to the game's log (game thread).
fn flush_logs() {
    let guard = running();
    if let Some(r) = guard.as_ref() {
        for message in r.shared.take_logs() {
            game_log(r.log, ffi::LOG_MESSAGE, &message);
        }
    }
}

/// # Safety
/// `ptr` is null or a NUL-terminated string.
unsafe fn text(ptr: *const c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: by the caller.
    unsafe { CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}

/// Starts the module for one of the two APIs (`telemetry` or not).
fn start(game: &str, log: Option<LogFn>, telemetry: bool) -> Result<(), String> {
    let mut guard = running();
    if let Some(r) = guard.as_mut() {
        if telemetry {
            r.telemetry = true;
        } else {
            r.input = true;
        }
        return Ok(());
    }
    let shared = Arc::new(Shared::new(game));
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| format!("listen: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("listen: {e}"))?
        .port();
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("random: {e}"))?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let session = match session_dir() {
        Some(dir) => {
            let path = dir.join(SESSION_FILE);
            let content = line(&Session {
                port,
                token: token.clone(),
                pid: std::process::id(),
            });
            write_private(&path, content.as_bytes())
                .map_err(|e| format!("{}: {e}", path.display()))?;
            Some((path, token.clone()))
        }
        None => return Err("the game's folder is unknown".into()),
    };
    let thread = {
        let shared = Arc::clone(&shared);
        std::thread::Builder::new()
            .name("padboard-link".into())
            .spawn(move || link::run(&shared, &listener, &token, VERSION))
            .map_err(|e| format!("thread: {e}"))?
    };
    game_log(
        log,
        ffi::LOG_MESSAGE,
        &format!("{VERSION} ready on port {port}"),
    );
    *guard = Some(Running {
        shared,
        thread: Some(thread),
        session,
        telemetry,
        input: !telemetry,
        log,
    });
    Ok(())
}

/// One API shut down; the last one stops the thread and removes the
/// session file.
fn stop(telemetry: bool) {
    let mut guard = running();
    let Some(r) = guard.as_mut() else {
        return;
    };
    if telemetry {
        r.telemetry = false;
    } else {
        r.input = false;
    }
    if r.telemetry || r.input {
        return;
    }
    let Some(mut r) = guard.take() else {
        return;
    };
    drop(guard);
    r.shared.stop();
    if let Some(t) = r.thread.take() {
        let _ = t.join();
    }
    if let Some((path, token)) = r.session {
        // Only ours: another game may have started since.
        let ours = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<Session>(&s).ok())
            .is_some_and(|s| s.token == token);
        if ours {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// The game's `plugins` folder (beside its program), or the test one.
fn session_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(SESSION_DIR_ENV) {
        return Some(dir.into());
    }
    Some(std::env::current_exe().ok()?.parent()?.join("plugins"))
}

/// Writes `bytes` readable by the user only, replacing `path` whole.
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options.open(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

// ---------------------------------------------------------------- telemetry

enum Field {
    Bool(fn(&mut Telemetry) -> &mut bool),
    Float(fn(&mut Telemetry) -> &mut f32),
}

/// The channels read, by name; the callback's context is the index here.
const CHANNELS: &[(&CStr, Field)] = &[
    (c"truck.engine.enabled", Field::Bool(|t| &mut t.engine)),
    (
        c"truck.brake.parking",
        Field::Bool(|t| &mut t.parking_brake),
    ),
    (c"truck.lblinker", Field::Bool(|t| &mut t.lblinker)),
    (c"truck.rblinker", Field::Bool(|t| &mut t.rblinker)),
    (c"truck.hazard.warning", Field::Bool(|t| &mut t.hazard)),
    (c"truck.light.beam.low", Field::Bool(|t| &mut t.low_beam)),
    (
        c"truck.light.parking",
        Field::Bool(|t| &mut t.parking_lights),
    ),
    (c"truck.light.beam.high", Field::Bool(|t| &mut t.high_beam)),
    (c"truck.light.beacon", Field::Bool(|t| &mut t.beacon)),
    (c"truck.wipers", Field::Bool(|t| &mut t.wipers)),
    // The first trailer: its own name since SDK 1.14, the older one
    // before (a game refuses the one it does not know, logged).
    (c"trailer.0.connected", Field::Bool(|t| &mut t.trailer)),
    (c"trailer.connected", Field::Bool(|t| &mut t.trailer)),
    (c"truck.speed", Field::Float(|t| &mut t.speed)),
    (c"truck.cruise_control", Field::Float(|t| &mut t.cruise)),
    (
        c"truck.navigation.speed.limit",
        Field::Float(|t| &mut t.speed_limit),
    ),
    (c"truck.fuel.amount", Field::Float(|t| &mut t.fuel)),
    (
        c"truck.navigation.distance",
        Field::Float(|t| &mut t.nav_distance),
    ),
    (c"truck.navigation.time", Field::Float(|t| &mut t.nav_time)),
];

unsafe extern "system" fn channel(
    _name: *const c_char,
    _index: u32,
    value: *const Value,
    ctx: *mut c_void,
) {
    guarded((), || {
        let Some((_, field)) = CHANNELS.get(ctx as usize) else {
            return;
        };
        let Some(shared) = shared() else {
            return;
        };
        // SAFETY: null (no value now) or a value the game keeps valid
        // during the call.
        let value = unsafe { value.as_ref() };
        match field {
            Field::Bool(f) => {
                let v = value.and_then(Value::as_bool).unwrap_or(false);
                shared.update(|t| *f(t) = v);
            }
            Field::Float(f) => {
                let v = value.and_then(Value::as_float).unwrap_or(0.0);
                let v = if v.is_finite() { v.abs() } else { 0.0 };
                shared.update(|t| *f(t) = v);
            }
        }
    });
}

unsafe extern "system" fn event(event: u32, info: *const c_void, _ctx: *mut c_void) {
    guarded((), || {
        flush_logs();
        let Some(shared) = shared() else {
            return;
        };
        match event {
            ffi::EVENT_PAUSED => shared.update(|t| t.paused = true),
            ffi::EVENT_STARTED => shared.update(|t| t.paused = false),
            ffi::EVENT_CONFIGURATION => {
                // SAFETY: the game passes a configuration with this event.
                if let Some(capacity) = unsafe { fuel_capacity(info.cast()) } {
                    shared.update(|t| t.fuel_capacity = capacity);
                }
            }
            _ => {}
        }
    });
}

/// The truck's fuel capacity, from a `truck` configuration event.
///
/// # Safety
/// `config` is null or the game's configuration, attributes ending with a
/// null name.
unsafe fn fuel_capacity(config: *const Configuration) -> Option<f32> {
    // SAFETY: by the caller.
    let config = unsafe { config.as_ref() }?;
    // SAFETY: by the caller.
    if unsafe { text(config.id) } != "truck" || config.attributes.is_null() {
        return None;
    }
    let mut attr: *const NamedValue = config.attributes;
    loop {
        // SAFETY: inside the array, which ends with a null name.
        let a = unsafe { &*attr };
        if a.name.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated name.
        if unsafe { CStr::from_ptr(a.name) } == c"fuel.capacity" {
            return a.value.as_float();
        }
        // SAFETY: not the last entry (its name is not null).
        attr = unsafe { attr.add(1) };
    }
}

/// Called by the game when it loads the module.
///
/// # Safety
/// The game's own call: `params` matches `version`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn scs_telemetry_init(
    version: u32,
    params: *const TelemetryParams,
) -> ffi::ScsResult {
    guarded(ffi::RESULT_GENERIC_ERROR, || {
        if version != ffi::TELEMETRY_VERSION_1_00 && version != ffi::TELEMETRY_VERSION_1_01 {
            return ffi::RESULT_UNSUPPORTED;
        }
        // SAFETY: by the caller.
        let Some(p) = (unsafe { params.as_ref() }) else {
            return ffi::RESULT_GENERIC_ERROR;
        };
        let log = p.common.log;
        // SAFETY: a game id from the SDK.
        let game = unsafe { text(p.common.game_id) };
        if game != "eut2" && game != "ats" {
            game_log(log, ffi::LOG_WARNING, &format!("unknown game {game}"));
            return ffi::RESULT_UNSUPPORTED;
        }
        let (Some(reg_event), Some(reg_channel)) = (p.register_for_event, p.register_for_channel)
        else {
            return ffi::RESULT_GENERIC_ERROR;
        };
        if let Err(e) = start(&game, log, true) {
            game_log(log, ffi::LOG_ERROR, &e);
            return ffi::RESULT_GENERIC_ERROR;
        }
        for e in [
            ffi::EVENT_PAUSED,
            ffi::EVENT_STARTED,
            ffi::EVENT_CONFIGURATION,
        ] {
            // SAFETY: the game's function, a callback living as long as
            // the module.
            unsafe { reg_event(e, event, std::ptr::null_mut()) };
        }
        for (i, (name, field)) in CHANNELS.iter().enumerate() {
            let kind = match field {
                Field::Bool(_) => ffi::VALUE_BOOL,
                Field::Float(_) => ffi::VALUE_FLOAT,
            };
            // SAFETY: as above; `name` is static.
            let r = unsafe {
                reg_channel(
                    name.as_ptr(),
                    ffi::U32_NIL,
                    kind,
                    ffi::CHANNEL_FLAG_NONE,
                    channel,
                    i as *mut c_void,
                )
            };
            if r != ffi::RESULT_OK {
                // An older game without it: that state stays off.
                game_log(
                    log,
                    ffi::LOG_WARNING,
                    &format!("no channel {} ({r})", name.to_string_lossy()),
                );
            }
        }
        ffi::RESULT_OK
    })
}

/// Called by the game when it unloads the module.
#[unsafe(no_mangle)]
pub extern "system" fn scs_telemetry_shutdown() {
    guarded((), || stop(true));
}

// -------------------------------------------------------------------- input

/// The device given to the game, alive as long as the module.
struct Device {
    _names: Vec<(CString, CString)>,
    _inputs: Vec<DeviceInput>,
    device: InputDevice,
}

// SAFETY: plain data, never changed after it is built; the pointers point
// into the vectors it owns.
unsafe impl Send for Device {}
// SAFETY: as above.
unsafe impl Sync for Device {}

static DEVICE: std::sync::OnceLock<Device> = std::sync::OnceLock::new();

fn device() -> &'static Device {
    DEVICE.get_or_init(|| {
        #[expect(clippy::unwrap_used, reason = "static texts without NUL")]
        let names: Vec<(CString, CString)> = INPUTS
            .iter()
            .map(|(id, name)| (CString::new(*id).unwrap(), CString::new(*name).unwrap()))
            .collect();
        let inputs: Vec<DeviceInput> = names
            .iter()
            .map(|(id, name)| DeviceInput {
                name: id.as_ptr(),
                display_name: name.as_ptr(),
                value_type: ffi::VALUE_BOOL,
            })
            .collect();
        let device = InputDevice {
            name: c"padboard".as_ptr(),
            display_name: c"Padboard".as_ptr(),
            kind: ffi::INPUT_DEVICE_SEMANTICAL,
            #[expect(clippy::cast_possible_truncation, reason = "at most 64")]
            input_count: inputs.len() as u32,
            inputs: inputs.as_ptr(),
            callback_context: std::ptr::null_mut(),
            input_active_callback: Some(input_active),
            input_event_callback: Some(input_event),
        };
        Device {
            _names: names,
            _inputs: inputs,
            device,
        }
    })
}

/// The game starts or stops reading Padboard's device. Logged only: ETS2
/// never calls it with 0 when it leaves the front (Windows test plan
/// 38.4, rc.2), it just stops asking; presses made meanwhile are dropped
/// by their age instead ([`link::PRESS_MAX_AGE`]).
unsafe extern "system" fn input_active(active: u8, _ctx: *mut c_void) {
    guarded((), || {
        let guard = running();
        if let Some(r) = guard.as_ref() {
            let message = if active == 0 {
                "the game stopped reading Padboard's controls"
            } else {
                "the game reads Padboard's controls"
            };
            game_log(r.log, ffi::LOG_MESSAGE, message);
        }
    });
}

unsafe extern "system" fn input_event(
    event: *mut InputEvent,
    flags: u32,
    _ctx: *mut c_void,
) -> ffi::ScsResult {
    guarded(ffi::RESULT_NOT_FOUND, || {
        let first = flags & ffi::INPUT_EVENT_FIRST_IN_FRAME != 0;
        if first {
            flush_logs();
        }
        let Some((index, down)) = shared().and_then(|s| s.next_input(first)) else {
            return ffi::RESULT_NOT_FOUND;
        };
        // SAFETY: the game's event to fill.
        let Some(event) = (unsafe { event.as_mut() }) else {
            return ffi::RESULT_NOT_FOUND;
        };
        #[expect(clippy::cast_possible_truncation, reason = "at most 64")]
        {
            event.input_index = index as u32;
        }
        event.value = [0; 24];
        event.value[0] = u8::from(down);
        ffi::RESULT_OK
    })
}

/// Called by the game when it loads the module's input side.
///
/// # Safety
/// The game's own call: `params` matches `version`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn scs_input_init(
    version: u32,
    params: *const InputParams,
) -> ffi::ScsResult {
    guarded(ffi::RESULT_GENERIC_ERROR, || {
        if version != ffi::INPUT_VERSION_1_00 {
            return ffi::RESULT_UNSUPPORTED;
        }
        // SAFETY: by the caller.
        let Some(p) = (unsafe { params.as_ref() }) else {
            return ffi::RESULT_GENERIC_ERROR;
        };
        let log = p.common.log;
        // SAFETY: a game id from the SDK.
        let game = unsafe { text(p.common.game_id) };
        if game != "eut2" && game != "ats" {
            return ffi::RESULT_UNSUPPORTED;
        }
        let Some(register) = p.register_device else {
            return ffi::RESULT_GENERIC_ERROR;
        };
        if let Err(e) = start(&game, log, false) {
            game_log(log, ffi::LOG_ERROR, &e);
            return ffi::RESULT_GENERIC_ERROR;
        }
        // SAFETY: the game's function; the device lives as long as the
        // module.
        let r = unsafe { register(&raw const device().device) };
        if r != ffi::RESULT_OK {
            game_log(log, ffi::LOG_ERROR, &format!("input device refused ({r})"));
            stop(false);
            return ffi::RESULT_GENERIC_ERROR;
        }
        ffi::RESULT_OK
    })
}

/// Called by the game when it unloads the module's input side.
#[unsafe(no_mangle)]
pub extern "system" fn scs_input_shutdown() {
    guarded((), || stop(false));
}
