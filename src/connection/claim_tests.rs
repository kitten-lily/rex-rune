//! A claim list the server refuses whole because one of its blocks has left the session (#13).
use super::*;

fn blocks(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|b| (*b).to_owned()).collect()
}

/// A view of `SESSION` with one tab per `(window, blocks)`, the first one active.
fn view(revision: u64, tabs: &[(&str, &[&str])]) -> Value {
    let windows: Vec<Value> = tabs
        .iter()
        .map(|(window, ids)| {
            json!({"window_id": window, "focused_block_id": ids.first(),
                   "layers": [{"kind": "tiled",
                               "blocks": ids.iter().map(|b| json!({"block_id": b})).collect::<Vec<_>>()}]})
        })
        .collect();
    json!({"revision": revision, "session_id": SESSION, "active_window_id": tabs[0].0,
           "windows": windows})
}

/// Background probes of the panes' metadata, answered with nothing.
fn background(req: &Value) -> Option<(u64, Value)> {
    let method = req["method"].as_str().unwrap_or_default();
    method
        .starts_with("com.superlogical.terminal.")
        .then(|| (2, json!({})))
}

/// Only background probes may follow until the host closes: no further claim or read.
fn only_background(req: &Value) -> Option<(u64, Value)> {
    let answer = background(req);
    assert!(answer.is_some(), "nothing more may be sent: {req}");
    answer
}

async fn refuse(ws: &mut WebSocketStream<TcpStream>, req: &Value) {
    send(
        ws,
        json!({"type": "response", "id": req["id"], "error": {"code": "bad_request",
               "message": "block block:gone is not in the session", "status": 400}}),
    )
    .await;
}

async fn own_block(ws: &mut WebSocketStream<TcpStream>, expected: &[&str]) -> Value {
    let req = recv_answering_sweep(ws, &mut background).await;
    assert_eq!(req["method"], "session.own_block");
    assert_eq!(req["payload"]["block_ids"], json!(expected));
    assert_eq!(req["payload"]["mode"], "take");
    req
}

async fn reread(ws: &mut WebSocketStream<TcpStream>, seq: u64, fresh: Value) {
    let req = recv_answering_sweep(ws, &mut background).await;
    assert_eq!(req["method"], "session.view", "the layout is read again");
    reply(ws, &req, seq, fresh).await;
}

/// Runs `serve` as the server for a host whose bootstrap shows `tabs`, sends one claim for
/// `claimed`, and returns the host once the claim has been handled.
async fn claim_with(
    tabs: &'static [(&'static str, &'static [&'static str])],
    claimed: &[&str],
    serve: impl FnOnce(WebSocketStream<TcpStream>) -> futures_util::future::BoxFuture<'static, ()>
    + Send
    + 'static,
) -> (HostConnection, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let (handled, done) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut ws = accept(&listener, "rex.control.v1").await;
        welcome(&mut ws, 11).await;
        let req = recv(&mut ws).await;
        let mut boot = serde_json::to_value(boot()).unwrap();
        boot["selected_session"]["view"] = view(1, tabs);
        reply(&mut ws, &req, 1, boot).await;
        serve(ws).await;
        handled.send(()).ok();
    });
    let host = HostConnection::spawn(endpoint, None, None, None, false, None);
    connected(&host).await;
    host.commands
        .send(HostCommand::Claim {
            session: SESSION.into(),
            blocks: blocks(claimed),
            mode: OwnMode::Take,
        })
        .unwrap();
    (
        host,
        tokio::spawn(async move {
            done.await.ok();
            server.await.unwrap()
        }),
    )
}

async fn failures(host: &HostConnection, count: usize) -> Vec<String> {
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            {
                let m = host.model.lock().unwrap();
                if m.claim_failures.len() >= count {
                    return m.claim_failures.clone();
                }
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap()
}

fn owner(host: &HostConnection, block: &str) -> Option<String> {
    let m = host.model.lock().unwrap();
    m.views[SESSION]
        .windows
        .iter()
        .flat_map(|w| &w.layers)
        .flat_map(|l| &l.blocks)
        .find(|b| b.block_id.as_deref() == Some(block))
        .and_then(|b| b.owner.clone())
}

#[tokio::test]
async fn a_refused_claim_claims_what_a_fresh_layout_still_shows() {
    // The cached layout still holds b3 when the refusal arrives; the fresh one does not.
    let (host, server) = claim_with(
        &[("w", &["b1", "b2", "b3"])],
        &["b1", "b2", "b3"],
        |mut ws| {
            Box::pin(async move {
                let req = own_block(&mut ws, &["b1", "b2", "b3"]).await;
                refuse(&mut ws, &req).await;
                reread(&mut ws, 3, view(2, &[("w", &["b1", "b2"])])).await;
                let req = own_block(&mut ws, &["b1", "b2"]).await;
                reply(
                    &mut ws,
                    &req,
                    4,
                    json!({"blocks": [
                {"block_id": "b1", "owner": "client:test"},
                {"block_id": "b2", "owner": "client:test"}]}),
                )
                .await;
                expect_close_answering_sweep(&mut ws, &mut only_background).await;
            })
        },
    )
    .await;
    assert_eq!(failures(&host, 1).await, ["b3"]);
    assert_eq!(owner(&host, "b1").as_deref(), Some("client:test"));
    assert_eq!(owner(&host, "b2").as_deref(), Some("client:test"));
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn a_claim_refused_again_on_an_unchanged_layout_reports_every_block() {
    let (host, server) = claim_with(&[("w", &["b1", "b2"])], &["b1", "b2"], |mut ws| {
        Box::pin(async move {
            let req = own_block(&mut ws, &["b1", "b2"]).await;
            refuse(&mut ws, &req).await;
            reread(&mut ws, 3, view(1, &[("w", &["b1", "b2"])])).await;
            let req = own_block(&mut ws, &["b1", "b2"]).await;
            refuse(&mut ws, &req).await;
            // Once: no third claim follows.
            expect_close_answering_sweep(&mut ws, &mut only_background).await;
        })
    })
    .await;
    let mut failed = failures(&host, 2).await;
    failed.sort();
    assert_eq!(failed, ["b1", "b2"]);
    assert!(
        host.model.lock().unwrap().connected,
        "a refusal is not a transport failure"
    );
    drop(host);
    server.await.unwrap();
}

#[tokio::test]
async fn a_refused_claim_for_a_tab_that_closed_sends_nothing_more() {
    let (host, server) = claim_with(
        &[("w", &["b1", "b2"]), ("other", &["b9"])],
        &["b1", "b2"],
        |mut ws| {
            Box::pin(async move {
                let req = own_block(&mut ws, &["b1", "b2"]).await;
                refuse(&mut ws, &req).await;
                // The tab this client showed closed meanwhile: it falls back to the other one,
                // and none of the requested panes is on screen any more.
                reread(&mut ws, 3, view(2, &[("other", &["b9"])])).await;
                // An empty list would claim the whole session; nothing is sent instead.
                expect_close_answering_sweep(&mut ws, &mut only_background).await;
            })
        },
    )
    .await;
    let mut failed = failures(&host, 2).await;
    failed.sort();
    assert_eq!(failed, ["b1", "b2"]);
    drop(host);
    server.await.unwrap();
}

#[test]
fn a_disconnect_forgets_unclaimed_blocks() {
    let mut model = HostModel::default();
    model.claim_failures.push("b1".into());
    let (wake, _woken) = flume::bounded(1);
    let shared = Shared {
        model: Arc::new(Mutex::new(model)),
        wake: title_wake::HostWake::new(wake),
        dial: Default::default(),
    };
    shared.status("Disconnected", false);
    assert!(shared.model.lock().unwrap().claim_failures.is_empty());
}
