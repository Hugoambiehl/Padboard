//! The PC's pointer driven through EIS (the libei protocol, `reis`), from
//! the portal's RemoteDesktop session (`ConnectToEIS`): touch as mouse on
//! Linux (#20, step 3). The portal's own `NotifyPointerMotionAbsolute` is
//! refused on a virtual monitor (see `portal.rs`); EIS gives each device
//! its regions, one per stream, matched by the stream's `mapping_id`.
//!
//! A thread reads the server's events: seats (bound to the pointer
//! capabilities), devices (used once resumed, after `start_emulating`).
//! Input sent before a device is ready is dropped (logged once).

use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, PoisonError};

use reis::ei;
use reis::event::{Connection, Device, DeviceCapability, EiEvent};

use super::touch::{Button, Pointer};

/// The devices in use.
#[derive(Default)]
struct Targets {
    /// The absolute pointer and the region of our stream.
    absolute: Option<(Device, Area)>,
    buttons: Option<Device>,
    scroll: Option<Device>,
}

/// A connection to the session's EIS server, ready to move the pointer
/// once the server resumed a device.
pub struct EisPointer {
    connection: Connection,
    targets: Arc<Mutex<Targets>>,
    /// The picture's size when it mirrors a monitor (scaled, black bars):
    /// touches are mapped back to the monitor through the same fit.
    mirror: Option<(u32, u32)>,
}

impl std::fmt::Debug for EisPointer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EisPointer").finish_non_exhaustive()
    }
}

impl EisPointer {
    /// Connects through `fd` (from `ConnectToEIS`); `mapping_id` names our
    /// stream's region, `size` (the picture's) picks it when the server
    /// gives no mapping; `mirror`: the picture shows a monitor scaled into
    /// it (touches mapped back through the same fit).
    ///
    /// # Errors
    /// The socket or the handshake failed.
    pub fn connect(
        fd: OwnedFd,
        mapping_id: Option<String>,
        size: (u32, u32),
        mirror: bool,
    ) -> Result<Self, String> {
        let targets = Arc::new(Mutex::new(Targets::default()));
        let shared = Arc::clone(&targets);
        // The events are read where the handshake was made (the iterator
        // stays on its thread); the connection comes back.
        let (ready_tx, ready) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("screen-eis".into())
            .spawn(move || {
                let handshake = ei::Context::new(UnixStream::from(fd))
                    .map_err(|e| e.to_string())
                    .and_then(|context| {
                        context
                            .handshake_blocking("Padboard", ei::handshake::ContextType::Sender)
                            .map_err(|e| e.to_string())
                    });
                let (connection, events) = match handshake {
                    Ok(done) => done,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                        return;
                    }
                };
                let _ = ready_tx.send(Ok(connection.clone()));
                read_events(&connection, events, &shared, mapping_id.as_deref(), size);
            })
            .map_err(|e| e.to_string())?;
        let connection = ready
            .recv()
            .map_err(|_| "the EIS thread ended".to_owned())??;
        Ok(Self {
            connection,
            targets,
            mirror: mirror.then_some(size),
        })
    }

    /// Sends one input; `Ok(false)` when no device can take it yet.
    ///
    /// # Errors
    /// The connection failed.
    pub fn apply(&self, input: Pointer) -> Result<bool, String> {
        let targets = self.targets.lock().unwrap_or_else(PoisonError::into_inner);
        let serial = self.connection.serial();
        let device = match input {
            Pointer::MoveTo { x, y } => {
                let Some((device, region)) = &targets.absolute else {
                    return Ok(false);
                };
                let Some(pointer) = device.interface::<ei::PointerAbsolute>() else {
                    return Ok(false);
                };
                let (x, y) = match self.mirror {
                    Some((w, h)) => {
                        let fit =
                            super::picture::fit(region.width as u32, region.height as u32, w, h);
                        super::picture::to_screen(x, y, fit, w, h)
                    }
                    None => (x, y),
                };
                pointer.motion_absolute(
                    (region.x + x * region.width) as f32,
                    (region.y + y * region.height) as f32,
                );
                device
            }
            Pointer::Press(button) | Pointer::Release(button) => {
                let Some(device) = &targets.buttons else {
                    return Ok(false);
                };
                let Some(buttons) = device.interface::<ei::Button>() else {
                    return Ok(false);
                };
                let state = if matches!(input, Pointer::Press(_)) {
                    ei::button::ButtonState::Press
                } else {
                    ei::button::ButtonState::Released
                };
                buttons.button(evdev(button), state);
                device
            }
            Pointer::Scroll { dx, dy } => {
                let Some(device) = &targets.scroll else {
                    return Ok(false);
                };
                let Some(scroll) = device.interface::<ei::Scroll>() else {
                    return Ok(false);
                };
                // In pixels of our region; the content follows the fingers:
                // a move down scrolls up.
                let (w, h) = targets
                    .absolute
                    .as_ref()
                    .map_or((1728.0, 1080.0), |(_, r)| (r.width, r.height));
                scroll.scroll((-dx * w) as f32, (-dy * h) as f32);
                device
            }
        };
        device.device().frame(serial, now_us());
        self.connection.flush().map_err(|e| e.to_string())?;
        Ok(true)
    }
}

/// Follows the server's seats and devices until it disconnects.
fn read_events(
    connection: &Connection,
    events: reis::event::EiConvertEventIterator,
    targets: &Mutex<Targets>,
    mapping_id: Option<&str>,
    size: (u32, u32),
) {
    let mut sequence = 0_u32;
    for event in events {
        let event = match event {
            Ok(event) => event,
            Err(e) => {
                tracing::warn!(error = %e, "second screen: EIS connection failed");
                break;
            }
        };
        let mut targets = targets.lock().unwrap_or_else(PoisonError::into_inner);
        match event {
            EiEvent::SeatAdded(added) => {
                added.seat.bind_capabilities(
                    DeviceCapability::Pointer
                        | DeviceCapability::PointerAbsolute
                        | DeviceCapability::Button
                        | DeviceCapability::Scroll,
                );
            }
            EiEvent::DeviceResumed(resumed) => {
                let device = resumed.device;
                sequence = sequence.wrapping_add(1);
                device.device().start_emulating(resumed.serial, sequence);
                take_device(&mut targets, &device, mapping_id, size);
            }
            EiEvent::DevicePaused(paused) => forget(&mut targets, &paused.device),
            EiEvent::DeviceRemoved(removed) => forget(&mut targets, &removed.device),
            EiEvent::Disconnected(_) => {
                *targets = Targets::default();
                tracing::info!("second screen: EIS disconnected");
                break;
            }
            _ => {}
        }
        drop(targets);
        let _ = connection.flush();
    }
}

/// Our stream's place among the server's regions (logical pixels).
#[derive(Debug, Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Uses `device` for what it can do (absolute motion on our region,
/// buttons, scroll), preferring the absolute pointer for everything.
fn take_device(targets: &mut Targets, device: &Device, mapping_id: Option<&str>, size: (u32, u32)) {
    let regions = device.regions();
    let ours = regions
        .iter()
        .find(|r| mapping_id.is_some() && r.mapping_id.as_deref() == mapping_id)
        .or_else(|| regions.iter().find(|r| (r.width, r.height) == size));
    let absolute = device.has_capability(DeviceCapability::PointerAbsolute);
    tracing::info!(
        name = device.name().unwrap_or_default(),
        absolute,
        regions = regions.len(),
        ours = ours.is_some(),
        "second screen: EIS device"
    );
    if absolute && let Some(region) = ours {
        let area = Area {
            x: f64::from(region.x),
            y: f64::from(region.y),
            width: f64::from(region.width),
            height: f64::from(region.height),
        };
        targets.absolute = Some((device.clone(), area));
        if device.has_capability(DeviceCapability::Button) {
            targets.buttons = Some(device.clone());
        }
        if device.has_capability(DeviceCapability::Scroll) {
            targets.scroll = Some(device.clone());
        }
        return;
    }
    if targets.buttons.is_none() && device.has_capability(DeviceCapability::Button) {
        targets.buttons = Some(device.clone());
    }
    if targets.scroll.is_none() && device.has_capability(DeviceCapability::Scroll) {
        targets.scroll = Some(device.clone());
    }
}

fn forget(targets: &mut Targets, device: &Device) {
    if targets.absolute.as_ref().is_some_and(|(d, _)| d == device) {
        targets.absolute = None;
    }
    if targets.buttons.as_ref() == Some(device) {
        targets.buttons = None;
    }
    if targets.scroll.as_ref() == Some(device) {
        targets.scroll = None;
    }
}

/// Linux input codes (`BTN_LEFT`, `BTN_RIGHT`).
fn evdev(button: Button) -> u32 {
    match button {
        Button::Left => 0x110,
        Button::Right => 0x111,
    }
}

/// `CLOCK_MONOTONIC` in microseconds, the protocol's event time.
fn now_us() -> u64 {
    let now = rustix::time::clock_gettime(rustix::time::ClockId::Monotonic);
    u64::try_from(now.tv_sec).unwrap_or(0) * 1_000_000
        + u64::try_from(now.tv_nsec).unwrap_or(0) / 1000
}
