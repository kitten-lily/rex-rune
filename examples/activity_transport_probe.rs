//! Whether Rex's client-to-client actions can carry Activity entries from a program to Rex
//! Rune, and a click back (#11). Run by `scripts/activity-transport-private.py` against a
//! disposable server.
//!
//! Three control clients connect, all named "Rex Rune" like real ones: `rune` declares
//! `client.activity.put`; `provider` declares `client.activity.activate`; `impostor` has the
//! provider's label. Each runs in its own task that answers requests between its own calls,
//! as Rex Rune's host worker does. The probe prints one line per finding.
use anyhow::{Context, Result, bail};
use rex_rune::transport;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

/// What a client does when another asks it to perform an action.
#[derive(Clone, Copy)]
enum Role {
    /// Accept every put and withdraw.
    Rune,
    /// On activate, optionally ask `rune` for something first, then open a tab and return it.
    Provider {
        nested_to: Option<()>,
    },
    Plain,
}

struct Seen {
    #[allow(dead_code)]
    action: String,
    requester: String,
    session: Option<String>,
    args: Value,
}

enum Ask {
    Call(String, Value, oneshot::Sender<Result<Value, String>>),
    /// Drop the connection without closing it, keeping the reconnect token.
    Drop(oneshot::Sender<String>),
    Close(oneshot::Sender<()>),
}

#[derive(Clone)]
struct Handle {
    tx: mpsc::UnboundedSender<Ask>,
    id: String,
}

impl Handle {
    async fn call(&self, method: &str, payload: Value) -> Result<Value, String> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Ask::Call(method.into(), payload, tx))
            .map_err(|_| "client task ended".to_owned())?;
        rx.await.map_err(|_| "client task ended".to_owned())?
    }
    async fn drop_connection(&self) -> String {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Ask::Drop(tx));
        rx.await.expect("token")
    }
    async fn close(&self) {
        let (tx, rx) = oneshot::channel();
        let _ = self.tx.send(Ask::Close(tx));
        let _ = rx.await;
    }
}

async fn connect(
    endpoint: &str,
    label: &str,
    reconnect: Option<&str>,
    role: Role,
    seen: mpsc::UnboundedSender<Seen>,
    rune_id: Option<String>,
) -> Result<(Handle, bool)> {
    let mut client = transport::control_with_label(endpoint, reconnect, label).await?;
    if matches!(role, Role::Provider { .. }) {
        // A client attached to nothing leaves at once when its connection drops.
        client
            .call_raw("session.attach_all", json!({"event_scope": "session"}))
            .await?;
    }
    let id = client
        .welcome()
        .client
        .as_ref()
        .map(|c| c.id.clone())
        .unwrap_or_default();
    let resumed = client.welcome().client.as_ref().is_some_and(|c| c.resumed);
    let (tx, mut rx) = mpsc::unbounded_channel::<Ask>();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                ask = rx.recv() => match ask {
                    Some(Ask::Call(method, payload, reply)) => {
                        let result = client.call_raw(&method, payload).await.map_err(|e| e.to_string());
                        let _ = reply.send(result);
                    }
                    Some(Ask::Drop(reply)) => {
                        let token = client.welcome().client.as_ref().map(|c| c.reconnect_token.clone()).unwrap_or_default();
                        drop(client);
                        let _ = reply.send(token);
                        return;
                    }
                    Some(Ask::Close(reply)) => {
                        let _ = client.close().await;
                        let _ = reply.send(());
                        return;
                    }
                    None => return,
                },
                event = client.next_event() => {
                    let Ok(event) = event else { return };
                    if event.name != "client_perform_requested" {
                        continue;
                    }
                    let p = &event.payload;
                    let call_id = p["call_id"].as_str().unwrap_or_default().to_owned();
                    let action = p["action"].as_str().unwrap_or_default().to_owned();
                    let _ = seen.send(Seen {
                        action: action.clone(),
                        requester: p["requester"]["client_id"].as_str().unwrap_or_default().into(),
                        session: p["session_id"].as_str().map(str::to_owned),
                        args: p["args"].clone(),
                    });
                    let result = match role {
                        Role::Provider { nested_to } if action == "client.activity.activate" => {
                            if let (Some(()), Some(rune)) = (nested_to, rune_id.as_deref()) {
                                // Ask Rune for something before answering its click.
                                let nested = client.call_raw("client.perform", json!({
                                    "client_id": rune, "action": "client.activity.put",
                                    "args": {"provider": "axel", "id": "nested", "title": "Nested", "state": "working"},
                                    "timeout_ms": 3000,
                                })).await;
                                println!("  nested perform from the provider's handler: {}",
                                    match nested { Ok(_) => "answered".into(), Err(e) => format!("failed: {e}") });
                            }
                            let session = p["session_id"].as_str().unwrap_or_default();
                            match client.call_raw("session.new_window", json!({
                                "session_id": session, "window_label": "thread",
                                "layout": {"block": {"flavor": "com.superlogical.terminal.shell",
                                    "options": {"shell": "none", "command": ["sleep", "600"]}}},
                            })).await {
                                Ok(made) => json!({"target": {"session_id": session,
                                    "window_id": made["window_id"].clone()}}),
                                Err(e) => json!({"error": e.to_string()}),
                            }
                        }
                        _ => Value::Null,
                    };
                    let _ = client.call_raw("client.reply", json!({"call_id": call_id, "result": result})).await;
                }
            }
        }
    });
    Ok((Handle { tx, id }, resumed))
}

fn action(name: &str, args: Value) -> Value {
    json!({"name": name, "kind": "client", "args": args})
}

fn put_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "provider": {"type": "string"}, "id": {"type": "string"},
            "title": {"type": "string"}, "state": {"type": "string"},
        },
        "required": ["provider", "id", "title", "state"],
        "additionalProperties": false,
    })
}

async fn declare(client: &Handle, actions: Vec<Value>) -> Result<()> {
    client
        .call("client.keymap", json!({"actions": actions}))
        .await
        .map_err(anyhow::Error::msg)?;
    Ok(())
}

async fn next(seen: &mut mpsc::UnboundedReceiver<Seen>) -> Option<Seen> {
    tokio::time::timeout(Duration::from_secs(5), seen.recv())
        .await
        .ok()
        .flatten()
}

fn put(rune: &str, id: &str, state: &str) -> Value {
    json!({"client_id": rune, "action": "client.activity.put", "timeout_ms": 3000,
           "args": {"provider": "axel", "id": id, "title": "Thread", "state": state}})
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let endpoint = std::env::args().nth(1).context("endpoint")?;
    let (rune_seen_tx, mut rune_seen) = mpsc::unbounded_channel();
    let (provider_seen_tx, mut provider_seen) = mpsc::unbounded_channel();
    let (other_tx, _other_rx) = mpsc::unbounded_channel();

    let (rune, _) = connect(
        &endpoint,
        "rune",
        None,
        Role::Rune,
        rune_seen_tx.clone(),
        None,
    )
    .await?;
    declare(
        &rune,
        vec![
            action("client.activity.put", put_schema()),
            action("client.activity.withdraw", json!({"type": "object"})),
        ],
    )
    .await?;
    let made = rune
        .call(
            "session.create",
            json!({"label": "work", "initial_windows": [{"layout": {"block": {
                "flavor": "com.superlogical.terminal.shell",
                "options": {"shell": "none", "command": ["sleep", "600"]}}}}]}),
        )
        .await
        .map_err(anyhow::Error::msg)?;
    let session = made["session_id"].as_str().context("session")?.to_owned();

    let (provider, _) = connect(
        &endpoint,
        "axel",
        None,
        Role::Provider { nested_to: None },
        provider_seen_tx.clone(),
        Some(rune.id.clone()),
    )
    .await?;
    declare(
        &provider,
        vec![action(
            "client.activity.activate",
            json!({"type": "object"}),
        )],
    )
    .await?;
    let (impostor, _) =
        connect(&endpoint, "axel", None, Role::Plain, other_tx.clone(), None).await?;

    // 1. Discovery: the provider finds Rune by the actions it declared.
    let list = provider
        .call("client.list", json!({}))
        .await
        .map_err(anyhow::Error::msg)?;
    let mut offering = Vec::new();
    for c in list["clients"].as_array().into_iter().flatten() {
        let id = c["client_id"].as_str().unwrap_or_default();
        let inspect = provider
            .call("client.inspect", json!({"client_id": id}))
            .await
            .map_err(anyhow::Error::msg)?;
        if inspect["actions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|a| a["name"] == "client.activity.put")
        {
            offering.push(id.to_owned());
        }
    }
    println!(
        "discovery: clients offering client.activity.put = {} (rune is {})",
        offering.len(),
        if offering == [rune.id.clone()] {
            "the only one"
        } else {
            "NOT the only one"
        }
    );

    // 2. Put reaches Rune, unattached to any view, with the sender's ID from the server.
    let reply = provider
        .call("client.perform", put(&rune.id, "t1", "working"))
        .await;
    let got = next(&mut rune_seen).await;
    match (&reply, &got) {
        (Ok(r), Some(s)) => println!(
            "put: delivered (performed_by rune: {}), requester is the provider: {}, args intact: {}",
            r["performed_by"] == rune.id.as_str(),
            s.requester == provider.id,
            s.args["state"] == "working"
        ),
        _ => println!("put: FAILED reply={reply:?} delivered={}", got.is_some()),
    }

    // 3. Same label and name: the requester ID still tells them apart.
    let _ = impostor
        .call("client.perform", put(&rune.id, "t1", "done"))
        .await;
    match next(&mut rune_seen).await {
        Some(s) => println!(
            "impostor (same name and label): requester differs from the provider: {}",
            s.requester != provider.id && s.requester == impostor.id
        ),
        None => println!("impostor: put not delivered"),
    }

    // 4. Arguments against the declared schema.
    let mut bad = put(&rune.id, "t2", "working");
    bad["args"]["extra"] = json!(true);
    let reply = provider.call("client.perform", bad).await;
    let delivered = next(&mut rune_seen).await.is_some();
    println!(
        "schema: an extra argument is {}",
        match (&reply, delivered) {
            (Err(e), false) => format!("refused by the server before Rune sees it ({e})"),
            (_, true) => "passed through to Rune; Rune must validate".into(),
            (Ok(_), false) => "accepted without delivery (unexpected)".into(),
        }
    );

    // 5. A click: Rune asks the provider, with Rune's session; the provider opens a tab and
    //    returns it. Rune waits inline, as a plain call does.
    let started = Instant::now();
    let reply = rune
        .call(
            "client.perform",
            json!({"client_id": provider.id, "action": "client.activity.activate",
                   "session_id": session, "args": {"provider": "axel", "id": "t1"},
                   "timeout_ms": 10000}),
        )
        .await;
    let got = next(&mut provider_seen).await;
    match (&reply, &got) {
        (Ok(r), Some(s)) => println!(
            "activate: answered in {} ms, requester is Rune: {}, session passed: {}, target window returned: {}",
            started.elapsed().as_millis(),
            s.requester == rune.id,
            s.session.as_deref() == Some(session.as_str()),
            if r["result"]["target"]["window_id"].is_string() {
                "true".to_owned()
            } else {
                r.to_string()
            }
        ),
        _ => println!(
            "activate: FAILED reply={reply:?} delivered={}",
            got.is_some()
        ),
    }

    // 6. The provider's handler asks Rune for something before it answers. Rune is waiting
    //    inline for that answer, so it can't answer the nested request until it times out.
    let (nested, _) = connect(
        &endpoint,
        "axel-nested",
        None,
        Role::Provider {
            nested_to: Some(()),
        },
        provider_seen_tx.clone(),
        Some(rune.id.clone()),
    )
    .await?;
    declare(
        &nested,
        vec![action(
            "client.activity.activate",
            json!({"type": "object"}),
        )],
    )
    .await?;
    let started = Instant::now();
    let reply = rune
        .call(
            "client.perform",
            json!({"client_id": nested.id, "action": "client.activity.activate",
                   "session_id": session, "args": {"provider": "axel", "id": "t1"},
                   "timeout_ms": 10000}),
        )
        .await;
    let _ = next(&mut provider_seen).await;
    println!(
        "nested while Rune waits inline: {} after {} ms",
        if reply.is_ok() { "answered" } else { "failed" },
        started.elapsed().as_millis()
    );
    while next(&mut rune_seen).await.is_some() {}

    // 7. Reconnect. Dropped without closing, the provider keeps its ID with its token;
    //    closed, it leaves at once and a new connection is a new client.
    let token = provider.drop_connection().await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    let state = rune
        .call("client.list", json!({}))
        .await
        .map_err(anyhow::Error::msg)?;
    let listed = state["clients"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|c| c["client_id"] == provider.id.as_str())
        .map(|c| {
            c["connection_state"]
                .as_str()
                .unwrap_or("connected")
                .to_owned()
        });
    let reply = rune
        .call(
            "client.perform",
            json!({"client_id": provider.id, "action": "client.activity.activate",
                   "args": {"provider": "axel", "id": "t1"}, "timeout_ms": 2000}),
        )
        .await;
    println!(
        "dropped provider: listed as {}, a click to it gives {}",
        listed.as_deref().unwrap_or("gone"),
        match &reply {
            Ok(_) => "an answer (unexpected)".into(),
            Err(e) => e.clone(),
        }
    );
    let (back, resumed) = connect(
        &endpoint,
        "axel",
        Some(&token),
        Role::Provider { nested_to: None },
        provider_seen_tx.clone(),
        Some(rune.id.clone()),
    )
    .await?;
    println!(
        "reconnect with token: resumed {resumed}, same client ID: {}",
        back.id == provider.id
    );
    let _ = back
        .call("client.perform", put(&rune.id, "t1", "blocked"))
        .await;
    match next(&mut rune_seen).await {
        Some(s) => println!(
            "put after reconnect: requester is the old ID: {}",
            s.requester == provider.id
        ),
        None => println!("put after reconnect: not delivered"),
    }
    let inspect = rune
        .call("client.inspect", json!({"client_id": back.id}))
        .await
        .map_err(anyhow::Error::msg)?;
    println!(
        "reconnect keeps declared actions: {}",
        inspect["actions"]
            .as_array()
            .is_some_and(|a| a.iter().any(|a| a["name"] == "client.activity.activate"))
    );
    back.close().await;
    let (fresh, resumed) =
        connect(&endpoint, "axel", None, Role::Plain, other_tx.clone(), None).await?;
    println!(
        "after a clean close, a new connection: resumed {resumed}, new client ID: {}",
        fresh.id != provider.id
    );
    let reply = rune
        .call(
            "client.perform",
            json!({"client_id": provider.id, "action": "client.activity.activate",
                   "args": {}, "timeout_ms": 2000}),
        )
        .await;
    println!(
        "click to a closed provider gives: {}",
        match &reply {
            Ok(_) => "an answer (unexpected)".into(),
            Err(e) => e.clone(),
        }
    );
    // 8. An undeclared action, and a Rune that never answers.
    let reply = provider_or(&fresh, &rune.id, "client.activity.nope").await;
    println!("undeclared action gives: {reply}");
    impostor.close().await;
    fresh.close().await;
    nested.close().await;
    rune.close().await;
    if offering.is_empty() {
        bail!("discovery failed");
    }
    Ok(())
}

async fn provider_or(from: &Handle, rune: &str, action: &str) -> String {
    match from
        .call(
            "client.perform",
            json!({"client_id": rune, "action": action, "args": {}, "timeout_ms": 2000}),
        )
        .await
    {
        Ok(_) => "an answer".into(),
        Err(e) => e,
    }
}
