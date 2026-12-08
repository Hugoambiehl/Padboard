//! Edit operations on the [`Config`] and the undo/redo history.
//!
//! The frontend never sends a whole configuration: it sends one [`Edit`] at a
//! time. Each one is applied to a copy, the copy is validated, and only then
//! does it replace the current configuration, so an invalid edit changes
//! nothing. History entries are full snapshots (the configuration is small).

use std::collections::{HashMap, VecDeque};

use padboard_actions::{Action, NavigateAction, NavigateTo};
use padboard_protocol::{Category, GridSize};
use serde::{Deserialize, Serialize};
use typeshare::typeshare;

use super::model::{
    ActiveLook, ButtonConfig, Config, IconConfig, PageConfig, ProfileApp, ProfileConfig,
    SecondaryGesture,
};
use super::new_id;
use super::validate::{ConfigError, EditError};

/// Undo entries kept.
const HISTORY: usize = 100;

/// One change requested by the editor.
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "params", rename_all = "camelCase")]
pub enum Edit {
    /// New profile with one empty page and a 5 × 3 grid.
    #[serde(rename_all = "camelCase")]
    AddProfile { name: String },
    /// Copy of a profile (new ids everywhere).
    #[serde(rename_all = "camelCase")]
    DuplicateProfile { profile_id: String, name: String },
    #[serde(rename_all = "camelCase")]
    RenameProfile { profile_id: String, name: String },
    /// Refused for the last profile. The active profile moves to the first one left.
    #[serde(rename_all = "camelCase")]
    DeleteProfile { profile_id: String },
    #[serde(rename_all = "camelCase")]
    SetActiveProfile { profile_id: String },
    /// A profile from a pack (#38), as a new profile (new ids). Use
    /// `import_pack`: it also marks the programs it starts for approval.
    #[serde(rename_all = "camelCase")]
    ImportProfile { profile: ProfileConfig },
    /// A page from a pack (#38), added to `profile_id` with the folders it
    /// opens (new ids); the grid grows to hold it.
    #[serde(rename_all = "camelCase")]
    ImportPage {
        profile_id: String,
        grid: GridSize,
        page: PageConfig,
        folders: Vec<PageConfig>,
    },
    /// The applications that bring the profile forward (#39).
    #[serde(rename_all = "camelCase")]
    SetProfileApps {
        profile_id: String,
        apps: Vec<ProfileApp>,
    },
    /// Refused (`outsideGrid`) if buttons would fall outside.
    #[serde(rename_all = "camelCase")]
    SetGrid {
        profile_id: String,
        cols: u32,
        rows: u32,
    },
    #[serde(rename_all = "camelCase")]
    AddPage { profile_id: String, name: String },
    /// Renames a page or a folder.
    #[serde(rename_all = "camelCase")]
    RenamePage { page_id: String, name: String },
    /// Moves a page to `index` within its profile.
    #[serde(rename_all = "camelCase")]
    MovePage { page_id: String, index: u32 },
    /// Deletes a page (refused for the last one) or a folder. Buttons that
    /// navigate to it are kept (the editor flags them).
    #[serde(rename_all = "camelCase")]
    DeletePage { page_id: String },
    /// New empty folder, and a button opening it at a free cell of a page or
    /// folder of the same profile. `createdId` is the folder's.
    #[serde(rename_all = "camelCase")]
    AddFolder {
        page_id: String,
        row: u32,
        col: u32,
        name: String,
        icon: Option<IconConfig>,
    },
    /// Adds a button to a page or a folder.
    #[serde(rename_all = "camelCase")]
    AddButton {
        page_id: String,
        row: u32,
        col: u32,
        label: String,
        subtitle: Option<String>,
        icon: Option<IconConfig>,
        color: Category,
        action: Action,
    },
    /// Moves a button to a cell of a page or folder of the same profile. If
    /// the cell is taken, the two buttons swap places.
    #[serde(rename_all = "camelCase")]
    MoveButton {
        button_id: String,
        page_id: String,
        row: u32,
        col: u32,
    },
    #[serde(rename_all = "camelCase")]
    SetLabel { button_id: String, label: String },
    #[serde(rename_all = "camelCase")]
    SetSubtitle {
        button_id: String,
        subtitle: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    SetIcon {
        button_id: String,
        icon: Option<IconConfig>,
    },
    #[serde(rename_all = "camelCase")]
    SetColor { button_id: String, color: Category },
    /// `replaceSubtitle`: the subtitle that goes with the new action (the
    /// editor sends it when the old one was the automatic text of the old
    /// action, e.g. "Ctrl + C"); empty removes it. Absent: unchanged.
    #[serde(rename_all = "camelCase")]
    SetAction {
        button_id: String,
        action: Action,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        replace_subtitle: Option<String>,
    },
    /// A second action (#36): long press or double tap; `None` removes it.
    #[serde(rename_all = "camelCase")]
    SetGestureAction {
        button_id: String,
        gesture: SecondaryGesture,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action: Option<Action>,
    },
    /// Look while active; `None` back to the automatic look.
    #[serde(rename_all = "camelCase")]
    SetActiveLook {
        button_id: String,
        look: Option<ActiveLook>,
    },
    #[serde(rename_all = "camelCase")]
    DeleteButton { button_id: String },
}

impl Edit {
    /// Successive edits with the same key (typing in one field) make a single
    /// undo entry.
    fn merge_key(&self) -> Option<String> {
        match self {
            Self::RenameProfile { profile_id, .. } => Some(format!("profile-name:{profile_id}")),
            Self::RenamePage { page_id, .. } => Some(format!("page-name:{page_id}")),
            Self::SetLabel { button_id, .. } => Some(format!("label:{button_id}")),
            Self::SetSubtitle { button_id, .. } => Some(format!("subtitle:{button_id}")),
            // Typing a target, a scene name… (the editor ends the entry with
            // `checkpoint` after each choice in a list).
            Self::SetAction { button_id, .. } => Some(format!("action:{button_id}")),
            Self::SetActiveLook { button_id, .. } => Some(format!("look:{button_id}")),
            Self::SetGestureAction {
                button_id, gesture, ..
            } => Some(format!("gesture:{button_id}:{gesture:?}")),
            _ => None,
        }
    }
}

/// What an edit created, for the frontend to select it.
#[typeshare]
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditOutcome {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_id: Option<String>,
}

/// What the editor UI shows, sent on every change (`editor` event).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorState {
    pub config: Config,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// The configuration and its history.
#[derive(Debug)]
pub struct Editor {
    config: Config,
    undo: VecDeque<Config>,
    redo: Vec<Config>,
    /// Merge key of the last edit, while it can still absorb the next one.
    merging: Option<String>,
}

impl Editor {
    #[must_use]
    pub fn new(config: Config) -> Self {
        Self {
            config,
            undo: VecDeque::new(),
            redo: Vec::new(),
            merging: None,
        }
    }

    #[must_use]
    pub fn config(&self) -> &Config {
        &self.config
    }

    #[must_use]
    pub fn state(&self) -> EditorState {
        EditorState {
            config: self.config.clone(),
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
        }
    }

    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Applies an edit if the result is valid.
    ///
    /// # Errors
    /// Why the edit was refused; the configuration is unchanged.
    pub fn apply(&mut self, edit: Edit) -> Result<EditOutcome, EditError> {
        let key = edit.merge_key();
        let mut next = self.config.clone();
        let outcome = apply(&mut next, edit)?;
        next.validate()?;
        if next == self.config {
            return Ok(outcome);
        }
        let merge = key.is_some() && key == self.merging;
        if !merge {
            self.undo
                .push_back(std::mem::replace(&mut self.config, next));
            if self.undo.len() > HISTORY {
                self.undo.pop_front();
            }
        } else {
            self.config = next;
        }
        self.redo.clear();
        self.merging = key;
        Ok(outcome)
    }

    /// Returns `false` if there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop_back() else {
            return false;
        };
        self.redo
            .push(std::mem::replace(&mut self.config, previous));
        self.merging = None;
        true
    }

    /// Returns `false` if there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo
            .push_back(std::mem::replace(&mut self.config, next));
        self.merging = None;
        true
    }

    /// Ends the current merge: the next edit of the same field gets its own
    /// undo entry (the user left the field).
    pub fn checkpoint(&mut self) {
        self.merging = None;
    }
}

fn not_found(what: &str, id: &str) -> EditError {
    EditError {
        code: "notFound".to_owned(),
        detail: format!("no {what} {id:?}"),
    }
}

fn refused(code: &str, detail: &str) -> EditError {
    EditError {
        code: code.to_owned(),
        detail: detail.to_owned(),
    }
}

fn profile_mut<'a>(c: &'a mut Config, id: &str) -> Result<&'a mut ProfileConfig, EditError> {
    c.profiles
        .iter_mut()
        .find(|p| p.id == id)
        .ok_or_else(|| not_found("profile", id))
}

/// A grid of buttons in a profile: a page or a folder (same id space).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Grid {
    Page(usize),
    Folder(usize),
}

fn grid_mut(profile: &mut ProfileConfig, grid: Grid) -> &mut PageConfig {
    match grid {
        Grid::Page(i) => &mut profile.pages[i],
        Grid::Folder(i) => &mut profile.folders[i],
    }
}

/// The profile holding a page or folder, and where it is in it.
fn grid_location(c: &Config, id: &str) -> Result<(usize, Grid), EditError> {
    for (p, profile) in c.profiles.iter().enumerate() {
        if let Some(i) = profile.pages.iter().position(|g| g.id == id) {
            return Ok((p, Grid::Page(i)));
        }
        if let Some(i) = profile.folders.iter().position(|g| g.id == id) {
            return Ok((p, Grid::Folder(i)));
        }
    }
    Err(not_found("page", id))
}

/// The profile holding a page (not a folder), and the page's index in it.
fn page_location(c: &Config, page_id: &str) -> Result<(usize, usize), EditError> {
    match grid_location(c, page_id)? {
        (p, Grid::Page(i)) => Ok((p, i)),
        (_, Grid::Folder(_)) => Err(not_found("page", page_id)),
    }
}

/// (profile index, grid, button index) of a button.
fn button_location(c: &Config, button_id: &str) -> Result<(usize, Grid, usize), EditError> {
    for (p, profile) in c.profiles.iter().enumerate() {
        let grids = (0..profile.pages.len())
            .map(Grid::Page)
            .chain((0..profile.folders.len()).map(Grid::Folder));
        for grid in grids {
            let buttons = match grid {
                Grid::Page(i) => &profile.pages[i].buttons,
                Grid::Folder(i) => &profile.folders[i].buttons,
            };
            if let Some(b) = buttons.iter().position(|b| b.id == button_id) {
                return Ok((p, grid, b));
            }
        }
    }
    Err(not_found("button", button_id))
}

fn button_mut<'a>(c: &'a mut Config, button_id: &str) -> Result<&'a mut ButtonConfig, EditError> {
    let (p, g, b) = button_location(c, button_id)?;
    Ok(&mut grid_mut(&mut c.profiles[p], g).buttons[b])
}

/// `name` if nothing has it yet, else the first free « name (N) » from 2
/// (an imported « Aeternum (2) » that is taken becomes « Aeternum (3) »).
fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    if !taken(name) {
        return name.to_owned();
    }
    let base = name
        .strip_suffix(')')
        .and_then(|s| s.rsplit_once(" ("))
        .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(base, _)| base);
    (2u32..)
        .map(|n| format!("{base} ({n})"))
        .find(|candidate| !taken(candidate))
        .expect("a free name")
}

/// New ids for a copied profile, and its navigation buttons pointed at the
/// copies of their pages and folders.
pub(crate) fn renew_ids(profile: &mut ProfileConfig) {
    let mut renamed = HashMap::new();
    for grid in profile.pages.iter_mut().chain(&mut profile.folders) {
        let id = new_id();
        renamed.insert(std::mem::replace(&mut grid.id, id.clone()), id);
        for button in &mut grid.buttons {
            button.id = new_id();
        }
    }
    for grid in profile.pages.iter_mut().chain(&mut profile.folders) {
        for button in &mut grid.buttons {
            retarget_button(button, &renamed);
        }
    }
}

/// A button's navigation (its action and second actions) to renamed
/// pages and folders.
pub(crate) fn retarget_button(button: &mut ButtonConfig, renamed: &HashMap<String, String>) {
    retarget(&mut button.action, renamed);
    for second in [&mut button.long_press, &mut button.double_tap]
        .into_iter()
        .flatten()
    {
        retarget(second, renamed);
    }
}

fn retarget(action: &mut Action, renamed: &HashMap<String, String>) {
    match action {
        Action::Navigate(NavigateAction { id: Some(id), .. }) => {
            if let Some(new) = renamed.get(id) {
                id.clone_from(new);
            }
        }
        Action::Multi(multi) => {
            for step in &mut multi.steps {
                retarget(&mut step.action, renamed);
            }
        }
        _ => {}
    }
}

fn add_button(c: &mut Config, grid_id: &str, button: ButtonConfig) -> Result<(), EditError> {
    let (p, g) = grid_location(c, grid_id)?;
    let grid = grid_mut(&mut c.profiles[p], g);
    if grid
        .buttons
        .iter()
        .any(|b| b.row == button.row && b.col == button.col)
    {
        return Err(ConfigError::CellTaken(grid_id.to_owned()).into());
    }
    grid.buttons.push(button);
    Ok(())
}

fn empty_page(name: String) -> PageConfig {
    PageConfig {
        id: new_id(),
        name,
        buttons: Vec::new(),
    }
}

fn apply(c: &mut Config, edit: Edit) -> Result<EditOutcome, EditError> {
    let mut created = None;
    match edit {
        Edit::AddProfile { name } => {
            let id = new_id();
            c.profiles.push(ProfileConfig {
                id: id.clone(),
                name,
                grid: GridSize { cols: 5, rows: 3 },
                pages: vec![empty_page("Page 1".to_owned())],
                folders: Vec::new(),
                apps: Vec::new(),
            });
            created = Some(id);
        }
        Edit::DuplicateProfile { profile_id, name } => {
            let mut copy = profile_mut(c, &profile_id)?.clone();
            copy.id = new_id();
            copy.name = name;
            renew_ids(&mut copy);
            created = Some(copy.id.clone());
            c.profiles.push(copy);
        }
        Edit::RenameProfile { profile_id, name } => profile_mut(c, &profile_id)?.name = name,
        Edit::DeleteProfile { profile_id } => {
            if c.profiles.len() <= 1 {
                return Err(refused("lastProfile", "the last profile cannot be deleted"));
            }
            let index = c
                .profiles
                .iter()
                .position(|p| p.id == profile_id)
                .ok_or_else(|| not_found("profile", &profile_id))?;
            c.profiles.remove(index);
            if c.active_profile_id == profile_id {
                c.active_profile_id.clone_from(&c.profiles[0].id);
            }
        }
        Edit::SetActiveProfile { profile_id } => {
            profile_mut(c, &profile_id)?;
            c.active_profile_id = profile_id;
        }
        Edit::ImportProfile { mut profile } => {
            renew_ids(&mut profile);
            profile.id = new_id();
            profile.name = free_name(&profile.name, |n| c.profiles.iter().any(|p| p.name == n));
            created = Some(profile.id.clone());
            c.profiles.push(profile);
        }
        Edit::ImportPage {
            profile_id,
            grid,
            page,
            folders,
        } => {
            let target = profile_mut(c, &profile_id)?;
            let mut page = page;
            page.name = free_name(&page.name, |n| target.pages.iter().any(|p| p.name == n));
            let mut part = ProfileConfig {
                id: String::new(),
                name: String::new(),
                grid,
                pages: vec![page],
                folders,
                apps: Vec::new(),
            };
            renew_ids(&mut part);
            target.grid = GridSize {
                cols: target.grid.cols.max(grid.cols),
                rows: target.grid.rows.max(grid.rows),
            };
            created = Some(part.pages[0].id.clone());
            target.pages.append(&mut part.pages);
            target.folders.append(&mut part.folders);
        }
        Edit::SetProfileApps { profile_id, apps } => {
            profile_mut(c, &profile_id)?.apps = apps;
        }
        Edit::SetGrid {
            profile_id,
            cols,
            rows,
        } => profile_mut(c, &profile_id)?.grid = GridSize { cols, rows },
        Edit::AddPage { profile_id, name } => {
            let page = empty_page(name);
            created = Some(page.id.clone());
            profile_mut(c, &profile_id)?.pages.push(page);
        }
        Edit::RenamePage { page_id, name } => {
            let (p, g) = grid_location(c, &page_id)?;
            grid_mut(&mut c.profiles[p], g).name = name;
        }
        Edit::MovePage { page_id, index } => {
            let (p, g) = page_location(c, &page_id)?;
            let pages = &mut c.profiles[p].pages;
            let page = pages.remove(g);
            let index = usize::try_from(index)
                .unwrap_or(usize::MAX)
                .min(pages.len());
            pages.insert(index, page);
        }
        Edit::DeletePage { page_id } => match grid_location(c, &page_id)? {
            (p, Grid::Page(g)) => {
                if c.profiles[p].pages.len() <= 1 {
                    return Err(refused(
                        "lastPage",
                        "the last page of a profile cannot be deleted",
                    ));
                }
                c.profiles[p].pages.remove(g);
            }
            (p, Grid::Folder(g)) => {
                c.profiles[p].folders.remove(g);
            }
        },
        Edit::AddFolder {
            page_id,
            row,
            col,
            name,
            icon,
        } => {
            let (p, _) = grid_location(c, &page_id)?;
            let folder = empty_page(name.clone());
            let folder_id = folder.id.clone();
            c.profiles[p].folders.push(folder);
            add_button(
                c,
                &page_id,
                ButtonConfig {
                    id: new_id(),
                    row,
                    col,
                    label: name,
                    subtitle: None,
                    icon,
                    color: Category::Violet,
                    action: Action::Navigate(NavigateAction {
                        to: NavigateTo::Folder,
                        id: Some(folder_id.clone()),
                    }),
                    active_look: None,
                    long_press: None,
                    double_tap: None,
                },
            )?;
            created = Some(folder_id);
        }
        Edit::AddButton {
            page_id,
            row,
            col,
            label,
            subtitle,
            icon,
            color,
            action,
        } => {
            let id = new_id();
            add_button(
                c,
                &page_id,
                ButtonConfig {
                    id: id.clone(),
                    row,
                    col,
                    label,
                    subtitle,
                    icon,
                    color,
                    action,
                    active_look: None,
                    long_press: None,
                    double_tap: None,
                },
            )?;
            created = Some(id);
        }
        Edit::MoveButton {
            button_id,
            page_id,
            row,
            col,
        } => move_button(c, &button_id, &page_id, row, col)?,
        Edit::SetLabel { button_id, label } => button_mut(c, &button_id)?.label = label,
        Edit::SetSubtitle {
            button_id,
            subtitle,
        } => button_mut(c, &button_id)?.subtitle = subtitle.filter(|s| !s.is_empty()),
        Edit::SetIcon { button_id, icon } => button_mut(c, &button_id)?.icon = icon,
        Edit::SetColor { button_id, color } => button_mut(c, &button_id)?.color = color,
        Edit::SetAction {
            button_id,
            action,
            replace_subtitle,
        } => {
            let button = button_mut(c, &button_id)?;
            button.action = action;
            if let Some(subtitle) = replace_subtitle {
                button.subtitle = Some(subtitle).filter(|s| !s.is_empty());
            }
        }
        Edit::SetGestureAction {
            button_id,
            gesture,
            action,
        } => {
            let button = button_mut(c, &button_id)?;
            match gesture {
                SecondaryGesture::LongPress => button.long_press = action,
                SecondaryGesture::DoubleTap => button.double_tap = action,
            }
        }
        Edit::SetActiveLook { button_id, look } => {
            // An empty look is no look.
            button_mut(c, &button_id)?.active_look = look.filter(|l| *l != ActiveLook::default());
        }
        Edit::DeleteButton { button_id } => {
            let (p, g, b) = button_location(c, &button_id)?;
            grid_mut(&mut c.profiles[p], g).buttons.remove(b);
        }
    }
    Ok(EditOutcome {
        created_id: created,
    })
}

fn move_button(
    c: &mut Config,
    button_id: &str,
    page_id: &str,
    row: u32,
    col: u32,
) -> Result<(), EditError> {
    let (p, from, b) = button_location(c, button_id)?;
    let (target_profile, to) = grid_location(c, page_id)?;
    if target_profile != p {
        return Err(refused(
            "otherProfile",
            "buttons move within their profile only",
        ));
    }
    let profile = &mut c.profiles[p];
    let mut button = grid_mut(profile, from).buttons.remove(b);
    // The button already in the target cell, if any, takes the vacated cell.
    let target = grid_mut(profile, to);
    if let Some(i) = target
        .buttons
        .iter()
        .position(|o| o.row == row && o.col == col)
    {
        let mut other = target.buttons.remove(i);
        other.row = button.row;
        other.col = button.col;
        grid_mut(profile, from).buttons.push(other);
    }
    button.row = row;
    button.col = col;
    grid_mut(profile, to).buttons.push(button);
    Ok(())
}

#[cfg(test)]
mod tests {
    use padboard_actions::{Hotkey, Key};

    use super::super::seed;
    use super::*;

    fn editor() -> Editor {
        Editor::new(seed::config())
    }

    fn page_id(e: &Editor) -> String {
        e.config().profiles[0].pages[0].id.clone()
    }

    fn button<'a>(e: &'a Editor, id: &str) -> &'a ButtonConfig {
        e.config().profiles[0]
            .pages
            .iter()
            .flat_map(|p| &p.buttons)
            .find(|b| b.id == id)
            .unwrap()
    }

    fn add_button(e: &mut Editor, row: u32, col: u32) -> String {
        e.apply(Edit::AddButton {
            page_id: page_id(e),
            row,
            col,
            label: "New".into(),
            subtitle: None,
            icon: None,
            color: Category::Blue,
            action: Action::Hotkey(Hotkey::new([Key::F14])),
        })
        .unwrap()
        .created_id
        .unwrap()
    }

    #[test]
    fn adding_a_button_creates_it_and_can_be_undone() {
        let mut e = editor();
        let before = e.config().clone();
        let id = add_button(&mut e, 2, 3);
        assert_eq!(button(&e, &id).label, "New");
        assert!(e.undo());
        assert_eq!(*e.config(), before);
        assert!(e.redo());
        assert_eq!(button(&e, &id).label, "New");
    }

    #[test]
    fn invalid_edits_change_nothing() {
        let mut e = editor();
        let before = e.config().clone();
        let page = page_id(&e);
        let taken = e.apply(Edit::AddButton {
            page_id: page,
            row: 0,
            col: 0,
            label: "X".into(),
            subtitle: None,
            icon: None,
            color: Category::Blue,
            action: Action::Hotkey(Hotkey::new([Key::F14])),
        });
        assert_eq!(taken.unwrap_err().code, "cellTaken");
        let shrink = e.apply(Edit::SetGrid {
            profile_id: "demo".into(),
            cols: 2,
            rows: 2,
        });
        assert_eq!(shrink.unwrap_err().code, "outsideGrid");
        let long = e.apply(Edit::SetLabel {
            button_id: "copy".into(),
            label: "x".repeat(41),
        });
        assert_eq!(long.unwrap_err().code, "invalidText");
        assert_eq!(
            e.apply(Edit::DeleteButton {
                button_id: "nope".into()
            })
            .unwrap_err()
            .code,
            "notFound"
        );
        assert_eq!(*e.config(), before);
        assert!(!e.can_undo());
    }

    #[test]
    fn typing_in_one_field_is_one_undo_entry() {
        let mut e = editor();
        for label in ["C", "Co", "Cop", "Copy!"] {
            e.apply(Edit::SetLabel {
                button_id: "copy".into(),
                label: label.into(),
            })
            .unwrap();
        }
        // Another field breaks the merge.
        e.apply(Edit::SetColor {
            button_id: "copy".into(),
            color: Category::Red,
        })
        .unwrap();
        e.apply(Edit::SetLabel {
            button_id: "copy".into(),
            label: "Copy!!".into(),
        })
        .unwrap();

        assert!(e.undo());
        assert_eq!(button(&e, "copy").label, "Copy!");
        assert!(e.undo());
        assert_eq!(button(&e, "copy").color, Category::Blue);
        assert!(e.undo());
        assert_eq!(button(&e, "copy").label, "Copier");
        assert!(!e.can_undo());
    }

    #[test]
    fn a_checkpoint_ends_the_merge() {
        let mut e = editor();
        let set = |e: &mut Editor, l: &str| {
            e.apply(Edit::SetLabel {
                button_id: "copy".into(),
                label: l.into(),
            })
            .unwrap();
        };
        set(&mut e, "A");
        e.checkpoint();
        set(&mut e, "AB");
        assert!(e.undo());
        assert_eq!(button(&e, "copy").label, "A");
    }

    #[test]
    fn moving_onto_a_taken_cell_swaps() {
        let mut e = editor();
        let page = page_id(&e);
        e.apply(Edit::MoveButton {
            button_id: "copy".into(),
            page_id: page,
            row: 0,
            col: 2,
        })
        .unwrap();
        assert_eq!((button(&e, "copy").row, button(&e, "copy").col), (0, 2));
        assert_eq!((button(&e, "paste").row, button(&e, "paste").col), (0, 1));
    }

    #[test]
    fn buttons_move_and_swap_across_pages() {
        let mut e = editor();
        let second = e
            .apply(Edit::AddPage {
                profile_id: "demo".into(),
                name: "Page 2".into(),
            })
            .unwrap()
            .created_id
            .unwrap();
        e.apply(Edit::MoveButton {
            button_id: "copy".into(),
            page_id: second.clone(),
            row: 1,
            col: 1,
        })
        .unwrap();
        let pages = &e.config().profiles[0].pages;
        assert!(pages[1].buttons.iter().any(|b| b.id == "copy"));
        assert!(!pages[0].buttons.iter().any(|b| b.id == "copy"));
        // Back onto "paste"'s cell on page 1: they swap across pages.
        let first = page_id(&e);
        e.apply(Edit::MoveButton {
            button_id: "copy".into(),
            page_id: first,
            row: 0,
            col: 2,
        })
        .unwrap();
        let pages = &e.config().profiles[0].pages;
        assert!(
            pages[0]
                .buttons
                .iter()
                .any(|b| b.id == "copy" && b.col == 2)
        );
        assert!(
            pages[1]
                .buttons
                .iter()
                .any(|b| b.id == "paste" && (b.row, b.col) == (1, 1))
        );
    }

    #[test]
    fn profile_applications_are_set_bounded_and_optional() {
        let mut e = editor();
        let ets2 = ProfileApp {
            name: "Euro Truck Simulator 2".into(),
            program: "eurotrucks2.exe".into(),
            aumid: None,
        };
        e.apply(Edit::SetProfileApps {
            profile_id: "demo".into(),
            apps: vec![ets2.clone()],
        })
        .unwrap();
        assert_eq!(e.config().profiles[0].apps, vec![ets2.clone()]);
        let json = serde_json::to_value(e.config()).unwrap();
        assert_eq!(json["profiles"][0]["apps"][0]["program"], "eurotrucks2.exe");
        assert!(json["profiles"][0]["apps"][0].get("aumid").is_none());

        // Neither a program nor an id, or too many: refused.
        let nothing = ProfileApp {
            name: "?".into(),
            program: " ".into(),
            aumid: None,
        };
        let refused = e
            .apply(Edit::SetProfileApps {
                profile_id: "demo".into(),
                apps: vec![nothing],
            })
            .unwrap_err();
        assert_eq!(refused.code, "invalidProfileApps");
        assert!(
            e.apply(Edit::SetProfileApps {
                profile_id: "demo".into(),
                apps: vec![ets2; super::super::validate::MAX_PROFILE_APPS + 1],
            })
            .is_err()
        );

        // A profile without applications writes nothing (0.5 reads it).
        e.apply(Edit::SetProfileApps {
            profile_id: "demo".into(),
            apps: Vec::new(),
        })
        .unwrap();
        let json = serde_json::to_value(e.config()).unwrap();
        assert!(json["profiles"][0].get("apps").is_none());
        assert!(e.undo());
        assert_eq!(e.config().profiles[0].apps.len(), 1);
    }

    #[test]
    fn profiles_and_pages_lifecycle() {
        let mut e = editor();
        let copy = e
            .apply(Edit::DuplicateProfile {
                profile_id: "demo".into(),
                name: "Copie".into(),
            })
            .unwrap()
            .created_id
            .unwrap();
        e.apply(Edit::SetActiveProfile {
            profile_id: copy.clone(),
        })
        .unwrap();
        assert_eq!(e.config().active_layout().layout.profile.name, "Copie");
        // Deleting the active profile falls back to the first one.
        e.apply(Edit::DeleteProfile { profile_id: copy }).unwrap();
        assert_eq!(e.config().active_profile_id, "demo");
        assert_eq!(
            e.apply(Edit::DeleteProfile {
                profile_id: "demo".into()
            })
            .unwrap_err()
            .code,
            "lastProfile"
        );
        let page = page_id(&e);
        assert_eq!(
            e.apply(Edit::DeletePage { page_id: page })
                .unwrap_err()
                .code,
            "lastPage"
        );
        let p2 = e
            .apply(Edit::AddPage {
                profile_id: "demo".into(),
                name: "B".into(),
            })
            .unwrap()
            .created_id
            .unwrap();
        e.apply(Edit::MovePage {
            page_id: p2.clone(),
            index: 0,
        })
        .unwrap();
        assert_eq!(e.config().profiles[0].pages[0].id, p2);
    }

    #[test]
    fn redo_is_dropped_by_a_new_edit_and_history_is_bounded() {
        let mut e = editor();
        add_button(&mut e, 2, 3);
        e.undo();
        assert!(e.can_redo());
        add_button(&mut e, 2, 3);
        assert!(!e.can_redo());
        for i in 0..(HISTORY + 20) {
            e.apply(Edit::SetColor {
                button_id: "copy".into(),
                color: if i % 2 == 0 {
                    Category::Red
                } else {
                    Category::Blue
                },
            })
            .unwrap();
        }
        assert_eq!(e.undo.len(), HISTORY);
    }

    /// The JSON the frontend sends (generated TypeScript types) decodes.
    #[test]
    fn frontend_edits_decode() {
        let cases = [
            r#"{"type":"setLabel","params":{"buttonId":"copy","label":"Copier"}}"#,
            r#"{"type":"setSubtitle","params":{"buttonId":"copy"}}"#,
            r#"{"type":"setIcon","params":{"buttonId":"copy","icon":{"name":"Mic","paths":["M12 19v3"]}}}"#,
            r#"{"type":"setColor","params":{"buttonId":"copy","color":"red"}}"#,
            r#"{"type":"setAction","params":{"buttonId":"copy","action":{"type":"hotkey","params":{"keys":["ControlLeft","KeyC"]}}}}"#,
            r#"{"type":"moveButton","params":{"buttonId":"copy","pageId":"page-1","row":2,"col":3}}"#,
            r#"{"type":"addButton","params":{"pageId":"page-1","row":0,"col":1,"label":"X","color":"blue","action":{"type":"hotkey","params":{"keys":[]}}}}"#,
            r#"{"type":"setGrid","params":{"profileId":"demo","cols":6,"rows":4}}"#,
            r#"{"type":"addProfile","params":{"name":"Gaming"}}"#,
            r#"{"type":"setActiveProfile","params":{"profileId":"demo"}}"#,
            r#"{"type":"movePage","params":{"pageId":"page-1","index":0}}"#,
        ];
        let mut e = editor();
        for json in cases {
            let edit: Edit =
                serde_json::from_str(json).unwrap_or_else(|err| panic!("{json}: {err}"));
            e.apply(edit)
                .unwrap_or_else(|err| panic!("{json}: {err:?}"));
        }
        assert_eq!(button(&e, "copy").color, Category::Red);
        assert_eq!(button(&e, "copy").subtitle, None);
    }

    fn folder_button(e: &Editor, folder: &str) -> ButtonConfig {
        e.config().profiles[0]
            .pages
            .iter()
            .flat_map(|p| &p.buttons)
            .find(|b| {
                matches!(&b.action, Action::Navigate(NavigateAction { id: Some(id), .. }) if id == folder)
            })
            .cloned()
            .unwrap()
    }

    fn add_folder(e: &mut Editor, name: &str) -> String {
        let page = page_id(e);
        e.apply(Edit::AddFolder {
            page_id: page,
            row: 2,
            col: 3,
            name: name.into(),
            icon: None,
        })
        .unwrap()
        .created_id
        .unwrap()
    }

    #[test]
    fn a_folder_comes_with_the_button_that_opens_it() {
        let mut e = editor();
        let folder = add_folder(&mut e, "Streaming");
        let profile = &e.config().profiles[0];
        assert_eq!(profile.folders.len(), 1);
        assert_eq!(profile.folders[0].name, "Streaming");
        let button = folder_button(&e, &folder);
        assert_eq!(
            (button.row, button.col, button.label.as_str()),
            (2, 3, "Streaming")
        );
        // One undo entry removes both.
        e.undo();
        assert!(e.config().profiles[0].folders.is_empty());
        assert!(
            e.config().profiles[0].pages[0]
                .buttons
                .iter()
                .all(|b| (b.row, b.col) != (2, 3))
        );
    }

    #[test]
    fn a_folder_needs_a_free_cell() {
        let mut e = editor();
        let page = page_id(&e);
        let err = e
            .apply(Edit::AddFolder {
                page_id: page,
                row: 0,
                col: 0,
                name: "X".into(),
                icon: None,
            })
            .unwrap_err();
        assert_eq!(err.code, "cellTaken");
        assert!(e.config().profiles[0].folders.is_empty());
    }

    #[test]
    fn folders_hold_buttons_like_pages() {
        let mut e = editor();
        let folder = add_folder(&mut e, "Streaming");
        let added = e
            .apply(Edit::AddButton {
                page_id: folder.clone(),
                row: 0,
                col: 0,
                label: "Scène".into(),
                subtitle: None,
                icon: None,
                color: Category::Teal,
                action: Action::Hotkey(Hotkey::new([])),
            })
            .unwrap()
            .created_id
            .unwrap();
        // Moved out to a page, then back in.
        let page = page_id(&e);
        e.apply(Edit::MoveButton {
            button_id: added.clone(),
            page_id: page,
            row: 2,
            col: 4,
        })
        .unwrap();
        // "lock" was in that cell: it took the moved button's place.
        assert!(
            e.config().profiles[0].folders[0]
                .buttons
                .iter()
                .any(|b| b.id == "lock")
        );
        e.apply(Edit::MoveButton {
            button_id: added.clone(),
            page_id: folder.clone(),
            row: 1,
            col: 1,
        })
        .unwrap();
        let inside = &e.config().profiles[0].folders[0].buttons;
        assert_eq!(
            inside.len(),
            2,
            "the swapped button followed it: {inside:?}"
        );
        e.apply(Edit::RenamePage {
            page_id: folder.clone(),
            name: "Live".into(),
        })
        .unwrap();
        assert_eq!(e.config().profiles[0].folders[0].name, "Live");
        e.apply(Edit::SetLabel {
            button_id: added,
            label: "Pause".into(),
        })
        .unwrap();
    }

    #[test]
    fn deleting_a_folder_keeps_the_buttons_that_opened_it() {
        let mut e = editor();
        let folder = add_folder(&mut e, "Streaming");
        e.apply(Edit::DeletePage {
            page_id: folder.clone(),
        })
        .unwrap();
        assert!(e.config().profiles[0].folders.is_empty());
        // Dangling, flagged by the editor, ignored by the tablet.
        folder_button(&e, &folder);
        assert!(e.config().validate().is_ok());
    }

    #[test]
    fn a_duplicated_profile_navigates_within_itself() {
        let mut e = editor();
        let folder = add_folder(&mut e, "Streaming");
        let copy = e
            .apply(Edit::DuplicateProfile {
                profile_id: "demo".into(),
                name: "Copie".into(),
            })
            .unwrap()
            .created_id
            .unwrap();
        let copied = e.config().profiles.iter().find(|p| p.id == copy).unwrap();
        let new_folder = &copied.folders[0].id;
        assert_ne!(new_folder, &folder);
        let opens_copy = copied.pages.iter().flat_map(|p| &p.buttons).any(|b| {
            matches!(&b.action, Action::Navigate(NavigateAction { id: Some(id), .. }) if id == new_folder)
        });
        assert!(opens_copy);
        assert!(e.config().validate().is_ok());
    }

    #[test]
    fn actions_being_set_up_are_kept_but_bounds_are_enforced() {
        use padboard_actions::{OpenAction, VolumeAction, VolumeCommand};
        let mut e = editor();
        e.apply(Edit::SetAction {
            button_id: "copy".into(),
            action: Action::Open(OpenAction {
                target: String::new(),
                activate: false,
            }),
            replace_subtitle: None,
        })
        .unwrap();
        let err = e
            .apply(Edit::SetAction {
                button_id: "copy".into(),
                action: Action::Volume(VolumeAction {
                    command: VolumeCommand::Set,
                    value: Some(200),
                }),
                replace_subtitle: None,
            })
            .unwrap_err();
        assert_eq!(err.code, "invalidAction");
    }

    fn copy_button(e: &Editor) -> &ButtonConfig {
        e.config().profiles[0].pages[0]
            .buttons
            .iter()
            .find(|b| b.id == "copy")
            .unwrap()
    }

    #[test]
    fn second_actions_are_set_removed_and_undone() {
        use padboard_actions::{Hotkey, Key};
        let mut e = editor();
        let lock = Action::Lock;
        e.apply(Edit::SetGestureAction {
            button_id: "copy".into(),
            gesture: SecondaryGesture::LongPress,
            action: Some(lock.clone()),
        })
        .unwrap();
        e.apply(Edit::SetGestureAction {
            button_id: "copy".into(),
            gesture: SecondaryGesture::DoubleTap,
            action: Some(Action::Hotkey(Hotkey::new([Key::KeyD]))),
        })
        .unwrap();
        assert_eq!(copy_button(&e).long_press, Some(lock));
        assert!(copy_button(&e).double_tap.is_some());
        assert_eq!(e.config().active_layout().long_presses.len(), 1);

        // Hold mode and second actions exclude each other.
        let held = Action::Hotkey(Hotkey {
            keys: vec![Key::KeyW],
            hold: true,
        });
        let err = e
            .apply(Edit::SetAction {
                button_id: "copy".into(),
                action: held.clone(),
                replace_subtitle: None,
            })
            .unwrap_err();
        assert_eq!(err.code, "invalidAction");
        // Never the second screen, never a hold, as a second action.
        for second in [Action::SecondScreen, held.clone()] {
            let err = e
                .apply(Edit::SetGestureAction {
                    button_id: "copy".into(),
                    gesture: SecondaryGesture::LongPress,
                    action: Some(second),
                })
                .unwrap_err();
            assert_eq!(err.code, "invalidAction");
        }

        e.apply(Edit::SetGestureAction {
            button_id: "copy".into(),
            gesture: SecondaryGesture::LongPress,
            action: None,
        })
        .unwrap();
        assert_eq!(copy_button(&e).long_press, None);
        assert!(e.undo());
        assert!(copy_button(&e).long_press.is_some());
        // Removed both: the hold is allowed.
        for gesture in [SecondaryGesture::LongPress, SecondaryGesture::DoubleTap] {
            e.apply(Edit::SetGestureAction {
                button_id: "copy".into(),
                gesture,
                action: None,
            })
            .unwrap();
        }
        e.apply(Edit::SetAction {
            button_id: "copy".into(),
            action: held,
            replace_subtitle: None,
        })
        .unwrap();
        // Absent fields are not written.
        let json = serde_json::to_value(copy_button(&e)).unwrap();
        assert!(json.get("longPress").is_none() && json.get("doubleTap").is_none());
        assert_eq!(json["action"]["params"]["hold"], true);
    }

    #[test]
    fn an_action_change_can_bring_its_subtitle() {
        use padboard_actions::{MediaAction, MediaCommand};
        let mut e = editor();
        e.apply(Edit::SetAction {
            button_id: "copy".into(),
            action: Action::Media(MediaAction {
                command: MediaCommand::Next,
            }),
            replace_subtitle: Some(String::new()),
        })
        .unwrap();
        let copy = button_mut(&mut e.config().clone(), "copy").unwrap().clone();
        assert_eq!(copy.subtitle, None);
        // One undo entry brings both back.
        e.undo();
        let copy = button_mut(&mut e.config().clone(), "copy").unwrap().clone();
        assert_eq!(copy.subtitle.as_deref(), Some("Ctrl + C"));
        assert!(matches!(copy.action, Action::Hotkey(_)));
    }
}
