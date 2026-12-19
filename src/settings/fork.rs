//! Reading a `workspace.json` the Rex Rune fork saved, once, before the file is read.
//!
//! [`migrate`] returns the top-level keys it changed, so loading can write them back.
//!
//! **Notifications.** The fork saved `notifications` as a table: for each of `working`, `blocked`, `error` and
//! `done`, an object of `tab`, `desktop`, `badge` and `sound` booleans, and for programs' own
//! notifications a `messages` object of `desktop` and `sound`. That object doesn't fit a
//! boolean field, so the whole file failed to load. This turns the table into the flat
//! switches once, before the file is read, as close to what it showed as they allow:
//!
//! - a state notifies when its desktop or sound cell was on;
//! - **Activity in tabs** is on when any state showed in tabs;
//! - **Desktop notifications** and **Play sounds** are on when any cell in their column was;
//! - **Messages from programs** is on when programs' notifications showed or sounded.
//!
//! The `badge` column has no switch here and is dropped. The fork reads these flat switches
//! back as its older format, so going back to it keeps the choices too.
use serde_json::{Map, Value};

const STATES: [&str; 4] = ["working", "blocked", "error", "done"];

/// Every fork setting that has a place here; the keys changed.
pub(super) fn migrate(object: &mut Map<String, Value>) -> Vec<&'static str> {
    let mut changed = Vec::new();
    if notification_table(object) {
        changed.push("notifications");
    }
    if activity(object) {
        changed.extend(["activity_grouping", "activity_show_idle", "interface"]);
    }
    changed
}

/// **Activity.** The fork's own Activity view kept its grouping and whether idle agents
/// show at the top level. By state's Activity view keeps the same two choices under
/// `interface`, with idle shown by default where the fork hid it. A choice already made
/// under `interface` stays. The old keys go, so this happens once.
fn activity(object: &mut Map<String, Value>) -> bool {
    let grouping = object.remove("activity_grouping");
    let show_idle = object.remove("activity_show_idle");
    if grouping.is_none() && show_idle.is_none() {
        return false;
    }
    let interface = object
        .entry("interface")
        .or_insert_with(|| Value::Object(Map::new()));
    if let Value::Object(interface) = interface {
        if let Some(Value::String(grouping)) = grouping {
            interface
                .entry("activity_grouping")
                .or_insert(Value::String(grouping));
        }
        if let Some(Value::Bool(show)) = show_idle {
            interface
                .entry("hide_idle_activity")
                .or_insert(Value::Bool(!show));
        }
    }
    true
}

/// Converts a channels table under `notifications`; true when it did. A file already in
/// this shape, or with no `notifications`, is left as it is. A state written as a switch
/// since (a save merges into the file and can leave the table's `messages`) stays a switch.
fn notification_table(object: &mut Map<String, Value>) -> bool {
    let Some(Value::Object(notifications)) = object.get_mut("notifications") else {
        return false;
    };
    let table = STATES
        .iter()
        .any(|state| notifications.get(*state).is_some_and(Value::is_object))
        || notifications.get("messages").is_some_and(Value::is_object);
    if !table {
        return false;
    }
    let cell = |cells: &Map<String, Value>, key: &str| {
        cells.get(key).and_then(Value::as_bool).unwrap_or(false)
    };
    let (mut tab, mut desktop, mut sound) = (false, false, false);
    for state in STATES {
        let Some(Value::Object(cells)) = notifications.get(state) else {
            continue;
        };
        let (shows, notifies, sounds) = (
            cell(cells, "tab"),
            cell(cells, "desktop"),
            cell(cells, "sound"),
        );
        tab |= shows;
        desktop |= notifies;
        sound |= sounds;
        notifications.insert(state.to_owned(), Value::Bool(notifies || sounds));
    }
    if let Some(Value::Object(cells)) = notifications.remove("messages") {
        let (notifies, sounds) = (cell(&cells, "desktop"), cell(&cells, "sound"));
        desktop |= notifies;
        sound |= sounds;
        notifications
            .entry("program_messages")
            .or_insert(Value::Bool(notifies || sounds));
    }
    for (key, on) in [
        ("show_in_tabs", tab),
        ("system_notifications", desktop),
        ("play_sounds", sound),
    ] {
        notifications.entry(key).or_insert(Value::Bool(on));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn migrated(notifications: Value) -> Value {
        let mut object = Map::new();
        object.insert("notifications".into(), notifications);
        assert!(notification_table(&mut object));
        object.remove("notifications").unwrap()
    }

    #[test]
    fn the_forks_activity_choices_move_under_interface_once() {
        let mut object = json!({
            "activity_grouping": "session",
            "activity_show_idle": false,
            "interface": {"keep_tabs_in_toolbar": true}
        })
        .as_object()
        .unwrap()
        .clone();
        assert_eq!(
            migrate(&mut object),
            ["activity_grouping", "activity_show_idle", "interface"]
        );
        assert_eq!(
            Value::Object(object.clone()),
            json!({"interface": {
                "keep_tabs_in_toolbar": true,
                "activity_grouping": "session",
                "hide_idle_activity": true
            }})
        );
        assert!(migrate(&mut object).is_empty());

        // A choice made here already wins.
        let mut object = json!({
            "activity_show_idle": false,
            "interface": {"hide_idle_activity": false}
        })
        .as_object()
        .unwrap()
        .clone();
        migrate(&mut object);
        assert_eq!(object["interface"]["hide_idle_activity"], false);
    }

    #[test]
    fn the_fork_defaults_read_as_these_defaults() {
        let on = json!({"tab": true, "desktop": true, "badge": true, "sound": false});
        let config: crate::settings::NotificationsConfig =
            serde_json::from_value(migrated(json!({
                "working": {"tab": true, "desktop": false, "badge": false, "sound": false},
                "blocked": on, "error": on, "done": on,
                "messages": {"desktop": true, "sound": false}
            })))
            .unwrap();
        assert_eq!(config, crate::settings::NotificationsConfig::default());
    }

    #[test]
    fn each_state_notifies_where_it_showed_or_sounded() {
        let cells = |tab, desktop, sound| json!({"tab": tab, "desktop": desktop, "badge": true, "sound": sound});
        let value = migrated(json!({
            "working": cells(false, false, false),
            "blocked": cells(false, true, false),
            "error": cells(false, false, true),
            "done": cells(false, false, false),
            "messages": {"desktop": false, "sound": false}
        }));
        assert_eq!(
            value,
            json!({
                "working": false, "blocked": true, "error": true, "done": false,
                "program_messages": false,
                "show_in_tabs": false, "system_notifications": true, "play_sounds": true
            })
        );
    }

    #[test]
    fn a_flat_file_or_none_is_left_alone() {
        let mut object = Map::new();
        assert!(!notification_table(&mut object));
        object.insert(
            "notifications".into(),
            json!({"show_in_tabs": true, "done": false}),
        );
        let before = object.clone();
        assert!(!notification_table(&mut object));
        assert_eq!(object, before);
    }

    #[test]
    fn switches_saved_since_win_over_a_left_over_messages_table() {
        let value = migrated(json!({
            "show_in_tabs": false, "system_notifications": false, "program_messages": true,
            "done": false,
            "messages": {"desktop": true, "sound": true}
        }));
        assert_eq!(value["program_messages"], true);
        assert_eq!(value["show_in_tabs"], false);
        assert_eq!(value["system_notifications"], false);
        assert_eq!(value["play_sounds"], true);
        assert_eq!(value["done"], false);
        assert!(value.get("messages").is_none());
    }
}
