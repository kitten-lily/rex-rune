//! Taking size ownership of the panes on screen (`session.own_block`, #13).
//!
//! Rex refuses a whole claim list with `bad_request`, and changes no owner, when one of its
//! blocks has left the session (it exited, or its floating layer closed) by the time the
//! request arrives. A layout change another program makes, such as Axel splitting new panes
//! and closing its launcher layer, can put such a block in the list. So a refused claim reads
//! the session's layout again and claims once more what is still in the tab this client shows.
//! Whatever stays unclaimed is reported in [`super::HostModel::claim_failures`], so the
//! workspace can claim it again should it still be on screen.
use super::{Client, ControlState, Shared, refresh_for_event, request};
use anyhow::Result;
use serde_json::{Value, json};

/// Claim `blocks` in `session` for this client. Returns the blocks left unclaimed.
pub(super) async fn claim(
    control: &mut Client,
    shared: &Shared,
    state: &mut ControlState,
    session: &str,
    blocks: Vec<String>,
    mode: super::OwnMode,
) -> Result<Vec<String>> {
    match own(control, session, &blocks, mode).await {
        Ok(result) => {
            record(shared, &result);
            return Ok(Vec::new());
        }
        Err(error) if !is_api(&error) => return Err(error),
        Err(_) if matches!(mode, super::OwnMode::Request) => return Ok(Vec::new()),
        Err(_) => {}
    }
    // The layout as the server has it now: a block it refused for is gone from it.
    match refresh_for_event(control, shared, state, session).await {
        Ok(()) => {}
        Err(error) if is_api(&error) => return Ok(blocks),
        Err(error) => return Err(error),
    }
    let (kept, dropped) = still_shown(shared, session, blocks);
    if kept.is_empty() {
        return Ok(dropped);
    }
    match own(control, session, &kept, mode).await {
        Ok(result) => {
            record(shared, &result);
            Ok(dropped)
        }
        Err(error) if is_api(&error) => Ok(kept.into_iter().chain(dropped).collect()),
        Err(error) => Err(error),
    }
}

async fn own(
    control: &mut Client,
    session: &str,
    blocks: &[String],
    mode: super::OwnMode,
) -> Result<Value> {
    request(
        control,
        "session.own_block",
        json!({"session_id": session, "block_ids": blocks, "mode": mode.wire()}),
    )
    .await
}

fn is_api(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<rexrs::Error>(),
        Some(rexrs::Error::Api(_))
    )
}

fn record(shared: &Shared, result: &Value) {
    shared.update(|m| {
        for b in result["blocks"].as_array().into_iter().flatten() {
            if let Some(id) = b["block_id"].as_str() {
                m.set_owner(id, b["owner"].as_str());
            }
        }
    });
}

/// Splits `blocks` into those still in the tab this client shows in `session`, while that
/// session is still the selected one, and the rest. An empty list is never sent: it would
/// claim the whole session.
fn still_shown(shared: &Shared, session: &str, blocks: Vec<String>) -> (Vec<String>, Vec<String>) {
    let m = shared.model.lock().expect("host model");
    let shown: Vec<&str> = if m.selected.as_deref() == Some(session) {
        m.window_of(session)
            .into_iter()
            .flat_map(|w| &w.layers)
            .flat_map(|l| &l.blocks)
            .filter_map(|b| b.block_id.as_deref())
            .collect()
    } else {
        Vec::new()
    };
    blocks
        .into_iter()
        .partition(|b| shown.contains(&b.as_str()))
}
