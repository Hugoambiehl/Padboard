//! What runs on the PC, for profiles that follow the application in front
//! (#39): the foreground application (Windows; Linux on X11), the running
//! programs (every system: GNOME Wayland tells no other application which
//! window is in front, so there a profile follows its program while it
//! runs), and the program of an application picked in the editor.

use std::collections::BTreeSet;

/// An application as profiles recognise it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppId {
    /// Its program file name, lower case (`eurotrucks2.exe`, `firefox`).
    pub program: String,
    /// Its application id (Windows AUMID), when it has one.
    pub aumid: Option<String>,
}

/// How the application in front can be known on this PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tracking {
    /// The foreground window's application.
    Foreground,
    /// Only the running programs (GNOME Wayland and other Wayland
    /// desktops).
    Running,
    /// Nothing (other systems).
    None,
}

/// What this session allows.
#[must_use]
pub fn tracking() -> Tracking {
    #[cfg(windows)]
    return Tracking::Foreground;
    #[cfg(target_os = "linux")]
    return crate::linux::foreground::tracking();
    #[allow(unreachable_code, reason = "other systems track nothing")]
    Tracking::None
}

/// Reads the foreground application again and again. Holds a connection to
/// the display on X11: keep it on one thread.
pub struct Watcher {
    #[cfg(target_os = "linux")]
    inner: Option<crate::linux::foreground::X11>,
}

impl std::fmt::Debug for Watcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Watcher").finish_non_exhaustive()
    }
}

impl Watcher {
    /// `None` when the foreground cannot be known ([`tracking`] is not
    /// [`Tracking::Foreground`], or the X display does not open).
    #[must_use]
    pub fn new() -> Option<Self> {
        if tracking() != Tracking::Foreground {
            return None;
        }
        #[cfg(target_os = "linux")]
        return crate::linux::foreground::X11::open().map(|x| Self { inner: Some(x) });
        #[allow(unreachable_code, reason = "Windows needs no state")]
        Some(Self {
            #[cfg(target_os = "linux")]
            inner: None,
        })
    }

    /// The application in front, if any is known.
    #[must_use]
    pub fn current(&mut self) -> Option<AppId> {
        #[cfg(windows)]
        return crate::win::foreground::current();
        #[cfg(target_os = "linux")]
        return self
            .inner
            .as_mut()
            .and_then(crate::linux::foreground::X11::current);
        #[allow(unreachable_code, reason = "other systems track nothing")]
        None
    }
}

/// The running programs' file names, lower case (this user's processes on
/// Linux).
#[must_use]
pub fn running_programs() -> BTreeSet<String> {
    #[cfg(windows)]
    return crate::win::foreground::running();
    #[cfg(target_os = "linux")]
    return crate::linux::foreground::running();
    #[allow(unreachable_code, reason = "other systems track nothing")]
    BTreeSet::new()
}

/// The programs that have a window on the taskbar, lower case, for the
/// editor's list of running programs. `None` where windows cannot be
/// listed (Wayland: [`running_programs`] instead).
#[must_use]
pub fn windowed_programs() -> Option<BTreeSet<String>> {
    #[cfg(windows)]
    return Some(crate::win::foreground::windowed());
    #[cfg(target_os = "linux")]
    return crate::linux::foreground::windowed();
    #[allow(unreachable_code, reason = "other systems track nothing")]
    None
}

/// Windows' own interface processes, which own taskbar-listed windows
/// (the touch keyboard, Start, search, the lock screen…) but are never an
/// application a user would link a profile to; left out of
/// [`windowed_programs`].
const WINDOWS_SHELL: &[&str] = &[
    "applicationframehost.exe",
    "lockapp.exe",
    "screenclippinghost.exe",
    "searchapp.exe",
    "searchhost.exe",
    "searchui.exe",
    "shellexperiencehost.exe",
    "shellhost.exe",
    "startmenuexperiencehost.exe",
    "textinputhost.exe",
    "widgets.exe",
];

/// Whether a program (lower-case file name) is one of Windows' interface
/// processes rather than an application.
#[must_use]
pub fn is_windows_shell(program: &str) -> bool {
    WINDOWS_SHELL.contains(&program)
}

/// The program an `open` target (an application picked in the editor)
/// starts, when it can be told: a Windows Start menu entry, a `.exe`, a
/// `.lnk`, a Linux `.desktop` entry or program.
#[must_use]
pub fn app_of(target: &str) -> Option<AppId> {
    #[cfg(windows)]
    return crate::win::foreground::app_of(target);
    #[cfg(target_os = "linux")]
    return crate::linux::foreground::app_of(target);
    #[allow(unreachable_code, reason = "other systems track nothing")]
    {
        let _ = target;
        None
    }
}

/// The file name of a program path, lower case
/// (`C:\Games\ETS2\eurotrucks2.exe` → `eurotrucks2.exe`).
#[must_use]
pub fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .trim()
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_lower_case_without_folders() {
        assert_eq!(
            file_name(r"C:\Games\ETS2\EuroTrucks2.exe"),
            "eurotrucks2.exe"
        );
        assert_eq!(file_name("/usr/lib/firefox/firefox"), "firefox");
        assert_eq!(file_name("obs"), "obs");
    }

    #[test]
    fn windows_interface_processes_are_told_apart() {
        assert!(is_windows_shell("textinputhost.exe"));
        assert!(is_windows_shell("startmenuexperiencehost.exe"));
        assert!(is_windows_shell("applicationframehost.exe"));
        assert!(!is_windows_shell("notepad.exe"));
        assert!(!is_windows_shell("systemsettings.exe"));
        assert!(!is_windows_shell("explorer.exe"));
    }

    #[test]
    fn running_programs_include_this_test() {
        if tracking() == Tracking::None {
            return;
        }
        let running = running_programs();
        let me = std::env::current_exe().unwrap();
        assert!(
            running.contains(&file_name(&me.to_string_lossy())),
            "{running:?}"
        );
    }
}
