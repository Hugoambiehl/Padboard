//! The application in front on Windows (#39): the foreground window's
//! application id (AUMID, Store apps and many programs) and program, the
//! running programs (ToolHelp snapshot), and the program of a Start menu
//! entry.

use std::collections::BTreeSet;
use std::mem::size_of;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use super::activate::{app_windows, wanted, window_aumid, window_exe};
use super::audio::Com;
use crate::foreground::{AppId, file_name};

/// The foreground window's application (`None`: the desktop, the lock
/// screen, a window being switched).
pub fn current() -> Option<AppId> {
    // The window's property store is a COM object.
    let _com = Com::init().ok()?;
    // SAFETY: no arguments; a null handle when no window is in front.
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() {
        return None;
    }
    let program = file_name(&window_exe(window)?);
    Some(AppId {
        program,
        aumid: window_aumid(window),
    })
}

/// The running programs' file names, lower case.
pub fn running() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    // SAFETY: a snapshot handle closed below; each entry is sized as the
    // API asks.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return out;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &raw mut entry).is_ok();
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if !name.is_empty() {
                out.insert(file_name(&name));
            }
            more = Process32NextW(snapshot, &raw mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    out
}

/// The programs of the taskbar's windows, lower case. Store applications
/// show through `ApplicationFrameHost.exe`, their frame: left out (they
/// are linked as installed applications, by their id).
pub fn windowed() -> BTreeSet<String> {
    app_windows()
        .into_iter()
        .filter_map(window_exe)
        .map(|exe| file_name(&exe))
        .filter(|program| program != "applicationframehost.exe")
        .collect()
}

/// The program and application id of an `open` target.
pub fn app_of(target: &str) -> Option<AppId> {
    let _com = Com::init().ok()?;
    let wanted = wanted(target);
    match (wanted.exe, wanted.aumid) {
        (None, None) => None,
        (exe, aumid) => Some(AppId {
            program: exe.map(|e| file_name(&e)).unwrap_or_default(),
            aumid,
        }),
    }
}
