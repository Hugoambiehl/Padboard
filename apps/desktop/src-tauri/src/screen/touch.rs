//! Touch as mouse (#20, step 3): the tablet's fingers on the picture
//! become mouse input on the PC (`docs/design/second-screen.md`, section
//! 6). The tablet only reports touches; the gestures are recognised here,
//! the same way for every PC:
//!
//! | Touch | Mouse |
//! |---|---|
//! | Tap | Left click |
//! | Hold still [`HOLD`] | Right click |
//! | Drag | Left button down, move, up |
//! | Two-finger drag | Scroll |
//!
//! The pointer follows a finger as soon as it is down (feedback on the
//! picture). Pure logic driven by the times it is given: unit-tested, and
//! the stream loop wakes it at [`Gestures::deadline`].

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use padboard_protocol::TouchAction;

/// Held still this long: a right click.
pub const HOLD: Duration = Duration::from_millis(500);

/// Moving farther than this (in pixels of the picture) makes a drag, not
/// a tap or a hold (Android's touch slop, 8 dp, on the SM-T580's picture).
const SLOP_PX: f64 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
}

/// Mouse input for the PC.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pointer {
    /// To this point of the picture, 0 (left, top) to 1 (right, bottom).
    MoveTo {
        x: f64,
        y: f64,
    },
    Press(Button),
    Release(Button),
    /// The fingers moved by this much (fractions of the picture's width
    /// and height); the content follows them (a move down scrolls up).
    Scroll {
        dx: f64,
        dy: f64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    /// One finger down, not decided yet.
    Pending {
        finger: u8,
        start: (f64, f64),
        at: Instant,
    },
    Dragging {
        finger: u8,
    },
    Scrolling {
        last: (f64, f64),
    },
    /// The gesture is over (right click, a finger of a scroll lifted…):
    /// nothing more until every finger is up.
    Done,
}

/// Recognises the gestures of one stream's touches.
#[derive(Debug)]
pub struct Gestures {
    /// The picture's size, for the slop.
    width: f64,
    height: f64,
    fingers: BTreeMap<u8, (f64, f64)>,
    state: State,
}

impl Gestures {
    #[must_use]
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: f64::from(width.max(1)),
            height: f64::from(height.max(1)),
            fingers: BTreeMap::new(),
            state: State::Idle,
        }
    }

    /// A touch (position as sent: 0 to 65535 on each axis).
    pub fn touch(
        &mut self,
        action: TouchAction,
        finger: u8,
        x: u16,
        y: u16,
        now: Instant,
    ) -> Vec<Pointer> {
        let point = (f64::from(x) / 65535.0, f64::from(y) / 65535.0);
        match action {
            TouchAction::Down => self.down(finger, point, now),
            TouchAction::Move => self.moved(finger, point),
            TouchAction::Up => self.lifted(finger, true),
            TouchAction::Cancel => self.lifted(finger, false),
        }
    }

    /// When [`Gestures::tick`] must run next (a finger held, undecided).
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        match self.state {
            State::Pending { at, .. } => Some(at + HOLD),
            _ => None,
        }
    }

    /// Time passed: a finger held still long enough is a right click.
    pub fn tick(&mut self, now: Instant) -> Vec<Pointer> {
        match self.state {
            State::Pending { at, .. } if now >= at + HOLD => {
                self.state = State::Done;
                vec![
                    Pointer::Press(Button::Right),
                    Pointer::Release(Button::Right),
                ]
            }
            _ => Vec::new(),
        }
    }

    /// The stream ends: a button still held is released.
    pub fn release_all(&mut self) -> Vec<Pointer> {
        let held = matches!(self.state, State::Dragging { .. });
        self.fingers.clear();
        self.state = State::Idle;
        if held {
            vec![Pointer::Release(Button::Left)]
        } else {
            Vec::new()
        }
    }

    fn down(&mut self, finger: u8, point: (f64, f64), now: Instant) -> Vec<Pointer> {
        self.fingers.insert(finger, point);
        match self.state {
            State::Idle => {
                self.state = State::Pending {
                    finger,
                    start: point,
                    at: now,
                };
                vec![move_to(point)]
            }
            // A second finger before the first one decided: scrolling.
            State::Pending { .. } | State::Scrolling { .. } => {
                self.state = State::Scrolling {
                    last: self.middle(),
                };
                Vec::new()
            }
            State::Dragging { .. } | State::Done => Vec::new(),
        }
    }

    fn moved(&mut self, finger: u8, point: (f64, f64)) -> Vec<Pointer> {
        if let Some(known) = self.fingers.get_mut(&finger) {
            *known = point;
        } else {
            // Its down never came (started in the kiosk corner): ignored.
            return Vec::new();
        }
        match self.state {
            State::Pending {
                finger: f, start, ..
            } if f == finger => {
                let (dx, dy) = (
                    (point.0 - start.0) * self.width,
                    (point.1 - start.1) * self.height,
                );
                if dx.hypot(dy) <= SLOP_PX {
                    return Vec::new();
                }
                self.state = State::Dragging { finger };
                // Pressed where the finger went down, then moved.
                vec![move_to(start), Pointer::Press(Button::Left), move_to(point)]
            }
            State::Dragging { finger: f } if f == finger => vec![move_to(point)],
            State::Scrolling { last } => {
                let middle = self.middle();
                self.state = State::Scrolling { last: middle };
                let (dx, dy) = (middle.0 - last.0, middle.1 - last.1);
                if dx == 0.0 && dy == 0.0 {
                    Vec::new()
                } else {
                    vec![Pointer::Scroll { dx, dy }]
                }
            }
            _ => Vec::new(),
        }
    }

    fn lifted(&mut self, finger: u8, up: bool) -> Vec<Pointer> {
        if self.fingers.remove(&finger).is_none() {
            return Vec::new();
        }
        let out = match self.state {
            State::Pending { finger: f, .. } if f == finger => {
                self.state = State::Done;
                if up {
                    vec![Pointer::Press(Button::Left), Pointer::Release(Button::Left)]
                } else {
                    Vec::new()
                }
            }
            State::Dragging { finger: f } if f == finger => {
                self.state = State::Done;
                vec![Pointer::Release(Button::Left)]
            }
            // One finger of a scroll lifted: the scroll is over.
            State::Scrolling { .. } => {
                self.state = State::Done;
                Vec::new()
            }
            _ => Vec::new(),
        };
        if self.fingers.is_empty() {
            self.state = State::Idle;
        }
        out
    }

    fn middle(&self) -> (f64, f64) {
        let n = self.fingers.len().max(1) as f64;
        let (sx, sy) = self
            .fingers
            .values()
            .fold((0.0, 0.0), |(sx, sy), (x, y)| (sx + x, sy + y));
        (sx / n, sy / n)
    }
}

fn move_to((x, y): (f64, f64)) -> Pointer {
    Pointer::MoveTo { x, y }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 1728;
    const H: u32 = 1080;

    /// A position in pixels of the picture, as the tablet sends it.
    fn at(px: f64, py: f64) -> (u16, u16) {
        (
            (px / f64::from(W) * 65535.0).round() as u16,
            (py / f64::from(H) * 65535.0).round() as u16,
        )
    }

    struct Fingers {
        g: Gestures,
        t0: Instant,
    }

    impl Fingers {
        fn new() -> Self {
            Self {
                g: Gestures::new(W, H),
                t0: Instant::now(),
            }
        }

        fn event(
            &mut self,
            action: TouchAction,
            finger: u8,
            px: f64,
            py: f64,
            ms: u64,
        ) -> Vec<Pointer> {
            let (x, y) = at(px, py);
            self.g
                .touch(action, finger, x, y, self.t0 + Duration::from_millis(ms))
        }

        fn tick(&mut self, ms: u64) -> Vec<Pointer> {
            self.g.tick(self.t0 + Duration::from_millis(ms))
        }
    }

    fn is_move(p: &Pointer) -> bool {
        matches!(p, Pointer::MoveTo { .. })
    }

    fn clicks(out: &[Pointer]) -> Vec<Pointer> {
        out.iter().filter(|p| !is_move(p)).copied().collect()
    }

    #[test]
    fn a_tap_is_a_left_click_where_the_finger_was() {
        let mut f = Fingers::new();
        let down = f.event(TouchAction::Down, 0, 864.0, 540.0, 0);
        let Pointer::MoveTo { x, y } = down[0] else {
            panic!("{down:?}")
        };
        assert!((x - 0.5).abs() < 1e-3 && (y - 0.5).abs() < 1e-3);
        // A little jitter is still a tap.
        assert!(f.event(TouchAction::Move, 0, 870.0, 545.0, 60).is_empty());
        assert_eq!(
            f.event(TouchAction::Up, 0, 870.0, 545.0, 120),
            [Pointer::Press(Button::Left), Pointer::Release(Button::Left)]
        );
        assert_eq!(f.g.deadline(), None);
    }

    #[test]
    fn holding_still_is_a_right_click_once() {
        let mut f = Fingers::new();
        f.event(TouchAction::Down, 0, 100.0, 100.0, 0);
        assert_eq!(f.g.deadline(), Some(f.t0 + HOLD));
        assert!(f.tick(499).is_empty());
        assert_eq!(
            f.tick(500),
            [
                Pointer::Press(Button::Right),
                Pointer::Release(Button::Right)
            ]
        );
        // Then nothing: no left click on lifting, no drag.
        assert!(f.event(TouchAction::Move, 0, 400.0, 400.0, 700).is_empty());
        assert!(f.event(TouchAction::Up, 0, 400.0, 400.0, 800).is_empty());
        // And the next tap works again.
        f.event(TouchAction::Down, 0, 10.0, 10.0, 900);
        assert_eq!(
            clicks(&f.event(TouchAction::Up, 0, 10.0, 10.0, 950)).len(),
            2
        );
    }

    #[test]
    fn a_drag_presses_where_it_started_and_releases_at_the_end() {
        let mut f = Fingers::new();
        f.event(TouchAction::Down, 0, 100.0, 100.0, 0);
        let start = f.event(TouchAction::Move, 0, 130.0, 100.0, 50);
        assert_eq!(start.len(), 3);
        assert!(is_move(&start[0]));
        assert_eq!(start[1], Pointer::Press(Button::Left));
        let Pointer::MoveTo { x, .. } = start[2] else {
            panic!()
        };
        assert!((x - 130.0 / f64::from(W)).abs() < 1e-3);
        // Past the hold time while dragging: no right click.
        assert_eq!(f.g.deadline(), None);
        assert!(f.tick(900).is_empty());
        assert!(is_move(
            &f.event(TouchAction::Move, 0, 300.0, 200.0, 900)[0]
        ));
        assert_eq!(
            f.event(TouchAction::Up, 0, 300.0, 200.0, 950),
            [Pointer::Release(Button::Left)]
        );
    }

    #[test]
    fn two_fingers_scroll_with_the_content_following_them() {
        let mut f = Fingers::new();
        f.event(TouchAction::Down, 0, 800.0, 500.0, 0);
        assert!(f.event(TouchAction::Down, 1, 900.0, 500.0, 30).is_empty());
        assert_eq!(f.g.deadline(), None, "no right click while scrolling");
        // Both fingers move down by 108 px (a tenth of the height).
        let mut out = f.event(TouchAction::Move, 0, 800.0, 608.0, 60);
        out.extend(f.event(TouchAction::Move, 1, 900.0, 608.0, 60));
        let total: f64 = out
            .iter()
            .map(|p| match p {
                Pointer::Scroll { dy, .. } => *dy,
                other => panic!("{other:?}"),
            })
            .sum();
        assert!((total - 0.1).abs() < 1e-3, "{total}");
        // No click when they lift.
        assert!(f.event(TouchAction::Up, 1, 900.0, 608.0, 90).is_empty());
        assert!(f.event(TouchAction::Up, 0, 800.0, 608.0, 95).is_empty());
    }

    #[test]
    fn a_cancelled_drag_releases_the_button_and_a_cancelled_tap_clicks_nothing() {
        let mut f = Fingers::new();
        f.event(TouchAction::Down, 0, 100.0, 100.0, 0);
        assert!(f.event(TouchAction::Cancel, 0, 100.0, 100.0, 50).is_empty());
        f.event(TouchAction::Down, 0, 100.0, 100.0, 100);
        f.event(TouchAction::Move, 0, 200.0, 100.0, 150);
        assert_eq!(
            f.event(TouchAction::Cancel, 0, 200.0, 100.0, 200),
            [Pointer::Release(Button::Left)]
        );
    }

    #[test]
    fn the_end_of_the_stream_releases_a_held_button() {
        let mut f = Fingers::new();
        f.event(TouchAction::Down, 0, 100.0, 100.0, 0);
        f.event(TouchAction::Move, 0, 200.0, 100.0, 50);
        assert_eq!(f.g.release_all(), [Pointer::Release(Button::Left)]);
        assert!(f.g.release_all().is_empty());
    }

    #[test]
    fn moves_of_an_unknown_finger_are_ignored() {
        // Its down started in the kiosk corner and was never sent.
        let mut f = Fingers::new();
        assert!(f.event(TouchAction::Move, 3, 100.0, 100.0, 0).is_empty());
        assert!(f.event(TouchAction::Up, 3, 100.0, 100.0, 10).is_empty());
    }
}
