//! Settings → Activity: subtask records on the sidebar's Activity rows.
use super::activity_sidebar_tests::{key, sample, settle};
use super::pane_verb_tests::rect;
use super::*;
use crate::app::activity_sidebar::subtasks::{own_record, subtasks, summary};
use crate::app::panel::SettingsSection;
use rex_rune::{
    connection::activity::{ProgramState, StatusRecord},
    settings::interface::{ActivityBars, ActivityParentState, ActivitySubtasks},
};
use std::collections::BTreeMap;

fn record(state: ProgramState, title: Option<&str>, progress: Option<u8>) -> StatusRecord {
    StatusRecord {
        state,
        title: title.map(Into::into),
        msg: Some(format!("{state:?}")),
        progress,
        ..Default::default()
    }
}

/// The "build" pane becomes a test suite at 40% with three subtasks, one of them failed.
fn suite() -> Workspace {
    let (mut ws, _rx) = sample();
    let records = ws.hosts[0].model.activity.get_mut("build").unwrap();
    records.clear();
    records.insert("".into(), record(ProgramState::Working, None, Some(40)));
    records.insert("unit".into(), record(ProgramState::Done, None, None));
    records.insert(
        "integration".into(),
        record(ProgramState::Working, Some("integration tests"), Some(15)),
    );
    records.insert("lint".into(), record(ProgramState::Error, None, None));
    ws
}

fn shown(ws: Workspace, change: impl FnOnce(&mut Workspace)) -> (Runtime<Workspace>, String) {
    let mut ws = ws;
    change(&mut ws);
    let row = key(&ws, "build");
    let mut rt = runtime(ws);
    settle(&mut rt);
    (rt, row)
}

#[test]
fn the_pane_record_is_the_shallowest_and_the_rest_are_its_subtasks() {
    let mut records = BTreeMap::new();
    records.insert(
        "build/link".to_owned(),
        record(ProgramState::Idle, None, None),
    );
    records.insert(
        "build".to_owned(),
        record(ProgramState::Working, None, Some(58)),
    );
    records.insert(
        "build/fetch".to_owned(),
        record(ProgramState::Done, None, None),
    );
    assert_eq!(own_record(&records).unwrap().0, "build");
    let ws = suite();
    let tasks = subtasks(&ws.hosts[0].model, "build", false);
    let names: Vec<_> = tasks.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        ["integration tests", "lint", "unit"],
        "title, else the id"
    );
    assert_eq!(tasks[0].progress, Some(15));
    assert_eq!(summary(&tasks), "1 of 3 done · 1 failed");
    assert!(
        subtasks(&ws.hosts[0].model, "build", true)[0]
            .message
            .is_none(),
        "muted"
    );
}

#[test]
fn the_pane_state_rule_picks_the_rows_section() {
    let ws = suite();
    let state = |ws: &Workspace| {
        ws.activity_processes()
            .into_iter()
            .find(|p| p.target.block == "build")
            .unwrap()
            .state
    };
    assert_eq!(
        state(&ws),
        ProgramState::Error,
        "the failed lint step, as today"
    );
    let mut ws = ws;
    ws.settings.interface.activity_parent_state = ActivityParentState::Own;
    assert_eq!(state(&ws), ProgramState::Working, "the suite's own record");
}

#[test]
fn hidden_subtasks_draw_nothing_extra_by_default() {
    let (rt, row) = shown(suite(), |_| {});
    assert!(has(&rt, &row));
    for part in ["subtask:0", "subtask-count", "subtask-pips", "progress"] {
        assert!(!has(&rt, &format!("{row}:{part}")), "{part}");
    }
}

#[test]
fn nested_rows_list_every_subtask_or_only_the_trouble() {
    let (rt, row) = shown(suite(), |ws| {
        ws.settings.interface.activity_subtasks = ActivitySubtasks::Nested;
    });
    let rows: Vec<_> = (0..3)
        .map(|i| rect(&rt, &format!("{row}:subtask:{i}")))
        .collect();
    let parent = rect(&rt, &row);
    assert!(rows[0][1] >= parent[1] + parent[3], "under the pane's row");
    assert!(rows[0][1] < rows[1][1] && rows[1][1] < rows[2][1]);
    assert!((rows[0][3] - 24.).abs() < 0.5);
    let (rt, row) = shown(suite(), |ws| {
        ws.settings.interface.activity_subtasks = ActivitySubtasks::NestedTrouble;
    });
    assert!(has(&rt, &format!("{row}:subtask:0")) && !has(&rt, &format!("{row}:subtask:1")));
}

#[test]
fn count_and_dots_sit_beside_the_name() {
    let (rt, row) = shown(suite(), |ws| {
        ws.settings.interface.activity_subtasks = ActivitySubtasks::Count;
    });
    assert!(has(&rt, &format!("{row}:subtask-count")));
    let (rt, row) = shown(suite(), |ws| {
        ws.settings.interface.activity_subtasks = ActivitySubtasks::Pips;
    });
    assert!(has(&rt, &format!("{row}:subtask-pips")));
    assert!(has(&rt, &format!("{row}:pip:2")) && !has(&rt, &format!("{row}:pip:3")));
}

#[test]
fn bars_follow_the_panes_own_record_and_hide_on_trouble() {
    // Highest of all: the failed step makes the row an Error row, which has no bar.
    let (rt, row) = shown(suite(), |ws| {
        ws.settings.interface.activity_bars = ActivityBars::Parents;
    });
    assert!(!has(&rt, &format!("{row}:progress")));
    let (rt, row) = shown(suite(), |ws| {
        let prefs = &mut ws.settings.interface;
        prefs.activity_bars = ActivityBars::All;
        prefs.activity_parent_state = ActivityParentState::Own;
        prefs.activity_subtasks = ActivitySubtasks::Nested;
    });
    assert!(has(&rt, &format!("{row}:progress")), "the suite's 40%");
    assert!(
        has(&rt, &format!("{row}:subtask:0:progress")),
        "integration's 15%"
    );
    assert!(
        !has(&rt, &format!("{row}:subtask:1:progress")),
        "lint failed"
    );
}

#[test]
fn the_settings_are_omitted_at_their_defaults_and_round_trip() {
    let settings: Settings = serde_json::from_str("{}").unwrap();
    let value = serde_json::to_value(&settings).unwrap();
    for field in [
        "activity_subtasks",
        "activity_parent_state",
        "activity_bars",
    ] {
        assert!(value["interface"].get(field).is_none(), "{field}");
    }
    let saved: Settings = serde_json::from_value(serde_json::json!({ "interface": {
        "activity_subtasks": "nested_trouble",
        "activity_parent_state": "own",
        "activity_bars": "all",
    }}))
    .unwrap();
    assert_eq!(
        saved.interface.activity_subtasks,
        ActivitySubtasks::NestedTrouble
    );
    assert_eq!(
        saved.interface.activity_parent_state,
        ActivityParentState::Own
    );
    assert_eq!(saved.interface.activity_bars, ActivityBars::All);
    let unknown: Settings = serde_json::from_value(
        serde_json::json!({ "interface": { "activity_subtasks": "future" } }),
    )
    .unwrap();
    assert_eq!(
        unknown.interface.activity_subtasks,
        ActivitySubtasks::Hidden
    );
}

#[test]
fn settings_has_an_activity_section_with_the_options() {
    let mut ws = suite();
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    let mut rt = runtime_at(ws, (1440., 1000.));
    rt.update(|s, _| s.navigate(SettingsSection::Activity));
    settle(&mut rt);
    for key in [
        "activity-grouping",
        "activity-subtasks",
        "activity-parent-state",
        "activity-bars",
    ] {
        assert!(has(&rt, key), "{key}");
    }
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn nested_messages_start_in_one_column_after_the_names() {
    let (rt, row) = shown(suite(), |ws| {
        ws.settings.interface.activity_subtasks = ActivitySubtasks::Nested;
    });
    // "integration tests", "lint" and "unit": names of different widths, one column.
    let starts: Vec<f32> = (0..3)
        .map(|i| {
            let line = format!("{row}:subtask:{i}");
            let texts: Vec<_> = rt
                .elements()
                .into_iter()
                .filter(|e| !e.exiting && e.path.contains(&line) && e.text.is_some())
                .map(|e| e.rect)
                .collect();
            texts[1][0]
        })
        .collect();
    assert!(
        starts.windows(2).all(|w| (w[0] - w[1]).abs() < 0.5),
        "{starts:?}"
    );
}

#[test]
fn nested_rows_say_each_subtasks_state_and_the_pane_stops_repeating_it() {
    let mut ws = suite();
    let records = ws.hosts[0].model.activity.get_mut("build").unwrap();
    // Axel's thread record repeats its agent's message after the agent's name.
    let root = records.get_mut("").unwrap();
    root.msg = Some("integration tests: Working".into());
    let (rt, row) = shown(ws, |ws| {
        ws.settings.interface.activity_subtasks = ActivitySubtasks::Nested;
        ws.settings.interface.activity_parent_state = ActivityParentState::Own;
    });
    let words: Vec<_> = (0..3)
        .map(|i| text_of(&rt, &format!("{row}:subtask:{i}:word")))
        .collect();
    assert_eq!(words, ["Working", "Error", "Done"]);
    let process = rt
        .state
        .activity_processes()
        .into_iter()
        .find(|p| p.target.block == "build")
        .unwrap();
    assert!(process.repeats_a_nested_subtask(&rt.state, "integration tests: Working"));
    assert!(!process.repeats_a_nested_subtask(&rt.state, "running the suite"));
}

fn text_of(rt: &Runtime<Workspace>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
        .and_then(|e| e.text)
        .unwrap_or_else(|| panic!("{key} has text"))
}

#[test]
fn an_axel_agents_name_takes_its_colour_from_this_machines_axel() {
    use crate::app::axel_colors::parse_agents;
    let mut ws = suite();
    let records = ws.hosts[0].model.activity.get_mut("build").unwrap();
    records.get_mut("unit").unwrap().app = Some("axel".into());
    ws.axel_colors.by_name = parse_agents(r#"[{"name":"unit","color":"red"}]"#).unwrap();
    let red = ws.agent_color("unit").expect("a known agent");
    assert_eq!(ws.agent_color("lint"), None, "not an agent Axel knows");
    let tasks = subtasks(&ws.hosts[0].model, "build", false);
    assert!(tasks.iter().find(|t| t.name == "unit").unwrap().axel);
    assert!(!tasks.iter().find(|t| t.name == "lint").unwrap().axel);
    let (rt, row) = shown(ws, |ws| {
        ws.settings.interface.activity_subtasks = ActivitySubtasks::Nested;
    });
    // "unit" is the third subtask by id; its name is the row's first text.
    let name = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.path.contains(&format!("{row}:subtask:2"))
                && e.text.as_deref() == Some("unit")
        })
        .expect("the unit row's name");
    assert_eq!(name.text_color, Some(crate::app::rgb(red)));
}

#[test]
fn subtask_rows_follow_the_activity_dots_and_light_an_unseen_done() {
    let mut ws = suite();
    ws.settings.interface.activity_subtasks = ActivitySubtasks::Nested;
    ws.hosts[0]
        .pane_results
        .done
        .entry("build".into())
        .or_default()
        .insert("unit".into(), true);
    let process = ws
        .activity_processes()
        .into_iter()
        .find(|p| p.target.block == "build")
        .unwrap();
    let unit = process.subtasks.iter().find(|t| t.id == "unit").unwrap();
    assert!(unit.unread, "a finish not yet seen");
    let notifications = &mut ws.settings.notifications;
    notifications.show_in_tabs = true;
    notifications.show_working_in_tabs = true;
    notifications.working_dots = true;
    let (rt, row) = shown(ws, |_| {});
    // integration (working) shows dots, not the word.
    let word = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(&format!("{row}:subtask:0:word")))
        .unwrap();
    assert_eq!(word.text, None, "dots, not a word");
    assert_eq!(text_of(&rt, &format!("{row}:subtask:2:word")), "Done");
}

#[test]
fn a_tab_whose_focused_pane_doesnt_report_keeps_its_reporting_row_current() {
    // "build" reports; give its tab a silent pane, like an Axel thread's compose pane.
    let mut ws = suite();
    let model = &mut ws.hosts[0].model;
    let window = model
        .views
        .values_mut()
        .flat_map(|v| &mut v.windows)
        .find(|w| {
            w.layers
                .iter()
                .flat_map(|l| &l.blocks)
                .any(|b| b.block_id.as_deref() == Some("build"))
        })
        .unwrap();
    let mut silent = window.layers[0].blocks[0].clone();
    silent.block_id = Some("compose".into());
    window.layers[0].blocks.push(silent);
    window.focused_block_id = Some("compose".into());
    let window = window.clone();
    let model = &ws.hosts[0].model;
    assert_eq!(ws.current_activity_block(model, &window), Some("build"));
    let mut quiet = window.clone();
    quiet.focused_block_id = Some("build".into());
    assert_eq!(ws.current_activity_block(model, &quiet), Some("build"));
}

#[test]
fn clicking_a_subtask_row_finds_its_message_in_the_pane() {
    let mut ws = suite();
    let records = ws.hosts[0].model.activity.get_mut("build").unwrap();
    records.get_mut("lint").unwrap().msg =
        Some("Found `2` problems in the **sidebar** code".into());
    let (mut rt, row) = shown(ws, |ws| {
        ws.settings.interface.activity_subtasks = ActivitySubtasks::Nested;
    });
    // integration tests, lint, unit: lint is the second row.
    click(&mut rt, &format!("{row}:subtask:1"));
    let reveal = rt
        .state
        .pending_reveal
        .as_ref()
        .expect("a search waits for the pane");
    assert_eq!(reveal.key, (rt.state.hosts[0].id, "build".to_owned()));
    assert_eq!(
        reveal.needle, "problems in the",
        "the first plain run long enough"
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}
