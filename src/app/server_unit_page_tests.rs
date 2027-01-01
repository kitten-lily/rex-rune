//! Settings -> Server's Keep on after restarts: the `zz-tailscale.conf` drop-in for this
//! machine's own server, in a temporary directory.
use super::*;
use crate::app::platform::server_unit::{self, UnitState};
use rex_rune::connection::tailscale::TailscaleAction;

/// The fixture's host as this machine's server on a Unix socket, with built-in Tailscale
/// off and Rex's user unit in a temporary directory.
fn local(name: &str) -> (Workspace, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("rex-rune-kept-on-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("lib")).unwrap();
    std::fs::write(
        root.join("lib/rex.service"),
        "[Service]\nExecStart=/usr/bin/rex server run --log-format text\n",
    )
    .unwrap();
    let mut ws = fixture();
    ws.settings.hosts[0].endpoint = "unix:///run/user/1000/rex/server.sock".into();
    ws.hosts[0].model.connection_epoch = 4;
    let Answer::Reported(p) = &mut ws.hosts[0].model.server_info.process else {
        panic!("process");
    };
    let t = p.tailscale.as_mut().unwrap();
    t.state = "disabled".into();
    t.https = None;
    t.auth_url = None;
    t.error = None;
    ws.server_unit_place = Some(server_unit::place_in(&root));
    (ws, root)
}

/// Open Settings > Server and let it read the drop-in, as the app's poll does.
fn opened(ws: Workspace) -> Runtime<Workspace> {
    let mut rt = open(ws, (1024., 900.));
    rt.update(|s, _| {
        s.refresh_server_at(std::time::Instant::now());
    });
    settle(&mut rt);
    rt
}

/// The built-in Tailscale changes sent.
fn changes(rx: &flume::Receiver<HostCommand>) -> Vec<TailscaleAction> {
    rx.try_iter()
        .filter_map(|c| match c {
            HostCommand::Tailscale { action, .. } => Some(action),
            _ => None,
        })
        .collect()
}

fn rename(name: &str) -> TailscaleAction {
    TailscaleAction::Rename {
        hostname: name.into(),
    }
}

#[test]
fn keep_on_writes_the_drop_in_turns_tailscale_on_and_off_removes_it() {
    let _families = rune::text::with_families("Inter", "Inter");
    let (mut ws, root) = local("toggle");
    let sent = capture_host(&mut ws, 0);
    let Answer::Reported(p) = &ws.hosts[0].model.server_info.process else {
        panic!("process");
    };
    let allowed = p.tailscale.as_ref().unwrap().allow_tailnet_members;
    let mut rt = opened(ws);
    assert!(has(&rt, "server-tailscale-kept-on"));
    assert!(
        !has(&rt, "server-tailscale-device-name"),
        "nothing kept yet"
    );

    tap(&mut rt, "server-tailscale-kept-on");
    let place = rt.state.server_unit_place.clone().unwrap();
    let name = server_unit::default_name(&server_unit::host_name());
    assert_eq!(
        place.read(),
        UnitState::On {
            name: name.clone(),
            stale: false
        }
    );
    assert_eq!(
        changes(&sent),
        [TailscaleAction::Enable {
            allow_tailnet_members: allowed,
            hostname: Some(name.clone()),
        }],
        "turned on now as well, under the name it keeps"
    );
    // As the server reports once it is on.
    rt.update(|s, _| {
        let Answer::Reported(p) = &mut s.hosts[0].model.server_info.process else {
            panic!("process");
        };
        let t = p.tailscale.as_mut().unwrap();
        t.state = "running".into();
        t.dns_name = Some(format!("{name}.tail1234.ts.net"));
    });
    settle(&mut rt);
    assert!(has(&rt, "server-tailscale-device-name"));

    // A new device name, through its form.
    tap(&mut rt, "server-tailscale-device-name");
    rt.update(|s, tx| {
        s.panel.as_mut().unwrap().inputs[0] = rune::TextEdit::new("Not a name");
        s.submit(tx);
    });
    assert!(
        matches!(
            rt.state.panel.as_ref().map(|p| &p.kind),
            Some(PanelKind::Form(
                crate::app::panel::Form::TailscaleDeviceName
            ))
        ),
        "an invalid name stays in the form"
    );
    rt.update(|s, tx| {
        s.panel.as_mut().unwrap().inputs[0] = rune::TextEdit::new("rex-desk");
        s.submit(tx);
    });
    assert_eq!(
        place.read(),
        UnitState::On {
            name: "rex-desk".into(),
            stale: false
        }
    );

    assert_eq!(changes(&sent), [rename("rex-desk")], "renamed at once");

    settle(&mut rt);
    tap(&mut rt, "server-tailscale-kept-on");
    assert_eq!(place.read(), UnitState::Off);
    assert_eq!(changes(&sent), [], "turning it off changes nothing running");

    // Kept on while it runs under Rex's own default name, then again under the kept one.
    for (running, expected) in [("rex", vec![rename(&name)]), (name.as_str(), vec![])] {
        place.stop_keeping().unwrap();
        rt.update(|s, _| {
            let Answer::Reported(p) = &mut s.hosts[0].model.server_info.process else {
                panic!("process");
            };
            p.tailscale.as_mut().unwrap().dns_name = Some(format!("{running}.tail1234.ts.net"));
            s.keep_tailscale_on_as(&name);
        });
        assert_eq!(changes(&sent), expected, "{running}");
    }
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_moved_binary_offers_to_update_the_drop_in() {
    let _families = rune::text::with_families("Inter", "Inter");
    let (mut ws, root) = local("stale");
    let place = ws.server_unit_place.clone().unwrap();
    place.keep_on("rex-melog").unwrap();
    // An install drop-in moves the binary after the drop-in was written.
    std::fs::create_dir_all(root.join("config/rex.service.d")).unwrap();
    std::fs::write(
        root.join("config/rex.service.d/usrlocal.conf"),
        "[Service]\nExecStart=\nExecStart=/usr/local/bin/rex server run --log-format text\n",
    )
    .unwrap();
    ws.settings.hosts[0].endpoint = "unix:///run/user/1000/rex/server.sock".into();
    let mut rt = opened(ws);
    assert!(has(&rt, "server-tailscale-dropin-update"));
    tap(&mut rt, "server-tailscale-dropin-update");
    assert_eq!(
        place.read(),
        UnitState::On {
            name: "rex-melog".into(),
            stale: false
        }
    );
    assert!(
        std::fs::read_to_string(place.dropin())
            .unwrap()
            .contains("ExecStart=/usr/local/bin/rex server run --log-format text --tailscale")
    );
    settle(&mut rt);
    assert!(!has(&rt, "server-tailscale-dropin-update"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn only_a_local_unix_host_offers_keep_on() {
    let _families = rune::text::with_families("Inter", "Inter");
    let (mut ws, root) = local("ssh");
    ws.settings.hosts[0].endpoint = "ssh://melog".into();
    let rt = opened(ws);
    assert!(!has(&rt, "server-tailscale-kept-on"));
    assert!(
        !rt.state
            .server_unit_place
            .as_ref()
            .unwrap()
            .dropin()
            .exists()
    );
    std::fs::remove_dir_all(root).unwrap();
}
