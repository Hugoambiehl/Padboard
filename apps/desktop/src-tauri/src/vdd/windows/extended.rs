//! The extended screen's life: VDD's monitor attached while the tablet
//! shows it, never left attached (`docs/design/second-screen.md` section
//! 7, step 4):
//! 1. the stream's source detaches it when dropped ([`Guard`]), and a
//!    panic hook does too;
//! 2. every clean exit (Ctrl+C, the end of the session, Quit) calls
//!    [`detach_on_exit`];
//! 3. the next launch detaches a monitor Padboard left attached
//!    ([`init`]: a marker file in the configuration folder, written
//!    before each attach, removed after each detach), logged as a
//!    recovery; a VDD someone else uses is left alone;
//! 4. Padboard killed: start it again (3.), else Settings → Display →
//!    « Déconnecter cet écran » (attaches and detaches are saved, so
//!    Windows sees the real state); Win+P « Écran du PC uniquement »
//!    only with one monitor: it turns every other one off (26.1).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::ccd::{self, Attached, Failure};
use crate::vdd::display::Side;

/// The marker's file name, in the configuration folder.
pub const MARKER: &str = "screen-attached";

static MARKER_PATH: OnceLock<PathBuf> = OnceLock::new();
/// One attach or detach at a time.
static LOCK: Mutex<()> = Mutex::new(());

/// At launch: remembers where the marker is, detaches a monitor Padboard
/// left attached, and installs the panic hook.
pub fn init(config_dir: &std::path::Path) {
    let marker = config_dir.join(MARKER);
    let _ = MARKER_PATH.set(marker.clone());
    if marker.exists() {
        match ccd::detach() {
            Ok(true) => tracing::warn!(
                "second screen: recovery: VDD's monitor was left attached (Padboard closed while it ran), detached"
            ),
            Ok(false) => {
                tracing::info!("second screen: recovery: VDD's monitor was already detached")
            }
            Err(e) => tracing::error!("second screen: recovery: cannot detach VDD's monitor: {e}"),
        }
        let _ = std::fs::remove_file(&marker);
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        detach_on_exit();
        previous(info);
    }));
}

fn marker() -> Option<&'static PathBuf> {
    MARKER_PATH.get()
}

/// Attaches VDD's monitor on `side` for a stream; `None` (logged) when it
/// cannot: not installed, refused, a physical monitor would change. The
/// stream then mirrors the main monitor.
#[must_use]
pub fn attach(side: Side) -> Option<(Attached, Guard)> {
    let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if !ccd::present() {
        return None;
    }
    if let Some(marker) = marker() {
        let _ = std::fs::write(marker, b"attached");
    }
    match ccd::attach(side) {
        Ok(attached) => {
            tracing::info!(?side, gdi = %attached.gdi_name, rect = ?attached.rect, "second screen: VDD's monitor attached");
            Some((attached, Guard(())))
        }
        Err(e) => {
            let level_warn = matches!(e, Failure::PhysicalChanged(_));
            if level_warn {
                tracing::warn!("second screen: extended screen refused, mirroring instead: {e}");
            } else {
                tracing::error!(
                    "second screen: cannot attach VDD's monitor, mirroring instead: {e}"
                );
            }
            detach_locked();
            None
        }
    }
}

/// Detaches VDD's monitor when dropped (the stream's end).
#[derive(Debug)]
pub struct Guard(());

impl Drop for Guard {
    fn drop(&mut self) {
        let _lock = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        detach_locked();
    }
}

fn detach_locked() {
    match ccd::detach() {
        Ok(true) => tracing::info!("second screen: VDD's monitor detached"),
        Ok(false) => {}
        Err(e) => {
            tracing::error!(
                "second screen: cannot detach VDD's monitor (Settings → Display → « Déconnecter cet écran »): {e}"
            );
            // The marker stays: the next launch tries again.
            return;
        }
    }
    if let Some(marker) = marker() {
        let _ = std::fs::remove_file(marker);
    }
}

/// Every exit: detaches the monitor if Padboard attached it. Never waits
/// on a stuck attach (a panic may come from inside one).
pub fn detach_on_exit() {
    if !marker().is_some_and(|m| m.exists()) {
        return;
    }
    let _lock = LOCK.try_lock();
    detach_locked();
}
