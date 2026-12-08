//! Integrations built into the desktop app (#40, option C, decided by
//! Hugo on 2026-12-08, `docs/design/plugins.md`): Discord, ETS2 / ATS…
//!
//! Each integration has a static [`Declaration`] (its actions, the state
//! each one shows) and, when it runs, an [`Integration`] that performs
//! them and publishes its states into [`SystemState::integrations`]
//! through a [`StatePublisher`]. Buttons name an action
//! ([`IntegrationAction`]); their look is resolved like the OBS ones
//! (`appearance.rs`), so the tablet never knows where a state comes from.
//!
//! The shapes here (declaration, state changes, perform / hold) are plain
//! data on purpose: they are the future plugin protocol if third-party
//! plugins are ever wanted (an external process speaking them).

use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use padboard_actions::{
    Action, ActionError, ActionExecutor, GamepadButton, HeldInput, IntegrationAction, Key,
};
use padboard_protocol::Category;
use tokio::sync::watch;

use crate::appearance::{Observed, SystemState};

pub mod trucks;

/// Every integration this version knows, for the library and the button
/// looks (whether it runs or not).
pub const ALL: &[&Declaration] = &[&trucks::DECLARATION];

/// The declaration of `id`, if this version knows it.
#[must_use]
pub fn declaration(id: &str) -> Option<&'static Declaration> {
    ALL.iter().copied().find(|d| d.id == id)
}

/// What an integration offers.
#[derive(Debug)]
pub struct Declaration {
    /// `[a-z0-9_]`, also the i18n key of its texts (`integrations.<id>`).
    pub id: &'static str,
    pub actions: &'static [ActionDecl],
}

impl Declaration {
    #[must_use]
    pub fn action(&self, id: &str) -> Option<&'static ActionDecl> {
        self.actions.iter().find(|a| a.id == id)
    }
}

/// One action of an integration. Its label is UI text
/// (`integrations.<integration>.actions.<id>`).
#[derive(Debug)]
pub struct ActionDecl {
    pub id: &'static str,
    /// Shows a value and does nothing when pressed (#82: speed, fuel…).
    pub display: bool,
    /// Can be held (down while the finger is).
    pub holdable: bool,
    /// An on / off state: the button looks active while it is on.
    pub state: Option<&'static str>,
    /// A text state shown as the button's subtitle (unless the user wrote
    /// one).
    pub value: Option<&'static str>,
    /// Lucide icon name and colour of its library entry.
    pub icon: &'static str,
    pub color: Category,
}

/// A state's value, as the integration publishes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StateValue {
    On(bool),
    /// Ready to show (« 87 km/h »): the integration formats it.
    Text(String),
}

/// The states of one integration, by id.
pub type States = BTreeMap<String, StateValue>;

/// Publishes one integration's states, only real changes.
#[expect(dead_code, reason = "used by the trucks integration, next")]
#[derive(Debug, Clone)]
pub struct StatePublisher {
    id: &'static str,
    tx: watch::Sender<SystemState>,
}

#[expect(dead_code, reason = "used by the trucks integration, next")]
impl StatePublisher {
    #[must_use]
    pub fn new(id: &'static str, tx: watch::Sender<SystemState>) -> Self {
        Self { id, tx }
    }

    /// `Unavailable` while the app or game is away, `Known` with every
    /// state once connected.
    pub fn publish(&self, states: Observed<States>) {
        self.tx.send_if_modified(|s| {
            if s.integrations.get(self.id) == Some(&states) {
                return false;
            }
            s.integrations.insert(self.id.to_owned(), states);
            true
        });
    }
}

/// A future an integration returns (boxed: the trait is used as `dyn`).
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// A running integration.
pub trait Integration: Send + Sync {
    #[expect(dead_code, reason = "used by the trucks integration, next")]
    fn declaration(&self) -> &'static Declaration;

    /// Runs a tap of `action` (already checked against the declaration).
    fn perform<'a>(&'a self, action: &'a str) -> BoxFuture<'a, Result<(), ActionError>>;

    /// A held action going down or up. Never blocks (holds are released
    /// from blocking threads and at exit).
    ///
    /// # Errors
    /// The integration's own (not connected…).
    fn hold(&self, action: &str, down: bool) -> Result<(), ActionError>;
}

/// The integrations running in this app.
#[derive(Default)]
pub struct Integrations {
    running: HashMap<&'static str, Arc<dyn Integration>>,
}

impl std::fmt::Debug for Integrations {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.running.keys()).finish()
    }
}

impl Integrations {
    #[expect(dead_code, reason = "used by the trucks integration, next")]
    pub fn add(&mut self, integration: Arc<dyn Integration>) {
        self.running
            .insert(integration.declaration().id, integration);
    }

    #[must_use]
    pub fn get(&self, id: &str) -> Option<&Arc<dyn Integration>> {
        self.running.get(id)
    }

    /// Runs a tap of `action`.
    ///
    /// # Errors
    /// Unknown action, integration not running, or its own error.
    pub async fn perform(&self, action: &IntegrationAction) -> Result<(), ActionError> {
        let decl = checked(action)?;
        if decl.display {
            return Ok(()); // shows a value, nothing to do
        }
        self.running(&action.integration)?
            .perform(&action.action)
            .await
    }

    fn running(&self, id: &str) -> Result<&Arc<dyn Integration>, ActionError> {
        self.get(id)
            .ok_or_else(|| ActionError::Unavailable(format!("the {id} integration is not set up")))
    }

    fn hold(&self, integration: &str, action: &str, down: bool) -> Result<(), ActionError> {
        self.running(integration)?.hold(action, down)
    }
}

/// The declaration of `action`'s action, or why it cannot run here.
///
/// # Errors
/// [`ActionError::NotSupportedByThisVersion`] for an integration or action
/// this version does not know (written by a newer Padboard).
pub fn checked(action: &IntegrationAction) -> Result<&'static ActionDecl, ActionError> {
    Action::Integration(action.clone()).validate()?;
    declaration(&action.integration)
        .and_then(|d| d.action(&action.action))
        .ok_or_else(|| {
            ActionError::NotSupportedByThisVersion(format!(
                "{}.{}",
                action.integration, action.action
            ))
        })
}

/// The platform executor, with held integration actions routed to the
/// integrations (the holds of `gestures.rs` only know executors).
#[derive(Debug)]
pub struct Routed {
    pub inner: Arc<dyn ActionExecutor>,
    pub integrations: Arc<Integrations>,
}

impl ActionExecutor for Routed {
    fn execute(&self, action: &Action) -> Result<(), ActionError> {
        self.inner.execute(action)
    }

    fn key_down(&self, key: Key) -> Result<(), ActionError> {
        self.inner.key_down(key)
    }

    fn key_up(&self, key: Key) -> Result<(), ActionError> {
        self.inner.key_up(key)
    }

    fn pad_down(&self, button: GamepadButton) -> Result<(), ActionError> {
        self.inner.pad_down(button)
    }

    fn pad_up(&self, button: GamepadButton) -> Result<(), ActionError> {
        self.inner.pad_up(button)
    }

    fn integration_hold(&self, input: &HeldInput, down: bool) -> Result<(), ActionError> {
        match input {
            HeldInput::Integration {
                integration,
                action,
            } => self.integrations.hold(integration, action, down),
            _ => self.inner.integration_hold(input, down),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarations_are_well_formed() {
        let id_ok = |id: &str| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        };
        let mut ids = Vec::new();
        for d in ALL {
            assert!(id_ok(d.id), "{}", d.id);
            assert!(!ids.contains(&d.id), "{} twice", d.id);
            ids.push(d.id);
            let mut actions = Vec::new();
            for a in d.actions {
                assert!(id_ok(a.id), "{}.{}", d.id, a.id);
                assert!(!actions.contains(&a.id), "{}.{} twice", d.id, a.id);
                actions.push(a.id);
                assert!(!(a.display && a.holdable), "{}.{}", d.id, a.id);
                assert!(
                    !a.display || a.value.is_some(),
                    "{}.{} shows nothing",
                    d.id,
                    a.id
                );
            }
        }
    }

    #[test]
    fn unknown_actions_come_from_a_newer_version() {
        let action = |integration: &str, action: &str| IntegrationAction {
            integration: integration.into(),
            action: action.into(),
            hold: false,
        };
        assert!(checked(&action("trucks", "horn")).is_ok());
        assert!(matches!(
            checked(&action("trucks", "teleport")),
            Err(ActionError::NotSupportedByThisVersion(_))
        ));
        assert!(matches!(
            checked(&action("Bad", "x")),
            Err(ActionError::Invalid(_))
        ));
    }
}
