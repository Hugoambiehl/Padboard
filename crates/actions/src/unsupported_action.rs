//! Actions written by a newer Padboard (an unknown kind, an unknown OBS
//! command, a field this version does not know): the button keeps them
//! whole instead of the whole configuration being moved aside.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use typeshare::typeshare;

use crate::Action;

/// An action this version cannot read. Stored as
/// `{ "type": "unsupported", "params": { "kind": …, "raw": … } }`: every
/// version that writes this form also reads it, and gets `raw` back as
/// soon as it understands it ([`read_lenient`]).
#[typeshare]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnsupportedAction {
    /// The `type` it was written with (empty if none), for the editor.
    pub kind: String,
    /// The action exactly as it was read.
    #[typeshare(serialized_as = "unknown")]
    pub raw: Value,
}

/// Reads a button's action from the configuration without ever failing:
/// what this version cannot read whole becomes [`Action::Unsupported`],
/// and an unsupported action this version now understands is restored.
///
/// An action is read whole when it deserializes, writing it back loses
/// nothing (serde would silently drop a field it does not know) and its
/// values are accepted ([`Action::validate_draft`]: bounds a newer version
/// may have widened).
#[must_use]
pub fn read_lenient(value: Value) -> Action {
    match Action::deserialize(&value) {
        Ok(Action::Unsupported(u)) => match read_whole(&u.raw) {
            Some(action) => action,
            None => Action::Unsupported(u),
        },
        _ => match read_whole(&value) {
            Some(action) => action,
            None => Action::Unsupported(UnsupportedAction {
                kind: value
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                raw: value,
            }),
        },
    }
}

/// `value` as an action this version reads whole, if it is one.
fn read_whole(value: &Value) -> Option<Action> {
    let action = Action::deserialize(value).ok()?;
    if matches!(action, Action::Unsupported(_)) || action.validate_draft().is_err() {
        return None;
    }
    let written = serde_json::to_value(&action).ok()?;
    covers(&written, value).then_some(action)
}

/// Whether `full` holds everything `part` says: every non-null field of an
/// object, arrays element by element, equal scalars. Fields `full` adds
/// (defaults written out) do not matter.
fn covers(full: &Value, part: &Value) -> bool {
    match (full, part) {
        (Value::Object(f), Value::Object(p)) => p
            .iter()
            .filter(|(_, v)| !v.is_null())
            .all(|(k, v)| f.get(k).is_some_and(|fv| covers(fv, v))),
        (Value::Array(f), Value::Array(p)) => {
            f.len() == p.len() && f.iter().zip(p).all(|(f, p)| covers(f, p))
        }
        (f, p) => f == p,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{ObsCommand, VolumeCommand};

    fn unsupported(action: &Action) -> &UnsupportedAction {
        match action {
            Action::Unsupported(u) => u,
            other => panic!("expected unsupported, got {other:?}"),
        }
    }

    #[test]
    fn known_actions_are_read_as_such() {
        let action = read_lenient(json!({"type": "obs", "params": {"command": "toggle_record"}}));
        assert!(matches!(action, Action::Obs(o) if o.command == ObsCommand::ToggleRecord));
        // Defaults left out and explicit nulls are not a loss.
        let action = read_lenient(json!({
            "type": "volume", "params": {"command": "up", "value": null}
        }));
        assert!(matches!(action, Action::Volume(v) if v.command == VolumeCommand::Up));
        let action = read_lenient(json!({"type": "multi", "params": {"steps": [
            {"action": {"type": "lock"}}
        ]}}));
        assert!(matches!(action, Action::Multi(_)));
        // A draft (nothing to open yet) is still a known action.
        let action = read_lenient(json!({"type": "open", "params": {"target": ""}}));
        assert!(matches!(action, Action::Open(_)));
    }

    #[test]
    fn a_future_kind_is_kept_whole() {
        let raw = json!({"type": "httpRequest", "params": {"url": "https://example.org"}});
        let action = read_lenient(raw.clone());
        let u = unsupported(&action);
        assert_eq!(u.kind, "httpRequest");
        assert_eq!(u.raw, raw);
        assert!(action.validate_draft().is_ok());
        assert!(matches!(
            action.validate(),
            Err(crate::ActionError::NotSupportedByThisVersion(k)) if k == "httpRequest"
        ));
    }

    #[test]
    fn a_future_command_or_field_or_value_is_kept_whole() {
        for raw in [
            // Unknown OBS command.
            json!({"type": "obs", "params": {"command": "set_transition",
                "target": "Fondu", "durationMs": 300}}),
            // Known command, unknown value.
            json!({"type": "obs", "params": {"command": "source_visibility",
                "target": "Caméra", "scene": "Partie", "mode": "blink"}}),
            // Known command, unknown field: serde alone would drop it.
            json!({"type": "obs", "params": {"command": "toggle_record", "split": true}}),
            // A bound a newer version may have widened.
            json!({"type": "volume", "params": {"command": "up", "value": 250}}),
            // One step a newer version added makes the whole button.
            json!({"type": "multi", "params": {"steps": [
                {"action": {"type": "lock"}},
                {"action": {"type": "httpRequest", "params": {}}, "delayMs": 100}
            ]}}),
            // Not even an action.
            json!("lock"),
        ] {
            let action = read_lenient(raw.clone());
            assert_eq!(unsupported(&action).raw, raw, "{raw}");
        }
        assert_eq!(unsupported(&read_lenient(json!(42))).kind, "");
    }

    #[test]
    fn the_stored_form_round_trips_and_comes_back_once_understood() {
        let raw = json!({"type": "httpRequest", "params": {"url": "https://example.org"}});
        let stored = serde_json::to_value(read_lenient(raw.clone())).unwrap();
        assert_eq!(stored["type"], "unsupported");
        assert_eq!(stored["params"]["raw"], raw);
        // Read again by this version: unchanged.
        assert_eq!(unsupported(&read_lenient(stored.clone())).raw, raw);

        // A version that understands what it holds restores it.
        let lock = json!({"type": "lock"});
        let stored = serde_json::to_value(Action::Unsupported(UnsupportedAction {
            kind: "lock".into(),
            raw: lock,
        }))
        .unwrap();
        assert_eq!(read_lenient(stored), Action::Lock);
    }

    #[test]
    fn steps_are_never_unsupported() {
        let action = Action::Multi(crate::MultiAction {
            steps: vec![crate::MultiStep {
                action: Action::Unsupported(UnsupportedAction {
                    kind: "x".into(),
                    raw: json!({"type": "x"}),
                }),
                delay_ms: 0,
            }],
        });
        assert!(action.validate_draft().is_err());
    }
}
