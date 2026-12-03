//! Installed applications on Windows: the Start menu's, as `shell:AppsFolder`
//! lists them (desktop programs and Microsoft Store apps). Each one is
//! started through `shell:AppsFolder\<its id>`, which works for both
//! kinds, with or without an `.exe` the user can reach. Icons come from
//! the shell at 32×32, encoded to PNG.

use std::mem::size_of;

use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItemImageFactory,
    KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    SIIGBF_ICONONLY,
};

use crate::apps::{AppIcon, InstalledApp, png};

/// The prefix of an application's `open` target.
pub const APPS_FOLDER: &str = "shell:AppsFolder\\";

/// Icon size, in pixels.
const ICON: i32 = 32;

/// Entries of the Start menu that are not applications: help files,
/// web links, read-me files, uninstallers.
fn is_application(id: &str, name: &str) -> bool {
    let lower = id.to_lowercase();
    let document = [
        ".txt", ".htm", ".html", ".url", ".chm", ".pdf", ".rtf", ".md",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext));
    let uninstaller = lower.contains("unins") || name.to_lowercase().contains("uninstall");
    !(document || uninstaller || lower.starts_with("http"))
}

/// Lists the applications on a thread of its own: the shell's icon
/// extraction wants a single-threaded apartment, which tokio's blocking
/// threads may not be.
pub fn list() -> Vec<InstalledApp> {
    let started = std::thread::Builder::new()
        .name("padboard-apps".into())
        .spawn(|| {
            // SAFETY: COM initialized for this new thread only, balanced
            // below.
            let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
            let apps = list_here().unwrap_or_else(|e| {
                tracing::warn!("cannot list the applications: {e}");
                Vec::new()
            });
            if hr.is_ok() {
                // SAFETY: balances the successful CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
            apps
        });
    match started.map(std::thread::JoinHandle::join) {
        Ok(Ok(apps)) => apps,
        _ => {
            tracing::warn!("the application list thread failed");
            Vec::new()
        }
    }
}

fn list_here() -> windows::core::Result<Vec<InstalledApp>> {
    // SAFETY: COM is initialized on this thread (`list`); every interface
    // is released when dropped.
    let items: IEnumShellItems = unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        folder.BindToHandler(None, &BHID_EnumItems)?
    };
    let mut apps = Vec::new();
    loop {
        let mut item = [None];
        let mut fetched = 0;
        // SAFETY: one slot, `fetched` written by the call.
        let hr = unsafe { items.Next(&mut item, Some(&mut fetched)) };
        if hr.is_err() || fetched == 0 {
            break;
        }
        let Some(item) = item[0].take() else { break };
        let (Some(name), Some(id)) = (
            display_name(&item, SIGDN_NORMALDISPLAY),
            display_name(&item, SIGDN_PARENTRELATIVEPARSING),
        ) else {
            continue;
        };
        if name.is_empty() || !is_application(&id, &name) {
            continue;
        }
        apps.push(InstalledApp {
            name,
            target: format!("{APPS_FOLDER}{id}"),
            icon: icon(&item),
        });
    }
    tracing::debug!(count = apps.len(), "installed applications listed");
    Ok(apps)
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the returned string is owned by us and freed once copied.
    unsafe {
        let text = item.GetDisplayName(kind).ok()?;
        let name = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        name
    }
}

/// The item's icon as a 32×32 PNG.
fn icon(item: &IShellItem) -> Option<AppIcon> {
    // SAFETY: the bitmap is ours (deleted below); `GetDIBits` writes at
    // most `width × height × 4` bytes into `pixels`, sized for it.
    unsafe {
        let factory: IShellItemImageFactory = windows::core::Interface::cast(item).ok()?;
        let bitmap = factory
            .GetImage(SIZE { cx: ICON, cy: ICON }, SIIGBF_ICONONLY)
            .ok()?;
        let pixels = bitmap_pixels(bitmap);
        let _ = DeleteObject(HGDIOBJ(bitmap.0));
        let (width, height, rgba) = pixels?;
        Some(AppIcon {
            mime: "image/png",
            bytes: png::encode(width, height, &rgba),
        })
    }
}

/// The pixels of a 32-bit bitmap, as RGBA rows from the top.
///
/// # Safety
/// `bitmap` must be a valid bitmap handle.
unsafe fn bitmap_pixels(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut info = BITMAP::default();
    // SAFETY: `info` is a BITMAP, as large as announced.
    let read = unsafe {
        GetObjectW(
            HGDIOBJ(bitmap.0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut info).cast()),
        )
    };
    if read == 0 || info.bmWidth <= 0 || info.bmHeight <= 0 || info.bmWidth > 256 {
        return None;
    }
    let (width, height) = (info.bmWidth, info.bmHeight);
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: rows from the top.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: a memory DC for the call, deleted after; `pixels` holds the
    // whole 32-bit picture described by `header`.
    let lines = unsafe {
        let dc = CreateCompatibleDC(None);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            Some(pixels.as_mut_ptr().cast()),
            &raw mut header,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        lines
    };
    if lines != height {
        return None;
    }
    // BGRA, premultiplied by alpha → RGBA.
    let any_alpha = pixels.as_chunks::<4>().0.iter().any(|p| p[3] != 0);
    for p in pixels.as_chunks_mut::<4>().0 {
        let alpha = if any_alpha { p[3] } else { 255 };
        let (b, r) = (p[0], p[2]);
        let unpremultiply = |c: u8| {
            if alpha == 0 || alpha == 255 {
                c
            } else {
                u8::try_from(u32::from(c) * 255 / u32::from(alpha)).unwrap_or(255)
            }
        };
        p[0] = unpremultiply(r);
        p[1] = unpremultiply(p[1]);
        p[2] = unpremultiply(b);
        p[3] = alpha;
    }
    Some((width as u32, height as u32, pixels))
}
