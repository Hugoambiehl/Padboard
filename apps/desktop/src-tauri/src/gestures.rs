//! Long presses, double taps and held keys (#36), told apart on the PC.
//!
//! The tablet only sends `button:press` (on lift for a tap, after 120 ms
//! held still otherwise) and `button:release`. Each session runs a
//! [`Gestures`] machine on them, which says what to fire and when; held
//! hotkeys go through [`Holds`], shared by every session, which keeps a
//! count per key (two tablets holding Shift) and always lets go.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use padboard_actions::{ActionError, ActionExecutor, HeldInput};
use serde::Serialize;
use tokio::time::Instant;

/// A press held this long fires the long press action.
pub const LONG_PRESS: Duration = Duration::from_millis(500);
/// A second press this soon after a release fires the double tap action.
pub const DOUBLE_TAP: Duration = Duration::from_millis(300);
/// Held keys stay down at least this long (a tap on a held button), so
/// games polling the keyboard see them.
pub const HOLD_MIN: Duration = Duration::from_millis(20);

/// Which of a button's actions ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Gesture {
    /// The button's own action.
    Tap,
    LongPress,
    DoubleTap,
    /// Its own action, a hotkey held while the finger is down.
    Hold,
}

impl Gesture {
    /// Key for [`ServerContext::running`](crate::server::ServerContext):
    /// a button's long press may run beside its own multi action.
    #[must_use]
    pub fn running_key(self, button_id: &str) -> String {
        match self {
            Self::Tap | Self::Hold => button_id.to_owned(),
            Self::LongPress => format!("{button_id}#long"),
            Self::DoubleTap => format!("{button_id}#double"),
        }
    }
}

/// What a button does besides its own action, read from the layout when
/// it is pressed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Kinds {
    /// A hotkey held while the finger is down (never with the others).
    pub hold: bool,
    pub long_press: bool,
    pub double_tap: bool,
}

/// What a session must do now.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fire {
    /// Run the action of this gesture.
    Run(String, Gesture),
    /// Press the held hotkey's keys.
    HoldDown(String),
    /// Let them go.
    HoldUp(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Pressed; with a long press, it fires at `long_at`.
    Down {
        long_at: Option<Instant>,
        double_tap: bool,
    },
    /// Pressed, its action already fired (long press, double tap): the
    /// release ends it.
    Done,
    /// Held keys down.
    Holding,
    /// Released once: a second press before `until` is a double tap,
    /// otherwise the button's own action runs then.
    Waiting { until: Instant },
}

/// One session's buttons between press and release.
#[derive(Debug, Default)]
pub struct Gestures {
    buttons: HashMap<String, Phase>,
}

impl Gestures {
    /// `button:press`.
    pub fn press(&mut self, button: &str, kinds: Kinds, now: Instant) -> Vec<Fire> {
        match self.buttons.get(button) {
            Some(Phase::Waiting { until }) if now <= *until => {
                self.buttons.insert(button.to_owned(), Phase::Done);
                return vec![Fire::Run(button.to_owned(), Gesture::DoubleTap)];
            }
            // Already down: a press repeated, nothing new.
            Some(Phase::Down { .. } | Phase::Done | Phase::Holding) => return Vec::new(),
            Some(Phase::Waiting { .. }) | None => {}
        }
        // A single tap that timed out but was not ticked yet still runs.
        let mut fired = self.expired(button, now);
        if kinds.hold {
            self.buttons.insert(button.to_owned(), Phase::Holding);
            fired.push(Fire::HoldDown(button.to_owned()));
        } else if kinds.long_press || kinds.double_tap {
            let phase = Phase::Down {
                long_at: kinds.long_press.then(|| now + LONG_PRESS),
                double_tap: kinds.double_tap,
            };
            self.buttons.insert(button.to_owned(), phase);
        } else {
            fired.push(Fire::Run(button.to_owned(), Gesture::Tap));
        }
        fired
    }

    /// `button:release`.
    pub fn release(&mut self, button: &str, now: Instant) -> Vec<Fire> {
        match self.buttons.get(button).copied() {
            Some(Phase::Down {
                long_at,
                double_tap,
            }) => {
                if long_at.is_some_and(|at| now >= at) {
                    // Released after the deadline, before it was ticked.
                    self.buttons.remove(button);
                    return vec![Fire::Run(button.to_owned(), Gesture::LongPress)];
                }
                if double_tap {
                    let until = now + DOUBLE_TAP;
                    self.buttons
                        .insert(button.to_owned(), Phase::Waiting { until });
                    Vec::new()
                } else {
                    self.buttons.remove(button);
                    vec![Fire::Run(button.to_owned(), Gesture::Tap)]
                }
            }
            Some(Phase::Done) => {
                self.buttons.remove(button);
                Vec::new()
            }
            Some(Phase::Holding) => {
                self.buttons.remove(button);
                vec![Fire::HoldUp(button.to_owned())]
            }
            Some(Phase::Waiting { .. }) | None => Vec::new(),
        }
    }

    /// What the deadlines passed at `now` fire.
    pub fn tick(&mut self, now: Instant) -> Vec<Fire> {
        let mut fired = Vec::new();
        for (button, phase) in &mut self.buttons {
            match *phase {
                Phase::Down {
                    long_at: Some(at), ..
                } if now >= at => {
                    *phase = Phase::Done;
                    fired.push(Fire::Run(button.clone(), Gesture::LongPress));
                }
                Phase::Waiting { until } if now > until => {
                    fired.push(Fire::Run(button.clone(), Gesture::Tap));
                }
                _ => {}
            }
        }
        self.buttons
            .retain(|_, phase| !matches!(phase, Phase::Waiting { until } if now > *until));
        fired.sort();
        fired
    }

    /// The next deadline, if any.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        self.buttons
            .values()
            .filter_map(|phase| match *phase {
                Phase::Down { long_at, .. } => long_at,
                // `tick` fires strictly after `until`.
                Phase::Waiting { until } => Some(until + Duration::from_millis(1)),
                Phase::Done | Phase::Holding => None,
            })
            .min()
    }

    /// Held buttons are forgotten (their keys let go elsewhere).
    pub fn forget_holds(&mut self) {
        self.buttons.retain(|_, phase| *phase != Phase::Holding);
    }

    fn expired(&mut self, button: &str, now: Instant) -> Vec<Fire> {
        match self.buttons.get(button) {
            Some(Phase::Waiting { until }) if now > *until => {
                self.buttons.remove(button);
                vec![Fire::Run(button.to_owned(), Gesture::Tap)]
            }
            _ => Vec::new(),
        }
    }
}

/// One held button: its keys or game controller button.
#[derive(Debug)]
struct Held {
    keys: Vec<HeldInput>,
    since: std::time::Instant,
}

#[derive(Debug, Default)]
struct HoldsInner {
    /// How many held buttons press each key: down at the first, up after
    /// the last.
    counts: HashMap<HeldInput, u32>,
    /// By (session, button).
    held: HashMap<(u64, String), Held>,
}

/// Every held hotkey of every session.
#[derive(Debug, Default)]
pub struct Holds {
    inner: Mutex<HoldsInner>,
}

impl Holds {
    /// Presses `keys` for `button` of session `client`, in order. On a
    /// failure the keys already down go up again.
    ///
    /// # Errors
    /// The executor's.
    pub fn down(
        &self,
        executor: &dyn ActionExecutor,
        client: u64,
        button: &str,
        keys: &[HeldInput],
    ) -> Result<(), ActionError> {
        let mut inner = self.lock();
        let id = (client, button.to_owned());
        if inner.held.contains_key(&id) {
            return Ok(());
        }
        let mut pressed = Vec::new();
        for key in keys {
            let count = inner.counts.entry(key.clone()).or_insert(0);
            if *count == 0
                && let Err(e) = executor.input_down(key)
            {
                inner.counts.remove(key);
                Self::let_go(&mut inner, executor, &pressed);
                return Err(e);
            }
            *inner.counts.get_mut(key).expect("just inserted") += 1;
            pressed.push(key.clone());
        }
        inner.held.insert(
            id,
            Held {
                keys: pressed,
                since: std::time::Instant::now(),
            },
        );
        Ok(())
    }

    /// Lets go of `button` of session `client`, if held (blocking: waits
    /// for [`HOLD_MIN`]).
    pub fn up(&self, executor: &dyn ActionExecutor, client: u64, button: &str) {
        self.release(executor, |c, b| c == client && b == button);
    }

    /// Lets go of everything session `client` holds; true if it held any.
    pub fn up_client(&self, executor: &dyn ActionExecutor, client: u64) -> bool {
        self.release(executor, |c, _| c == client)
    }

    /// Lets go of the buttons of session `client` that `keep` refuses.
    pub fn up_unless(
        &self,
        executor: &dyn ActionExecutor,
        client: u64,
        keep: impl Fn(&str, &[HeldInput]) -> bool,
    ) -> bool {
        let stale: Vec<String> = {
            let inner = self.lock();
            inner
                .held
                .iter()
                .filter(|((c, b), held)| *c == client && !keep(b, &held.keys))
                .map(|((_, b), _)| b.clone())
                .collect()
        };
        self.release(executor, |c, b| c == client && stale.iter().any(|s| s == b))
    }

    /// Lets go of everything (the app exits).
    pub fn up_all(&self, executor: &dyn ActionExecutor) -> bool {
        self.release(executor, |_, _| true)
    }

    /// Whether session `client` holds anything.
    #[must_use]
    pub fn holding(&self, client: u64) -> bool {
        self.lock().held.keys().any(|(c, _)| *c == client)
    }

    fn release(&self, executor: &dyn ActionExecutor, which: impl Fn(u64, &str) -> bool) -> bool {
        let mut inner = self.lock();
        let ids: Vec<(u64, String)> = inner
            .held
            .keys()
            .filter(|(c, b)| which(*c, b))
            .cloned()
            .collect();
        for id in &ids {
            let held = inner.held.remove(id).expect("listed above");
            if let Some(rest) = HOLD_MIN.checked_sub(held.since.elapsed()) {
                std::thread::sleep(rest);
            }
            Self::let_go(&mut inner, executor, &held.keys);
            tracing::debug!(client = id.0, button = %id.1, "held keys released");
        }
        !ids.is_empty()
    }

    /// Releases `keys` in reverse order; a key still held by another
    /// button stays down.
    fn let_go(inner: &mut HoldsInner, executor: &dyn ActionExecutor, keys: &[HeldInput]) {
        for key in keys.iter().rev() {
            let Some(count) = inner.counts.get_mut(key) else {
                continue;
            };
            *count -= 1;
            if *count == 0 {
                inner.counts.remove(key);
                if let Err(e) = executor.input_up(key) {
                    tracing::error!(%key, "could not release a held key: {e}");
                }
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HoldsInner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs `f` with the holds on a blocking thread (key injection blocks), or
/// right here outside a runtime (the app exiting).
pub fn on_blocking(
    holds: &Arc<Holds>,
    executor: Arc<dyn ActionExecutor>,
    f: impl FnOnce(&Holds, &dyn ActionExecutor) + Send + 'static,
) {
    let holds = Arc::clone(holds);
    if tokio::runtime::Handle::try_current().is_ok() {
        tokio::task::spawn_blocking(move || f(&holds, executor.as_ref()));
    } else {
        f(&holds, executor.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use padboard_actions::{GamepadButton, Key};

    fn k(keys: &[Key]) -> Vec<HeldInput> {
        keys.iter().copied().map(HeldInput::Key).collect()
    }

    fn kinds(hold: bool, long_press: bool, double_tap: bool) -> Kinds {
        Kinds {
            hold,
            long_press,
            double_tap,
        }
    }

    fn run(button: &str, gesture: Gesture) -> Vec<Fire> {
        vec![Fire::Run(button.into(), gesture)]
    }

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_plain_button_runs_on_press() {
        let mut g = Gestures::default();
        let t = Instant::now();
        assert_eq!(g.press("a", Kinds::default(), t), run("a", Gesture::Tap));
        assert!(g.release("a", t + 10 * MS).is_empty());
        assert_eq!(g.next_deadline(), None);
    }

    #[test]
    fn a_long_press_fires_at_its_deadline_and_a_tap_on_release() {
        let mut g = Gestures::default();
        let t = Instant::now();
        let k = kinds(false, true, false);
        assert!(g.press("a", k, t).is_empty());
        assert_eq!(g.next_deadline(), Some(t + LONG_PRESS));
        assert!(g.tick(t + LONG_PRESS - MS).is_empty());
        assert_eq!(g.tick(t + LONG_PRESS), run("a", Gesture::LongPress));
        // Released afterwards: nothing more.
        assert!(g.release("a", t + LONG_PRESS + 100 * MS).is_empty());
        assert!(g.tick(t + 2 * LONG_PRESS).is_empty());

        // Released before: the button's own action.
        assert!(g.press("a", k, t).is_empty());
        assert_eq!(g.release("a", t + 200 * MS), run("a", Gesture::Tap));
        assert!(g.tick(t + LONG_PRESS).is_empty());
        assert_eq!(g.next_deadline(), None);
    }

    #[test]
    fn a_release_after_the_deadline_not_ticked_yet_is_a_long_press() {
        let mut g = Gestures::default();
        let t = Instant::now();
        assert!(g.press("a", kinds(false, true, true), t).is_empty());
        assert_eq!(g.release("a", t + LONG_PRESS), run("a", Gesture::LongPress));
        assert!(g.tick(t + 2 * LONG_PRESS).is_empty());
    }

    #[test]
    fn a_double_tap_fires_on_the_second_press_and_a_single_tap_waits() {
        let mut g = Gestures::default();
        let t = Instant::now();
        let k = kinds(false, false, true);
        assert!(g.press("a", k, t).is_empty());
        assert!(g.release("a", t + 10 * MS).is_empty());
        let second = t + 10 * MS + DOUBLE_TAP;
        assert_eq!(g.press("a", k, second), run("a", Gesture::DoubleTap));
        assert!(g.release("a", second + 10 * MS).is_empty());
        assert!(g.tick(second + DOUBLE_TAP * 2).is_empty());

        // A single tap: its action once the window is over.
        assert!(g.press("a", k, t).is_empty());
        assert!(g.release("a", t + 10 * MS).is_empty());
        let deadline = g.next_deadline().unwrap();
        assert!(deadline > t + 10 * MS + DOUBLE_TAP);
        assert!(g.tick(t + 10 * MS + DOUBLE_TAP).is_empty());
        assert_eq!(g.tick(deadline), run("a", Gesture::Tap));
        assert_eq!(g.next_deadline(), None);
    }

    #[test]
    fn a_late_second_press_is_two_single_taps() {
        let mut g = Gestures::default();
        let t = Instant::now();
        let k = kinds(false, false, true);
        g.press("a", k, t);
        g.release("a", t);
        // Not ticked yet: the first tap runs, the second waits in turn.
        let late = t + DOUBLE_TAP + MS;
        assert_eq!(g.press("a", k, late), run("a", Gesture::Tap));
        g.release("a", late);
        assert_eq!(g.tick(late + DOUBLE_TAP + MS), run("a", Gesture::Tap));
    }

    #[test]
    fn long_press_and_double_tap_together() {
        let mut g = Gestures::default();
        let t = Instant::now();
        let k = kinds(false, true, true);
        g.press("a", k, t);
        g.release("a", t + 50 * MS);
        // The second press of a double tap never becomes a long press.
        assert_eq!(g.press("a", k, t + 100 * MS), run("a", Gesture::DoubleTap));
        assert!(g.tick(t + 100 * MS + LONG_PRESS).is_empty());
        assert!(g.release("a", t + 100 * MS + LONG_PRESS).is_empty());
        // A long press first: no single tap after its release.
        g.press("a", k, t);
        assert_eq!(g.tick(t + LONG_PRESS), run("a", Gesture::LongPress));
        assert!(g.release("a", t + LONG_PRESS + MS).is_empty());
        assert!(g.tick(t + LONG_PRESS + DOUBLE_TAP * 2).is_empty());
    }

    #[test]
    fn buttons_are_independent() {
        let mut g = Gestures::default();
        let t = Instant::now();
        g.press("a", kinds(false, true, false), t);
        assert_eq!(g.press("b", Kinds::default(), t), run("b", Gesture::Tap));
        assert_eq!(g.release("a", t + MS), run("a", Gesture::Tap));
    }

    #[test]
    fn a_held_hotkey_goes_down_and_up() {
        let mut g = Gestures::default();
        let t = Instant::now();
        let k = kinds(true, false, false);
        assert_eq!(g.press("a", k, t), vec![Fire::HoldDown("a".into())]);
        assert!(g.press("a", k, t + MS).is_empty(), "repeated press");
        assert_eq!(g.next_deadline(), None);
        assert_eq!(g.release("a", t + 2 * MS), vec![Fire::HoldUp("a".into())]);
        assert!(g.release("a", t + 3 * MS).is_empty());
        // Forgotten (keys let go elsewhere): its release does nothing.
        g.press("a", k, t);
        g.forget_holds();
        assert!(g.release("a", t + MS).is_empty());
    }

    #[test]
    fn a_release_without_a_press_does_nothing() {
        let mut g = Gestures::default();
        assert!(g.release("a", Instant::now()).is_empty());
    }

    #[derive(Debug, Default)]
    struct Keys {
        log: Mutex<Vec<String>>,
        fail_on: Option<Key>,
    }

    impl ActionExecutor for Keys {
        fn execute(&self, _: &padboard_actions::Action) -> Result<(), ActionError> {
            Ok(())
        }
        fn key_down(&self, key: Key) -> Result<(), ActionError> {
            if self.fail_on == Some(key) {
                return Err(ActionError::Failed("no".into()));
            }
            self.log.lock().unwrap().push(format!("down {key:?}"));
            Ok(())
        }
        fn key_up(&self, key: Key) -> Result<(), ActionError> {
            self.log.lock().unwrap().push(format!("up {key:?}"));
            Ok(())
        }
        fn pad_down(&self, button: GamepadButton) -> Result<(), ActionError> {
            self.log
                .lock()
                .unwrap()
                .push(format!("down pad {button:?}"));
            Ok(())
        }
        fn pad_up(&self, button: GamepadButton) -> Result<(), ActionError> {
            self.log.lock().unwrap().push(format!("up pad {button:?}"));
            Ok(())
        }
    }

    impl Keys {
        fn take(&self) -> Vec<String> {
            std::mem::take(&mut self.log.lock().unwrap())
        }
    }

    #[test]
    fn held_keys_go_up_in_reverse_order_after_the_minimum() {
        let keys = Keys::default();
        let holds = Holds::default();
        let start = std::time::Instant::now();
        holds
            .down(&keys, 1, "a", &k(&[Key::ShiftLeft, Key::KeyH]))
            .unwrap();
        assert!(holds.holding(1));
        holds.up(&keys, 1, "a");
        assert!(start.elapsed() >= HOLD_MIN);
        assert_eq!(
            keys.take(),
            ["down ShiftLeft", "down KeyH", "up KeyH", "up ShiftLeft"]
        );
        assert!(!holds.holding(1));
        holds.up(&keys, 1, "a");
        assert!(keys.take().is_empty());
    }

    #[test]
    fn a_key_held_twice_goes_up_after_the_last() {
        let keys = Keys::default();
        let holds = Holds::default();
        holds.down(&keys, 1, "a", &k(&[Key::ShiftLeft])).unwrap();
        holds
            .down(&keys, 2, "b", &k(&[Key::ShiftLeft, Key::KeyB]))
            .unwrap();
        assert_eq!(keys.take(), ["down ShiftLeft", "down KeyB"]);
        assert!(holds.up_client(&keys, 1));
        assert!(keys.take().is_empty(), "the other tablet still holds Shift");
        assert!(!holds.up_client(&keys, 1));
        assert!(holds.up_all(&keys));
        assert_eq!(keys.take(), ["up KeyB", "up ShiftLeft"]);
    }

    #[test]
    fn a_failed_key_lets_go_of_the_others() {
        let keys = Keys {
            fail_on: Some(Key::KeyX),
            ..Keys::default()
        };
        let holds = Holds::default();
        assert!(
            holds
                .down(&keys, 1, "a", &k(&[Key::ControlLeft, Key::KeyX]))
                .is_err()
        );
        assert_eq!(keys.take(), ["down ControlLeft", "up ControlLeft"]);
        assert!(!holds.holding(1));
        // Nothing left counted: the next hold presses Control again.
        holds.down(&keys, 1, "b", &k(&[Key::ControlLeft])).unwrap();
        assert_eq!(keys.take(), ["down ControlLeft"]);
    }

    #[test]
    fn stale_holds_are_released_others_kept() {
        let keys = Keys::default();
        let holds = Holds::default();
        holds.down(&keys, 1, "a", &k(&[Key::KeyA])).unwrap();
        holds.down(&keys, 1, "b", &k(&[Key::KeyB])).unwrap();
        keys.take();
        assert!(holds.up_unless(&keys, 1, |button, _| button == "a"));
        assert_eq!(keys.take(), ["up KeyB"]);
        assert!(holds.holding(1));
    }

    #[test]
    fn a_game_controller_button_is_held_like_a_key() {
        let keys = Keys::default();
        let holds = Holds::default();
        let pad = [HeldInput::Pad(GamepadButton::A)];
        holds.down(&keys, 1, "a", &pad).unwrap();
        holds.down(&keys, 2, "b", &pad).unwrap();
        assert!(holds.up_client(&keys, 1));
        assert_eq!(
            keys.take(),
            ["down pad A"],
            "the other tablet still holds it"
        );
        assert!(holds.up_all(&keys));
        assert_eq!(keys.take(), ["up pad A"]);
    }
}
