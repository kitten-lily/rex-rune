//! Activity entries that programs publish (#11): consent, sender isolation, leases, rows,
//! deduplication against pane rows, and clicks routed back to the publisher.
use super::remote_tests::code;
use super::*;
use crate::app::{
    actions,
    activity_list::{ActivityGroup, RowTarget, activity_groups},
    provided::{EntryKey, MAX_ENTRIES, PUT, WITHDRAW},
    workspace::HostId,
};
use rex_rune::connection::{
    activate::{Outcome as Answer, Request as Click},
    activity::{ProgramState, StatusRecord},
    perform::{Outcome, Pending, Request},
};
use rex_rune::settings::ActivityGrouping;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn from(client: &str, action: &str, args: Value) -> Pending {
    Pending {
        epoch: 0,
        received: Instant::now(),
        request: serde_json::from_value::<Request>(json!({
            "call_id": "1", "action": action, "args": args,
            "requester": {"client_id": client, "info": {"name": "axel"},
                          "principal": {"display": "uid 1000"}}
        }))
        .unwrap(),
    }
}

fn put(id: &str, state: &str) -> Value {
    json!({"provider": "axel", "id": id, "title": format!("Thread {id}"), "state": state,
           "activatable": true})
}

/// Send one request and return its reply.
fn perform(ws: &mut Workspace, rx: &flume::Receiver<HostCommand>, pending: Pending) -> Outcome {
    ws.remote_perform(0, pending, &mut rune::Tx::default());
    super::remote_tests::reply(rx)
}

fn allowed() -> (Workspace, flume::Receiver<HostCommand>) {
    let (mut ws, rx) = tabbed_workspace("single");
    ws.toggle_activity_from_programs(0);
    assert!(ws.activity_from_programs(0));
    (ws, rx)
}

fn groups(ws: &Workspace, show_idle: bool) -> Vec<ActivityGroup> {
    let hosts: Vec<_> = ws
        .hosts
        .iter()
        .zip(&ws.settings.hosts)
        .map(|(h, c)| (h.id, c.label.as_str(), &h.model))
        .collect();
    activity_groups(
        &hosts,
        &ws.unseen_panes,
        &ws.allowed_provided(),
        ActivityGrouping::Priority,
        show_idle,
        false,
    )
}

fn names(ws: &Workspace) -> Vec<(String, Vec<String>)> {
    groups(ws, false)
        .into_iter()
        .map(|g| (g.title, g.rows.into_iter().map(|r| r.name).collect()))
        .collect()
}

fn key(id: &str, publisher: &str) -> EntryKey {
    EntryKey {
        host: HostId(0),
        publisher: publisher.into(),
        provider: "axel".into(),
        id: id.into(),
    }
}

#[test]
fn programs_are_refused_until_the_person_allows_them_and_told_once() {
    let (mut ws, rx) = tabbed_workspace("single");
    // Remote control does not allow it either.
    ws.settings.hosts[0].remote_control = true;
    for _ in 0..2 {
        code(
            perform(&mut ws, &rx, from("cli:axel", PUT, put("t1", "working"))),
            "refused",
        );
    }
    assert!(ws.provided.entries.is_empty());
    let notices: Vec<_> = ws.notices.iter().map(|n| n.text.as_str()).collect();
    assert_eq!(notices.len(), 1, "{notices:?}");
    assert!(notices[0].contains("Activity from programs"), "{notices:?}");

    ws.toggle_activity_from_programs(0);
    assert_eq!(
        perform(&mut ws, &rx, from("cli:axel", PUT, put("t1", "working"))),
        Outcome::Performed
    );
    assert_eq!(ws.provided.entries.len(), 1);
    // Turning it off drops the host's entries at once and saves nothing about them.
    ws.toggle_activity_from_programs(0);
    assert!(ws.provided.entries.is_empty());
    assert!(ws.settings.activity_from_programs.is_empty());
}

#[test]
fn a_put_shows_a_row_and_a_renewal_updates_it_in_place() {
    let (mut ws, rx) = allowed();
    for (id, state) in [("t1", "working"), ("t2", "working")] {
        assert_eq!(
            perform(&mut ws, &rx, from("cli:axel", PUT, put(id, state))),
            Outcome::Performed
        );
    }
    assert_eq!(
        names(&ws),
        [(
            "Working".to_owned(),
            vec!["Thread t1".to_owned(), "Thread t2".to_owned()]
        )]
    );
    // t1 asks a question: it moves to Needs you; a renewal keeps the put order.
    perform(&mut ws, &rx, from("cli:axel", PUT, put("t1", "blocked")));
    perform(&mut ws, &rx, from("cli:axel", PUT, put("t2", "working")));
    assert_eq!(
        names(&ws),
        [
            ("Needs you".to_owned(), vec!["Thread t1".to_owned()]),
            ("Working".to_owned(), vec!["Thread t2".to_owned()]),
        ]
    );
    let row = &groups(&ws, false)[0].rows[0];
    assert_eq!(row.target, RowTarget::Provided(key("t1", "cli:axel")));
    assert!(row.detail.starts_with("axel"), "{}", row.detail);
    assert_eq!(row.from.as_deref(), Some("axel (uid 1000)"));
    assert!(!row.inert);

    // Done is unseen once; renewing Done keeps it unseen until clicked, then seen for good.
    perform(&mut ws, &rx, from("cli:axel", PUT, put("t2", "done")));
    assert_eq!(names(&ws)[1].0, "Done");
    ws.activate_provided(&key("t2", "cli:axel"));
    perform(&mut ws, &rx, from("cli:axel", PUT, put("t2", "done")));
    assert_eq!(names(&ws)[1].0, "Finished");
}

#[test]
fn entries_belong_to_the_client_that_put_them() {
    let (mut ws, rx) = allowed();
    perform(&mut ws, &rx, from("cli:axel", PUT, put("t1", "working")));
    // Another client with the same provider name and entry ID gets its own entry.
    perform(&mut ws, &rx, from("cli:other", PUT, put("t1", "blocked")));
    assert_eq!(ws.provided.entries.len(), 2);
    assert_eq!(
        ws.provided.entries[&key("t1", "cli:axel")].state,
        ProgramState::Working
    );
    // And it can't withdraw the first one's, by ID or all at once.
    for args in [
        json!({"provider": "axel", "id": "t1"}),
        json!({"provider": "axel"}),
    ] {
        assert_eq!(
            perform(&mut ws, &rx, from("cli:other", WITHDRAW, args)),
            Outcome::Performed
        );
    }
    assert_eq!(
        ws.provided.entries.keys().cloned().collect::<Vec<_>>(),
        [key("t1", "cli:axel")]
    );
    perform(
        &mut ws,
        &rx,
        from(
            "cli:axel",
            WITHDRAW,
            json!({"provider": "axel", "id": "t1"}),
        ),
    );
    assert!(ws.provided.entries.is_empty());
    assert!(names(&ws).is_empty());
    // A request Rex sent without a client ID changes nothing.
    code(
        perform(&mut ws, &rx, from("", PUT, put("t1", "working"))),
        "bad_request",
    );
}

#[test]
fn malformed_puts_and_withdraws_are_refused_before_anything_changes() {
    let (mut ws, rx) = allowed();
    let base = put("t1", "working");
    let mut cases = Vec::new();
    for (k, v) in [
        ("provider", json!("")),
        ("provider", json!("has space")),
        ("id", json!("x".repeat(129))),
        ("title", json!("\u{202e}\u{200b}")),
        ("state", json!("sleeping")),
        ("ttl_s", json!(5)),
        ("ttl_s", json!(901)),
        ("activatable", json!("yes")),
        ("block_id", json!(7)),
        ("unknown", json!(1)),
    ] {
        let mut args = base.clone();
        args[k] = v;
        cases.push(from("cli:axel", PUT, args));
    }
    cases.push(from("cli:axel", PUT, Value::Null));
    cases.push(from("cli:axel", WITHDRAW, json!({"id": "t1"})));
    cases.push(from(
        "cli:axel",
        WITHDRAW,
        json!({"provider": "axel", "x": 1}),
    ));
    for pending in cases {
        code(perform(&mut ws, &rx, pending), "bad_request");
    }
    assert!(ws.provided.entries.is_empty());
    // Text is cleaned and capped, not refused.
    let mut args = base;
    args["title"] = json!(format!("a\u{1b}[31m\n{}", "b".repeat(200)));
    assert_eq!(
        perform(&mut ws, &rx, from("cli:axel", PUT, args)),
        Outcome::Performed
    );
    let title = &ws.provided.entries[&key("t1", "cli:axel")].title;
    assert!(
        title.chars().all(|c| !c.is_control()) && title.chars().count() <= 80,
        "{title}"
    );
}

#[test]
fn a_late_or_disconnected_request_changes_nothing() {
    let (mut ws, rx) = allowed();
    let mut late = from("cli:axel", PUT, put("t1", "working"));
    late.received = Instant::now() - Duration::from_secs(10);
    code(perform(&mut ws, &rx, late), "internal");
    ws.hosts[0].model.connected = false;
    code(
        perform(&mut ws, &rx, from("cli:axel", PUT, put("t1", "working"))),
        "internal",
    );
    assert!(ws.provided.entries.is_empty());
}

#[test]
fn a_host_holds_at_most_its_cap_and_updates_still_work_when_full() {
    let (mut ws, rx) = allowed();
    for n in 0..MAX_ENTRIES {
        assert_eq!(
            perform(
                &mut ws,
                &rx,
                from("cli:axel", PUT, put(&format!("t{n}"), "working"))
            ),
            Outcome::Performed
        );
    }
    code(
        perform(&mut ws, &rx, from("cli:axel", PUT, put("extra", "working"))),
        "refused",
    );
    assert_eq!(
        perform(&mut ws, &rx, from("cli:axel", PUT, put("t0", "blocked"))),
        Outcome::Performed
    );
    // An expired entry frees its place.
    ws.provided
        .entries
        .get_mut(&key("t1", "cli:axel"))
        .unwrap()
        .expires = Instant::now();
    assert_eq!(
        perform(&mut ws, &rx, from("cli:axel", PUT, put("extra", "working"))),
        Outcome::Performed
    );
}

#[test]
fn leases_expire_and_their_rows_go() {
    let (mut ws, rx) = allowed();
    let mut args = put("t1", "working");
    args["ttl_s"] = json!(30);
    perform(&mut ws, &rx, from("cli:axel", PUT, args));
    let expires = ws.provided.entries[&key("t1", "cli:axel")].expires;
    let left = expires - Instant::now();
    assert!(left > Duration::from_secs(29) && left <= Duration::from_secs(30));
    assert_eq!(ws.provided.next_expiry(), Some(expires));
    assert!(!ws.expire_provided(Instant::now()));
    assert!(ws.expire_provided(expires + Duration::from_millis(1)));
    assert!(names(&ws).is_empty());
}

#[test]
fn an_entry_gives_way_only_to_a_pane_row_that_is_shown() {
    let (mut ws, rx) = allowed();
    let mut args = put("t1", "working");
    args["block_id"] = json!("block:a");
    perform(&mut ws, &rx, from("cli:axel", PUT, args));
    // block:a is a terminal: only a terminal pane gets a row of its own.
    ws.hosts[0].model.views.get_mut("s").unwrap().windows[0].layers[0].blocks[0].creator_name =
        Some(rex_rune::connection::activity::TERMINAL.into());
    // block:a is open but reports nothing, so it has no row: the entry stays.
    assert_eq!(
        names(&ws),
        [("Working".to_owned(), vec!["Thread t1".to_owned()])]
    );
    // An idle agent's pane row is hidden unless idle rows are shown: the entry still stays.
    let report = |ws: &mut Workspace, state| {
        ws.hosts[0]
            .model
            .activity
            .entry("block:a".into())
            .or_default()
            .insert(
                String::new(),
                StatusRecord {
                    state,
                    ..Default::default()
                },
            );
    };
    report(&mut ws, ProgramState::Idle);
    assert_eq!(
        names(&ws),
        [("Working".to_owned(), vec!["Thread t1".to_owned()])]
    );
    // Once the pane reports for itself, its own row takes over.
    report(&mut ws, ProgramState::Working);
    let rows: Vec<_> = groups(&ws, false)
        .into_iter()
        .flat_map(|g| g.rows)
        .collect();
    assert_eq!(rows.len(), 1);
    assert!(matches!(&rows[0].target, RowTarget::Pane(p) if p.block == "block:a"));
}

#[test]
fn a_click_asks_the_publisher_once_with_this_clients_session_and_shows_its_answer() {
    let (mut ws, rx) = allowed();
    perform(&mut ws, &rx, from("cli:axel", PUT, put("t1", "blocked")));
    let mut quiet = put("t2", "working");
    quiet["activatable"] = json!(false);
    perform(&mut ws, &rx, from("cli:axel", PUT, quiet));
    assert!(
        groups(&ws, false)
            .iter()
            .flat_map(|g| &g.rows)
            .any(|r| r.inert)
    );

    ws.activate_provided(&key("t2", "cli:axel"));
    assert!(
        rx.try_iter().next().is_none(),
        "an entry without clicks sends nothing"
    );

    let k = key("t1", "cli:axel");
    ws.activate_provided(&k);
    ws.activate_provided(&k);
    let clicks: Vec<Click> = rx
        .try_iter()
        .filter_map(|c| match c {
            HostCommand::Activate(click) => Some(click),
            _ => None,
        })
        .collect();
    assert_eq!(clicks.len(), 1, "one click in flight per entry");
    let click = &clicks[0];
    assert_eq!(
        (
            click.client_id.as_str(),
            click.provider.as_str(),
            click.entry.as_str()
        ),
        ("cli:axel", "axel", "t1")
    );
    assert_eq!(click.session.as_deref(), Some("s"));

    // The program opened a tab: this client shows it, by its own request.
    ws.finish_activations(
        0,
        vec![(
            click.id,
            Answer::Target {
                session: "s".into(),
                window: "split".into(),
                block: None,
            },
        )],
        &mut rune::Tx::default(),
    );
    let visit = ws.navigation.pending.as_ref().map(|p| p.visit.clone());
    assert_eq!(
        visit.and_then(|v| v.window).as_deref(),
        Some("split"),
        "navigates to the tab the program returned"
    );
    assert!(!ws.provided.entries[&k].activating);
}

#[test]
fn a_publisher_that_is_gone_loses_its_entries_and_other_failures_are_reported() {
    let (mut ws, rx) = allowed();
    perform(&mut ws, &rx, from("cli:axel", PUT, put("t1", "working")));
    perform(&mut ws, &rx, from("cli:axel", PUT, put("t2", "working")));
    perform(&mut ws, &rx, from("cli:other", PUT, put("t3", "working")));
    let click = |ws: &mut Workspace, id: &str| {
        ws.activate_provided(&key(id, "cli:axel"));
        rx.try_iter()
            .find_map(|c| match c {
                HostCommand::Activate(click) => Some(click.id),
                _ => None,
            })
            .unwrap()
    };
    let id = click(&mut ws, "t1");
    ws.finish_activations(
        0,
        vec![(
            id,
            Answer::Failed {
                code: Some("timeout".into()),
                message: "The program did not answer in time.".into(),
            },
        )],
        &mut rune::Tx::default(),
    );
    assert_eq!(ws.provided.entries.len(), 3);
    assert!(
        ws.notices
            .iter()
            .any(|n| n.text.contains("Could not open Thread t1"))
    );
    let id = click(&mut ws, "t1");
    ws.finish_activations(
        0,
        vec![(
            id,
            Answer::Failed {
                code: Some("not_found".into()),
                message: "client not found".into(),
            },
        )],
        &mut rune::Tx::default(),
    );
    assert_eq!(
        ws.provided.entries.keys().cloned().collect::<Vec<_>>(),
        [key("t3", "cli:other")]
    );
    // Clicks on an entry the person no longer allows send nothing.
    ws.toggle_activity_from_programs(0);
    ws.activate_provided(&key("t3", "cli:other"));
    assert!(rx.try_iter().next().is_none());
}

#[test]
fn the_declared_schemas_match_what_rune_accepts() {
    let declarations = actions::declarations();
    for name in [PUT, WITHDRAW] {
        let action = declarations.iter().find(|a| a.name == name).expect(name);
        assert_eq!(action.kind.as_deref(), Some("client"));
        let schema = action.args.as_ref().expect("schema");
        assert_eq!(schema["additionalProperties"], false);
        assert!(
            action
                .description
                .as_deref()
                .unwrap()
                .contains("Activity from programs")
        );
    }
    let put_schema = &declarations.iter().find(|a| a.name == PUT).unwrap().args;
    assert_eq!(
        put_schema.as_ref().unwrap()["properties"]["state"]["enum"],
        json!(["working", "blocked", "error", "done", "idle"])
    );
    assert!(
        actions::find(PUT).is_none(),
        "not a shortcut or a returned action"
    );
}

#[test]
fn settings_has_the_switch_and_search_finds_it() {
    let (mut ws, _rx) = tabbed_workspace("single");
    ws.perform(Intent::Settings, &mut rune::Tx::default());
    ws.open_section(crate::app::panel::SettingsSection::Hosts);
    ws.settings_nav.search.text = "activity programs".into();
    ws.settings_search_changed();
    assert!(
        ws.settings_nav
            .hits()
            .iter()
            .any(|hit| hit.page == crate::app::panel::SettingsSection::Hosts)
    );
    ws.clear_settings_search();
    let mut rt = runtime_at(ws, (640., 480.));
    for _ in 0..90 {
        rt.frame(1. / 60.);
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("activity-from-programs:0"))
    );
}
