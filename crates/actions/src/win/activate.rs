//! "If it is already running, bring it to the front" (#47): the `open`
//! action's application is looked for among the top-level windows, by its
//! application id (AUMID, which Store apps and many programs give their
//! windows) or by its program file. Found: restored and brought to the
//! front; not found: started as usual.

use std::mem::size_of;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT, SendInput,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{
    IShellItem2, KF_FLAG_DEFAULT, SHCreateItemFromParsingName, SHGetKnownFolderPath,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongW, GetWindowTextLengthW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow,
    ShowWindow, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, GUID, HSTRING, PCWSTR, PWSTR};

use super::apps::APPS_FOLDER;
use crate::ActionError;

/// How the application of a target is recognised.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Wanted {
    /// Its application id (`shell:AppsFolder\<id>`).
    pub aumid: Option<String>,
    /// Its program, lower case.
    pub exe: Option<String>,
}

/// Brings the running application of `target` to the front; `false` when
/// none of its windows is found (the caller starts it).
///
/// # Errors
/// Never: a window that cannot be brought forward counts as found (Windows
/// then flashes its taskbar button).
pub fn bring_forward(target: &str) -> Result<bool, ActionError> {
    let wanted = wanted(target);
    if wanted == Wanted::default() {
        tracing::debug!(target, "open: no application to look for");
        return Ok(false);
    }
    let Some(window) = find_window(&wanted) else {
        return Ok(false);
    };
    // SAFETY: plain window calls on a handle that may have closed since
    // (they then fail harmlessly).
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        // Windows lets a background process take the foreground only when
        // it sent the last input: a mouse move of zero pixels (an Alt tap,
        // the usual trick, can open the menu bar of the window).
        nudge();
        let done = SetForegroundWindow(window).as_bool();
        tracing::info!(
            target,
            done,
            "open: brought the running application forward"
        );
    }
    Ok(true)
}

fn nudge() {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: MOUSEEVENTF_MOVE,
                ..Default::default()
            },
        },
    };
    // SAFETY: one well-formed input.
    unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
}

/// What to look for, from the `open` target.
pub(crate) fn wanted(target: &str) -> Wanted {
    let target = target.trim();
    if let Some(id) = target.strip_prefix(APPS_FOLDER) {
        return Wanted {
            aumid: Some(id.to_owned()),
            exe: link_target(target).or_else(|| known_folder_path(id)),
        };
    }
    let lower = target.to_lowercase();
    if lower.ends_with(".exe") {
        Wanted {
            aumid: None,
            exe: Some(lower),
        }
    } else if lower.ends_with(".lnk") {
        Wanted {
            aumid: None,
            exe: link_target(target),
        }
    } else {
        Wanted::default()
    }
}

/// The program a shortcut or a Start menu entry starts.
fn link_target(parsing: &str) -> Option<String> {
    let name = HSTRING::from(parsing);
    // SAFETY: the returned string is ours, freed once copied.
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None).ok()?;
        let text = item.GetString(&PKEY_Link_TargetParsingPath).ok()?;
        let path = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        path.filter(|p| p.to_lowercase().ends_with(".exe"))
            .map(|p| p.to_lowercase())
    }
}

/// `{6D809377-…}\Notepad++\notepad++.exe` (a desktop program's Start menu
/// id) → `c:\program files\notepad++\notepad++.exe`.
fn known_folder_path(id: &str) -> Option<String> {
    let (folder, rest) = id.strip_prefix('{')?.split_once("}\\")?;
    let guid = GUID::try_from(folder).ok()?;
    // SAFETY: the returned string is ours, freed once copied.
    let base = unsafe {
        let text = SHGetKnownFolderPath(&guid, KF_FLAG_DEFAULT, None).ok()?;
        let base = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        base?
    };
    let path = PathBuf::from(base).join(rest);
    let lower = path.to_string_lossy().to_lowercase();
    lower.ends_with(".exe").then_some(lower)
}

/// The first window of the application, front-most first.
fn find_window(wanted: &Wanted) -> Option<HWND> {
    app_windows().into_iter().find(|w| matches(*w, wanted))
}

/// The taskbar's windows ([`is_app_window`]), front-most first.
pub(crate) fn app_windows() -> Vec<HWND> {
    let mut windows: Vec<HWND> = Vec::new();
    unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the Vec passed below, alive for the call.
        let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
        list.push(window);
        BOOL(1)
    }
    // SAFETY: the callback only pushes into `windows`, which outlives it.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
    windows.retain(|w| is_app_window(*w));
    windows
}

/// A window of the taskbar: visible, titled, not owned, not a tool window.
fn is_app_window(window: HWND) -> bool {
    // SAFETY: read-only queries on a window handle.
    unsafe {
        IsWindowVisible(window).as_bool()
            && GetWindow(window, GW_OWNER).is_err()
            && GetWindowTextLengthW(window) > 0
            && GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 == 0
    }
}

fn matches(window: HWND, wanted: &Wanted) -> bool {
    if let Some(aumid) = &wanted.aumid
        && window_aumid(window).is_some_and(|id| id.eq_ignore_ascii_case(aumid))
    {
        return true;
    }
    wanted.exe.as_ref().is_some_and(|exe| {
        window_exe(window).is_some_and(|path| Path::new(&path) == Path::new(exe))
    })
}

/// The application id a window carries, if it sets one.
pub(crate) fn window_aumid(window: HWND) -> Option<String> {
    // SAFETY: the property value and its string copy are freed here.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(window).ok()?;
        let value = store.GetValue(&PKEY_AppUserModel_ID).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let id = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        id.filter(|id| !id.is_empty())
    }
}

/// The program file of a window's process, lower case.
pub(crate) fn window_exe(window: HWND) -> Option<String> {
    let mut pid = 0u32;
    // SAFETY: `pid` written by the call; the process handle is closed.
    unsafe {
        GetWindowThreadProcessId(window, Some(&raw mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = vec![0u16; 1024];
        let mut len = buffer.len() as u32;
        let read = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut len,
        );
        let _ = CloseHandle(process);
        read.ok()?;
        Some(String::from_utf16_lossy(&buffer[..len as usize]).to_lowercase())
    }
}
