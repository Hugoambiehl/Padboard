//! Attaching and detaching VDD's monitor: the decisions, pure and tested
//! everywhere. `vdd/windows/ccd.rs` reads Windows' display configuration
//! (`QueryDisplayConfig`) into [`PathView`]s, asks these functions what
//! to change, and applies it with `SetDisplayConfig` (no administrator
//! rights: Windows test plan section 25).
//!
//! Decided after step 0 (`docs/design/second-screen.md` section 7):
//! - VDD is found by its target's name or device path only, never by a
//!   GDI name (`DISPLAYn` moves) nor an adapter LUID (new at every boot);
//!   another virtual display (Parsec) is never touched;
//! - the 1728×1080 source mode is always Padboard's;
//! - placed against the other monitors, right by default, top-aligned
//!   with the main one;
//! - a physical monitor's resolution, position or refresh rate never
//!   changes: checked after each change ([`physical_changes`]).

use serde::{Deserialize, Serialize};

use super::settings::{HEIGHT, WIDTH};

/// VDD's monitor name (`monitorFriendlyDeviceName`).
pub const NAME: &str = "VDD by MTT";
/// In its device path: `\\?\DISPLAY#MTT1337#…`.
pub const DEVICE_PATH_PART: &str = "#MTT1337#";

/// Is this target VDD's monitor?
#[must_use]
pub fn is_vdd(name: &str, device_path: &str) -> bool {
    name == NAME || device_path.to_ascii_uppercase().contains(DEVICE_PATH_PART)
}

/// Is this a hardware ID of VDD's monitor (`MONITOR\MTT1337`, the
/// monitor device Windows keeps, greyed out, once VDD's device is gone)?
#[must_use]
pub fn is_vdd_monitor_id(id: &str) -> bool {
    id.eq_ignore_ascii_case(r"MONITOR\MTT1337")
}

/// Where the virtual monitor goes, next to the PC's monitors.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Side {
    Left,
    /// Decided by Hugo (2026-11-30).
    #[default]
    Right,
}

/// A rectangle of the virtual desktop (a source mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Rect {
    fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }
}

/// A display path, as much of it as the decisions need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathView {
    /// The target's device path: stable across boots, the key.
    pub device_path: String,
    pub name: String,
    pub active: bool,
    /// The target can be shown (`targetAvailable`).
    pub available: bool,
    /// The source: its adapter (as read now) and its id on that adapter.
    pub source: (u32, i32, u32),
    /// Its source mode, when active.
    pub rect: Option<Rect>,
    /// The target's refresh rate (numerator, denominator), when active.
    pub refresh: Option<(u32, u32)>,
}

impl PathView {
    fn vdd(&self) -> bool {
        is_vdd(&self.name, &self.device_path)
    }
}

/// Why VDD's monitor cannot be attached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AttachError {
    /// No VDD monitor at all: not installed, or its device removed.
    NotFound,
    /// Every source of its adapter is taken, or Windows says its
    /// monitor cannot be shown.
    NoSource,
}

/// What to do to attach it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attach {
    /// Already attached (left so by a crash, or Win+P): used as it is if
    /// its size is right, otherwise its mode is set again.
    Already { active_index: usize, rect: Rect },
    /// Activate `all[all_index]` with that source mode.
    Activate { all_index: usize, rect: Rect },
}

/// Where the virtual monitor goes among the `others` (the active
/// monitors but VDD's): against them on `side`, top-aligned with the main
/// one (the monitor at 0,0).
#[must_use]
pub fn place(others: &[Rect], side: Side) -> Rect {
    let top = others
        .iter()
        .find(|r| r.x == 0 && r.y == 0)
        .or_else(|| others.first())
        .map_or(0, |r| r.y);
    let x = match side {
        Side::Right => others.iter().map(|r| r.right()).max().unwrap_or(0),
        Side::Left => others.iter().map(|r| i64::from(r.x)).min().unwrap_or(0) - i64::from(WIDTH),
    };
    Rect {
        x: i32::try_from(x).unwrap_or(0),
        y: top,
        width: WIDTH,
        height: HEIGHT,
    }
}

/// What attaching needs, from every path (`QDC_ALL_PATHS`) and the
/// active ones (`QDC_ONLY_ACTIVE_PATHS`).
///
/// # Errors
/// See [`AttachError`].
pub fn plan_attach(
    all: &[PathView],
    active: &[PathView],
    side: Side,
) -> Result<Attach, AttachError> {
    let others: Vec<Rect> = active
        .iter()
        .filter(|p| !p.vdd())
        .filter_map(|p| p.rect)
        .collect();
    let rect = place(&others, side);
    if let Some(active_index) = active.iter().position(PathView::vdd) {
        return Ok(Attach::Already { active_index, rect });
    }
    let mut candidates = all.iter().enumerate().filter(|(_, p)| p.vdd()).peekable();
    if candidates.peek().is_none() {
        return Err(AttachError::NotFound);
    }
    let taken = |source: (u32, i32, u32)| active.iter().any(|p| p.source == source);
    candidates
        .find(|(_, p)| p.available && !taken(p.source))
        .map(|(all_index, _)| Attach::Activate { all_index, rect })
        .ok_or(AttachError::NoSource)
}

/// The active paths that are VDD's (to detach).
#[must_use]
pub fn attached(active: &[PathView]) -> Vec<usize> {
    active
        .iter()
        .enumerate()
        .filter(|(_, p)| p.vdd())
        .map(|(i, _)| i)
        .collect()
}

/// What VDD's monitor shows now, read again at every capture attempt:
/// its GDI name moves (Windows test plan 28.4: after Win+P « Dupliquer »
/// then « Étendre », `\\.\DISPLAY2` was VDD's, then the LG's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VddShows {
    /// Not on the desktop (detached, Win+P « Écran du PC uniquement »).
    Nothing,
    /// A copy of a physical monitor (« Dupliquer »): never captured, the
    /// tablet is told the screen is gone.
    Copy,
    /// Its own part of the desktop: `active[index]`.
    Own(usize),
}

/// What VDD's monitor shows, from the active paths: a copy when it shares
/// its source or its place on the desktop with another monitor (extended
/// monitors never overlap).
#[must_use]
pub fn vdd_shows(active: &[PathView]) -> VddShows {
    let Some(index) = active.iter().position(|p| p.active && p.vdd()) else {
        return VddShows::Nothing;
    };
    let vdd = &active[index];
    let copy = active.iter().filter(|p| p.active && !p.vdd()).any(|p| {
        p.source == vdd.source
            || match (p.rect, vdd.rect) {
                (Some(a), Some(b)) => overlap(a, b),
                _ => false,
            }
    });
    if copy {
        VddShows::Copy
    } else {
        VddShows::Own(index)
    }
}

fn overlap(a: Rect, b: Rect) -> bool {
    i64::from(a.x) < b.right()
        && i64::from(b.x) < a.right()
        && i64::from(a.y) < i64::from(b.y) + i64::from(b.height)
        && i64::from(b.y) < i64::from(a.y) + i64::from(a.height)
}

/// The physical monitors on the desktop (every active target but VDD's),
/// for the rescue text: Windows offers « Déconnecter cet écran » only
/// with two or more beside VDD's (Windows test plan 28.4).
#[must_use]
pub fn physical_monitors(active: &[PathView]) -> u32 {
    let mut seen: Vec<&str> = Vec::new();
    for p in active.iter().filter(|p| p.active && !p.vdd()) {
        if !seen.contains(&p.device_path.as_str()) {
            seen.push(&p.device_path);
        }
    }
    u32::try_from(seen.len()).unwrap_or(u32::MAX)
}

/// Is there a VDD monitor at all (installed, by Padboard or not)?
#[must_use]
pub fn present(all: &[PathView]) -> bool {
    all.iter().any(PathView::vdd)
}

/// The physical monitors (every active one but VDD's) whose position,
/// size or refresh rate differs between `before` and `after`, or which
/// are gone: each described for the log. Empty = untouched.
#[must_use]
pub fn physical_changes(before: &[PathView], after: &[PathView]) -> Vec<String> {
    before
        .iter()
        .filter(|p| p.active && !p.vdd())
        .filter_map(|old| {
            let Some(new) = after
                .iter()
                .find(|p| p.active && p.device_path == old.device_path)
            else {
                return Some(format!(
                    "{} ({}) no longer active",
                    old.name, old.device_path
                ));
            };
            (old.rect != new.rect || !same_rate(old.refresh, new.refresh)).then(|| {
                format!(
                    "{} ({}): {:?} @ {:?} became {:?} @ {:?}",
                    old.name, old.device_path, old.rect, old.refresh, new.rect, new.refresh
                )
            })
        })
        .collect()
}

/// Two refresh rates (numerator, denominator) are the same rate, however
/// Windows wrote the fraction.
fn same_rate(a: Option<(u32, u32)>, b: Option<(u32, u32)>) -> bool {
    match (a, b) {
        (Some((an, ad)), Some((bn, bd))) => {
            u64::from(an) * u64::from(bd) == u64::from(bn) * u64::from(ad)
        }
        (a, b) => a == b,
    }
}

/// The active physical monitors, for the log: name, size, place, rate.
#[must_use]
pub fn describe(views: &[PathView]) -> Vec<String> {
    views
        .iter()
        .filter(|p| p.active && !p.vdd())
        .map(|p| {
            let rect = p.rect.map_or_else(
                || "no mode".to_owned(),
                |r| format!("{}x{} at ({},{})", r.width, r.height, r.x, r.y),
            );
            let hz = p.refresh.filter(|&(_, d)| d != 0).map_or_else(
                || "? Hz".to_owned(),
                |(n, d)| format!("{:.2} Hz", f64::from(n) / f64::from(d)),
            );
            format!("{} {rect} {hz}", p.name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LG: &str =
        r"\\?\DISPLAY#GSM5BB1#5&1a2b3c&0&UID4352#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
    const LG2: &str =
        r"\\?\DISPLAY#GSM5BB1#5&1a2b3c&0&UID4353#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
    const VDD: &str =
        r"\\?\DISPLAY#MTT1337#1&15ecd195&1&UID256#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";
    const PARSEC: &str =
        r"\\?\DISPLAY#PSCCDD0#1&2b3c&0&UID0#{e6f07b5f-ee97-4a90-b076-33f57bf4eaa7}";

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    fn path(
        device_path: &str,
        name: &str,
        source: (u32, i32, u32),
        rect: Option<Rect>,
    ) -> PathView {
        PathView {
            device_path: device_path.into(),
            name: name.into(),
            active: rect.is_some(),
            available: true,
            source,
            rect,
            refresh: rect.map(|_| (60_000, 1_000)),
        }
    }

    /// The tester's PC in step 0: the LG main at (0,0), VDD (its own
    /// adapter, two sources) and Parsec (16 targets, none active).
    fn step0() -> (Vec<PathView>, Vec<PathView>) {
        let lg = path(
            LG,
            "LG ULTRAGEAR",
            (0x8650, 0, 0),
            Some(rect(0, 0, 1920, 1080)),
        );
        let mut all = vec![lg.clone()];
        all.push(path(LG2, "LG ULTRAGEAR", (0x8650, 0, 1), None));
        all.push(path(VDD, "VDD by MTT", (0x27661, 0, 0), None));
        all.push(path(VDD, "VDD by MTT", (0x27661, 0, 1), None));
        for id in 0..16 {
            all.push(path(
                PARSEC,
                "Parsec Virtual Display",
                (0x9000, 0, id),
                None,
            ));
        }
        (all, vec![lg])
    }

    #[test]
    fn vdd_in_a_copy_is_never_its_own_screen() {
        let lg = path(
            LG,
            "LG ULTRAGEAR",
            (0x8650, 0, 0),
            Some(rect(0, 0, 1920, 1080)),
        );
        assert_eq!(vdd_shows(std::slice::from_ref(&lg)), VddShows::Nothing);
        // Extended, right of the LG.
        let vdd = path(
            VDD,
            "VDD by MTT",
            (0x27661, 0, 0),
            Some(rect(1920, 0, 1728, 1080)),
        );
        assert_eq!(vdd_shows(&[lg.clone(), vdd.clone()]), VddShows::Own(1));
        // Left of it, touching but not overlapping.
        let left = path(VDD, "", (0x27661, 0, 0), Some(rect(-1728, 0, 1728, 1080)));
        assert_eq!(vdd_shows(&[left, lg.clone()]), VddShows::Own(0));
        // « Dupliquer » (28.4): both at (0,0), 1728×1080, VDD on the LG's
        // source or on its own.
        let lg_copy = path(
            LG,
            "LG ULTRAGEAR",
            (0x8650, 0, 0),
            Some(rect(0, 0, 1728, 1080)),
        );
        let same_source = path(
            VDD,
            "VDD by MTT",
            (0x8650, 0, 0),
            Some(rect(0, 0, 1728, 1080)),
        );
        assert_eq!(vdd_shows(&[lg_copy.clone(), same_source]), VddShows::Copy);
        let own_source = path(
            VDD,
            "VDD by MTT",
            (0x27661, 0, 0),
            Some(rect(0, 0, 1728, 1080)),
        );
        assert_eq!(vdd_shows(&[own_source, lg_copy]), VddShows::Copy);
        // Parsec beside it changes nothing.
        let parsec = path(
            PARSEC,
            "Parsec Virtual Display",
            (0x9000, 0, 0),
            Some(rect(3648, 0, 1920, 1080)),
        );
        assert_eq!(vdd_shows(&[lg, vdd, parsec]), VddShows::Own(1));
    }

    #[test]
    fn counts_the_physical_monitors_only() {
        let lg = path(
            LG,
            "LG ULTRAGEAR",
            (0x8650, 0, 0),
            Some(rect(0, 0, 1920, 1080)),
        );
        let lg2 = path(
            LG2,
            "LG ULTRAGEAR",
            (0x8650, 0, 1),
            Some(rect(1920, 0, 1920, 1080)),
        );
        let vdd = path(
            VDD,
            "VDD by MTT",
            (0x27661, 0, 0),
            Some(rect(3840, 0, 1728, 1080)),
        );
        let off = path(LG2, "LG ULTRAGEAR", (0x8650, 0, 1), None);
        assert_eq!(physical_monitors(&[]), 0);
        assert_eq!(physical_monitors(&[lg.clone(), vdd.clone()]), 1);
        assert_eq!(physical_monitors(&[lg.clone(), off]), 1);
        assert_eq!(physical_monitors(&[lg.clone(), lg2, vdd]), 2);
        // A clone lists the same monitor once.
        assert_eq!(physical_monitors(&[lg.clone(), lg]), 1);
    }

    #[test]
    fn vdd_is_known_by_its_name_or_its_device_path_only() {
        assert!(is_vdd("VDD by MTT", ""));
        assert!(is_vdd("", VDD));
        assert!(is_vdd("", &VDD.to_lowercase()));
        assert!(!is_vdd("Parsec Virtual Display", PARSEC));
        assert!(!is_vdd("LG ULTRAGEAR", LG));
        assert!(!is_vdd("VDD", r"\\?\DISPLAY#MTT1338#"));
        assert!(is_vdd_monitor_id(r"MONITOR\MTT1337"));
        assert!(is_vdd_monitor_id(r"monitor\mtt1337"));
        assert!(!is_vdd_monitor_id(r"MONITOR\GSM5BB1"));
        assert!(!is_vdd_monitor_id(r"MONITOR\MTT13370"));
    }

    #[test]
    fn attaches_right_of_the_monitors_top_aligned() {
        let (all, active) = step0();
        assert_eq!(
            plan_attach(&all, &active, Side::Right),
            Ok(Attach::Activate {
                all_index: 2,
                rect: rect(1920, 0, 1728, 1080)
            })
        );
        assert_eq!(
            plan_attach(&all, &active, Side::Left),
            Ok(Attach::Activate {
                all_index: 2,
                rect: rect(-1728, 0, 1728, 1080)
            })
        );
        assert_eq!(Side::default(), Side::Right);
    }

    #[test]
    fn placement_follows_every_monitor_and_the_main_ones_top() {
        // Two monitors, the second left of the main one and lower.
        let others = [rect(0, 0, 2560, 1440), rect(-1920, 360, 1920, 1080)];
        assert_eq!(place(&others, Side::Right), rect(2560, 0, 1728, 1080));
        assert_eq!(place(&others, Side::Left), rect(-3648, 0, 1728, 1080));
        // The main one is not at the top of the desktop.
        let others = [rect(1920, -200, 1920, 1080), rect(0, 0, 1920, 1080)];
        assert_eq!(place(&others, Side::Right), rect(3840, 0, 1728, 1080));
        // No monitor known: at the origin.
        assert_eq!(place(&[], Side::Right), rect(0, 0, 1728, 1080));
    }

    #[test]
    fn a_source_already_taken_is_skipped() {
        let (all, mut active) = step0();
        // Something else uses VDD's adapter's first source.
        active.push(path(
            "other",
            "Other",
            (0x27661, 0, 0),
            Some(rect(1920, 0, 800, 600)),
        ));
        assert_eq!(
            plan_attach(&all, &active, Side::Right),
            Ok(Attach::Activate {
                all_index: 3,
                rect: rect(2720, 0, 1728, 1080)
            })
        );
        let mut unavailable = all.clone();
        unavailable[3].available = false;
        assert_eq!(
            plan_attach(&unavailable, &active, Side::Right),
            Err(AttachError::NoSource)
        );
        active.push(path(
            "other2",
            "Other",
            (0x27661, 0, 1),
            Some(rect(2720, 0, 800, 600)),
        ));
        assert_eq!(
            plan_attach(&all, &active, Side::Right),
            Err(AttachError::NoSource)
        );
    }

    #[test]
    fn already_attached_is_reported_with_its_place_without_itself() {
        let (all, mut active) = step0();
        // Win+P "Étendre": Windows' own 800×600.
        active.push(path(
            VDD,
            "VDD by MTT",
            (0x27661, 0, 0),
            Some(rect(1920, 0, 800, 600)),
        ));
        assert_eq!(
            plan_attach(&all, &active, Side::Right),
            Ok(Attach::Already {
                active_index: 1,
                rect: rect(1920, 0, 1728, 1080)
            })
        );
        assert_eq!(attached(&active), [1]);
    }

    #[test]
    fn without_vdd_nothing_is_attached_and_parsec_never() {
        let (all, active) = step0();
        let without: Vec<PathView> = all
            .into_iter()
            .filter(|p| !p.device_path.contains("MTT"))
            .collect();
        assert_eq!(
            plan_attach(&without, &active, Side::Right),
            Err(AttachError::NotFound)
        );
        assert!(!present(&without));
        assert!(attached(&active).is_empty());
    }

    #[test]
    fn a_physical_monitor_that_moved_is_reported() {
        let (_, before) = step0();
        let mut after = before.clone();
        after.push(path(
            VDD,
            "VDD by MTT",
            (0x27661, 0, 0),
            Some(rect(1920, 0, 1728, 1080)),
        ));
        assert!(physical_changes(&before, &after).is_empty());

        // The LG dropped from 179 Hz to 60 Hz.
        let mut before_high = before.clone();
        before_high[0].refresh = Some((179_000, 1_000));
        let changes = physical_changes(&before_high, &after);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].contains("LG ULTRAGEAR"), "{changes:?}");

        // Moved.
        let mut moved = after.clone();
        moved[0].rect = Some(rect(-1920, 0, 1920, 1080));
        assert_eq!(physical_changes(&before, &moved).len(), 1);
        // Gone.
        assert_eq!(physical_changes(&before, &after[1..]).len(), 1);
        // VDD's own changes are not physical ones.
        assert!(physical_changes(&after, &before).is_empty());
        // The same rate written as another fraction is no change.
        let mut same = before.clone();
        same[0].refresh = Some((60_000_000, 1_000_000));
        assert!(physical_changes(&before, &same).is_empty());
    }

    /// Windows test plan 26.1: installing the driver, Windows attached
    /// VDD between the two LGs (the second one moved) and dropped the
    /// main LG from 179.96 to 143.98 Hz; Padboard's detach put the second
    /// one back but not the rate. Both are seen against the layout read
    /// before the device was created, and only physical monitors count.
    #[test]
    fn the_install_layout_change_of_section_26_is_seen() {
        let mut main = path(
            LG,
            "LG ULTRAGEAR",
            (0x8650, 0, 0),
            Some(rect(0, 0, 1920, 1080)),
        );
        main.refresh = Some((179_960, 1_000));
        let mut second = path(
            LG2,
            "LG ULTRAGEAR",
            (0x8650, 0, 1),
            Some(rect(1920, 0, 1920, 1080)),
        );
        second.refresh = Some((143_980, 1_000));
        let before = vec![main.clone(), second.clone()];
        assert_eq!(
            describe(&before),
            [
                "LG ULTRAGEAR 1920x1080 at (0,0) 179.96 Hz",
                "LG ULTRAGEAR 1920x1080 at (1920,0) 143.98 Hz"
            ]
        );

        // Windows' attach at install: VDD between them, the rate dropped.
        let mut slow = main.clone();
        slow.refresh = Some((143_980, 1_000));
        let mut moved = second.clone();
        moved.rect = Some(rect(5376, 0, 1920, 1080));
        let vdd = path(
            VDD,
            "VDD by MTT",
            (0x27661, 0, 0),
            Some(rect(1920, 0, 3456, 2160)),
        );
        let attached = vec![slow.clone(), moved, vdd];
        assert_eq!(physical_changes(&before, &attached).len(), 2);

        // After the detach: only the rate is left to put back.
        let detached = vec![slow, second];
        let changes = physical_changes(&before, &detached);
        assert_eq!(changes.len(), 1);
        assert!(changes[0].contains("179960"), "{changes:?}");
        // Put back: nothing left.
        assert!(physical_changes(&before, &before).is_empty());
    }
}
