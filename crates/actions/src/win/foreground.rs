//! The application in front on Windows (#39): the foreground window's
//! application id (AUMID, Store apps and many programs) and program, the
//! running programs (ToolHelp snapshot), and the program of a Start menu
//! entry.

use std::collections::BTreeSet;
use std::mem::size_of;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetForegroundWindow};
use windows::core::{PCWSTR, w};

use super::activate::{app_windows, wanted, window_aumid, window_exe};
use super::audio::Com;
use crate::foreground::{AppId, file_name, is_windows_shell};

/// The frame Windows draws around Store applications. One process hosts
/// the frames of all of them (Settings too) and outlives each: an
/// application closing is only seen through its own process.
const FRAME_HOST: &str = "applicationframehost.exe";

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
    let mut program = file_name(&window_exe(window)?);
    let mut aumid = window_aumid(window);
    if program == FRAME_HOST {
        // A Store application (Calculator): its own window, a CoreWindow
        // inside the frame, belongs to its process (`CalculatorApp.exe`),
        // the one whose end closes it (Windows test plan 34, « Close »).
        // Not attached yet (starting, restored): asked again next tick.
        let core = core_window(window)?;
        program = file_name(&window_exe(core)?);
        if aumid.is_none() {
            aumid = window_aumid(core);
        }
    }
    Some(AppId { program, aumid })
}

/// The Store application's window inside a frame.
fn core_window(frame: HWND) -> Option<HWND> {
    // SAFETY: a lookup among the frame's child windows, constant strings.
    unsafe {
        FindWindowExW(
            Some(frame),
            None,
            w!("Windows.UI.Core.CoreWindow"),
            PCWSTR::null(),
        )
    }
    .ok()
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
/// are linked as installed applications, by their id), like Windows' other
/// interface processes (`TextInputHost.exe`…).
pub fn windowed() -> BTreeSet<String> {
    app_windows()
        .into_iter()
        .filter_map(window_exe)
        .map(|exe| file_name(&exe))
        .filter(|program| !is_windows_shell(program))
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
