//! Layout and input contracts shared by all three docked sidebar modes.
use super::activity_list_tests::fixture;
use super::pane_verb_tests::rect;
use super::tab_icon_tests::element;
use super::*;
use crate::app::theme;
use rex_rune::settings::{ChromeTheme, MutedTab, TabPosition};

fn settle(rt: &mut Runtime<Workspace>) {
    for _ in 0..45 {
        rt.frame(1. / 60.);
    }
}

#[test]
fn overflowing_rails_keep_both_insets_the_thumb_and_the_saved_width() {
    for chrome in ["midnight", "s2-dark", "catppuccin_latte"] {
        for (size, saved, expected) in [
            ((640., 480.), 360., 200.),
            ((1024., 700.), 236., 236.),
            ((1280., 800.), 360., 360.),
        ] {
            let (mut ws, _rx) = tabbed_workspace("single");
            ws.chrome.palette = theme::palette_of(&ChromeTheme::from_id(chrome));
            ws.sidebar.set_open(true);
            ws.sidebar.drag_to(saved);
            ws.hosts[0]
                .model
                .sessions
                .extend((0..32).map(|i| session(&format!("extra-{i}"))));
            let mut rt = runtime_at(ws, size);
            settle(&mut rt);
            let [left, top, w, h] = rect(&rt, "sidebar");
            assert_eq!(w, expected, "{chrome} {size:?}");
            assert_eq!(rt.state.sidebar.width(), saved);
            assert_eq!(rt.state.area[0], left + w);
            assert_eq!(
                element(&rt, "sidebar").fill,
                theme::rgb(rt.state.chrome.palette.surface_rail)
            );
            let [x, _, width, _] = rect(&rt, "session:0:s");
            assert_eq!([x - left, left + w - x - width], [8., 8.]);
            let [_, y, _, footer] = rect(&rt, "sidebar-footer");
            assert_eq!([footer, y + footer], [38., top + h]);
            assert!(has(&rt, "sidebar-thumb"));
            // The paint-time live rect is relative to the scroller.
            let [x, y, width, height] = rt.state.sidebar_fx.thumb.get();
            let [sx, _, sw, sh] = rect(&rt, "sidebar-list");
            assert_eq!([x, width], [sw - 6., 4.]);
            assert!(height >= 16. && height < sh && y >= 0. && y + height <= sh);
            assert!(sx + x + width <= left + w);
            rt.update(|s, _| s.hosts[0].model.sessions.truncate(1));
            settle(&mut rt);
            assert!(!has(&rt, "sidebar-thumb"));
        }
    }
}

#[test]
fn dragging_back_to_the_constrained_edge_restores_the_saved_width() {
    let (mut ws, _rx) = tabbed_workspace("single");
    ws.sidebar.set_open(true);
    ws.sidebar.drag_to(360.);
    ws.save();
    let mut rt = runtime(ws);
    settle(&mut rt);
    assert_eq!(rect(&rt, "sidebar")[2], 360.);
    rt.set_viewport((700., 600.), 1.);
    settle(&mut rt);
    assert_eq!(rect(&rt, "sidebar")[2], 260.);
    let [left, top, width, _] = rect(&rt, "sidebar-edge");
    let (x, y) = (left + width / 2., top + 120.);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 20., y);
    settle(&mut rt);
    assert_eq!(rect(&rt, "sidebar")[2], 240.);
    rt.pointer_move(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert_eq!(rect(&rt, "sidebar")[2], 260.);
    assert_eq!(rt.state.sidebar.width(), 360.);
    assert_eq!(relaunch(&rt.state).sidebar.width(), 360.);
    rt.set_viewport((640., 480.), 1.);
    settle(&mut rt);
    let [left, top, width, _] = rect(&rt, "sidebar-edge");
    let (x, y) = (left + width / 2., top + 120.);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 1., y);
    rt.pointer_up(x - 1., y);
    settle(&mut rt);
    assert_eq!(rect(&rt, "sidebar")[2], 200.);
    assert_eq!(relaunch(&rt.state).sidebar.width(), 360.);
    rt.set_viewport((1024., 700.), 1.);
    settle(&mut rt);
    assert_eq!(rect(&rt, "sidebar")[2], 360.);
}

#[test]
fn host_create_button_keeps_the_whole_accessible_name() {
    let (mut ws, _rx) = tabbed_workspace("single");
    ws.settings.hosts[0].label = "Build · prod".into();
    ws.sidebar.set_open(true);
    let mut rt = runtime_at(ws, (640., 480.));
    for mode in [TabPosition::Top, TabPosition::ByState] {
        rt.update(|s, _| s.set_tab_position(mode));
        settle(&mut rt);
        let button = element(&rt, "host-new-session:0");
        assert_eq!(button.label.as_deref(), Some("New session on Build · prod"));
        assert_eq!(button.help, button.label);
    }
}

#[test]
fn current_rows_share_a_flat_fill_and_vertical_tabs_have_one_guide_per_session() {
    let (mut ws, _rx) = tabbed_workspace("single");
    ws.hosts[0].model.sessions.push(session("other"));
    ws.sidebar.set_open(true);
    let mut rt = runtime_at(ws, (640., 480.));
    let check = |rt: &Runtime<Workspace>, key: &str, height| {
        let row = element(rt, key);
        let fill = element(rt, "sidebar-current");
        assert_eq!(row.rect[3], height);
        assert_eq!(row.radius, 8.);
        assert_eq!(fill.rect, row.rect);
        assert_eq!(fill.radius, 8.);
        assert_eq!(fill.fill, theme::tint(0.10));
        assert_eq!(fill.border_color, Some(theme::border_strong()));
    };
    settle(&mut rt);
    // Hosts, sessions and tabs share one row height.
    check(&rt, "session:0:s", 32.);
    assert_eq!(rect(&rt, "host:0")[3], 32.);
    rt.update(|s, _| s.set_tab_position(TabPosition::Sidebar));
    settle(&mut rt);
    check(&rt, "sidebar-tab:0:s:single", 32.);
    let heading = rect(&rt, "session:0:s");
    let first = rect(&rt, "sidebar-tab:0:s:single");
    let last = rect(&rt, "sidebar-tab:0:s:split");
    assert_eq!(heading[3], 32.);
    assert_eq!(rect(&rt, "host:0")[3], 32.);
    assert_eq!(first[0] - heading[0], 14.);
    assert_eq!(
        rect(&rt, "sidebar-guide:0:s"),
        [heading[0] + 11.5, first[1], 1., 66.]
    );
    assert_eq!(rect(&rt, "session:0:other")[1] - last[1] - last[3], 8.);
    assert!(!has(&rt, "sidebar-guide:0:other"));
    rt.update(|s, _| s.set_tab_position(TabPosition::ByState));
    settle(&mut rt);
    let key = crate::app::terminals::terminal_key(rt.state.hosts[0].id, "s", "single");
    check(&rt, &key, 44.);
    assert_eq!(element_text(&rt, "sidebar-session-count"), ["2 terminals"]);
}

#[test]
fn collapsed_and_offline_summaries_only_read_the_cache() {
    let (mut ws, rx) = fixture();
    ws.sidebar.set_open(true);
    ws.settings.hosts[0].collapsed = true;
    ws.hosts[1].model.connected = false;
    let bells = ws.unseen_bells.clone();
    let done = ws.unseen_done.clone();
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    assert_eq!(element_text(&rt, "host-count:0"), ["3"]);
    assert_eq!(element_text(&rt, "host-word:0"), ["Needs approval"]);
    assert_eq!(
        rect(&rt, "sidebar-host-icon:0")[0],
        rect(&rt, "sidebar-host-icon:1")[0]
    );
    let [x, _, width, _] = rect(&rt, "host-word:0");
    assert!(rect(&rt, "host-count:0")[0] >= x + width + 6.);
    assert_eq!(element_text(&rt, "host-offline:1"), ["Offline"]);
    assert!(has(&rt, "session:1:s") && !has(&rt, "session-word:1:other"));
    let header = rect(&rt, "host:1");
    let retry = rect(&rt, "retry-host:1");
    assert!(
        retry[3] >= 24. && retry[1] >= header[1] && retry[1] + retry[3] <= header[1] + header[3]
    );
    rt.update(|s, _| {
        s.settings.muted_tabs.push(MutedTab {
            endpoint: s.settings.hosts[0].endpoint.clone(),
            session: "s".into(),
            window: "blocked".into(),
        })
    });
    settle(&mut rt);
    assert_eq!(element_text(&rt, "host-word:0"), ["Error"]);
    click(&mut rt, "host-disclosure:1");
    settle(&mut rt);
    assert!(has(&rt, "retry-host:1") && !has(&rt, "session:1:s"));
    assert_eq!(rt.state.unseen_bells, bells);
    assert_eq!(rt.state.unseen_done, done);
    assert!(rx.iter().all(flume::Receiver::is_empty));
    click(&mut rt, "retry-host:1");
    assert!(matches!(rx[1].try_recv(), Ok(HostCommand::Reconnect)));
    assert!(rx.iter().all(flume::Receiver::is_empty));
}

#[test]
fn offline_names_and_counts_dim_only_outside_the_current_row() {
    let (mut ws, _rx) = fixture();
    ws.chrome.palette = theme::palette_of(&ChromeTheme::from_id("catppuccin_latte"));
    ws.sidebar.set_open(true);
    for host in &mut ws.hosts {
        host.model.connected = false;
    }
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    let p = &rt.state.chrome.palette;
    let (current, stale) = (theme::rgb(p.muted_on_rail), theme::rgb(p.stale_on_rail));
    assert_ne!(current, stale);
    for (host, expected) in [(0, current), (1, stale)] {
        let prefix = format!("{}/", element(&rt, &format!("session:{host}:s")).path);
        let name = rt
            .elements()
            .into_iter()
            .find(|e| e.path.starts_with(&prefix) && e.text.as_deref() == Some("s-label"))
            .unwrap();
        assert_eq!(name.text_color, Some(expected));
        assert_eq!(
            element(&rt, &format!("session-count:{host}:s")).text_color,
            Some(expected)
        );
    }
    rt.update(|s, _| s.set_tab_position(TabPosition::Sidebar));
    settle(&mut rt);
    assert_eq!(
        element(&rt, "sidebar-tab-name:0:s:front").text_color,
        Some(current)
    );
    assert_eq!(
        element(&rt, "sidebar-tab-name:0:s:blocked").text_color,
        Some(stale)
    );
}

#[test]
fn by_state_hint_fits_inside_the_narrow_rail() {
    let (mut ws, _rx) = fixture();
    ws.set_tab_position(TabPosition::ByState);
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    let [left, _, width, _] = rect(&rt, "sidebar");
    let hint = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("More terminals below"))
        .unwrap();
    let [x, _, w, _] = hint.rect;
    assert!(hint.truncate && !hint.text_cut);
    assert!(x >= left + 12. && x + w <= left + width - 12.);
}

#[test]
fn list_popups_clip_their_contents_but_not_their_shadows() {
    for activity in [true, false] {
        let (mut ws, _rx) = fixture();
        if activity {
            ws.show_activity();
        } else {
            ws.picker(false);
        }
        let mut rt = runtime_at(ws, (640., 480.));
        settle(&mut rt);
        let frame = element(&rt, "menu-surface");
        assert!(!frame.clips);
        let pose = rt.presented_pose("menu-surface").unwrap();
        assert!(
            pose.shadows()
                .iter()
                .any(|s| !s.inset && (!activity || [s.x, s.y, s.blur] == [0., 10., 26.]))
        );
        let body = element(&rt, "menu-content");
        assert!(body.clips && body.path.starts_with(&format!("{}/", frame.path)));
        assert_eq!(body.radius, 12.);
        assert_eq!(body.rect, frame.rect);
        for key in ["popup-search", "results-scroll"] {
            assert!(
                element(&rt, key)
                    .path
                    .starts_with(&format!("{}/", body.path))
            );
        }
    }
}

#[test]
fn only_the_sidebar_search_anchors_to_the_rail_and_dismissal_returns_all_terminal_keys() {
    for mode in [TabPosition::Top, TabPosition::Sidebar, TabPosition::ByState] {
        let (mut ws, _rx) = tabbed_workspace("single");
        ws.sidebar.set_open(true);
        ws.set_tab_position(mode);
        let (tx, rx) = flume::unbounded();
        live_terminal(&mut ws, "block:a", &tx);
        let mut rt = runtime_at(ws, (640., 480.));
        settle(&mut rt);
        let field = rect(&rt, "session-search");
        click(&mut rt, "session-search");
        settle(&mut rt);
        let menu = rect(&rt, "menu-surface");
        if mode == TabPosition::ByState {
            assert!(matches!(
                rt.state.panel.as_ref().unwrap().kind,
                PanelKind::Terminals
            ));
        } else {
            assert_eq!(menu[0], field[0]);
            assert_eq!(
                menu[1],
                field[1] + field[3] + crate::app::popups::CONTROL_GAP
            );
        }
        assert!(menu[1] + menu[3] <= 480.);
        press(&mut rt, Key::Escape);
        settle(&mut rt);
        assert!(rt.state.panel.is_none());
        assert!(sent_keys(&rx).is_empty());
        for key in [Key::Tab, Key::Text(" ".into()), Key::Enter] {
            press(&mut rt, key.clone());
            assert_eq!(focused(&rt), None, "{mode:?} {key:?}");
            assert_eq!(sent_keys(&rx).len(), 1, "{mode:?} {key:?}");
        }
        if mode != TabPosition::ByState {
            rt.update(|s, _| s.switch_or_find());
            settle(&mut rt);
            assert!(rect(&rt, "menu-surface")[1] < menu[1]);
        }
    }
}

fn vertical_tabs_two_sessions() -> (Workspace, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = tabbed_workspace("single");
    let mut other = ws.hosts[0].model.views["s"].clone();
    other.session_id = Some("other".into());
    other.active_window_id = Some("other-first".into());
    for (window, (id, label, block)) in other.windows.iter_mut().zip([
        ("other-first", "editor", "block:o1"),
        ("other-second", "server-logs", "block:o2"),
    ]) {
        window.window_id = Some(id.into());
        window.label = Some(label.into());
        window.focused_block_id = Some(block.into());
    }
    ws.hosts[0].model.sessions.push(session("other"));
    ws.hosts[0].model.views.insert("other".into(), other);
    ws.set_tab_position(TabPosition::Sidebar);
    (ws, rx)
}

#[test]
fn new_tab_moves_to_sidebar_session_rows_only_when_tabs_are_sidebar_exclusive() {
    for unified in [false, true] {
        let (mut ws, _rx) = vertical_tabs_two_sessions();
        ws.unified_title = unified;
        let mut rt = runtime_at(ws, (1024., 700.));
        if unified {
            rt.set_chrome_insets(super::title_row_tests::lights(76.));
        }
        settle(&mut rt);

        // Sidebar tab position with open sidebar and keep_tabs_in_toolbar off:
        // `+` lives on connected session rows and is removed from the toolbar.
        assert!(!has(&rt, "new-tab"), "unified={unified}");
        assert!(has(&rt, "session-new-tab:0:s"), "unified={unified}");
        assert!(has(&rt, "session-new-tab:0:other"), "unified={unified}");

        // Every inline `+` and vertical-tab `x` aligns on the same vertical center axis.
        let center_x = |rt: &Runtime<Workspace>, key: &str| {
            let [x, _, w, _] = rect(rt, key);
            x + w / 2.
        };
        let rail_axis = center_x(&rt, "new-session");
        assert!(
            !has(&rt, "sidebar-tab-close:0:s:split"),
            "unified={unified}"
        );
        for key in [
            "host-new-session:0",
            "session-new-tab:0:s",
            "session-new-tab:0:other",
            "sidebar-tab-close:0:s:single",
        ] {
            assert!(
                (center_x(&rt, key) - rail_axis).abs() < 0.5,
                "unified={unified}: {key} center {} != rail axis {rail_axis}",
                center_x(&rt, key)
            );
        }
        let split_row = rect(&rt, "sidebar-tab:0:s:split");
        rt.pointer_move(split_row[0] + 20., split_row[1] + split_row[3] / 2.);
        settle(&mut rt);
        assert!(
            (center_x(&rt, "sidebar-tab-close:0:s:split") - rail_axis).abs() < 0.5,
            "unified={unified}: hovered inactive close center != rail axis {rail_axis}"
        );
        rt.pointer_move(500., 300.);
        settle(&mut rt);

        // Labels name the target session; only the active session includes the global shortcut.
        let active_btn = element(&rt, "session-new-tab:0:s");
        assert_eq!(active_btn.label.as_deref(), Some("New tab in s-label"));
        assert!(
            active_btn
                .help
                .as_deref()
                .is_some_and(|h| h.starts_with("New tab in s-label · ")),
            "active session tooltip includes shortcut: {:?}",
            active_btn.help
        );
        let other_btn = element(&rt, "session-new-tab:0:other");
        assert_eq!(other_btn.label.as_deref(), Some("New tab in other-label"));
        assert_eq!(other_btn.help.as_deref(), Some("New tab in other-label"));

        // Toolbar commands and settings sit directly adjacent with no dead 34 pt gap.
        let commands = rect(&rt, "commands");
        let settings = rect(&rt, "settings");
        let expected_gap = if unified { 6. } else { 0. };
        assert!(
            (settings[0] - (commands[0] + commands[2]) - expected_gap).abs() < 0.5,
            "unified={unified}: commands={commands:?} settings={settings:?}"
        );

        // keep_tabs_in_toolbar restores toolbar `+` while session rows keep theirs.
        rt.update(|s, _| s.settings.interface.keep_tabs_in_toolbar = true);
        settle(&mut rt);
        assert!(has(&rt, "new-tab"), "unified={unified}");
        assert!(has(&rt, "session-new-tab:0:s"), "unified={unified}");

        // Collapsing the sidebar brings tabs and `+` back to the toolbar.
        rt.update(|s, _| {
            s.settings.interface.keep_tabs_in_toolbar = false;
            s.toggle_sidebar();
        });
        settle(&mut rt);
        assert!(has(&rt, "new-tab"), "unified={unified}");
        assert!(!has(&rt, "session-new-tab:0:s"), "unified={unified}");

        // Reopening sidebar hides toolbar `+` again.
        rt.update(|s, _| s.toggle_sidebar());
        settle(&mut rt);
        assert!(!has(&rt, "new-tab"), "unified={unified}");
        assert!(has(&rt, "session-new-tab:0:s"), "unified={unified}");

        // Collapsing the active host hides its session rows, so toolbar `+` returns until expanded.
        click(&mut rt, "host-disclosure:0");
        settle(&mut rt);
        assert!(rt.state.settings.hosts[0].collapsed, "unified={unified}");
        assert!(has(&rt, "new-tab"), "unified={unified}");
        assert!(!has(&rt, "session-new-tab:0:s"), "unified={unified}");
        click(&mut rt, "host-disclosure:0");
        settle(&mut rt);
        assert!(!rt.state.settings.hosts[0].collapsed, "unified={unified}");
        assert!(!has(&rt, "new-tab"), "unified={unified}");
        assert!(has(&rt, "session-new-tab:0:s"), "unified={unified}");

        // Horizontal tabs keep `+` in the toolbar and omit it on session rows.
        rt.update(|s, _| s.set_tab_position(TabPosition::Top));
        settle(&mut rt);
        assert!(has(&rt, "new-tab"), "unified={unified}");
        assert!(!has(&rt, "session-new-tab:0:s"), "unified={unified}");

        // By state has no session rows, so `+` stays in the toolbar.
        rt.update(|s, _| s.set_tab_position(TabPosition::ByState));
        settle(&mut rt);
        assert!(has(&rt, "new-tab"), "unified={unified}");
        assert!(!has(&rt, "session-new-tab:0:s"), "unified={unified}");

        // Disconnected hosts omit session `+` and tab close buttons.
        rt.update(|s, _| {
            s.set_tab_position(TabPosition::Sidebar);
            s.hosts[0].model.connected = false;
        });
        settle(&mut rt);
        assert!(!has(&rt, "session-new-tab:0:s"), "unified={unified}");
        assert!(
            !has(&rt, "sidebar-tab-close:0:s:single"),
            "unified={unified}"
        );
    }
}

#[test]
fn clicking_sidebar_session_new_tab_creates_tab_in_that_session() {
    let (ws, rx) = vertical_tabs_two_sessions();
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    requests(&rx);

    // Active session: opens a new tab inheriting the focused pane's cwd.
    click(&mut rt, "session-new-tab:0:s");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].1, "s");
    assert_eq!(sent[0].2["cwd_from"], "block:a");
    assert_eq!(rt.state.model().selected.as_deref(), Some("s"));

    // Inactive session: opens a new tab in `other` without switching active session.
    click(&mut rt, "session-new-tab:0:other");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].1, "other");
    assert_eq!(sent[0].2["cwd_from"], "block:o1");
    assert_eq!(
        rt.state.model().selected.as_deref(),
        Some("s"),
        "clicking + on another session does not switch away from the active session"
    );
}

#[test]
fn clicking_sidebar_session_new_tab_preserves_copy_mode_for_background_session() {
    use super::pane_verb_tests::framed_terminal;

    let (mut ws, rx) = vertical_tabs_two_sessions();
    let (sender, _sent) = flume::unbounded();
    framed_terminal(&mut ws, "block:a", &sender, b"$ hello world\r\n$ ");
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    rt.update(|s, tx| s.enter_copy_mode(tx));
    settle(&mut rt);
    assert!(rt.state.in_copy_mode());
    requests(&rx);

    // Background session `+` keeps copy mode alive on the foreground pane.
    click(&mut rt, "session-new-tab:0:other");
    settle(&mut rt);
    assert!(
        rt.state.in_copy_mode(),
        "creating a tab in a background session must not leave copy mode"
    );
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].1, "other");

    // Active session `+` routes through new_tab_on_screen and exits copy mode.
    click(&mut rt, "session-new-tab:0:s");
    settle(&mut rt);
    assert!(!rt.state.in_copy_mode());
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].1, "s");
}

#[test]
fn clicking_sidebar_session_new_tab_in_workspace_uses_bound_slot_window() {
    use crate::app::navigation::Visit;
    use rex_rune::slots::SplitAxis;

    let (mut ws, rx) = vertical_tabs_two_sessions();
    ws.settings.experimental.multi_server_workspaces = true;
    let host_id = ws.hosts[0].id;
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    // Split into two workspace slots: slot 0 shows `other` on `other-second` (while
    // `model.active_window_id("other")` is `other-first`), and slot 1 is focused on `s`.
    rt.update(|s, tx| {
        s.open_in_split(
            Visit {
                host: host_id,
                session: "other".into(),
                window: Some("other-second".into()),
            },
            SplitAxis::Horizontal,
            tx,
        );
        let s_slot = s
            .slots
            .leaves
            .iter()
            .find(|slot| slot.session.as_deref() == Some("s"))
            .unwrap()
            .id;
        s.focus_slot(s_slot, tx);
    });
    settle(&mut rt);
    assert!(rt.state.slots.in_workspace());
    assert!(has(&rt, "new-tab"));
    requests(&rx);

    // Non-focused bound slot's session uses that slot's window (`other-second` -> `block:o2`),
    // not the server's default active window (`other-first` -> `block:o1`).
    click(&mut rt, "session-new-tab:0:other");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].1, "other");
    assert_eq!(sent[0].2["cwd_from"], "block:o2");

    // Focused slot's session routes through new_tab_on_screen using the focused slot's pane.
    click(&mut rt, "session-new-tab:0:s");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.new_window");
    assert_eq!(sent[0].1, "s");
    assert_eq!(sent[0].2["cwd_from"], "block:a");
}

#[test]
fn clicking_vertical_tab_close_closes_inactive_tab_without_switching_to_it() {
    use rex_rune::settings::interface::CloseConfirm;

    let (ws, rx) = vertical_tabs_two_sessions();
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    requests(&rx);

    // Inactive tab close button is unmounted until hovered, and hovering does not shift
    // the row's name or icon.
    assert!(!has(&rt, "sidebar-tab-close:0:s:split"));
    let name_before = rect(&rt, "sidebar-tab-name:0:s:split");
    let icon_before = rect(&rt, "sidebar-tab-icon:0:s:split");
    let row_rect = rect(&rt, "sidebar-tab:0:s:split");
    rt.pointer_move(row_rect[0] + 20., row_rect[1] + row_rect[3] / 2.);
    settle(&mut rt);
    assert!(has(&rt, "sidebar-tab-close:0:s:split"));
    assert_eq!(rect(&rt, "sidebar-tab-name:0:s:split"), name_before);
    assert_eq!(rect(&rt, "sidebar-tab-icon:0:s:split"), icon_before);

    // Accessible name identifies the tab being closed.
    let close_el = element(&rt, "sidebar-tab-close:0:s:split");
    assert_eq!(close_el.label.as_deref(), Some("Close dev"));

    // Clicking close on inactive tab `split` opens confirmation without switching away from `single`.
    click(&mut rt, "sidebar-tab-close:0:s:split");
    settle(&mut rt);
    assert_eq!(
        rt.state.model().active_window_id("s"),
        Some("single"),
        "active tab stayed on single"
    );
    assert!(
        rx.try_iter().next().is_none(),
        "no Navigate or close sent before confirmation"
    );
    let panel = rt.state.panel.as_ref().expect("close confirmation");
    assert!(matches!(
        &panel.kind,
        PanelKind::Confirm { method, payload, .. }
            if method == "session.close_window" && payload["window_id"] == "split"
    ));
    assert!(has(&rt, "tab-target:split"));
    assert!(
        focused(&rt).is_some_and(|path| path.ends_with("cancel-close")),
        "Keep running keeps focus by default"
    );
    click(&mut rt, "confirm-close");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.close_window");
    assert_eq!(sent[0].1, "s");
    assert_eq!(sent[0].2["window_id"], "split");

    // Closing a tab on another session keeps the active session and tab untouched.
    let other_second = rect(&rt, "sidebar-tab:0:other:other-second");
    rt.pointer_move(
        other_second[0] + 20.,
        other_second[1] + other_second[3] / 2.,
    );
    settle(&mut rt);
    click(&mut rt, "sidebar-tab-close:0:other:other-second");
    settle(&mut rt);
    assert_eq!(rt.state.model().selected.as_deref(), Some("s"));
    assert_eq!(rt.state.model().active_window_id("s"), Some("single"));
    click(&mut rt, "confirm-close");
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.close_window");
    assert_eq!(sent[0].1, "other");
    assert_eq!(sent[0].2["window_id"], "other-second");

    // With CloseConfirm::Never, clicking close on an inactive tab closes directly via HumanClose::Tab.
    rt.update(|s, _| s.settings.interface.close_confirm = CloseConfirm::Never);
    settle(&mut rt);
    let other_first = rect(&rt, "sidebar-tab:0:other:other-first");
    rt.pointer_move(other_first[0] + 20., other_first[1] + other_first[3] / 2.);
    settle(&mut rt);
    click(&mut rt, "sidebar-tab-close:0:other:other-first");
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert_eq!(rt.state.model().selected.as_deref(), Some("s"));
    let sent = requests(&rx);
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, "session.close_window");
    assert_eq!(sent[0].1, "other");
    assert_eq!(sent[0].2["window_id"], "other-first");

    // Single-tab session still uses the normal tab-close confirmation and never closes the window.
    rt.update(|s, _| {
        s.settings.interface.close_confirm = CloseConfirm::Always;
        s.hosts[0]
            .model
            .views
            .get_mut("s")
            .unwrap()
            .windows
            .truncate(1);
    });
    settle(&mut rt);
    click(&mut rt, "sidebar-tab-close:0:s:single");
    settle(&mut rt);
    assert!(matches!(
        rt.state.panel.as_ref().map(|p| &p.kind),
        Some(PanelKind::Confirm { method, payload, .. })
            if method == "session.close_window" && payload["window_id"] == "single"
    ));
    assert!(rt.state.window_presses.is_empty());
}

#[test]
fn narrow_vertical_tabs_truncate_titles_without_clipping_activity_or_close_button() {
    use rex_rune::connection::activity::{BlockedKind, ProgramState, StatusRecord};

    let (mut ws, _rx) = vertical_tabs_two_sessions();
    ws.hosts[0].model.views.get_mut("s").unwrap().windows[0].label =
        Some("extremely-long-tab-title-for-narrow-sidebar-truncation".into());
    ws.hosts[0].model.views.get_mut("s").unwrap().windows[1].label =
        Some("deployment-pipeline-monitor".into());
    ws.hosts[0].model.activity.insert(
        "block:b".into(),
        [(
            String::new(),
            StatusRecord {
                state: ProgramState::Blocked,
                kind: Some(BlockedKind::Permission),
                live: true,
                ..Default::default()
            },
        )]
        .into(),
    );
    ws.settings.muted_tabs.push(MutedTab {
        endpoint: ws.settings.hosts[0].endpoint.clone(),
        session: "other".into(),
        window: "other-first".into(),
    });
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    assert_eq!(rect(&rt, "sidebar")[2], 200.);

    for (session, id) in [
        ("s", "single"),
        ("s", "split"),
        ("other", "other-first"),
        ("other", "other-second"),
    ] {
        let row = rect(&rt, &format!("sidebar-tab:0:{session}:{id}"));
        let name_before = rect(&rt, &format!("sidebar-tab-name:0:{session}:{id}"));
        rt.pointer_move(row[0] + 16., row[1] + row[3] / 2.);
        settle(&mut rt);
        let name = rect(&rt, &format!("sidebar-tab-name:0:{session}:{id}"));
        assert_eq!(name, name_before, "{session}:{id}: hover shifted title");
        let close = rect(&rt, &format!("sidebar-tab-close:0:{session}:{id}"));
        assert!(
            name[0] >= row[0] && name[0] + name[2] <= close[0] + 0.5,
            "{session}:{id}: name={name:?} close={close:?}"
        );
        assert!(
            close[0] >= row[0] && close[0] + close[2] <= row[0] + row[2] + 0.5,
            "{session}:{id}: close={close:?} row={row:?}"
        );
    }
    let split_row = rect(&rt, "sidebar-tab:0:s:split");
    rt.pointer_move(split_row[0] + 16., split_row[1] + split_row[3] / 2.);
    settle(&mut rt);
    let word = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Needs approval"))
        .unwrap();
    let split_close = rect(&rt, "sidebar-tab-close:0:s:split");
    assert!(
        word.rect[0] >= split_row[0] && word.rect[0] + word.rect[2] <= split_close[0] + 0.5,
        "word={:?} close={split_close:?}",
        word.rect
    );
    let muted_row = rect(&rt, "sidebar-tab:0:other:other-first");
    rt.pointer_move(muted_row[0] + 16., muted_row[1] + muted_row[3] / 2.);
    settle(&mut rt);
    let muted = rect(&rt, "tab-muted:other-first");
    let muted_close = rect(&rt, "sidebar-tab-close:0:other:other-first");
    assert!(
        muted[0] + muted[2] <= muted_close[0] + 0.5,
        "muted={muted:?} close={muted_close:?}"
    );
}

#[test]
fn narrow_five_icon_status_row_uses_hover_swap_close_and_keeps_shortcut_help() {
    use rex_rune::{connection::activity::TerminalProgress, keymap::Overrides};
    use serde_json::json;

    let _families = rune::text::with_families("Inter", "Inter");
    let (mut ws, _rx) = tabbed_workspace("split");
    super::tab_icon_tests::five_programs(&mut ws);
    ws.settings.interface.tab_icon_count = 5;
    ws.set_tab_position(TabPosition::Sidebar);
    ws.hosts[0]
        .model
        .progress
        .insert("block:c".into(), TerminalProgress::Paused(Some(42)));
    ws.settings.shortcut_file.overrides =
        Overrides::parse(&json!([{"keys": "ctrl+b>x", "action": "client.tab.close"}]));
    ws.local_keymap = crate::app::actions::resolve(&ws.settings.shortcut_file.overrides);
    ws.keymap_generation += 1;

    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    assert_eq!(rect(&rt, "sidebar")[2], 200.);

    // At rest in hover-swap mode: no close button covers the visible status word, and all 5
    // icons plus the status word stay whole inside the 200 pt rail.
    assert!(!has(&rt, "sidebar-tab-close:0:s:split"));
    for i in 0..5 {
        let key = if i == 0 {
            "sidebar-tab-icon:0:s:split".to_owned()
        } else {
            format!("sidebar-tab-icon:0:s:split:{i}")
        };
        assert!(has(&rt, &key), "missing {key}");
    }
    let row = rect(&rt, "sidebar-tab:0:s:split");
    let word = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Paused 42%"))
        .unwrap();
    assert!(
        word.rect[0] >= row[0] && word.rect[0] + word.rect[2] <= row[0] + row[2],
        "word={:?} row={row:?}",
        word.rect
    );
    // Hovering the row mounts the pinned close button at the trailing edge and preserves the
    // active tab's `client.tab.close` shortcut hint in its tooltip.
    rt.pointer_move(row[0] + 16., row[1] + row[3] / 2.);
    settle(&mut rt);
    let close = element(&rt, "sidebar-tab-close:0:s:split");
    assert!(
        close.rect[0] >= row[0] && close.rect[0] + close.rect[2] <= row[0] + row[2] + 0.5,
        "close={:?} row={row:?}",
        close.rect
    );
    assert_eq!(close.help.as_deref(), Some("Close dev · Ctrl B, X"));
}

#[test]
fn touch_tapping_unrevealed_close_area_selects_tab_instead_of_closing() {
    use rex_rune::connection::activity::TerminalProgress;
    use rune::TouchPhase::{Ended, Started};

    let nav_targets = |rx: &flume::Receiver<HostCommand>| -> Vec<(String, Option<String>)> {
        rx.try_iter()
            .filter_map(|c| match c {
                HostCommand::Navigate {
                    session, window, ..
                } => Some((session, window)),
                HostCommand::Close { .. } => panic!("touch tap unexpectedly closed tab"),
                _ => None,
            })
            .collect()
    };

    // 1. Tapping the trailing edge of an unhovered inactive vertical tab selects it.
    let (ws, rx) = vertical_tabs_two_sessions();
    let mut rt = runtime_at(ws, (1024., 700.));
    settle(&mut rt);
    nav_targets(&rx);
    assert!(!has(&rt, "sidebar-tab-close:0:s:split"));
    let split_row = rect(&rt, "sidebar-tab:0:s:split");
    let (tx, ty) = (
        split_row[0] + split_row[2] - 12.,
        split_row[1] + split_row[3] / 2.,
    );
    rt.touch(1, Started, tx, ty, 0.0);
    rt.touch(1, Ended, tx, ty, 0.05);
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert_eq!(nav_targets(&rx), [("s".into(), Some("split".into()))]);

    // 2. Tapping the visible status word in narrow 5-icon `overlay_close` mode selects the tab,
    //    both unhovered and even if a prior pointer hover revealed the close button.
    let _families = rune::text::with_families("Inter", "Inter");
    let (mut ws, rx) = tabbed_workspace("single");
    super::tab_icon_tests::five_programs(&mut ws);
    ws.settings.interface.tab_icon_count = 5;
    ws.set_tab_position(TabPosition::Sidebar);
    ws.hosts[0]
        .model
        .progress
        .insert("block:c".into(), TerminalProgress::Paused(Some(42)));
    let mut rt = runtime_at(ws, (640., 480.));
    settle(&mut rt);
    nav_targets(&rx);
    assert!(!has(&rt, "sidebar-tab-close:0:s:split"));
    let word = rt
        .elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some("Paused 42%"))
        .unwrap()
        .rect;
    let (wx, wy) = (word[0] + word[2] - 8., word[1] + word[3] / 2.);
    rt.touch(2, Started, wx, wy, 1.0);
    rt.touch(2, Ended, wx, wy, 1.05);
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert_eq!(nav_targets(&rx), [("s".into(), Some("split".into()))]);

    // Even after hovering reveals `sidebar-tab-close` on an unrevealed-at-rest row, a touch tap
    // on it still selects the tab rather than closing it.
    let split_row = rect(&rt, "sidebar-tab:0:s:split");
    rt.pointer_move(split_row[0] + 16., split_row[1] + split_row[3] / 2.);
    settle(&mut rt);
    assert!(has(&rt, "sidebar-tab-close:0:s:split"));
    let close = rect(&rt, "sidebar-tab-close:0:s:split");
    let (cx, cy) = (close[0] + close[2] / 2., close[1] + close[3] / 2.);
    rt.touch(3, Started, cx, cy, 2.0);
    rt.touch(3, Ended, cx, cy, 2.05);
    settle(&mut rt);
    assert!(rt.state.panel.is_none());
    assert_eq!(nav_targets(&rx), [("s".into(), Some("split".into()))]);
}

#[test]
fn toolbar_budget_reclaims_new_tab_width_when_tabs_move_to_sidebar() {
    use super::key_mode_tests::{ctrl, with_download, with_modes};
    use rune::PhysicalKeyCode as Code;

    for unified in [false, true] {
        let (mut ws, _rx) = vertical_tabs_two_sessions();
        ws.unified_title = unified;
        ws.settings.experimental.multi_server_workspaces = true;
        with_modes(&mut ws, false);
        with_download(&mut ws);
        let mut rt = runtime_at(ws, (640., 480.));
        if unified {
            rt.set_chrome_insets(super::title_row_tests::lights(76.));
        }
        settle(&mut rt);
        ctrl(&mut rt, Code::KeyL, 'l');
        ctrl(&mut rt, Code::KeyB, 'b');
        settle(&mut rt);

        assert!(!has(&rt, "new-tab"), "unified={unified}");
        assert!(rect(&rt, "title-drag")[2] >= 47.5, "unified={unified}");
        let mut keys: Vec<_> = [
            "toggle-sidebar",
            "identity",
            "title",
            "mode-chip",
            "pending-sequence",
            "download-chip",
            "title-drag",
            "workspace-split",
            "commands",
            "settings",
            "close-app",
            "pane-actions:block:a",
        ]
        .into_iter()
        .filter(|k| has(&rt, k))
        .map(|k| (k, rect(&rt, k)))
        .filter(|(_, r)| r[1] < 40.)
        .collect();
        keys.sort_by(|a, b| a.1[0].total_cmp(&b.1[0]));
        let mut end = if unified { 84. } else { 0. };
        for (k, [x, y, w, h]) in &keys {
            assert!(
                *x >= end - 0.5 && *w > 0. && x + w <= 640.5 && *y >= 0. && y + h <= 40.5,
                "unified={unified} {k} overlaps or clips: {keys:?}"
            );
            end = x + w;
        }
    }
}

#[test]
#[ignore = "real-font capture"]
fn vertical_tabs_sidebar_controls_draw() {
    use super::pane_verb_tests::{Camera, framed_terminal, studio};
    use rex_rune::connection::activity::{BlockedKind, ProgramState, StatusRecord};

    let Some(mut camera) = Camera::new() else {
        return;
    };
    let (mut ws, _rx) = vertical_tabs_two_sessions();
    ws.hosts[0].model.sessions[0].label = "kylver-de".into();
    ws.hosts[0].model.sessions[1].label = "staging-api".into();
    ws.hosts[0].model.views.get_mut("s").unwrap().label = Some("kylver-de".into());
    ws.hosts[0].model.views.get_mut("s").unwrap().windows[0].label = Some("Shell".into());
    ws.hosts[0].model.views.get_mut("s").unwrap().windows[1].label =
        Some("build-and-deploy-release".into());
    ws.hosts[0].model.activity.insert(
        "block:b".into(),
        [(
            String::new(),
            StatusRecord {
                state: ProgramState::Blocked,
                kind: Some(BlockedKind::Permission),
                live: true,
                ..Default::default()
            },
        )]
        .into(),
    );
    ws.unseen_done
        .insert((ws.hosts[0].id, "other-first".into()));
    ws.settings.muted_tabs.push(MutedTab {
        endpoint: ws.settings.hosts[0].endpoint.clone(),
        session: "other".into(),
        window: "other-second".into(),
    });
    let (sender, _sent) = flume::unbounded();
    framed_terminal(
        &mut ws,
        "block:a",
        &sender,
        b"$ cargo test --locked\r\nrunning 42 tests\r\ntest result: ok.\r\n\r\n$ ",
    );

    let mut rt = studio(ws, (1024., 700.), Env::new(true, 1.), true);
    rt.poll = Some(crate::app::poll);
    settle(&mut rt);
    camera.snap(&mut rt, "vertical-tabs-default");

    // Hover an inactive tab row (not yet over its close button).
    let split_row = rect(&rt, "sidebar-tab:0:s:split");
    rt.pointer_move(split_row[0] + 24., split_row[1] + split_row[3] / 2.);
    settle(&mut rt);
    camera.snap(&mut rt, "vertical-tabs-hover-row");

    // Hover directly over the inactive tab's close button.
    let split_close = rect(&rt, "sidebar-tab-close:0:s:split");
    rt.pointer_move(
        split_close[0] + split_close[2] / 2.,
        split_close[1] + split_close[3] / 2.,
    );
    settle(&mut rt);
    camera.snap(&mut rt, "vertical-tabs-hover-close");

    // Hover over the session row's `+` button.
    let plus = rect(&rt, "session-new-tab:0:s");
    rt.pointer_move(plus[0] + plus[2] / 2., plus[1] + plus[3] / 2.);
    settle(&mut rt);
    camera.snap(&mut rt, "vertical-tabs-hover-new-tab");

    // Narrow 640x480 viewport (200 pt sidebar).
    rt.pointer_move(500., 300.);
    rt.set_viewport((640., 480.), 1.);
    settle(&mut rt);
    camera.snap(&mut rt, "vertical-tabs-narrow-640");

    // Keep tabs in toolbar restores `+` in toolbar alongside horizontal tabs.
    rt.set_viewport((1024., 700.), 1.);
    rt.update(|s, _| s.settings.interface.keep_tabs_in_toolbar = true);
    settle(&mut rt);
    camera.snap(&mut rt, "vertical-tabs-keep-in-toolbar");

    // Light theme check (Catppuccin Latte).
    rt.update(|s, _| {
        s.settings.interface.keep_tabs_in_toolbar = false;
        s.chrome.palette = theme::palette_of(&ChromeTheme::from_id("catppuccin_latte"));
    });
    settle(&mut rt);
    let other_row = rect(&rt, "sidebar-tab:0:other:other-first");
    rt.pointer_move(other_row[0] + 24., other_row[1] + other_row[3] / 2.);
    settle(&mut rt);
    let other_close = rect(&rt, "sidebar-tab-close:0:other:other-first");
    rt.pointer_move(
        other_close[0] + other_close[2] / 2.,
        other_close[1] + other_close[3] / 2.,
    );
    settle(&mut rt);
    camera.snap(&mut rt, "vertical-tabs-light-hover-close");
}
