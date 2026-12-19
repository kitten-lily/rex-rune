//! The sidebar's Sessions | Activity switch: By state's lists without moving tabs.
use super::activity_sidebar_tests::{key, sample, settle};
use super::pane_verb_tests::framed_terminal;
use super::*;
use rex_rune::settings::{SidebarView, TabPosition};

/// Press the switch's segment that reads `label`.
fn pick(rt: &mut Runtime<Workspace>, label: &str) {
    let r = rt
        .elements()
        .into_iter()
        .find(|e| {
            !e.exiting
                && e.key.as_deref().is_some_and(|k| k.starts_with("segment"))
                && e.label.as_deref() == Some(label)
        })
        .unwrap_or_else(|| panic!("missing segment {label}"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2., r[1] + r[3] / 2.);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

fn top_with_sessions() -> (Runtime<Workspace>, Vec<flume::Receiver<HostCommand>>) {
    let (mut ws, rx) = sample();
    ws.set_tab_position(TabPosition::Top);
    ws.settings.interface.sidebar_activity = false;
    let mut rt = runtime_at(ws, (1024., 740.));
    settle(&mut rt);
    (rt, rx)
}

#[test]
fn activity_lists_by_state_and_keeps_toolbar_tabs_under_top() {
    let (mut ws, rx) = sample();
    ws.set_tab_position(TabPosition::Top);
    ws.settings.interface.sidebar_activity = false;
    let (sender, sent) = flume::unbounded();
    let _term = framed_terminal(&mut ws, "front", &sender, b"$ ok");
    let mut rt = runtime_at(ws, (1024., 740.));
    settle(&mut rt);
    assert_eq!(
        element_text(&rt, "sidebar-heading"),
        ["Sessions", "Activity"]
    );
    assert!(has(&rt, "tab-track"));
    let blocked = key(&rt.state, "blocked");
    assert!(!has(&rt, &blocked));

    pick(&mut rt, "Activity");
    assert_eq!(rt.state.settings.tab_position(), TabPosition::Top);
    assert_eq!(rt.state.settings.sidebar_view, SidebarView::Activity);
    assert!(rt.state.by_state() && rt.state.activity_sidebar());
    assert!(has(&rt, "tab-track"), "tabs stay in the toolbar");
    assert!(has(&rt, &blocked), "a reporting pane gets an Activity row");
    assert!(has(&rt, "sidebar-activity-eye"));

    // The eye still shows All Tabs, and the segment says so.
    click(&mut rt, "sidebar-activity-eye");
    settle(&mut rt);
    assert_eq!(
        element_text(&rt, "sidebar-heading"),
        ["Sessions", "All Tabs"]
    );
    assert!(has(&rt, "machines"));
    assert_eq!(rt.state.settings.tab_position(), TabPosition::Top);

    pick(&mut rt, "Sessions");
    assert_eq!(rt.state.settings.sidebar_view, SidebarView::Sessions);
    assert_eq!(rt.state.settings.tab_position(), TabPosition::Top);
    assert!(!rt.state.by_state());
    assert!(!has(&rt, "sidebar-activity-eye"));
    assert!(has(&rt, "tab-track"));

    // Switching reads nothing new: By state projects what the sweep already has.
    assert!(rx[0].is_empty());
    assert!(sent.is_empty());
}

#[test]
fn sessions_leaves_by_state_for_sidebar_and_activity_comes_back_to_it() {
    let (ws, _rx) = sample();
    let mut rt = runtime_at(ws, (1024., 740.));
    settle(&mut rt);
    assert_eq!(rt.state.settings.tab_position(), TabPosition::ByState);
    assert_eq!(
        element_text(&rt, "sidebar-heading"),
        ["Sessions", "Activity"]
    );

    pick(&mut rt, "Sessions");
    assert_eq!(rt.state.settings.tab_position(), TabPosition::Sidebar);
    assert!(!rt.state.by_state());

    pick(&mut rt, "Activity");
    assert_eq!(rt.state.settings.tab_position(), TabPosition::Sidebar);
    assert!(rt.state.activity_sidebar());
}

#[test]
fn the_eye_command_opens_activity_without_leaving_top() {
    let (mut rt, _rx) = top_with_sessions();
    rt.update(|ws, tx| ws.toggle_sidebar_activity(tx));
    settle(&mut rt);
    assert_eq!(rt.state.settings.tab_position(), TabPosition::Top);
    assert_eq!(rt.state.settings.sidebar_view, SidebarView::Activity);
    assert!(rt.state.activity_sidebar());
}

#[test]
fn a_closed_sidebar_opens_on_the_chosen_view() {
    let (mut rt, _rx) = top_with_sessions();
    rt.update(|ws, _| ws.toggle_sidebar());
    settle(&mut rt);
    assert!(!rt.state.by_state());
    rt.update(|ws, tx| ws.set_sidebar_view(SidebarView::Activity, tx));
    settle(&mut rt);
    assert!(rt.state.sidebar.is_open() && rt.state.activity_sidebar());
}
