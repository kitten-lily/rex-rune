//! Sessions folded in the sidebar while it lists tabs.
use super::tab_icon_tests::element;
use super::*;
use rex_rune::settings::TabPosition;
use std::collections::HashSet;

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..45 {
        rt.frame(1. / 60.);
    }
}

/// Two sessions on one host with the sidebar listing tabs: `s` (current, tabs `single`
/// and `split`, `single` on screen) and `other` (tabs `o1` and `o2`).
fn listing() -> (Runtime<Workspace>, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = tabbed_workspace("single");
    ws.hosts[0].model.sessions.push(session("other"));
    let mut other = ws.hosts[0].model.views["s"].clone();
    other.session_id = Some("other".into());
    other.active_window_id = Some("o1".into());
    for (window, id) in other.windows.iter_mut().zip(["o1", "o2"]) {
        window.window_id = Some(id.into());
    }
    ws.hosts[0].model.views.insert("other".into(), other);
    ws.sidebar.set_open(true);
    ws.set_tab_position(TabPosition::Sidebar);
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    (rt, rx)
}

fn prefetched(rx: &flume::Receiver<HostCommand>) -> Option<HashSet<String>> {
    rx.try_iter()
        .filter_map(|c| match c {
            HostCommand::PrefetchViews(sessions) => Some(sessions),
            _ => None,
        })
        .last()
}

#[test]
fn a_collapsed_session_folds_its_tabs_and_is_saved() {
    let (mut rt, rx) = listing();
    assert!(has(&rt, "sidebar-tab:0:other:o1"));
    assert!(has(&rt, "sidebar-tab:0:other:o2"));
    let _ = prefetched(&rx);

    click(&mut rt, "session-disclosure:0:other");
    settle(&mut rt);
    assert!(!has(&rt, "sidebar-tab:0:other:o1"));
    assert!(!has(&rt, "sidebar-tab:0:other:o2"));
    assert!(!has(&rt, "sidebar-guide:0:other"));
    assert_eq!(
        element(&rt, "session-disclosure:0:other").label.as_deref(),
        Some("Expand session")
    );
    assert_eq!(element_text(&rt, "session-count:0:other"), ["2"]);
    assert_eq!(
        prefetched(&rx),
        Some(HashSet::from(["s".to_owned()])),
        "a collapsed session's layouts are not prefetched"
    );
    // Saved by host endpoint and session, across a relaunch.
    let saved = relaunch(&rt.state);
    assert!(saved.session_collapsed(0, "other"));
    assert!(!saved.session_collapsed(0, "s"));

    click(&mut rt, "session-disclosure:0:other");
    settle(&mut rt);
    assert!(has(&rt, "sidebar-tab:0:other:o1"));
    assert!(rt.state.settings.collapsed_sessions.is_empty());
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn the_current_session_collapsed_keeps_its_tab_on_screen_in_sight() {
    let (mut rt, _rx) = listing();
    click(&mut rt, "session-disclosure:0:s");
    settle(&mut rt);
    assert!(
        has(&rt, "sidebar-tab:0:s:single"),
        "the tab on screen stays"
    );
    assert!(!has(&rt, "sidebar-tab:0:s:split"));
    // Switching tabs from elsewhere shows the new one under the collapsed row instead.
    rt.update(|s, tx| s.select_window(0, "s".into(), "split".into(), tx));
    rt.update(|s, _| {
        s.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .active_window_id = Some("split".into());
    });
    settle(&mut rt);
    assert!(has(&rt, "sidebar-tab:0:s:split"));
    assert!(!has(&rt, "sidebar-tab:0:s:single"));
    assert!(rt.state.session_collapsed(0, "s"), "still collapsed");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn the_session_menu_collapses_and_expands_while_tabs_are_listed() {
    let (mut rt, _rx) = listing();
    rt.update(|s, _| s.session_menu(0, "other".into(), (40., 120.)));
    let labels: Vec<String> = rt.state.entries().iter().map(|e| e.label.clone()).collect();
    assert!(
        labels.contains(&"Collapse session".to_owned()),
        "{labels:?}"
    );
    let row = labels.iter().position(|l| l == "Collapse session").unwrap();
    rt.update(|s, tx| {
        s.select_row(row);
        s.submit(tx);
    });
    settle(&mut rt);
    assert!(rt.state.session_collapsed(0, "other"));
    assert!(rt.state.panel.is_none());
    rt.update(|s, _| s.session_menu(0, "other".into(), (40., 120.)));
    assert!(
        rt.state
            .entries()
            .iter()
            .any(|e| e.label == "Expand session")
    );
    // Without tabs in the sidebar there is nothing to fold.
    rt.update(|s, tx| s.close_panel(tx));
    rt.update(|s, _| s.set_tab_position(TabPosition::Top));
    rt.update(|s, _| s.session_menu(0, "other".into(), (40., 120.)));
    assert!(
        !rt.state
            .entries()
            .iter()
            .any(|e| e.label.ends_with(" session") && e.label.starts_with("Expand"))
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn an_ended_session_is_forgotten() {
    let (mut rt, _rx) = listing();
    click(&mut rt, "session-disclosure:0:other");
    settle(&mut rt);
    assert!(rt.state.session_collapsed(0, "other"));
    rt.update(|s, _| {
        s.hosts[0]
            .model
            .sessions
            .retain(|x| x.session_id != "other");
        s.sync_collapsed_sessions(0);
    });
    assert!(rt.state.settings.collapsed_sessions.is_empty());
    std::fs::remove_file(&rt.state.settings_path).ok();
}
