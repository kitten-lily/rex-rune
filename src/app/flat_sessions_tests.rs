//! The sidebar's flat session list (Settings → Interface → Session list → Flat).
use super::*;
use rex_rune::settings::{HostFilter, SessionList};

/// Three hosts: two connected (the second collapsed), one offline.
fn flat_workspace() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let mut ws = workspace_hosts(3);
    let rx = (0..3).map(|i| capture_host(&mut ws, i)).collect();
    for (i, ids) in [&["a", "b"][..], &["c"], &["d"]].into_iter().enumerate() {
        ws.hosts[i].model.connected = i < 2;
        ws.hosts[i].model.sessions = ids.iter().map(|id| session(id)).collect();
    }
    ws.hosts[0].model.selected = Some("a".into());
    ws.settings.hosts[1].collapsed = true;
    ws.settings.sidebar_sessions = SessionList::Flat;
    ws.sidebar.toggle();
    (ws, rx)
}

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
}

fn rect(rt: &Runtime<Workspace>, key: &str) -> [f32; 4] {
    super::pane_verb_tests::rect(rt, key)
}

fn latest(rx: &flume::Receiver<HostCommand>) -> Option<Vec<String>> {
    rx.try_iter()
        .filter_map(|c| match c {
            HostCommand::PrefetchViews(ids) => {
                let mut ids: Vec<_> = ids.into_iter().collect();
                ids.sort();
                Some(ids)
            }
            _ => None,
        })
        .last()
}

#[test]
fn the_flat_session_list_names_hosts_only_while_two_are_connected() {
    let (ws, _rx) = flat_workspace();
    let mut rt = runtime(ws);
    settle(&mut rt);
    for key in ["host:0", "host:1", "host:2", "session:2:d"] {
        assert!(!has(&rt, key), "{key} is not listed");
    }
    let rows = ["session:0:a", "session:0:b", "session:1:c"].map(|k| rect(&rt, k)[1]);
    assert!(
        rows[0] < rows[1] && rows[1] < rows[2],
        "host order: {rows:?}"
    );
    assert!(has(&rt, "session-host:0:a") && has(&rt, "session-host:1:c"));
    rt.update(|s, _| s.hosts[1].model.connected = false);
    settle(&mut rt);
    assert!(!has(&rt, "session:1:c"));
    assert!(has(&rt, "session:0:a") && !has(&rt, "session-host:0:a"));
    rt.update(|s, _| s.set_session_list(SessionList::ByHost));
    settle(&mut rt);
    assert!(
        has(&rt, "host:1") && !has(&rt, "session:1:c"),
        "still collapsed"
    );
    assert_eq!(
        Settings::load(&rt.state.settings_path)
            .unwrap()
            .sidebar_sessions,
        SessionList::ByHost
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn a_long_host_prefix_shortens_before_the_session_name() {
    let (mut ws, _rx) = flat_workspace();
    ws.settings.hosts[0].label = "a-rather-long-build-machine-name".into();
    ws.hosts[0].model.sessions = vec![
        session("a"),
        session("a-session-name-too-long-to-fit-anywhere"),
    ];
    let mut rt = runtime(ws);
    settle(&mut rt);
    let host = |rt: &Runtime<Workspace>, id: &str| rect(rt, &format!("session-host:0:{id}"))[2];
    let name = |rt: &Runtime<Workspace>, id: &str| rect(rt, &format!("session-label:0:{id}"))[2];
    let full = rune::text::advance(
        "A-RATHER-LONG-BUILD-MACHINE-NAME",
        crate::app::theme::label_caps(),
    );
    assert!(host(&rt, "a") < full, "the prefix is cut");
    assert!(
        name(&rt, "a") >= rune::text::advance("a", crate::app::theme::medium(13.)) - 0.5,
        "a short name stays whole"
    );
    let least = rune::text::advance("A-R…", crate::app::theme::label_caps()).ceil();
    let long = "a-session-name-too-long-to-fit-anywhere";
    assert!((host(&rt, long) - least).abs() < 0.5, "down to its minimum");
    assert!(name(&rt, long) < rune::text::advance(long, crate::app::theme::ui(13.)));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn the_flat_list_loads_tabs_of_collapsed_hosts() {
    let (mut ws, rx) = flat_workspace();
    ws.set_vertical_tabs(true);
    assert_eq!(
        latest(&rx[1]),
        Some(vec!["c".to_owned()]),
        "collapsed, but listed"
    );
    ws.set_session_list(SessionList::ByHost);
    assert_eq!(latest(&rx[1]), Some(vec![]));
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn auto_lists_by_host_until_the_filter_leaves_one_host() {
    let (mut ws, rx) = flat_workspace();
    ws.settings.sidebar_sessions = SessionList::Auto;
    ws.set_vertical_tabs(true);
    assert!(
        latest(&rx[1]).unwrap_or_default().is_empty(),
        "collapsed under By host"
    );
    let mut rt = runtime(ws);
    settle(&mut rt);
    for key in ["host:0", "host:1", "host:2"] {
        assert!(has(&rt, key), "{key} has a header");
    }
    let only = rt.state.settings.hosts[0].endpoint.clone();
    rt.update(|s, _| {
        s.settings.sidebar_host_filter = HostFilter::Selected([only].into());
        s.sync_prefetch();
    });
    settle(&mut rt);
    assert!(!has(&rt, "host:0") && has(&rt, "session:0:a"), "flat");
    assert!(!has(&rt, "session-host:0:a"), "one host is not named");
    rt.update(|s, _| {
        s.settings.sidebar_host_filter = HostFilter::Online;
        s.sync_prefetch();
    });
    settle(&mut rt);
    assert!(has(&rt, "host:1"), "two online hosts: by host");
    assert!(!has(&rt, "host:2"), "the offline host is filtered out");
    rt.update(|s, _| {
        s.hosts[1].model.connected = false;
        s.sync_prefetch();
    });
    settle(&mut rt);
    assert!(
        !has(&rt, "host:0") && !has(&rt, "host:1"),
        "one online: flat"
    );
    assert!(has(&rt, "session:0:a"));
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn auto_loads_tabs_of_a_collapsed_host_when_it_is_the_only_one() {
    let (mut ws, rx) = flat_workspace();
    ws.settings.sidebar_sessions = SessionList::Auto;
    ws.active = 1;
    ws.settings.sidebar_host_filter = HostFilter::Selected(Default::default());
    ws.set_vertical_tabs(true);
    assert_eq!(latest(&rx[1]), Some(vec!["c".to_owned()]));
    ws.settings.sidebar_host_filter = HostFilter::All;
    ws.sync_prefetch();
    assert_eq!(latest(&rx[1]), Some(vec![]));
    std::fs::remove_file(&ws.settings_path).ok();
}
