//! How `session.own_block` treats a claim list with a block that is not in the session's
//! layout any more (#13). Run by `scripts/claim-private.py` against a disposable server.
//!
//! Client B owns every pane first. Client A then claims one live pane together with one
//! block that is gone in one of four ways: never existed, belongs to another session, was
//! detached, or exited. Each case reports whether the call failed and who owns the live
//! pane afterwards, as client B reads it.
use anyhow::{Context, Result};
use rex_rune::transport;
use serde_json::{Value, json};
use std::time::Duration;

const SHELL: &str = "com.superlogical.terminal.shell";

fn block(command: &[&str]) -> Value {
    json!({"block": {"flavor": SHELL, "options": {"shell": "none", "command": command}}})
}

async fn session(control: &mut transport::Client, label: &str) -> Result<(String, String)> {
    let created = control
        .call_raw(
            "session.create",
            json!({"label": label, "initial_windows": [{"layout": block(&["sleep", "600"])}]}),
        )
        .await?;
    let session = created["session_id"]
        .as_str()
        .context("session ID")?
        .to_owned();
    let first = created["initial_windows"][0]["block_ids"][0]
        .as_str()
        .context("block ID")?
        .to_owned();
    Ok((session, first))
}

async fn split(
    control: &mut transport::Client,
    session: &str,
    anchor: &str,
    command: &[&str],
) -> Result<String> {
    let reply = control
        .call_raw(
            "session.new_split",
            json!({"session_id": session, "anchor_id": anchor, "direction": "horizontal",
                   "side": "after", "layout": block(command)}),
        )
        .await?;
    Ok(reply["block_ids"][0]
        .as_str()
        .context("split block ID")?
        .to_owned())
}

/// Who owns `block`, by the layout as `observer` reads it.
async fn owner(observer: &mut transport::Client, session: &str, block: &str) -> Result<String> {
    let view = observer
        .call_raw("session.view", json!({"session_id": session}))
        .await?;
    let owner = view["windows"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|w| w["layers"].as_array().into_iter().flatten())
        .flat_map(|l| l["blocks"].as_array().into_iter().flatten())
        .find(|b| b["block_id"] == block)
        .map(|b| b["owner"].as_str().unwrap_or("none").to_owned());
    Ok(owner.unwrap_or_else(|| "not in layout".into()))
}

async fn claim(
    claimer: &mut transport::Client,
    observer: &mut transport::Client,
    case: &str,
    session: &str,
    live: &str,
    gone: &str,
) -> Result<()> {
    // The observer owns the live pane before each claim.
    observer
        .call_raw(
            "session.own_block",
            json!({"session_id": session, "block_ids": [live], "mode": "take"}),
        )
        .await?;
    let before = owner(observer, session, live).await?;
    let result = claimer
        .call_raw(
            "session.own_block",
            json!({"session_id": session, "block_ids": [live, gone], "mode": "take"}),
        )
        .await;
    let after = owner(observer, session, live).await?;
    let outcome = match &result {
        Ok(value) => format!("ok {value}"),
        Err(error) => format!("error {error:#}"),
    };
    println!("case {case}: {outcome}");
    println!(
        "case {case}: live pane owner before={before} after={after} changed={}",
        before != after
    );
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let endpoint = std::env::args().nth(1).context("endpoint")?;
    let mut a = transport::control_with_label(&endpoint, None, "claim-probe-a").await?;
    let mut b = transport::control_with_label(&endpoint, None, "claim-probe-b").await?;
    let (s1, first) = session(&mut a, "claim-probe").await?;
    let (s2, other) = session(&mut a, "claim-probe-other").await?;
    for c in [&mut a, &mut b] {
        c.call_raw("session.attach", json!({"session_id": s1}))
            .await?;
    }
    let detached = split(&mut a, &s1, &first, &["sleep", "600"]).await?;
    let exited = split(&mut a, &s1, &first, &["true"]).await?;
    a.call_raw(
        "session.detach_block",
        json!({"session_id": s1, "block_id": detached}),
    )
    .await?;
    tokio::time::sleep(Duration::from_secs(2)).await;
    println!(
        "exited block in layout after 2s: {}",
        owner(&mut b, &s1, &exited).await? != "not in layout"
    );
    println!(
        "detached block in layout: {}",
        owner(&mut b, &s1, &detached).await? != "not in layout"
    );

    claim(
        &mut a,
        &mut b,
        "unknown",
        &s1,
        &first,
        "block:0000-not-a-block",
    )
    .await?;
    claim(&mut a, &mut b, "other-session", &s1, &first, &other).await?;
    claim(&mut a, &mut b, "detached", &s1, &first, &detached).await?;
    claim(&mut a, &mut b, "exited", &s1, &first, &exited).await?;
    // Control: the live pane alone.
    b.call_raw(
        "session.own_block",
        json!({"session_id": s1, "block_ids": [first], "mode": "take"}),
    )
    .await?;
    let alone = a
        .call_raw(
            "session.own_block",
            json!({"session_id": s1, "block_ids": [first], "mode": "take"}),
        )
        .await?;
    println!("case alone: ok {alone}");
    println!(
        "case alone: owner after={}",
        owner(&mut b, &s1, &first).await?
    );
    for s in [s1, s2] {
        let _ = a
            .call_raw("session.destroy", json!({"session_id": s}))
            .await;
    }
    Ok(())
}
