//! Claiming the panes on screen again after the server refused a claim (#13).
use super::*;
use rex_rune::connection::LocalTab;

/// The split tab (`block:b`, `block:c`) on screen in a focused window, its host's model in the
/// shared connection model so `Workspace::sync` reads it as a host worker's wake would.
fn claiming() -> (Workspace, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = tabbed_workspace("split");
    let model = ws.hosts[0].model.clone();
    *ws.hosts[0].connection.model.lock().unwrap() = model;
    ws.window_focused = true;
    ws.sync(0, &mut rune::Tx::default());
    (ws, rx)
}

fn claims(rx: &flume::Receiver<HostCommand>) -> Vec<Vec<String>> {
    rx.try_iter()
        .filter_map(|command| match command {
            HostCommand::Claim { blocks, .. } => Some(blocks),
            _ => None,
        })
        .collect()
}

fn blocks(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|b| (*b).to_owned()).collect()
}

/// The host worker reports `refused` left unclaimed, and wakes the window.
fn refuse(ws: &mut Workspace, refused: &[&str]) {
    ws.hosts[0]
        .connection
        .model
        .lock()
        .unwrap()
        .claim_failures
        .extend(blocks(refused));
    ws.sync(0, &mut rune::Tx::default());
}

fn show(ws: &mut Workspace, window: &str, index: usize) {
    ws.hosts[0]
        .connection
        .model
        .lock()
        .unwrap()
        .local_tabs
        .insert(
            "s".into(),
            LocalTab {
                window_id: window.into(),
                index,
                choice_seq: 0,
            },
        );
    ws.sync(0, &mut rune::Tx::default());
}

#[test]
fn a_refused_claim_is_asked_for_once_more_then_left_until_the_window_comes_forward() {
    let (mut ws, rx) = claiming();
    assert_eq!(claims(&rx), [blocks(&["block:b", "block:c"])]);
    refuse(&mut ws, &["block:b", "block:c"]);
    assert_eq!(
        claims(&rx),
        [blocks(&["block:b", "block:c"])],
        "the panes still on screen are claimed again"
    );
    // Refused again on an unchanged layout: no loop of claims, one per wake.
    refuse(&mut ws, &["block:b", "block:c"]);
    ws.sync(0, &mut rune::Tx::default());
    assert!(claims(&rx).is_empty());
    ws.window_focus(false);
    ws.window_focus(true);
    assert_eq!(claims(&rx), [blocks(&["block:b", "block:c"])]);
}

#[test]
fn a_refusal_for_one_pane_asks_again_for_that_pane_alone() {
    let (mut ws, rx) = claiming();
    claims(&rx);
    refuse(&mut ws, &["block:c"]);
    assert_eq!(claims(&rx), [blocks(&["block:c"])]);
}

#[test]
fn a_refusal_after_switching_tabs_leaves_the_old_tab_alone() {
    let (mut ws, rx) = claiming();
    claims(&rx);
    // The window moves to the other tab before the refusal for the split tab arrives.
    show(&mut ws, "single", 0);
    assert_eq!(claims(&rx), [blocks(&["block:a"])]);
    refuse(&mut ws, &["block:b", "block:c"]);
    assert!(
        claims(&rx).is_empty(),
        "panes no longer on screen are not claimed"
    );
    // Back on the split tab, its panes are claimed as any newly shown pane is.
    show(&mut ws, "split", 1);
    assert_eq!(claims(&rx), [blocks(&["block:b", "block:c"])]);
}

#[test]
fn a_refusal_while_unfocused_waits_for_the_window_to_come_forward() {
    let (mut ws, rx) = claiming();
    claims(&rx);
    ws.window_focus(false);
    refuse(&mut ws, &["block:b", "block:c"]);
    assert!(claims(&rx).is_empty(), "an unfocused window claims nothing");
    ws.window_focus(true);
    assert_eq!(claims(&rx), [blocks(&["block:b", "block:c"])]);
}

#[test]
fn a_new_connection_claims_the_panes_on_screen_again() {
    let (mut ws, rx) = claiming();
    claims(&rx);
    ws.sync(0, &mut rune::Tx::default());
    assert!(claims(&rx).is_empty(), "claimed once per focus");
    ws.hosts[0]
        .connection
        .model
        .lock()
        .unwrap()
        .connection_epoch += 1;
    ws.sync(0, &mut rune::Tx::default());
    assert_eq!(claims(&rx), [blocks(&["block:b", "block:c"])]);
}

/// A pane another program splits into the split tab on screen.
fn split_in(ws: &mut Workspace, block: &str) {
    let mut shared = ws.hosts[0].connection.model.lock().unwrap();
    let view = shared.views.get_mut("s").unwrap();
    let tab = view
        .windows
        .iter_mut()
        .find(|w| w.window_id.as_deref() == Some("split"))
        .unwrap();
    tab.layers[0].blocks.push(
        serde_json::from_value(
            serde_json::json!({"block_id": block, "creator_name": "com.superlogical.terminal"}),
        )
        .unwrap(),
    );
    drop(shared);
    ws.sync(0, &mut rune::Tx::default());
}

fn idle(ws: &mut Workspace) {
    ws.last_input = std::time::Instant::now() - super::super::workspace::CLAIM_IDLE;
}

fn pointer_at(ws: &mut Workspace, x: f32, y: f32) {
    let mut point = rune::PointerEvent::default();
    point.x = x;
    point.y = y;
    super::super::toolbar_reveal::pointer(ws, point, &mut rune::Tx::default());
}

#[test]
fn an_unattended_window_leaves_panes_that_appear_to_a_client_in_use() {
    let (mut ws, rx) = claiming();
    claims(&rx);
    // Focused as far as the desktop says, but nobody has used it for CLAIM_IDLE: another
    // computer's window, say, while its person works at this one.
    idle(&mut ws);
    split_in(&mut ws, "block:d");
    assert!(claims(&rx).is_empty(), "an idle window takes no new pane");
    // Someone moves the pointer in it: the pane is this window's to size.
    pointer_at(&mut ws, 40., 40.);
    ws.sync(0, &mut rune::Tx::default());
    assert_eq!(claims(&rx), [blocks(&["block:d"])]);
}

#[test]
fn a_pointer_that_did_not_move_is_not_use() {
    let (mut ws, rx) = claiming();
    claims(&rx);
    pointer_at(&mut ws, 40., 40.);
    idle(&mut ws);
    // Told again of the pointer where it rests, as the layout changes under it.
    pointer_at(&mut ws, 40., 40.);
    split_in(&mut ws, "block:d");
    assert!(claims(&rx).is_empty());
}

#[test]
fn coming_forward_claims_even_after_a_long_idle() {
    let (mut ws, rx) = claiming();
    claims(&rx);
    idle(&mut ws);
    ws.window_focus(false);
    ws.window_focus(true);
    assert_eq!(claims(&rx), [blocks(&["block:b", "block:c"])]);
}
