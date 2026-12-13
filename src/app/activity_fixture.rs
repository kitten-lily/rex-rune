use super::*;
use rex_rune::connection::activity::{BlockedKind, ProgramState, StatusRecord};
use serde_json::json;
pub(super) fn fixture() -> (Workspace, Vec<flume::Receiver<HostCommand>>) {
    let mut ws = workspace_hosts(2);
    ws.window_focused = true;
    let receivers = (0..2).map(|h| capture_host(&mut ws, h)).collect();
    for h in 0..2 {
        let m = &mut ws.hosts[h].model;
        m.connected = true;
        m.sessions = vec![session("s"), session("other"), session("unknown")];
        m.views.insert(
            "unknown".into(),
            serde_json::from_value(json!({"session_id":"unknown","revision":1,"windows":[]}))
                .unwrap(),
        );
        m.selected = Some("s".into());
        for (sid, ids) in [
            ("s", vec!["front", "blocked", "error", "done", "idle"]),
            ("other", vec!["build"]),
        ] {
            m.views.insert(
                sid.into(),
                serde_json::from_value(json!({
                    "session_id":sid, "revision":1, "active_window_id":ids[0],
                    "windows":ids.iter().map(|id| json!({"window_id":id, "label":id,
                        "focused_block_id":id, "layers":[{"kind":"tiled", "layout":{"block_id":id},
                        "blocks":[{"block_id":id}]}]})).collect::<Vec<_>>()
                }))
                .unwrap(),
            );
        }
        for (id, state) in [
            ("front", ProgramState::Working),
            ("blocked", ProgramState::Blocked),
            ("error", ProgramState::Error),
            ("done", ProgramState::Done),
            ("idle", ProgramState::Idle),
            ("build", ProgramState::Working),
        ] {
            m.status_read.insert(id.into());
            m.activity.insert(
                id.into(),
                [(
                    String::new(),
                    StatusRecord {
                        state,
                        kind: (state == ProgramState::Blocked).then_some(BlockedKind::Permission),
                        app: Some("cargo".into()),
                        live: true,
                        ..Default::default()
                    },
                )]
                .into(),
            );
        }
        ws.hosts[h].prefetch = ws.hosts[h]
            .model
            .sessions
            .iter()
            .map(|s| s.session_id.clone())
            .collect();
        ws.unseen_done.insert((ws.hosts[h].id, "done".into()));
        ws.unseen_bells.insert((ws.hosts[h].id, "done".into()));
    }
    (ws, receivers)
}
