//! Windows' display configuration (CCD): reads it, attaches and detaches
//! VDD's monitor as the step 0 probe did (`scripts/windows/vdd-ccd-probe.ps1`,
//! Windows test plan 25.1), without administrator rights. The decisions
//! are in [`crate::vdd::display`].

use std::time::Instant;

use windows::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
    DISPLAYCONFIG_MODE_INFO_TYPE_TARGET, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_PIXELFORMAT_32BPP,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo,
    GetDisplayConfigBufferSizes, QDC_ALL_PATHS, QDC_ONLY_ACTIVE_PATHS, QUERY_DISPLAY_CONFIG_FLAGS,
    QueryDisplayConfig, SDC_ALLOW_CHANGES, SDC_APPLY, SDC_SAVE_TO_DATABASE,
    SDC_USE_SUPPLIED_DISPLAY_CONFIG, SDC_VALIDATE, SET_DISPLAY_CONFIG_FLAGS, SetDisplayConfig,
};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, LUID, POINTL};

use crate::vdd::display::{self, Attach, AttachError, PathView, Rect, Side};
use crate::vdd::settings::{HEIGHT, WIDTH};

const PATH_ACTIVE: u32 = 1;
const IDX_INVALID: u32 = 0xFFFF_FFFF;

/// A display configuration as Windows gives it, and the views of its
/// paths (same order).
#[derive(Clone)]
pub struct Config {
    paths: Vec<DISPLAYCONFIG_PATH_INFO>,
    modes: Vec<DISPLAYCONFIG_MODE_INFO>,
    pub views: Vec<PathView>,
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Config")
            .field("views", &self.views)
            .finish_non_exhaustive()
    }
}

/// Every path (`all`) or the active ones.
///
/// # Errors
/// Windows' error code, for the log.
pub fn query(all: bool) -> Result<Config, String> {
    let flags = if all {
        QDC_ALL_PATHS
    } else {
        QDC_ONLY_ACTIVE_PATHS
    };
    let (paths, modes) = query_raw(flags)?;
    let views = paths.iter().map(|p| view(p, &modes)).collect();
    Ok(Config {
        paths,
        modes,
        views,
    })
}

fn query_raw(
    flags: QUERY_DISPLAY_CONFIG_FLAGS,
) -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>), String> {
    // The configuration may change between the two calls: asked again.
    for _ in 0..5 {
        let (mut np, mut nm) = (0u32, 0u32);
        // SAFETY: two valid out pointers.
        let r = unsafe { GetDisplayConfigBufferSizes(flags, &raw mut np, &raw mut nm) };
        if r != ERROR_SUCCESS {
            return Err(format!("GetDisplayConfigBufferSizes {}", r.0));
        }
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        // SAFETY: the arrays hold `np` and `nm` elements, as passed.
        let r = unsafe {
            QueryDisplayConfig(
                flags,
                &raw mut np,
                paths.as_mut_ptr(),
                &raw mut nm,
                modes.as_mut_ptr(),
                None,
            )
        };
        if r == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        if r != ERROR_SUCCESS {
            return Err(format!("QueryDisplayConfig {}", r.0));
        }
        paths.truncate(np as usize);
        modes.truncate(nm as usize);
        return Ok((paths, modes));
    }
    Err("QueryDisplayConfig: the configuration kept changing".into())
}

fn view(path: &DISPLAYCONFIG_PATH_INFO, modes: &[DISPLAYCONFIG_MODE_INFO]) -> PathView {
    let target = &path.targetInfo;
    let (name, device_path) = target_name(target.adapterId, target.id);
    let active = path.flags & PATH_ACTIVE != 0;
    // SAFETY: without QDC_VIRTUAL_MODE_AWARE the union holds modeInfoIdx.
    let source_idx = unsafe { path.sourceInfo.Anonymous.modeInfoIdx };
    let rect = modes
        .get(source_idx as usize)
        .filter(|m| active && m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE)
        .map(|m| {
            // SAFETY: a source mode, as its type says.
            let s = unsafe { m.Anonymous.sourceMode };
            Rect {
                x: s.position.x,
                y: s.position.y,
                width: s.width,
                height: s.height,
            }
        });
    // SAFETY: as above.
    let target_idx = unsafe { target.Anonymous.modeInfoIdx };
    let refresh = active.then(|| {
        modes
            .get(target_idx as usize)
            .filter(|m| m.infoType == DISPLAYCONFIG_MODE_INFO_TYPE_TARGET)
            .map_or(
                (target.refreshRate.Numerator, target.refreshRate.Denominator),
                |m| {
                    // SAFETY: a target mode, as its type says.
                    let v = unsafe { m.Anonymous.targetMode.targetVideoSignalInfo.vSyncFreq };
                    (v.Numerator, v.Denominator)
                },
            )
    });
    PathView {
        device_path,
        name,
        active,
        available: target.targetAvailable.as_bool(),
        source: (
            path.sourceInfo.adapterId.LowPart,
            path.sourceInfo.adapterId.HighPart,
            path.sourceInfo.id,
        ),
        rect,
        refresh,
    }
}

fn wide(buffer: &[u16]) -> String {
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

/// The monitor's name and device path.
fn target_name(adapter: LUID, id: u32) -> (String, String) {
    let mut info = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: adapter,
            id,
        },
        ..Default::default()
    };
    // SAFETY: the header describes the structure it heads.
    let r = unsafe { DisplayConfigGetDeviceInfo(&raw mut info.header) };
    if r != 0 {
        return (String::new(), String::new());
    }
    (
        wide(&info.monitorFriendlyDeviceName),
        wide(&info.monitorDevicePath),
    )
}

/// The GDI name of a source (`\\.\DISPLAY21`): what DXGI calls the
/// output. Read when needed, never kept (it moves).
fn source_gdi_name(adapter: LUID, id: u32) -> Option<String> {
    let mut info = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: adapter,
            id,
        },
        ..Default::default()
    };
    // SAFETY: as above.
    let r = unsafe { DisplayConfigGetDeviceInfo(&raw mut info.header) };
    (r == 0).then(|| wide(&info.viewGdiDeviceName))
}

/// VDD's monitor once attached: its GDI name and its place on the
/// virtual desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attached {
    pub gdi_name: String,
    pub rect: Rect,
}

/// Why an attach failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Plan(AttachError),
    /// Windows refused it, or reading the configuration failed.
    Windows(String),
    /// A physical monitor changed: put back, the attach undone.
    PhysicalChanged(Vec<String>),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Plan(e) => write!(f, "{e:?}"),
            Self::Windows(e) => f.write_str(e),
            Self::PhysicalChanged(c) => write!(f, "a physical monitor changed: {}", c.join("; ")),
        }
    }
}

/// Is VDD's monitor there at all (installed)?
#[must_use]
pub fn present() -> bool {
    query(true).is_ok_and(|c| display::present(&c.views))
}

/// Attaches VDD's monitor at 1728×1080 on `side`, saved to the database
/// (Win+P then sees it). Physical monitors are checked afterwards and put
/// back if anything moved.
///
/// # Errors
/// See [`Failure`].
pub fn attach(side: Side) -> Result<Attached, Failure> {
    let before = query(false).map_err(Failure::Windows)?;
    let all = query(true).map_err(Failure::Windows)?;
    let plan = display::plan_attach(&all.views, &before.views, side).map_err(Failure::Plan)?;
    let mut paths = before.paths.clone();
    let mut modes = before.modes.clone();
    let (path_index, rect) = match plan {
        Attach::Already { active_index, rect } => {
            tracing::info!(
                ?rect,
                "second screen: VDD's monitor already attached, its mode set again"
            );
            (active_index, rect)
        }
        Attach::Activate { all_index, rect } => {
            paths.push(all.paths[all_index]);
            (paths.len() - 1, rect)
        }
    };
    let path = &mut paths[path_index];
    path.flags |= PATH_ACTIVE;
    // The target's mode is Windows' to choose from ours (its own was
    // 800×600 @ 30 at install).
    path.targetInfo.Anonymous.modeInfoIdx = IDX_INVALID;
    let mut mode = DISPLAYCONFIG_MODE_INFO {
        infoType: DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE,
        id: path.sourceInfo.id,
        adapterId: path.sourceInfo.adapterId,
        ..Default::default()
    };
    mode.Anonymous.sourceMode.width = WIDTH;
    mode.Anonymous.sourceMode.height = HEIGHT;
    mode.Anonymous.sourceMode.pixelFormat = DISPLAYCONFIG_PIXELFORMAT_32BPP;
    mode.Anonymous.sourceMode.position = POINTL {
        x: rect.x,
        y: rect.y,
    };
    path.sourceInfo.Anonymous.modeInfoIdx = u32::try_from(modes.len()).unwrap_or(IDX_INVALID);
    let source = (path.sourceInfo.adapterId, path.sourceInfo.id);
    modes.push(mode);

    apply(&paths, &modes, "attach").map_err(Failure::Windows)?;
    let after = query(false).map_err(Failure::Windows)?;
    let changes = display::physical_changes(&before.views, &after.views);
    if !changes.is_empty() {
        tracing::warn!(
            ?changes,
            "second screen: a physical monitor changed with the attach, putting it back"
        );
        if let Err(e) = apply(&before.paths, &before.modes, "restore") {
            tracing::error!("second screen: putting the monitors back failed: {e}");
        }
        return Err(Failure::PhysicalChanged(changes));
    }
    let gdi_name = source_gdi_name(source.0, source.1)
        .ok_or_else(|| Failure::Windows("no GDI name for VDD's source".into()))?;
    Ok(Attached { gdi_name, rect })
}

/// Detaches VDD's monitor if attached, saved to the database. Returns
/// whether it was attached.
///
/// # Errors
/// Windows refused it, or reading the configuration failed.
pub fn detach() -> Result<bool, String> {
    let before = query(false)?;
    let indexes = display::attached(&before.views);
    if indexes.is_empty() {
        return Ok(false);
    }
    let mut paths = before.paths.clone();
    for i in indexes {
        paths[i].flags &= !PATH_ACTIVE;
    }
    apply(&paths, &before.modes, "detach")?;
    if let Ok(after) = query(false) {
        let changes = display::physical_changes(&before.views, &after.views);
        if !changes.is_empty() {
            // Not undone: VDD must go; said loudly for the test plan.
            tracing::warn!(
                ?changes,
                "second screen: a physical monitor changed with the detach"
            );
        }
    }
    Ok(true)
}

/// The active monitors now, for [`restore_physical`]; logged.
///
/// # Errors
/// Reading the configuration failed.
pub fn snapshot(what: &str) -> Result<Config, String> {
    let config = query(false)?;
    tracing::info!(
        what,
        monitors = ?display::describe(&config.views),
        "physical monitors before"
    );
    Ok(config)
}

/// Puts the physical monitors back as `before` had them (resolution,
/// place, refresh rate) if one changed since, VDD's monitor left
/// detached: installing the driver, Windows attaches its monitor itself
/// and may change a physical monitor's mode on the way (Windows test plan
/// 26.1: the main monitor dropped from 179.96 to 143.98 Hz). Returns the
/// changes found (empty: none), every step logged.
pub fn restore_physical(before: &Config, what: &str) -> Vec<String> {
    let after = match query(false) {
        Ok(after) => after,
        Err(e) => {
            tracing::error!(what, "cannot read the monitors to compare them: {e}");
            return Vec::new();
        }
    };
    let changes = display::physical_changes(&before.views, &after.views);
    if changes.is_empty() {
        tracing::info!(what, "physical monitors unchanged");
        return changes;
    }
    tracing::warn!(
        what,
        ?changes,
        "a physical monitor changed: putting it back"
    );
    let mut paths = before.paths.clone();
    for i in display::attached(&before.views) {
        paths[i].flags &= !PATH_ACTIVE;
    }
    if let Err(e) = apply(&paths, &before.modes, "restore") {
        tracing::error!(what, "putting the physical monitors back failed: {e}");
        return changes;
    }
    match query(false) {
        Ok(now) => {
            let left = display::physical_changes(&before.views, &now.views);
            if left.is_empty() {
                tracing::info!(
                    what,
                    monitors = ?display::describe(&now.views),
                    "physical monitors put back"
                );
            } else {
                tracing::error!(
                    what,
                    ?left,
                    "physical monitors still changed after putting them back"
                );
            }
        }
        Err(e) => tracing::warn!(what, "cannot read the monitors back: {e}"),
    }
    changes
}

/// How many physical monitors are on the desktop (see
/// [`display::physical_monitors`]); `None` when it cannot be read.
#[must_use]
pub fn physical_monitors() -> Option<u32> {
    query(false)
        .ok()
        .map(|c| display::physical_monitors(&c.views))
}

/// Where VDD's monitor is now, found by its device path, never by a GDI
/// name kept from before (it moves: Windows test plan 28.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VddNow {
    /// Not on the desktop, or the configuration could not be read.
    Off,
    /// A copy of a physical monitor (Win+P « Dupliquer »).
    Copy,
    /// Its own part of the desktop, under that GDI name (`\\.\DISPLAY21`).
    Extended(String),
}

/// What VDD's monitor shows now (see [`VddNow`]).
#[must_use]
pub fn vdd_now() -> VddNow {
    let active = match query(false) {
        Ok(active) => active,
        Err(e) => {
            tracing::debug!("second screen: cannot read the monitors: {e}");
            return VddNow::Off;
        }
    };
    match display::vdd_shows(&active.views) {
        display::VddShows::Nothing => VddNow::Off,
        display::VddShows::Copy => VddNow::Copy,
        display::VddShows::Own(index) => {
            let source = &active.paths[index].sourceInfo;
            source_gdi_name(source.adapterId, source.id).map_or(VddNow::Off, VddNow::Extended)
        }
    }
}

/// Validates then applies, saved to the database: first exactly as given,
/// then, if Windows refuses that, letting it adjust (`SDC_ALLOW_CHANGES`,
/// what the step 0 probe always used); the caller checks the physical
/// monitors afterwards either way.
fn apply(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    what: &str,
) -> Result<(), String> {
    let exact: SET_DISPLAY_CONFIG_FLAGS = SDC_USE_SUPPLIED_DISPLAY_CONFIG;
    let mut errors = Vec::new();
    for flags in [exact, exact | SDC_ALLOW_CHANGES] {
        // SAFETY: the arrays are valid for the call.
        let check = unsafe { SetDisplayConfig(Some(paths), Some(modes), flags | SDC_VALIDATE) };
        if check != 0 {
            errors.push(format!("validate {check} ({flags:?})"));
            continue;
        }
        let started = Instant::now();
        // SAFETY: as above.
        let r = unsafe {
            SetDisplayConfig(
                Some(paths),
                Some(modes),
                flags | SDC_APPLY | SDC_SAVE_TO_DATABASE,
            )
        };
        if r == 0 {
            tracing::info!(
                what,
                allow_changes = flags.contains(SDC_ALLOW_CHANGES),
                ms = started.elapsed().as_millis(),
                "second screen: display configuration applied"
            );
            return Ok(());
        }
        errors.push(format!("apply {r} ({flags:?})"));
    }
    Err(format!("SetDisplayConfig ({what}): {}", errors.join(", ")))
}
