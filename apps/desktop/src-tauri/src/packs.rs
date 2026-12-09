//! Packs (#38): a profile or a page shared as a file, ready for an app or
//! a game. Decided with Hugo:
//!
//! - the first packs live in `packs/` (reviewed through pull requests) and
//!   ship inside Padboard; any other one is imported from a file;
//! - a pack never holds a secret: secret header values are exported empty;
//! - before import, a summary lists every command, HTTP address and
//!   « Ouvrir » target; commands still need the PC's approval (#37), and so
//!   does an « Ouvrir » from a pack that starts a program or a script
//!   (sites and folders are only listed);
//! - a profile pack carries its linked applications (#39), kept unless the
//!   user unticks them.

use std::collections::HashSet;

use padboard_actions::{Action, HttpMethod};
use padboard_protocol::GridSize;
use serde::{Deserialize, Serialize};

use crate::config::{ButtonConfig, Config, PageConfig, ProfileApp, ProfileConfig};

/// The format version this Padboard writes and reads (newer ones are
/// refused: their content could be misread).
pub const PACK_VERSION: u32 = 1;
/// Largest pack file read, in bytes.
pub const MAX_PACK_BYTES: u64 = 2 * 1024 * 1024;

/// A pack file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pack {
    /// The format version ([`PACK_VERSION`]).
    pub padboard_pack: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// What to set up in the application first (its key bindings…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub setup: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The Padboard version that wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_version: Option<String>,
    /// The profile's linked applications are a suggestion: the import
    /// offers them unticked (a game the user may not play). Older
    /// versions ignore it and offer them ticked.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub apps_optional: bool,
    #[serde(flatten)]
    pub content: PackContent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum PackContent {
    Profile {
        profile: ProfileConfig,
    },
    /// A page and the folders its buttons open.
    Page {
        grid: GridSize,
        page: PageConfig,
        #[serde(default)]
        folders: Vec<PageConfig>,
    },
}

/// Why a pack cannot be read or written.
#[derive(Debug, thiserror::Error)]
pub enum PackError {
    #[error("not a Padboard pack: {0}")]
    Invalid(String),
    #[error("made by a newer Padboard (pack format {0})")]
    Newer(u32),
    #[error("the file is larger than {MAX_PACK_BYTES} bytes")]
    TooLarge,
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("no profile or page {0:?}")]
    NotFound(String),
}

impl PackError {
    /// Stable code the UI translates.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Invalid(_) => "invalid",
            Self::Newer(_) => "newer",
            Self::TooLarge => "tooLarge",
            Self::Io(_) => "io",
            Self::NotFound(_) => "notFound",
        }
    }
}

/// Every action of a button: its own, its second ones, multi action steps.
fn button_actions(button: &ButtonConfig) -> Vec<&Action> {
    let mut out = Vec::new();
    for action in std::iter::once(&button.action)
        .chain(&button.long_press)
        .chain(&button.double_tap)
    {
        match action {
            Action::Multi(m) => out.extend(m.steps.iter().map(|s| &s.action)),
            other => out.push(other),
        }
    }
    out
}

fn actions_mut(button: &mut ButtonConfig) -> Vec<&mut Action> {
    let mut out = Vec::new();
    for action in std::iter::once(&mut button.action)
        .chain(&mut button.long_press)
        .chain(&mut button.double_tap)
    {
        match action {
            Action::Multi(m) => out.extend(m.steps.iter_mut().map(|s| &mut s.action)),
            other => out.push(other),
        }
    }
    out
}

/// Empties secret header values (their ids point into this PC's
/// `secrets.json`): the importer fills them in.
fn strip_secrets(grids: &mut [PageConfig]) -> usize {
    let mut stripped = 0;
    for button in grids.iter_mut().flat_map(|g| &mut g.buttons) {
        for action in actions_mut(button) {
            if let Action::Http(http) = action {
                for header in &mut http.headers {
                    if header.secret_id.take().is_some() {
                        header.value = Some(String::new());
                        stripped += 1;
                    }
                }
            }
        }
    }
    stripped
}

/// The folders `start`'s buttons open, and the folders those open.
fn reachable_folders(profile: &ProfileConfig, start: &PageConfig) -> Vec<PageConfig> {
    let mut wanted: Vec<&str> = Vec::new();
    let mut queue = vec![start];
    while let Some(grid) = queue.pop() {
        for button in &grid.buttons {
            for action in button_actions(button) {
                if let Action::Navigate(nav) = action
                    && let Some(id) = &nav.id
                    && !wanted.contains(&id.as_str())
                    && let Some(folder) = profile.folders.iter().find(|f| &f.id == id)
                {
                    wanted.push(&folder.id);
                    queue.push(folder);
                }
            }
        }
    }
    profile
        .folders
        .iter()
        .filter(|f| wanted.contains(&f.id.as_str()))
        .cloned()
        .collect()
}

/// A profile, or one of its pages (`page_id`), as a pack.
///
/// # Errors
/// The profile or the page does not exist.
pub fn export(config: &Config, profile_id: &str, page_id: Option<&str>) -> Result<Pack, PackError> {
    let profile = config
        .profiles
        .iter()
        .find(|p| p.id == profile_id)
        .ok_or_else(|| PackError::NotFound(profile_id.to_owned()))?;
    let (name, content) = match page_id {
        None => {
            let mut profile = profile.clone();
            strip_secrets(&mut profile.pages);
            strip_secrets(&mut profile.folders);
            (profile.name.clone(), PackContent::Profile { profile })
        }
        Some(page_id) => {
            let page = profile
                .pages
                .iter()
                .chain(&profile.folders)
                .find(|p| p.id == page_id)
                .ok_or_else(|| PackError::NotFound(page_id.to_owned()))?;
            let mut folders = reachable_folders(profile, page);
            let mut page = page.clone();
            strip_secrets(std::slice::from_mut(&mut page));
            strip_secrets(&mut folders);
            (
                format!("{} · {}", profile.name, page.name),
                PackContent::Page {
                    grid: profile.grid,
                    page,
                    folders,
                },
            )
        }
    };
    Ok(Pack {
        padboard_pack: PACK_VERSION,
        name,
        description: None,
        setup: None,
        author: None,
        app_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
        apps_optional: false,
        content,
    })
}

/// Reads a pack file's text.
///
/// # Errors
/// Not a pack, or a newer format.
pub fn parse(text: &str) -> Result<Pack, PackError> {
    // The version first: a newer pack may not parse as this version's.
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Version {
        padboard_pack: Option<u32>,
    }
    let version: Version =
        serde_json::from_str(text).map_err(|e| PackError::Invalid(e.to_string()))?;
    match version.padboard_pack {
        None => return Err(PackError::Invalid("no padboardPack version".into())),
        Some(v) if v > PACK_VERSION => return Err(PackError::Newer(v)),
        Some(_) => {}
    }
    serde_json::from_str(text).map_err(|e| PackError::Invalid(e.to_string()))
}

/// Reads a pack file.
///
/// # Errors
/// Unreadable, too large, not a pack, or a newer format.
pub fn read(path: &std::path::Path) -> Result<Pack, PackError> {
    if std::fs::metadata(path)?.len() > MAX_PACK_BYTES {
        return Err(PackError::TooLarge);
    }
    parse(&std::fs::read_to_string(path)?)
}

/// Writes a pack, readable by people (indented).
///
/// # Errors
/// The file cannot be written.
pub fn write(path: &std::path::Path, pack: &Pack) -> Result<(), PackError> {
    let mut text =
        serde_json::to_string_pretty(pack).map_err(|e| PackError::Invalid(e.to_string()))?;
    text.push('\n');
    std::fs::write(path, text)?;
    Ok(())
}

/// Whether an « Ouvrir » target starts something (a program, a script,
/// an application, a document's handler, a `steam://` link…) rather than
/// a web page or a folder. From a pack, it needs the PC's approval.
#[must_use]
pub fn open_starts_program(target: &str) -> bool {
    let target = target.trim();
    let lower = target.to_lowercase();
    let site = ["http://", "https://", "mailto:"]
        .iter()
        .any(|p| lower.starts_with(p));
    let folder = target.ends_with(['/', '\\'])
        || target == "~"
        || (lower.starts_with("shell:") && !lower.starts_with("shell:appsfolder"))
        || std::path::Path::new(&expand_home(target)).is_dir();
    !(site || folder)
}

fn expand_home(target: &str) -> String {
    match (target.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => format!("{}/{rest}", home.to_string_lossy()),
        _ => target.to_owned(),
    }
}

/// A sensitive action of a pack, listed before import (mirrored by hand
/// in `commands.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackSensitive {
    /// `command`, `http` or `open`.
    pub kind: String,
    /// The button's label.
    pub button: String,
    /// The program and its arguments, the method and address, or the
    /// target.
    pub detail: String,
    /// Runs only once approved on the PC.
    pub needs_approval: bool,
}

/// What the user reads before importing a pack (mirrored by hand in
/// `commands.ts`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackSummary {
    pub name: String,
    pub description: Option<String>,
    pub setup: Option<String>,
    pub author: Option<String>,
    /// `profile` or `page`.
    pub kind: String,
    pub grid: GridSize,
    pub pages: u32,
    pub folders: u32,
    pub buttons: u32,
    pub apps: Vec<ProfileApp>,
    /// Offer `apps` unticked.
    pub apps_optional: bool,
    pub sensitive: Vec<PackSensitive>,
    /// HTTP headers whose secret value is to be entered again.
    pub empty_secrets: u32,
    /// Buttons this version cannot run (made by a newer Padboard).
    pub unsupported: u32,
}

fn method_name(method: HttpMethod) -> &'static str {
    match method {
        HttpMethod::Get => "GET",
        HttpMethod::Post => "POST",
        HttpMethod::Put => "PUT",
        HttpMethod::Patch => "PATCH",
        HttpMethod::Delete => "DELETE",
    }
}

/// The pages and folders of a pack.
fn grids(pack: &Pack) -> (Vec<&PageConfig>, Vec<&PageConfig>) {
    match &pack.content {
        PackContent::Profile { profile } => (
            profile.pages.iter().collect(),
            profile.folders.iter().collect(),
        ),
        PackContent::Page { page, folders, .. } => (vec![page], folders.iter().collect()),
    }
}

/// The summary shown before import.
#[must_use]
pub fn summary(pack: &Pack) -> PackSummary {
    let (pages, folders) = grids(pack);
    let mut sensitive = Vec::new();
    let mut seen = HashSet::new();
    let (mut buttons, mut empty_secrets, mut unsupported) = (0u32, 0u32, 0u32);
    for button in pages.iter().chain(&folders).flat_map(|g| &g.buttons) {
        buttons += 1;
        for action in button_actions(button) {
            let item = match action {
                Action::Command(c) => {
                    let mut detail = c.program.clone();
                    for arg in &c.args {
                        detail.push(' ');
                        detail.push_str(arg);
                    }
                    Some(("command", detail, true))
                }
                Action::Http(h) => {
                    empty_secrets += u32::try_from(
                        h.headers
                            .iter()
                            .filter(|x| x.secret_id.is_some() || x.value.as_deref() == Some(""))
                            .count(),
                    )
                    .unwrap_or(0);
                    Some((
                        "http",
                        format!("{} {}", method_name(h.method), h.url),
                        false,
                    ))
                }
                Action::Open(o) if !o.target.trim().is_empty() => {
                    Some(("open", o.target.clone(), open_starts_program(&o.target)))
                }
                Action::Unsupported(_) => {
                    unsupported += 1;
                    None
                }
                _ => None,
            };
            if let Some((kind, detail, needs_approval)) = item
                && seen.insert((button.id.clone(), kind, detail.clone()))
            {
                sensitive.push(PackSensitive {
                    kind: kind.to_owned(),
                    button: button.label.clone(),
                    detail,
                    needs_approval,
                });
            }
        }
    }
    let (kind, grid, apps) = match &pack.content {
        PackContent::Profile { profile } => ("profile", profile.grid, profile.apps.clone()),
        PackContent::Page { grid, .. } => ("page", *grid, Vec::new()),
    };
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    PackSummary {
        name: pack.name.clone(),
        description: pack.description.clone(),
        setup: pack.setup.clone(),
        author: pack.author.clone(),
        kind: kind.to_owned(),
        grid,
        pages: count(pages.len()),
        folders: count(folders.len()),
        buttons,
        apps,
        apps_optional: pack.apps_optional,
        sensitive,
        empty_secrets,
        unsupported,
    }
}

/// The « Ouvrir » targets of a pack that start a program: approved on the
/// PC before they run.
#[must_use]
pub fn program_opens(pack: &Pack) -> Vec<String> {
    let (pages, folders) = grids(pack);
    let mut out: Vec<String> = pages
        .iter()
        .chain(&folders)
        .flat_map(|g| &g.buttons)
        .flat_map(button_actions)
        .filter_map(|a| match a {
            Action::Open(o) if !o.target.trim().is_empty() && open_starts_program(&o.target) => {
                Some(o.target.clone())
            }
            _ => None,
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// The edit that imports `pack`: a new profile (its linked applications
/// kept or not), or a new page of `profile_id`. Secret ids a pack should
/// never hold are dropped (they would point into this PC's secrets).
#[must_use]
pub fn edit_for(
    pack: &Pack,
    keep_apps: bool,
    profile_id: &str,
    name: Option<String>,
) -> crate::config::edit::Edit {
    use crate::config::edit::Edit;
    match pack.content.clone() {
        PackContent::Profile { mut profile } => {
            strip_secrets(&mut profile.pages);
            strip_secrets(&mut profile.folders);
            if !keep_apps {
                profile.apps.clear();
            }
            if let Some(name) = name {
                profile.name = name;
            }
            Edit::ImportProfile { profile }
        }
        PackContent::Page {
            grid,
            mut page,
            mut folders,
        } => {
            strip_secrets(std::slice::from_mut(&mut page));
            strip_secrets(&mut folders);
            Edit::ImportPage {
                profile_id: profile_id.to_owned(),
                grid,
                page,
                folders,
            }
        }
    }
}

/// Built-in packs, from `packs/` at the repository's root: id, English
/// text, French text (the PC's language picks one, `locale.rs`).
macro_rules! builtin_pack {
    ($id:literal) => {
        (
            $id,
            include_str!(concat!("../../../../packs/", $id, ".en.json")),
            include_str!(concat!("../../../../packs/", $id, ".fr.json")),
        )
    };
}
const BUILTIN: &[(&str, &str, &str)] = &[
    builtin_pack!("trucks"),
    builtin_pack!("discord"),
    builtin_pack!("f1"),
    builtin_pack!("obs"),
    builtin_pack!("aeternum"),
];

fn localized(en: &'static str, fr: &'static str) -> &'static str {
    match crate::locale::current() {
        crate::locale::Locale::Fr => fr,
        crate::locale::Locale::En => en,
    }
}

/// A built-in pack by id, in the PC's language.
#[must_use]
pub fn builtin(id: &str) -> Option<Pack> {
    BUILTIN
        .iter()
        .find(|(name, ..)| *name == id)
        .and_then(|(_, en, fr)| parse(localized(en, fr)).ok())
}

/// Every built-in pack, in the PC's language: its id and summary.
#[must_use]
pub fn builtins() -> Vec<(String, PackSummary)> {
    BUILTIN
        .iter()
        .filter_map(|(id, en, fr)| {
            parse(localized(en, fr))
                .ok()
                .map(|p| ((*id).to_owned(), summary(&p)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use padboard_actions::{
        CommandAction, HttpAction, HttpHeader, NavigateAction, NavigateTo, OpenAction,
    };

    use super::*;
    use crate::config::edit::{Edit, Editor};
    use crate::config::seed;

    /// The demo profile with a folder, a secret header, a command and two
    /// « Ouvrir ».
    fn config() -> Config {
        let mut config = seed::config();
        let profile = &mut config.profiles[0];
        let buttons = &mut profile.pages[0].buttons;
        buttons[0].action = Action::Http(HttpAction {
            method: HttpMethod::Post,
            url: "http://ha.local/api".into(),
            headers: vec![HttpHeader {
                name: "Authorization".into(),
                value: None,
                secret_id: Some("abc".into()),
            }],
            body: None,
            timeout_ms: None,
        });
        buttons[1].action = Action::Command(CommandAction {
            program: "notepad.exe".into(),
            args: vec!["a.txt".into()],
            cwd: None,
            timeout_ms: None,
        });
        buttons[2].action = Action::Open(OpenAction {
            target: r"C:\Games\ets2.exe".into(),
            activate: false,
        });
        buttons[3].action = Action::Open(OpenAction {
            target: "https://example.org".into(),
            activate: false,
        });
        buttons[4].action = Action::Navigate(NavigateAction {
            to: NavigateTo::Folder,
            id: Some("folder-1".into()),
        });
        let mut folder = profile.pages[0].clone();
        folder.id = "folder-1".into();
        folder.name = "Dossier".into();
        folder.buttons.truncate(1);
        for b in &mut folder.buttons {
            b.id = format!("{}-in-folder", b.id);
        }
        profile.folders.push(folder);
        profile.apps.push(ProfileApp {
            name: "ETS2".into(),
            program: "eurotrucks2.exe".into(),
            aumid: None,
        });
        config.validate().unwrap();
        config
    }

    #[test]
    fn a_profile_round_trips_without_its_secrets() {
        let config = config();
        let pack = export(&config, "demo", None).unwrap();
        let text = serde_json::to_string_pretty(&pack).unwrap();
        assert!(!text.contains("\"abc\""), "no secret id: {text}");
        assert!(text.contains("\"kind\": \"profile\""));
        let back = parse(&text).unwrap();
        assert_eq!(back, pack);

        let s = summary(&back);
        assert_eq!((s.kind.as_str(), s.pages, s.folders), ("profile", 1, 1));
        assert_eq!(s.apps.len(), 1);
        assert_eq!(
            s.empty_secrets, 2,
            "the header, in the page and its folder copy"
        );
        let kinds: Vec<(&str, bool)> = s
            .sensitive
            .iter()
            .map(|x| (x.kind.as_str(), x.needs_approval))
            .collect();
        assert!(kinds.contains(&("command", true)));
        assert!(kinds.contains(&("http", false)));
        assert!(kinds.contains(&("open", true)), "{kinds:?}");
        assert!(kinds.contains(&("open", false)));
        assert_eq!(program_opens(&back), vec![r"C:\Games\ets2.exe".to_owned()]);
    }

    #[test]
    fn imports_as_a_new_profile_with_new_ids_and_navigation() {
        let config = config();
        let pack = export(&config, "demo", None).unwrap();
        let mut editor = Editor::new(config);
        let id = editor
            .apply(edit_for(&pack, false, "demo", Some("ETS2".into())))
            .unwrap()
            .created_id
            .unwrap();
        let imported = editor
            .config()
            .profiles
            .iter()
            .find(|p| p.id == id)
            .unwrap();
        assert_eq!(imported.name, "ETS2");
        assert!(imported.apps.is_empty(), "apps unticked");
        let folder = &imported.folders[0];
        assert_ne!(folder.id, "folder-1");
        let Action::Navigate(nav) = &imported.pages[0].buttons[4].action else {
            panic!("navigation kept")
        };
        assert_eq!(nav.id.as_deref(), Some(folder.id.as_str()), "retargeted");
        assert_ne!(imported.pages[0].buttons[0].id, "copy");
    }

    #[test]
    fn a_page_brings_its_folders_and_grows_the_grid() {
        let mut config = config();
        config.profiles[0].grid = GridSize { cols: 6, rows: 4 };
        let pack = export(&config, "demo", Some("page-1")).unwrap();
        let PackContent::Page { folders, .. } = &pack.content else {
            panic!("a page pack")
        };
        assert_eq!(folders.len(), 1);
        let mut small = seed::config();
        small.profiles[0].grid = GridSize { cols: 5, rows: 3 };
        let mut editor = Editor::new(small);
        let page = editor
            .apply(edit_for(&pack, true, "demo", None))
            .unwrap()
            .created_id
            .unwrap();
        let profile = &editor.config().profiles[0];
        assert_eq!(profile.grid, GridSize { cols: 6, rows: 4 });
        assert_eq!(profile.pages.len(), 2);
        assert_eq!(profile.pages[1].id, page);
        assert_eq!(profile.folders.len(), 1);
        assert!(editor.undo());
        assert_eq!(editor.config().profiles[0].pages.len(), 1);
    }

    #[test]
    fn imports_under_a_free_name() {
        let config = config();
        let pack = export(&config, "demo", None).unwrap();
        let name = config.profiles[0].name.clone();
        let mut editor = Editor::new(config);
        let mut names = Vec::new();
        for _ in 0..3 {
            let id = editor
                .apply(edit_for(&pack, true, "demo", None))
                .unwrap()
                .created_id
                .unwrap();
            let p = editor
                .config()
                .profiles
                .iter()
                .find(|p| p.id == id)
                .unwrap();
            names.push(p.name.clone());
        }
        assert_eq!(
            names,
            [
                format!("{name} (2)"),
                format!("{name} (3)"),
                format!("{name} (4)")
            ]
        );
        // A chosen name that is taken gets the next free number too.
        let id = editor
            .apply(edit_for(&pack, true, "demo", Some(format!("{name} (3)"))))
            .unwrap()
            .created_id
            .unwrap();
        let p = editor
            .config()
            .profiles
            .iter()
            .find(|p| p.id == id)
            .unwrap();
        assert_eq!(p.name, format!("{name} (5)"));

        // A page into a profile that has a page of that name.
        let page_pack = export(editor.config(), "demo", Some("page-1")).unwrap();
        let page_name = editor.config().profiles[0].pages[0].name.clone();
        for expected in [format!("{page_name} (2)"), format!("{page_name} (3)")] {
            let page = editor
                .apply(edit_for(&page_pack, true, "demo", None))
                .unwrap()
                .created_id
                .unwrap();
            let pages = &editor.config().profiles[0].pages;
            assert_eq!(pages.iter().find(|p| p.id == page).unwrap().name, expected);
        }
    }

    #[test]
    fn refuses_newer_or_foreign_files() {
        assert!(matches!(
            parse("{\"padboardPack\": 9}"),
            Err(PackError::Newer(9))
        ));
        assert!(matches!(
            parse("{\"name\": \"x\"}"),
            Err(PackError::Invalid(_))
        ));
        assert!(matches!(parse("[]"), Err(PackError::Invalid(_))));
        // A secret id smuggled into a pack is dropped at import.
        let mut pack = export(&config(), "demo", None).unwrap();
        if let PackContent::Profile { profile } = &mut pack.content
            && let Action::Http(h) = &mut profile.pages[0].buttons[0].action
        {
            h.headers[0].secret_id = Some("someone-elses".into());
            h.headers[0].value = None;
        }
        let Edit::ImportProfile { profile } = edit_for(&pack, true, "demo", None) else {
            panic!("a profile")
        };
        let Action::Http(h) = &profile.pages[0].buttons[0].action else {
            panic!("http")
        };
        assert_eq!(h.headers[0].secret_id, None);
    }

    #[test]
    fn tells_programs_from_sites_and_folders() {
        for program in [
            r"C:\Windows\notepad.exe",
            "run.bat",
            "x.ps1",
            "shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
            "/usr/share/applications/firefox.desktop",
            "obs",
            "steam://rungameid/227300",
            "report.pdf",
        ] {
            assert!(open_starts_program(program), "{program}");
        }
        for not in [
            "https://example.org",
            "HTTP://x",
            "mailto:a@b.c",
            r"C:\Users\",
            "~/Documents/",
            "shell:Personal",
            "/",
        ] {
            assert!(!open_starts_program(not), "{not}");
        }
    }

    #[test]
    fn optional_apps_are_read_and_written_only_when_set() {
        let mut pack = builtin("aeternum").expect("aeternum");
        assert!(pack.apps_optional && summary(&pack).apps_optional);
        let text = serde_json::to_string(&pack).unwrap();
        assert!(text.contains("\"appsOptional\":true"));
        pack.apps_optional = false;
        let text = serde_json::to_string(&pack).unwrap();
        assert!(!text.contains("appsOptional"));
        assert!(!parse(&text).unwrap().apps_optional);
    }

    #[test]
    fn builtin_packs_are_valid() {
        for (id, en, fr) in BUILTIN {
            let [en, fr] = [en, fr].map(|text| {
                let pack = parse(text).unwrap_or_else(|e| panic!("{id}: {e}"));
                assert!(pack.description.is_some(), "{id}: a description");
                let mut editor = Editor::new(seed::config());
                editor
                    .apply(edit_for(&pack, true, "demo", None))
                    .unwrap_or_else(|e| panic!("{id}: {e:?}"));
                let s = summary(&pack);
                assert_eq!(s.empty_secrets + s.unsupported, 0, "{id}");
                pack
            });
            // Both languages hold the same buttons and actions.
            let shape = |p: &Pack| {
                let (pages, folders) = grids(p);
                pages
                    .iter()
                    .chain(&folders)
                    .flat_map(|g| &g.buttons)
                    .map(|b| (b.id.clone(), b.row, b.col, b.icon.clone(), b.color))
                    .collect::<Vec<_>>()
            };
            assert_eq!(shape(&en), shape(&fr), "{id}");
            let apps = |p: &Pack| (summary(p).apps, p.apps_optional);
            assert_eq!(apps(&en), apps(&fr), "{id}: same linked apps");
            assert_eq!(builtin(id).map(|p| p.padboard_pack), Some(PACK_VERSION));
        }
        assert_eq!(builtins().len(), BUILTIN.len());
    }
}
