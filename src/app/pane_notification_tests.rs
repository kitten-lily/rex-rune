//! Desktop notifications follow each pane (`pane_news`), and clicking one focuses its pane.
use super::*;
use rex_rune::connection::activity::ProgramState::*;

fn panes(ws: &Workspace) -> Vec<(String, Option<String>)> {
    ws.outbox
        .iter()
        .map(|n| (n.summary.clone(), n.pane.clone()))
        .collect()
}

#[test]
fn a_pane_finishing_beside_one_still_working_is_news_while_its_tab_says_working() {
    let (mut ws, _rx) = tabbed_workspace("single");
    ws.track_activity(0);
    set_activity(&mut ws, "block:b", &[("", record(Working, true))]);
    set_activity(&mut ws, "block:c", &[("", record(Working, true))]);
    set_activity(&mut ws, "block:b", &[("", record(Done, true))]);
    assert_eq!(
        panes(&ws),
        [("claude · Done".into(), Some("block:b".into()))]
    );
    let note = &ws.outbox[0];
    assert_eq!(
        note.target.as_ref().unwrap().window.as_deref(),
        Some("split")
    );
    // The tab keeps its most pressing pane's word.
    let model = &ws.hosts[0].model;
    let split = &model.views["s"].windows[1];
    assert_eq!(
        super::super::activity::tab_activity(model, split).state,
        Working
    );
    assert!(!ws.unseen("split"));

    set_activity(&mut ws, "block:c", &[("", record(Done, true))]);
    assert_eq!(ws.outbox.len(), 2);
    assert_eq!(ws.outbox[1].pane.as_deref(), Some("block:c"));
    assert!(ws.unseen("split"), "the tab is Done now");
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn finishing_is_announced_once_until_the_pane_works_again() {
    let (mut ws, _rx) = tabbed_workspace("single");
    ws.track_activity(0);
    set_activity(&mut ws, "block:b", &[("", record(Working, true))]);
    // The working record goes away: that is the finish.
    set_activity(&mut ws, "block:b", &[]);
    assert_eq!(ws.outbox.len(), 1);
    // A Done record after it, or one cleared and sent again, is the same finish.
    set_activity(&mut ws, "block:b", &[("", record(Done, true))]);
    set_activity(&mut ws, "block:b", &[]);
    set_activity(&mut ws, "block:b", &[("", record(Done, true))]);
    assert_eq!(ws.outbox.len(), 1);
    // New work makes the next finish news again.
    set_activity(&mut ws, "block:b", &[("", record(Working, true))]);
    set_activity(&mut ws, "block:b", &[("", record(Done, true))]);
    assert_eq!(ws.outbox.len(), 2);
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn a_queried_done_is_already_announced_and_a_returning_pane_starts_over() {
    let (mut ws, _rx) = tabbed_workspace("single");
    set_activity(&mut ws, "block:b", &[("", record(Done, false))]);
    set_activity(&mut ws, "block:b", &[]);
    set_activity(&mut ws, "block:b", &[("", record(Done, true))]);
    assert!(ws.outbox.is_empty(), "the queried Done was already true");

    // The pane leaves its tab and comes back: a new baseline, so a live question is news.
    let windows = &mut ws.hosts[0].model.views.get_mut("s").unwrap().windows;
    let split = windows.remove(1);
    ws.track_activity(0);
    ws.hosts[0]
        .model
        .views
        .get_mut("s")
        .unwrap()
        .windows
        .push(split);
    set_activity(&mut ws, "block:b", &[("", record(Blocked, true))]);
    assert_eq!(ws.outbox.len(), 1);
    std::fs::remove_file(&ws.settings_path).ok();
}

#[test]
fn clicking_a_notification_focuses_its_pane_or_shows_its_tab_when_the_pane_closed() {
    let (mut ws, _rx) = tabbed_workspace("single");
    ws.track_activity(0);
    set_activity(&mut ws, "block:c", &[("", record(Working, true))]);
    set_activity(&mut ws, "block:c", &[("", record(Done, true))]);
    let note = ws.outbox[0].clone();
    let mut tx = rune::Tx::default();
    ws.open_note(
        note.target.clone().unwrap(),
        note.pane.clone(),
        None,
        &mut tx,
    );
    let pending = ws.navigation.pending.as_ref().expect("going to the tab");
    assert_eq!(
        pending.pane.as_ref().map(|p| p.block.as_str()),
        Some("block:c"),
        "then to its pane"
    );
    assert!(ws.notices.is_empty());

    let (mut ws, _rx) = tabbed_workspace("single");
    ws.track_activity(0);
    ws.open_note(
        note.target.clone().unwrap(),
        Some("block:gone".into()),
        None,
        &mut tx,
    );
    let pending = ws.navigation.pending.as_ref().expect("going to the tab");
    assert!(pending.pane.is_none());
    assert!(
        ws.notices
            .iter()
            .any(|n| n.text == "That pane has closed. Showing its tab.")
    );
    std::fs::remove_file(&ws.settings_path).ok();
}
