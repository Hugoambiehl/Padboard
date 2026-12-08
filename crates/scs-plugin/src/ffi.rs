//! The parts of the SCS SDK 1.17 (MIT, `scssdk*.h`) this module uses,
//! for 64-bit games only (ETS2 and ATS have no 32-bit build any more).
//! `SCSAPI` functions are `__stdcall` on Windows (the C convention on
//! x64): `extern "system"`.

use std::ffi::{c_char, c_void};

pub type ScsResult = i32;
pub const RESULT_OK: ScsResult = 0;
pub const RESULT_UNSUPPORTED: ScsResult = -1;
pub const RESULT_NOT_FOUND: ScsResult = -4;
pub const RESULT_GENERIC_ERROR: ScsResult = -7;

#[must_use]
pub const fn make_version(major: u32, minor: u32) -> u32 {
    (major << 16) | minor
}
pub const TELEMETRY_VERSION_1_00: u32 = make_version(1, 0);
pub const TELEMETRY_VERSION_1_01: u32 = make_version(1, 1);
pub const INPUT_VERSION_1_00: u32 = make_version(1, 0);

pub const U32_NIL: u32 = u32::MAX;

pub const VALUE_BOOL: u32 = 1;
pub const VALUE_FLOAT: u32 = 5;

pub const EVENT_PAUSED: u32 = 3;
pub const EVENT_STARTED: u32 = 4;
pub const EVENT_CONFIGURATION: u32 = 5;

pub const CHANNEL_FLAG_NONE: u32 = 0;

pub const LOG_MESSAGE: i32 = 0;
pub const LOG_WARNING: i32 = 1;
pub const LOG_ERROR: i32 = 2;

pub const INPUT_DEVICE_SEMANTICAL: u32 = 2;
pub const INPUT_EVENT_FIRST_IN_FRAME: u32 = 1;

pub type LogFn = unsafe extern "system" fn(kind: i32, message: *const c_char);

/// `scs_value_t`: a type, then a union aligned on 8 bytes.
#[repr(C)]
#[derive(Debug)]
pub struct Value {
    pub kind: u32,
    _padding: u32,
    data: [u64; 5],
}

impl Value {
    /// The value as a bool (`scs_value_bool_t`: one byte), if it is one.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        (self.kind == VALUE_BOOL).then(|| self.data[0].to_le_bytes()[0] != 0)
    }

    /// The value as a float, if it is one.
    #[must_use]
    pub fn as_float(&self) -> Option<f32> {
        let b = self.data[0].to_le_bytes();
        (self.kind == VALUE_FLOAT).then(|| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    /// A bool value (tests: the game's side).
    #[must_use]
    pub fn new_bool(v: bool) -> Self {
        Self {
            kind: VALUE_BOOL,
            _padding: 0,
            data: [u64::from(v), 0, 0, 0, 0],
        }
    }

    /// A float value (tests: the game's side).
    #[must_use]
    pub fn new_float(v: f32) -> Self {
        Self {
            kind: VALUE_FLOAT,
            _padding: 0,
            data: [u64::from(v.to_bits()), 0, 0, 0, 0],
        }
    }
}

/// `scs_named_value_t`: arrays of them end with a null name.
#[repr(C)]
#[derive(Debug)]
pub struct NamedValue {
    pub name: *const c_char,
    pub index: u32,
    pub value: Value,
}

/// `scs_sdk_init_params_v100_t`.
#[repr(C)]
#[derive(Debug)]
pub struct InitCommon {
    pub game_name: *const c_char,
    pub game_id: *const c_char,
    pub game_version: u32,
    pub log: Option<LogFn>,
}

pub type EventCallback =
    unsafe extern "system" fn(event: u32, info: *const c_void, ctx: *mut c_void);
pub type RegisterForEvent =
    unsafe extern "system" fn(event: u32, callback: EventCallback, ctx: *mut c_void) -> ScsResult;
pub type UnregisterFromEvent = unsafe extern "system" fn(event: u32) -> ScsResult;
pub type ChannelCallback = unsafe extern "system" fn(
    name: *const c_char,
    index: u32,
    value: *const Value,
    ctx: *mut c_void,
);
pub type RegisterForChannel = unsafe extern "system" fn(
    name: *const c_char,
    index: u32,
    kind: u32,
    flags: u32,
    callback: ChannelCallback,
    ctx: *mut c_void,
) -> ScsResult;
pub type UnregisterFromChannel =
    unsafe extern "system" fn(name: *const c_char, index: u32, kind: u32) -> ScsResult;

/// `scs_telemetry_init_params_v100_t` (also v1.01).
#[repr(C)]
#[derive(Debug)]
pub struct TelemetryParams {
    pub common: InitCommon,
    pub register_for_event: Option<RegisterForEvent>,
    pub unregister_from_event: Option<UnregisterFromEvent>,
    pub register_for_channel: Option<RegisterForChannel>,
    pub unregister_from_channel: Option<UnregisterFromChannel>,
}

/// `scs_telemetry_configuration_t`.
#[repr(C)]
#[derive(Debug)]
pub struct Configuration {
    pub id: *const c_char,
    pub attributes: *const NamedValue,
}

/// `scs_input_device_input_t`.
#[repr(C)]
#[derive(Debug)]
pub struct DeviceInput {
    pub name: *const c_char,
    pub display_name: *const c_char,
    pub value_type: u32,
}

/// `scs_input_event_t`: an index, then a union of 24 bytes.
#[repr(C)]
#[derive(Debug)]
pub struct InputEvent {
    pub input_index: u32,
    pub value: [u8; 24],
}

pub type ActiveCallback = unsafe extern "system" fn(active: u8, ctx: *mut c_void);
pub type InputCallback =
    unsafe extern "system" fn(event: *mut InputEvent, flags: u32, ctx: *mut c_void) -> ScsResult;

/// `scs_input_device_t`.
#[repr(C)]
#[derive(Debug)]
pub struct InputDevice {
    pub name: *const c_char,
    pub display_name: *const c_char,
    pub kind: u32,
    pub input_count: u32,
    pub inputs: *const DeviceInput,
    pub callback_context: *mut c_void,
    pub input_active_callback: Option<ActiveCallback>,
    pub input_event_callback: Option<InputCallback>,
}

pub type RegisterDevice = unsafe extern "system" fn(device: *const InputDevice) -> ScsResult;

/// `scs_input_init_params_v100_t`.
#[repr(C)]
#[derive(Debug)]
pub struct InputParams {
    pub common: InitCommon,
    pub register_device: Option<RegisterDevice>,
}

// The sizes the SDK's headers check (`scs_check_size`, 64-bit).
const _: () = {
    use std::mem::size_of;
    assert!(size_of::<Value>() == 48);
    assert!(size_of::<NamedValue>() == 64);
    assert!(size_of::<InitCommon>() == 32);
    assert!(size_of::<TelemetryParams>() == 64);
    assert!(size_of::<Configuration>() == 16);
    assert!(size_of::<DeviceInput>() == 24);
    assert!(size_of::<InputEvent>() == 28);
    assert!(size_of::<InputDevice>() == 56);
    assert!(size_of::<InputParams>() == 40);
};
