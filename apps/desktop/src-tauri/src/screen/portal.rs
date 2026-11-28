//! The screen on Linux: the XDG desktop portal's ScreenCast interface
//! (GNOME, KDE… on Wayland and X11), read with GStreamer's `pipewiresrc`.
//!
//! A session asks for a **virtual** monitor (an extended screen, its size
//! decided by the stream's caps; mirroring a monitor would be another
//! source type). The first time, the desktop asks the user (a dialog on the
//! PC); with a restore token (`persist_mode` 2) the next sessions start
//! without asking, until the user revokes it. Closing the session (or the
//! D-Bus connection) removes the virtual monitor.
//!
//! With `pointer` (touch as mouse, #20 step 3) the session is a
//! **RemoteDesktop** one holding the ScreenCast source: one question from
//! the desktop for both, its restore token given to `SelectDevices`; the
//! pointer then moves on the stream (`NotifyPointerMotionAbsolute`, in the
//! stream's pixels), clicks and scrolls.
//!
//! Every portal call answers through a `Request` object's `Response`
//! signal; its path is known in advance (sender + `handle_token`), so it is
//! watched before the call (no race).

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SCREEN_CAST: &str = "org.freedesktop.portal.ScreenCast";
const REMOTE_DESKTOP: &str = "org.freedesktop.portal.RemoteDesktop";

/// Device type bit of a pointer (1 keyboard, 2 pointer, 4 touchscreen).
const POINTER: u32 = 2;

/// How long the user has to answer the desktop's dialog.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(120);

/// Source type bit of a virtual monitor (1 monitor, 2 window, 4 virtual).
const VIRTUAL: u32 = 4;

/// Why a session could not start.
#[derive(Debug, thiserror::Error)]
pub enum PortalError {
    #[error("no screen sharing portal on this desktop ({0})")]
    Unavailable(String),
    #[error("this desktop cannot add a virtual screen")]
    Unsupported,
    #[error("screen sharing refused on the PC")]
    Cancelled,
    #[error("screen sharing not answered on the PC")]
    NoAnswer,
    #[error("screen sharing failed: {0}")]
    Failed(String),
}

impl From<zbus::Error> for PortalError {
    fn from(e: zbus::Error) -> Self {
        Self::Failed(e.to_string())
    }
}

/// A started session: PipeWire's connection and node to read. Dropping it
/// closes the session (a virtual monitor disappears).
pub struct Session {
    open: Open,
    /// RemoteDesktop: the pointer may be moved.
    remote: Option<Proxy<'static>>,
    /// PipeWire remote for `pipewiresrc fd=…` (which duplicates it).
    pub fd: OwnedFd,
    /// The stream's node, `pipewiresrc path=…`.
    pub node: u32,
    /// Token to start the same sharing next time without asking.
    pub restore_token: Option<String>,
    /// The stream's properties from the portal (diagnostics).
    #[cfg(test)]
    properties: HashMap<String, OwnedValue>,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("node", &self.node)
            .field(
                "restore_token",
                &self
                    .restore_token
                    .as_ref()
                    .map(|_| padboard_protocol::REDACTED),
            )
            .finish_non_exhaustive()
    }
}

/// A portal session, closed when dropped (also on a failure while it
/// starts).
struct Open {
    connection: Connection,
    handle: OwnedObjectPath,
}

impl Drop for Open {
    fn drop(&mut self) {
        let closed = Proxy::new(
            &self.connection,
            DEST,
            self.handle.as_str(),
            "org.freedesktop.portal.Session",
        )
        .and_then(|p| p.call_method("Close", &()).map(|_| ()));
        if let Err(e) = closed {
            tracing::debug!(error = %e, "second screen: closing the portal session");
        }
    }
}

impl Session {
    /// Whether the pointer can be moved (a RemoteDesktop session).
    #[must_use]
    pub fn has_pointer(&self) -> bool {
        self.remote.is_some()
    }

    fn remote(&self) -> zbus::Result<&Proxy<'static>> {
        self.remote
            .as_ref()
            .ok_or_else(|| zbus::Error::Failure("no pointer in this session".into()))
    }

    /// Moves the pointer to (`x`, `y`) pixels of the stream.
    ///
    /// # Errors
    /// Not a RemoteDesktop session, or the portal refused it.
    pub fn move_to(&self, x: f64, y: f64) -> zbus::Result<()> {
        self.remote()?
            .call_method(
                "NotifyPointerMotionAbsolute",
                &(
                    &self.open.handle,
                    HashMap::<&str, Value>::new(),
                    self.node,
                    x,
                    y,
                ),
            )
            .map(|_| ())
    }

    /// Presses or releases a button (evdev code: `BTN_LEFT` 0x110…).
    ///
    /// # Errors
    /// Not a RemoteDesktop session, or the portal refused it.
    pub fn button(&self, code: i32, pressed: bool) -> zbus::Result<()> {
        self.remote()?
            .call_method(
                "NotifyPointerButton",
                &(
                    &self.open.handle,
                    HashMap::<&str, Value>::new(),
                    code,
                    u32::from(pressed),
                ),
            )
            .map(|_| ())
    }

    /// Moves the pointer by (`dx`, `dy`) pixels (diagnostics).
    ///
    /// # Errors
    /// Not a RemoteDesktop session, or the portal refused it.
    #[cfg(test)]
    pub fn move_by(&self, dx: f64, dy: f64) -> zbus::Result<()> {
        self.remote()?
            .call_method(
                "NotifyPointerMotion",
                &(&self.open.handle, HashMap::<&str, Value>::new(), dx, dy),
            )
            .map(|_| ())
    }

    /// Scrolls by (`dx`, `dy`) pixels (positive `dy`: the content moves up).
    ///
    /// # Errors
    /// Not a RemoteDesktop session, or the portal refused it.
    pub fn scroll(&self, dx: f64, dy: f64) -> zbus::Result<()> {
        self.remote()?
            .call_method(
                "NotifyPointerAxis",
                &(&self.open.handle, HashMap::<&str, Value>::new(), dx, dy),
            )
            .map(|_| ())
    }
}

/// Starts sharing a new virtual monitor, the cursor drawn in the picture;
/// with `pointer`, the pointer may be moved on it too. Blocks until the
/// user answers the desktop's dialog (none with a valid `restore` token).
///
/// # Errors
/// No portal, refused or unanswered, or a portal failure.
pub fn start(restore: Option<&str>, pointer: bool) -> Result<Session, PortalError> {
    let connection = Connection::session().map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let portal = Proxy::new(&connection, DEST, PATH, SCREEN_CAST)
        .map_err(|e| PortalError::Unavailable(e.to_string()))?;
    let available: u32 = portal
        .get_property("AvailableSourceTypes")
        .map_err(|e| PortalError::Unavailable(e.to_string()))?;
    if available & VIRTUAL == 0 {
        return Err(PortalError::Unsupported);
    }

    let remote = if pointer {
        let remote = Proxy::new(&connection, DEST, PATH, REMOTE_DESKTOP)
            .map_err(|e| PortalError::Unavailable(e.to_string()))?;
        let devices: u32 = remote
            .get_property("AvailableDeviceTypes")
            .map_err(|e| PortalError::Unavailable(e.to_string()))?;
        if devices & POINTER == 0 {
            return Err(PortalError::Unsupported);
        }
        Some(remote)
    } else {
        None
    };
    // The session belongs to RemoteDesktop when the pointer is wanted.
    let creator = remote.as_ref().unwrap_or(&portal);

    let session_token = token();
    let created = request(&connection, |handle_token| {
        let options = HashMap::from([
            ("handle_token", Value::from(handle_token)),
            ("session_handle_token", Value::from(session_token.as_str())),
        ]);
        creator
            .call_method("CreateSession", &(options,))
            .map(|_| ())
    })?;
    let handle: String = take(&created, "session_handle")?;
    let handle =
        OwnedObjectPath::try_from(handle).map_err(|e| PortalError::Failed(e.to_string()))?;
    // From here the session exists: closed by Drop on any failure.
    let open = Open {
        connection: connection.clone(),
        handle,
    };

    // Kept until revoked: in SelectDevices for a RemoteDesktop session
    // (where SelectSources must not carry it), else in SelectSources.
    let persist = |options: &mut HashMap<&str, Value<'_>>| {
        options.insert("persist_mode", Value::from(2_u32));
        if let Some(restore) = restore {
            options.insert("restore_token", Value::from(restore.to_owned()));
        }
    };
    if let Some(remote) = &remote {
        request(&connection, |handle_token| {
            let mut options = HashMap::from([
                ("handle_token", Value::from(handle_token)),
                ("types", Value::from(POINTER)),
            ]);
            persist(&mut options);
            remote
                .call_method("SelectDevices", &(&open.handle, options))
                .map(|_| ())
        })?;
    }
    request(&connection, |handle_token| {
        let mut options = HashMap::from([
            ("handle_token", Value::from(handle_token)),
            ("types", Value::from(VIRTUAL)),
            ("multiple", Value::from(false)),
            // Embedded: the tablet shows the pointer.
            ("cursor_mode", Value::from(2_u32)),
        ]);
        if remote.is_none() {
            persist(&mut options);
        }
        portal
            .call_method("SelectSources", &(&open.handle, options))
            .map(|_| ())
    })?;

    let started = request(&connection, |handle_token| {
        let options = HashMap::from([("handle_token", Value::from(handle_token))]);
        creator
            .call_method("Start", &(&open.handle, "", options))
            .map(|_| ())
    })?;
    let mut remote = remote;
    if remote.is_some() && take::<u32>(&started, "devices").unwrap_or(0) & POINTER == 0 {
        // Refused in the dialog ("allow remote interaction" off): picture only.
        tracing::warn!("second screen: the pointer was not granted");
        remote = None;
    }
    let pointer = remote.is_some();
    let streams: Vec<(u32, HashMap<String, OwnedValue>)> = take(&started, "streams")?;
    let (node, properties) = streams
        .into_iter()
        .next()
        .ok_or_else(|| PortalError::Failed("no stream".into()))?;
    tracing::debug!(?properties, "second screen: the portal's stream");
    let restore_token = take::<String>(&started, "restore_token").ok();
    let fd: zbus::zvariant::OwnedFd = portal.call(
        "OpenPipeWireRemote",
        &(&open.handle, HashMap::<&str, Value>::new()),
    )?;
    tracing::info!(node, pointer, "second screen: virtual screen shared");
    Ok(Session {
        open,
        remote,
        fd: fd.into(),
        node,
        restore_token,
        #[cfg(test)]
        properties,
    })
}

/// A unique token for the portal's object paths.
fn token() -> String {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    format!(
        "padboard_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

/// Calls a portal method through `call` (given the `handle_token` to put
/// in its options) and waits for its answer's results.
fn request(
    connection: &Connection,
    call: impl FnOnce(&str) -> zbus::Result<()>,
) -> Result<HashMap<String, OwnedValue>, PortalError> {
    let handle_token = token();
    let sender = connection
        .unique_name()
        .ok_or_else(|| PortalError::Failed("no D-Bus name".into()))?
        .trim_start_matches(':')
        .replace('.', "_");
    let path = format!("{PATH}/request/{sender}/{handle_token}");
    let request = Proxy::new(
        connection,
        DEST,
        path.as_str(),
        "org.freedesktop.portal.Request",
    )?;
    let mut responses = request.receive_signal("Response")?;
    call(&handle_token)?;
    // The iterator blocks: wait for it in a thread, with a deadline.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("screen-portal".into())
        .spawn(move || {
            let _ = tx.send(responses.next());
        })
        .map_err(|e| PortalError::Failed(e.to_string()))?;
    let message = match rx.recv_timeout(ANSWER_TIMEOUT) {
        Ok(Some(message)) => message,
        Ok(None) => return Err(PortalError::Failed("the portal went away".into())),
        Err(_) => {
            // Closes the dialog; the waiting thread then ends.
            let _ = request.call_method("Close", &());
            return Err(PortalError::NoAnswer);
        }
    };
    let (response, results): (u32, HashMap<String, OwnedValue>) = message
        .body()
        .deserialize()
        .map_err(|e| PortalError::Failed(e.to_string()))?;
    match response {
        0 => Ok(results),
        1 => Err(PortalError::Cancelled),
        _ => Err(PortalError::Failed("the desktop ended the request".into())),
    }
}

fn take<T>(results: &HashMap<String, OwnedValue>, key: &str) -> Result<T, PortalError>
where
    T: TryFrom<OwnedValue>,
    T::Error: std::fmt::Display,
{
    let value = results
        .get(key)
        .ok_or_else(|| PortalError::Failed(format!("no {key} in the answer")))?;
    T::try_from(
        value
            .try_clone()
            .map_err(|e| PortalError::Failed(e.to_string()))?,
    )
    .map_err(|e| PortalError::Failed(format!("{key}: {e}")))
}

#[cfg(test)]
mod tests {
    /// Diagnostics of the pointer on a virtual monitor, with the restore
    /// token in `PADBOARD_PORTAL_TOKEN` (a file; rewritten with the new
    /// token). Run by hand:
    /// `cargo test -p padboard-desktop --lib pointer_probe -- --ignored --nocapture`.
    #[test]
    #[ignore = "uses the desktop's portal"]
    fn pointer_probe() {
        let file = std::env::var("PADBOARD_PORTAL_TOKEN").unwrap();
        let token = std::fs::read_to_string(&file).unwrap();
        let session = super::start(Some(token.trim()), true).unwrap();
        if let Some(new) = &session.restore_token {
            std::fs::write(&file, new).unwrap();
        }
        eprintln!("PROBE node {} pointer {}", session.node, session.has_pointer());
        eprintln!("PROBE properties {:?}", session.properties);
        let session = std::sync::Arc::new(session);
        let try_at = |label: &str| {
            for (x, y) in [(864.0, 540.0), (10.0, 10.0), (0.5, 0.5)] {
                eprintln!("PROBE {label} abs ({x},{y}): {:?}", session.move_to(x, y));
            }
            eprintln!("PROBE {label} rel (5,5): {:?}", session.move_by(5.0, 5.0));
        };
        try_at("no consumer");
        let source = crate::screen::gst::GstSource::start(
            crate::screen::gst::Input::Screen(std::sync::Arc::clone(&session)),
            crate::screen::StreamFormat {
                codec: padboard_protocol::VideoCodec::Vp8,
                width: 1728,
                height: 1080,
                fps: 60,
            },
        )
        .unwrap();
        for wait in [200, 1000, 3000] {
            std::thread::sleep(std::time::Duration::from_millis(wait));
            try_at(&format!("streaming +{wait} ms"));
        }
        drop(source);
    }
}
