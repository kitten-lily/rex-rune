//! A small Activity publisher for trying `client.activity.*` against a running Rex Rune
//! (#11), and a model for real ones such as Axel's. See docs/activity-providers.md.
//!
//! `cargo run --no-default-features --example activity_publisher -- [ENDPOINT]`
//!
//! It stays connected, declares `client.activity.activate`, finds every Rex Rune client that
//! offers `client.activity.put`, and publishes one entry, "Demo thread", as Working. It puts
//! it again every minute. Type a line and Enter to change it:
//!
//! - `w`, `b`, `e`, `d`, `i`: Working, Blocked, Error, Done, Idle
//! - `x`: withdraw it; `q`: withdraw and quit
//!
//! The first click opens a tab running a shell in the session that Rex Rune shows and returns
//! it; later clicks return the same tab while it is open.
use anyhow::{Context, Result};
use rex_rune::transport;
use serde_json::{Value, json};
use std::time::Duration;

const PROVIDER: &str = "demo";
const ENTRY: &str = "thread-1";
const TTL_S: u64 = 120;

async fn rune_clients(client: &mut transport::Client) -> Result<Vec<String>> {
    let list = client.call_raw("client.list", json!({})).await?;
    let mut found = Vec::new();
    for c in list["clients"].as_array().into_iter().flatten() {
        let Some(id) = c["client_id"].as_str() else {
            continue;
        };
        let Ok(inspect) = client
            .call_raw("client.inspect", json!({"client_id": id}))
            .await
        else {
            continue;
        };
        if inspect["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|a| a["name"] == "client.activity.put")
        {
            found.push(id.to_owned());
        }
    }
    Ok(found)
}

/// Put or withdraw on every Rex Rune; one that has gone is dropped and found again later.
async fn publish(client: &mut transport::Client, runes: &mut Vec<String>, state: Option<&str>) {
    let mut kept = Vec::new();
    for rune in runes.drain(..) {
        let (action, args) = match state {
            Some(state) => (
                "client.activity.put",
                json!({"provider": PROVIDER, "id": ENTRY, "title": "Demo thread", "state": state,
                       "detail": "from examples/activity_publisher.rs", "activatable": true,
                       "ttl_s": TTL_S}),
            ),
            None => (
                "client.activity.withdraw",
                json!({"provider": PROVIDER, "id": ENTRY}),
            ),
        };
        let reply = client
            .call_raw(
                "client.perform",
                json!({"client_id": rune, "action": action, "args": args, "timeout_ms": 5000}),
            )
            .await;
        match reply {
            Ok(_) => kept.push(rune),
            Err(error) => {
                eprintln!("{rune}: {error}");
                // Refused (Activity from programs is off) or unavailable: keep trying it
                // only if it may come back.
                if !error.to_string().starts_with("not found") {
                    kept.push(rune);
                }
            }
        }
    }
    *runes = kept;
}

/// Answer a click: show the open tab, or open one in the clicking client's session.
async fn activate(
    client: &mut transport::Client,
    payload: &Value,
    tab: &mut Option<(String, String)>,
) -> Value {
    if payload["args"]["id"] != ENTRY {
        return json!({"error": "unknown entry"});
    }
    if let Some((session, window)) = tab.clone() {
        let open = client
            .call_raw("session.view", json!({"session_id": session}))
            .await
            .is_ok_and(|view| {
                view["windows"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|w| w["window_id"] == window.as_str())
            });
        if open {
            return json!({"target": {"session_id": session, "window_id": window}});
        }
    }
    let Some(session) = payload["session_id"].as_str() else {
        return Value::Null;
    };
    match client
        .call_raw(
            "session.new_window",
            json!({"session_id": session, "window_label": "Demo thread", "focus": false,
                   "layout": {"block": {"flavor": "com.superlogical.terminal.shell"}}}),
        )
        .await
    {
        Ok(made) => {
            let window = made["window_id"].as_str().unwrap_or_default().to_owned();
            *tab = Some((session.to_owned(), window.clone()));
            json!({"target": {"session_id": session, "window_id": window}})
        }
        Err(error) => {
            eprintln!("could not open a tab: {error}");
            Value::Null
        }
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let endpoint = std::env::args()
        .nth(1)
        .unwrap_or_else(transport::local_endpoint);
    let mut client = transport::control_with_label(&endpoint, None, "activity-publisher").await?;
    // Attached, a dropped connection can resume with the same client ID.
    client
        .call_raw("session.attach_all", json!({"event_scope": "session"}))
        .await?;
    client
        .call_raw(
            "client.keymap",
            json!({"actions": [{"name": "client.activity.activate", "kind": "client",
                "title": "Open a demo Activity entry",
                "args": {"type": "object",
                         "properties": {"provider": {"type": "string"}, "id": {"type": "string"}},
                         "required": ["provider", "id"], "additionalProperties": false}}]}),
        )
        .await?;
    let mut runes = rune_clients(&mut client).await?;
    eprintln!("Rex Rune clients offering Activity: {}", runes.len());
    let mut state = "working";
    publish(&mut client, &mut runes, Some(state)).await;
    let mut tab = None;
    let mut refresh = tokio::time::interval(Duration::from_secs(60));
    refresh.tick().await;
    // Lines from stdin, read on a thread of their own.
    let (send, mut lines) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            let Ok(line) = line else { break };
            if send.send(line).is_err() {
                break;
            }
        }
    });
    loop {
        tokio::select! {
            _ = refresh.tick() => {
                runes = rune_clients(&mut client).await?;
                publish(&mut client, &mut runes, Some(state)).await;
            }
            line = lines.recv() => {
                let line = line.unwrap_or_else(|| "q".into());
                state = match line.trim() {
                    "w" => "working",
                    "b" => "blocked",
                    "e" => "error",
                    "d" => "done",
                    "i" => "idle",
                    "x" => {
                        publish(&mut client, &mut runes, None).await;
                        runes = rune_clients(&mut client).await?;
                        continue;
                    }
                    "q" => {
                        publish(&mut client, &mut runes, None).await;
                        client.close().await.ok();
                        return Ok(());
                    }
                    _ => continue,
                };
                runes = rune_clients(&mut client).await?;
                publish(&mut client, &mut runes, Some(state)).await;
            }
            event = client.next_event() => {
                let event = event?;
                if event.name != "client_perform_requested" {
                    continue;
                }
                let call_id = event.payload["call_id"].as_str().context("call_id")?.to_owned();
                let result = activate(&mut client, &event.payload, &mut tab).await;
                eprintln!("clicked by {}: {result}", event.payload["requester"]["client_id"]);
                client.call_raw("client.reply", json!({"call_id": call_id, "result": result})).await?;
            }
        }
    }
}
