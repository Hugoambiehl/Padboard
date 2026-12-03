//! Installed applications on Linux: the `.desktop` entries of the XDG data
//! folders (`applications/`), as a menu shows them, with their icon from
//! the `hicolor` theme or `pixmaps/`. Started with `gio launch` like any
//! `.desktop` target of the `open` action.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::apps::{AppIcon, InstalledApp, MAX_ICON_BYTES};

/// What a menu needs from a `.desktop` file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    pub name: String,
    pub icon: Option<String>,
}

/// The XDG data folders, most important first: `XDG_DATA_HOME` (default
/// `~/.local/share`), then `XDG_DATA_DIRS` (default `/usr/local/share` and
/// `/usr/share`; Flatpak and snap add theirs there).
fn data_dirs() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut dirs = Vec::new();
    match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        Some(dir) => dirs.push(PathBuf::from(dir)),
        None => dirs.extend(home.map(|h| h.join(".local/share"))),
    }
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(std::env::split_paths(&system));
    dirs
}

/// The language codes to look for in `Name[…]`, most precise first
/// (`LANGUAGE=fr_FR:en`, or `LANG=fr_FR.UTF-8` → `fr_FR`, `fr`).
fn languages() -> Vec<String> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let locales = var("LANGUAGE")
        .or_else(|| var("LC_ALL"))
        .or_else(|| var("LC_MESSAGES"))
        .or_else(|| var("LANG"))
        .unwrap_or_default();
    let mut out = Vec::new();
    for locale in locales.split(':') {
        let base = locale.split(['.', '@']).next().unwrap_or_default();
        if base.is_empty() || base == "C" || base == "POSIX" {
            continue;
        }
        out.push(base.to_owned());
        if let Some((lang, _)) = base.split_once('_') {
            out.push(lang.to_owned());
        }
    }
    out
}

/// The desktops of this session (`XDG_CURRENT_DESKTOP`, e.g. `ubuntu:GNOME`).
fn current_desktops() -> Vec<String> {
    std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|d| !d.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Reads a `.desktop` file's `[Desktop Entry]` group. `None` when a menu
/// would not show it: not an application, `NoDisplay`, `Hidden`, not for
/// this desktop (`OnlyShowIn`, `NotShowIn`), or its `TryExec` program
/// missing (`has_program`).
pub fn parse(
    text: &str,
    languages: &[String],
    desktops: &[String],
    has_program: impl Fn(&str) -> bool,
) -> Option<DesktopEntry> {
    let mut in_entry = false;
    let mut name: Option<String> = None;
    // Index in `languages` of the localized name kept (lower is better).
    let mut localized: Option<(usize, String)> = None;
    let mut icon = None;
    let mut application = false;
    let mut shown_here = true;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let list = || value.split(';').filter(|v| !v.is_empty());
        match key {
            "Type" => application = value == "Application",
            "Name" => name = Some(value.to_owned()),
            "Icon" if !value.is_empty() => icon = Some(value.to_owned()),
            "NoDisplay" | "Hidden" if value == "true" => return None,
            "OnlyShowIn" => {
                shown_here &= list().any(|d| desktops.iter().any(|c| c == d));
            }
            "NotShowIn" => {
                shown_here &= !list().any(|d| desktops.iter().any(|c| c == d));
            }
            "TryExec" if !value.is_empty() && !has_program(value) => return None,
            _ => {
                if let Some(lang) = key.strip_prefix("Name[").and_then(|k| k.strip_suffix(']'))
                    && let Some(rank) = languages.iter().position(|l| l == lang)
                    && localized.as_ref().is_none_or(|(r, _)| rank < *r)
                {
                    localized = Some((rank, value.to_owned()));
                }
            }
        }
    }
    let name = localized.map(|(_, n)| n).or(name)?;
    (application && shown_here && !name.is_empty()).then_some(DesktopEntry { name, icon })
}

/// Whether `program` (`TryExec`) exists: an absolute path, or a name in
/// `PATH`.
fn has_program(program: &str) -> bool {
    let path = Path::new(program);
    if path.is_absolute() {
        return path.is_file();
    }
    std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|dir| dir.join(program).is_file()))
}

/// Icon sizes looked for in the `hicolor` theme, best first for a 40 px
/// tile in the picker.
const SIZES: [&str; 9] = [
    "48x48", "64x64", "scalable", "96x96", "128x128", "256x256", "32x32", "512x512", "24x24",
];

/// The file of icon `name` (a theme name, or an absolute path).
pub fn icon_file(name: &str, data_dirs: &[PathBuf]) -> Option<PathBuf> {
    let path = Path::new(name);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_owned());
    }
    // Old entries write `Icon=foo.png`.
    let stem = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .unwrap_or(name);
    // `hicolor` is every application's own; GNOME's Adwaita holds the
    // system tools' (other themes are not looked at).
    let in_theme = ["hicolor", "Adwaita"].into_iter().flat_map(|theme| {
        data_dirs.iter().flat_map(move |dir| {
            SIZES.iter().flat_map(move |size| {
                ["png", "svg"].map(|ext| {
                    dir.join("icons")
                        .join(theme)
                        .join(size)
                        .join("apps")
                        .join(format!("{stem}.{ext}"))
                })
            })
        })
    });
    let pixmaps = data_dirs.iter().flat_map(|dir| {
        ["png", "svg"].map(|ext| dir.join("pixmaps").join(format!("{stem}.{ext}")))
    });
    in_theme.chain(pixmaps).find(|p| p.is_file())
}

/// Reads an icon file (PNG or SVG, at most [`MAX_ICON_BYTES`]).
fn read_icon(file: &Path) -> Option<AppIcon> {
    let mime = match file.extension()?.to_str()? {
        "png" => "image/png",
        "svg" => "image/svg+xml",
        _ => return None,
    };
    if file.metadata().ok()?.len() > MAX_ICON_BYTES as u64 {
        return None;
    }
    let bytes = std::fs::read(file).ok()?;
    Some(AppIcon { mime, bytes })
}

/// The `.desktop` files under `dir`, with their desktop file id
/// (`kde/foo.desktop` → `kde-foo.desktop`).
fn entries_in(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            entries_in(&path, &format!("{prefix}{name}-"), out);
        } else if name.ends_with(".desktop") {
            out.push((format!("{prefix}{name}"), path));
        }
    }
}

/// Every application a menu would show. An id found in several folders is
/// taken from the first (the user's own copy hides the system's).
pub fn list() -> Vec<InstalledApp> {
    let dirs = data_dirs();
    let languages = languages();
    let desktops = current_desktops();
    let mut seen = HashSet::new();
    let mut apps = Vec::new();
    for dir in &dirs {
        let mut files = Vec::new();
        entries_in(&dir.join("applications"), "", &mut files);
        for (id, file) in files {
            if !seen.insert(id) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            let Some(entry) = parse(&text, &languages, &desktops, has_program) else {
                continue;
            };
            let icon = entry
                .icon
                .as_deref()
                .and_then(|name| icon_file(name, &dirs))
                .and_then(|file| read_icon(&file));
            apps.push(InstalledApp {
                name: entry.name,
                target: file.to_string_lossy().into_owned(),
                icon,
            });
        }
    }
    tracing::debug!(count = apps.len(), "installed applications listed");
    apps
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREFOX: &str = "\
[Desktop Entry]
Version=1.0
Name=Firefox Web Browser
Name[fr]=Navigateur Web Firefox
Name[fr_CA]=Navigateur Firefox
Exec=firefox %u
Icon=firefox
Type=Application

[Desktop Action new-window]
Name=Open a New Window
Name[fr]=Nouvelle fenêtre
Exec=firefox -new-window
";

    fn langs(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn reads_the_name_in_the_best_language_and_the_icon() {
        let any = |_: &str| true;
        let entry = parse(FIREFOX, &langs(&["fr_FR", "fr"]), &[], any).unwrap();
        assert_eq!(entry.name, "Navigateur Web Firefox");
        assert_eq!(entry.icon.as_deref(), Some("firefox"));
        let entry = parse(FIREFOX, &langs(&["fr_CA", "fr"]), &[], any).unwrap();
        assert_eq!(entry.name, "Navigateur Firefox");
        let entry = parse(FIREFOX, &[], &[], any).unwrap();
        assert_eq!(entry.name, "Firefox Web Browser", "actions are ignored");
    }

    #[test]
    fn skips_what_a_menu_hides() {
        let any = |_: &str| true;
        let desktops = langs(&["ubuntu", "GNOME"]);
        let with = |extra: &str| format!("[Desktop Entry]\nType=Application\nName=X\n{extra}\n");
        assert!(parse(&with(""), &[], &desktops, any).is_some());
        assert!(parse(&with("NoDisplay=true"), &[], &desktops, any).is_none());
        assert!(parse(&with("Hidden=true"), &[], &desktops, any).is_none());
        assert!(parse(&with("OnlyShowIn=KDE;"), &[], &desktops, any).is_none());
        assert!(parse(&with("OnlyShowIn=KDE;GNOME;"), &[], &desktops, any).is_some());
        assert!(parse(&with("NotShowIn=GNOME;"), &[], &desktops, any).is_none());
        assert!(parse(&with("TryExec=gone"), &[], &desktops, |p| p != "gone").is_none());
        let link = "[Desktop Entry]\nType=Link\nName=Site\nURL=https://example.org\n";
        assert!(parse(link, &[], &desktops, any).is_none());
        assert!(parse("[Other]\nType=Application\nName=X\n", &[], &desktops, any).is_none());
    }

    #[test]
    fn finds_icons_in_hicolor_then_pixmaps() {
        let dir = tempfile::tempdir().unwrap();
        let share = dir.path().to_owned();
        let put = |rel: &str| {
            let file = share.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, b"icon").unwrap();
            file
        };
        let big = put("icons/hicolor/256x256/apps/app.png");
        assert_eq!(icon_file("app", std::slice::from_ref(&share)), Some(big));
        let best = put("icons/hicolor/48x48/apps/app.png");
        assert_eq!(
            icon_file("app", std::slice::from_ref(&share)),
            Some(best.clone())
        );
        assert_eq!(
            icon_file("app.png", std::slice::from_ref(&share)),
            Some(best.clone())
        );
        let pixmap = put("pixmaps/old.svg");
        assert_eq!(
            icon_file("old", std::slice::from_ref(&share)),
            Some(pixmap.clone())
        );
        assert_eq!(
            icon_file(&best.to_string_lossy(), &[]),
            Some(best),
            "an absolute path"
        );
        assert_eq!(icon_file("missing", &[share]), None);
        assert_eq!(read_icon(&pixmap).unwrap().mime, "image/svg+xml");
    }

    #[test]
    fn lists_the_apps_of_this_pc() {
        // Whatever is installed: every entry has a name and a target.
        for app in list() {
            assert!(!app.name.is_empty());
            assert!(app.target.ends_with(".desktop"), "{}", app.target);
        }
    }
}
