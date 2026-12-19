//! Settings → Notifications → Replace with activity dots: the opt-in Working word drawn as
//! three pulsing dots, on pills, session and host rows, sidebar tab rows and the switcher.
use super::working_word_tests::{element, fixture, working};
use super::*;

fn dots_on(ws: &mut Workspace) {
    ws.settings.notifications.show_working_in_tabs = true;
    ws.settings.notifications.working_dots = true;
}

/// Three dots and no text under `key`, named for assistive technology as the word was.
fn dots(rt: &Runtime<Workspace>, key: &str) -> Option<String> {
    let mark = element(rt, key)?;
    // The mark and its three dots.
    let parts = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains(key))
        .count();
    (mark.text.is_none() && parts >= 4).then(|| mark.label.unwrap_or_default())
}

#[test]
fn dots_take_the_working_words_place_on_pills_and_session_rows() {
    let (mut ws, _rx) = fixture();
    dots_on(&mut ws);
    working(&mut ws, "block:b");
    working(&mut ws, "block:build");
    let rt = runtime(ws);
    assert_eq!(dots(&rt, "tab-word:split").as_deref(), Some("Working"));
    assert_eq!(
        element(&rt, "tab:split").and_then(|e| e.label),
        Some("dev · Working".into()),
        "the pill is still named for its state"
    );
    assert_eq!(
        dots(&rt, "session-word:0:other").as_deref(),
        Some("Working: build")
    );
    std::fs::remove_file(&rt.state.settings_path).ok();

    let (mut ws, _rx) = fixture();
    ws.settings.vertical_tabs = true;
    dots_on(&mut ws);
    working(&mut ws, "block:b");
    let rt = runtime(ws);
    assert_eq!(
        dots(&rt, "sidebar-tab-working:0:split").as_deref(),
        Some("Working")
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn dots_need_working_in_tabs_and_never_replace_another_word() {
    let (mut ws, _rx) = fixture();
    ws.settings.notifications.working_dots = true;
    working(&mut ws, "block:b");
    let rt = runtime(ws);
    assert!(
        element(&rt, "tab-word:split").is_none(),
        "Working in tabs is off"
    );
    std::fs::remove_file(&rt.state.settings_path).ok();

    let (mut ws, _rx) = fixture();
    dots_on(&mut ws);
    working(&mut ws, "block:build");
    let host = ws.hosts[0].id;
    ws.unseen_done.insert((host, "agent".into()));
    let rt = runtime(ws);
    let done = element(&rt, "session-word:0:other").expect("the row's word");
    assert_eq!(done.text.as_deref(), Some("Done"), "Done stays a word");
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn the_switcher_and_a_collapsed_host_follow_the_same_rule() {
    use rex_rune::settings::NotificationsConfig;
    let mut n = NotificationsConfig {
        show_working_in_tabs: true,
        working_dots: true,
        ..Default::default()
    };
    assert!(super::super::activity::dots_for(&n, "Working"));
    assert!(!super::super::activity::dots_for(&n, "Done"));
    n.show_in_tabs = false;
    assert!(!super::super::activity::dots_for(&n, "Working"));

    let (mut ws, _rx) = fixture();
    dots_on(&mut ws);
    working(&mut ws, "block:b");
    ws.settings.hosts[0].collapsed = true;
    let rt = runtime(ws);
    assert!(dots(&rt, "host-word:0").is_some());
    std::fs::remove_file(&rt.state.settings_path).ok();
}

#[test]
fn the_setting_is_off_by_default_and_omitted_until_turned_on() {
    let settings = rex_rune::settings::Settings::default();
    assert!(!settings.notifications.working_dots);
    let saved = serde_json::to_value(&settings).unwrap();
    assert!(saved["notifications"].get("working_dots").is_none());
    let mut on = settings.clone();
    on.notifications.working_dots = true;
    let saved = serde_json::to_value(&on).unwrap();
    assert_eq!(saved["notifications"]["working_dots"], true);
}

#[test]
fn the_switcher_draws_dots_for_a_working_session() {
    let (mut ws, _rx) = fixture();
    dots_on(&mut ws);
    working(&mut ws, "block:build");
    ws.picker(true);
    let rt = runtime(ws);
    let row_parts = |text: bool| {
        rt.elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.path.contains("entry:")
                    && e.path.contains(":dots")
                    && (e.text.as_deref() == Some("Working")) == text
            })
            .count()
    };
    assert!(row_parts(false) >= 4, "the dots and their mark");
    assert_eq!(row_parts(true), 0);
    assert!(
        !rt.elements().into_iter().any(|e| !e.exiting
            && e.path.contains("entry:")
            && e.text.as_deref() == Some("Working")),
        "no Working word left in the switcher"
    );
    std::fs::remove_file(&rt.state.settings_path).ok();
}
