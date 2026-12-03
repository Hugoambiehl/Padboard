//! The application in front on Linux (#39). X11: the window manager's
//! `_NET_ACTIVE_WINDOW`, its `_NET_WM_PID`, then the process's program.
//! Wayland (GNOME's included) keeps the focused window from other
//! applications: only the running programs are known there.

use std::collections::BTreeSet;
use std::path::Path;

use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, Window};
use x11rb::rust_connection::RustConnection;

use crate::foreground::{AppId, Tracking, file_name};

/// X11 session: the foreground; Wayland (or unknown): running programs.
pub fn tracking() -> Tracking {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    match var("XDG_SESSION_TYPE").as_deref() {
        Some("x11") => Tracking::Foreground,
        Some("wayland") => Tracking::Running,
        _ if var("WAYLAND_DISPLAY").is_some() => Tracking::Running,
        _ if var("DISPLAY").is_some() => Tracking::Foreground,
        _ => Tracking::Running,
    }
}

/// A connection to the X display.
pub struct X11 {
    connection: RustConnection,
    root: Window,
    active_window: u32,
    wm_pid: u32,
    client_list: u32,
}

impl X11 {
    pub fn open() -> Option<Self> {
        let (connection, screen) = x11rb::connect(None)
            .inspect_err(|e| tracing::warn!("cannot open the X display: {e}"))
            .ok()?;
        let root = connection.setup().roots.get(screen)?.root;
        let atom = |name: &[u8]| -> Option<u32> {
            Some(connection.intern_atom(false, name).ok()?.reply().ok()?.atom)
        };
        let active_window = atom(b"_NET_ACTIVE_WINDOW")?;
        let wm_pid = atom(b"_NET_WM_PID")?;
        let client_list = atom(b"_NET_CLIENT_LIST")?;
        Some(Self {
            connection,
            root,
            active_window,
            wm_pid,
            client_list,
        })
    }

    /// One 32-bit value of a window property.
    fn property(&self, window: Window, name: u32, kind: AtomEnum) -> Option<u32> {
        let reply = self
            .connection
            .get_property(false, window, name, kind, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        reply.value32()?.next()
    }

    pub fn current(&mut self) -> Option<AppId> {
        let window = self.property(self.root, self.active_window, AtomEnum::WINDOW)?;
        if window == 0 {
            return None;
        }
        let pid = self.property(window, self.wm_pid, AtomEnum::CARDINAL)?;
        let program = program_of(&Path::new("/proc").join(pid.to_string()))?;
        Some(AppId {
            program,
            aumid: None,
        })
    }
}

/// The programs of the windows the window manager lists (its taskbar's).
pub fn windowed() -> Option<BTreeSet<String>> {
    if tracking() != Tracking::Foreground {
        return None;
    }
    let x = X11::open()?;
    let reply = x
        .connection
        .get_property(false, x.root, x.client_list, AtomEnum::WINDOW, 0, 4096)
        .ok()?
        .reply()
        .ok()?;
    let windows: Vec<u32> = reply.value32()?.collect();
    Some(
        windows
            .into_iter()
            .filter_map(|w| x.property(w, x.wm_pid, AtomEnum::CARDINAL))
            .filter_map(|pid| program_of(&Path::new("/proc").join(pid.to_string())))
            .collect(),
    )
}

/// The program of a process (`/proc/<pid>`): its executable's file name
/// (readable for this user's processes only).
fn program_of(process: &Path) -> Option<String> {
    let exe = std::fs::read_link(process.join("exe")).ok()?;
    let exe = exe.to_string_lossy();
    // A program replaced by an update keeps running as "… (deleted)".
    let exe = exe.strip_suffix(" (deleted)").unwrap_or(&exe);
    Some(file_name(exe))
}

/// The name a process was started as (`argv[0]`): a script's own name,
/// where its executable is the interpreter.
fn started_as(process: &Path) -> Option<String> {
    let cmdline = std::fs::read(process.join("cmdline")).ok()?;
    let first = cmdline.split(|b| *b == 0).next()?;
    let first = String::from_utf8_lossy(first);
    // Some programs rewrite argv[0] with their arguments.
    let first = first.split(' ').next()?;
    (!first.is_empty()).then(|| file_name(first))
}

/// The programs of this user's processes, by executable and by the name
/// they were started as.
pub fn running() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return out;
    };
    for entry in entries.flatten() {
        if !entry
            .file_name()
            .to_string_lossy()
            .bytes()
            .all(|b| b.is_ascii_digit())
        {
            continue;
        }
        let process = entry.path();
        // Kernel threads and other users' processes have no readable exe.
        let Some(program) = program_of(&process) else {
            continue;
        };
        out.insert(program);
        out.extend(started_as(&process));
    }
    out
}

/// The program a `.desktop` entry (its `Exec` line) or a program path
/// starts. Flatpak applications run inside their sandbox: unknown.
pub fn app_of(target: &str) -> Option<AppId> {
    let target = target.trim();
    let program = if target.ends_with(".desktop") {
        let text = std::fs::read_to_string(target).ok()?;
        exec_program(&text)?
    } else if target.contains("://") || target.is_empty() {
        return None;
    } else {
        file_name(target)
    };
    Some(AppId {
        program,
        aumid: None,
    })
}

/// The program of the `[Desktop Entry]`'s `Exec` line: the first word,
/// after `env VAR=…`; `None` for Flatpak.
pub fn exec_program(text: &str) -> Option<String> {
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some(exec) = line.strip_prefix("Exec=").filter(|_| in_entry) else {
            continue;
        };
        let words = split_words(exec);
        let mut words = words.iter().map(String::as_str);
        let mut program = words.next()?;
        if file_name(program) == "env" {
            program = words.find(|w| !w.contains('=') && !w.starts_with('-'))?;
        }
        let program = file_name(program);
        return (program != "flatpak" && !program.is_empty()).then_some(program);
    }
    None
}

/// The words of an `Exec` line; double quotes keep spaces in a word.
fn split_words(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut started) = (false, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                quoted = !quoted;
                started = true;
            }
            '\\' if quoted => word.extend(chars.next()),
            c if c.is_whitespace() && !quoted => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            c => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_program_of_an_exec_line() {
        let entry = |exec: &str| format!("[Desktop Entry]\nName=X\nExec={exec}\n");
        assert_eq!(
            exec_program(&entry("firefox %u")).as_deref(),
            Some("firefox")
        );
        assert_eq!(
            exec_program(&entry("/usr/bin/obs --startreplaybuffer")).as_deref(),
            Some("obs")
        );
        assert_eq!(
            exec_program(&entry(
                "env BAMF_DESKTOP_FILE_HINT=/var/lib/snapd/desktop/applications/spotify_spotify.desktop /snap/bin/spotify %U"
            ))
            .as_deref(),
            Some("spotify")
        );
        assert_eq!(
            exec_program(&entry("\"/opt/My Game/game.x86_64\" --fullscreen")).as_deref(),
            Some("game.x86_64")
        );
        assert_eq!(
            exec_program(&entry("/usr/bin/flatpak run --branch=stable org.gimp.GIMP")),
            None
        );
        assert_eq!(
            exec_program("[Desktop Action x]\nExec=other\n[Desktop Entry]\nExec=main\n").as_deref(),
            Some("main")
        );
    }

    #[test]
    fn this_process_is_running() {
        let me = file_name(&std::env::current_exe().unwrap().to_string_lossy());
        assert!(running().contains(&me));
        assert_eq!(
            program_of(Path::new("/proc/self")).as_deref(),
            Some(me.as_str())
        );
    }
}
