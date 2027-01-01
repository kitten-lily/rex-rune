//! The **Set up Rex on this computer** dialog: what would run, a confirmation, Rex's own
//! output, then a connection. Nothing runs before the confirmation but a read-only look at
//! what is installed.
use super::{
    panel::PanelKind,
    theme::*,
    widgets::{Pill, pill},
    workspace::Workspace,
};
use rex_rune::{
    connection::HostCommand,
    local_install::{self, Account, Plan},
    platform::local::default_socket_endpoint,
    ssh::install::{Event, Run, append_bounded},
};
use rune::{El, Tx, col, row, text};

pub(super) const ACTION: &str = "Set up Rex on this computer…";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Phase {
    Checking,
    Refused(String),
    Review(Plan),
    Running(Plan),
    Stopping,
    Finished { code: Option<i32>, stopped: bool },
}

pub(super) struct Setup {
    pub(super) run: u64,
    pub(super) phase: Phase,
    transcript: String,
    process: Option<Run>,
}

impl Workspace {
    /// The saved host for this computer's own server, whatever it is called.
    fn local_host(&self) -> Option<usize> {
        let endpoint = default_socket_endpoint();
        self.settings
            .hosts
            .iter()
            .position(|host| host.endpoint == endpoint)
    }

    pub(super) fn can_set_up_local(&self, host: usize) -> bool {
        local_install::SUPPORTED
            && self.local_host() == Some(host)
            && self.hosts.get(host).is_some_and(|h| !h.model.connected)
    }

    pub(super) fn open_local_setup(&mut self) {
        if !self.local_host().is_some_and(|h| self.can_set_up_local(h)) {
            return;
        }
        self.open_panel(PanelKind::SetUpLocal, "Set up Rex on this computer?", &[]);
        self.install_serial += 1;
        let run = self.install_serial;
        self.local_setup = Some(Setup {
            run,
            phase: Phase::Checking,
            transcript: String::new(),
            process: None,
        });
        #[cfg(not(test))]
        {
            let handle = self.handle.clone();
            if let Err(error) = std::thread::Builder::new()
                .name("rex-local-check".into())
                .spawn(move || {
                    let plan = local_install::probe();
                    handle.update(move |s, _| s.local_setup_checked(run, plan));
                })
            {
                self.local_setup_checked(run, Err(error.into()));
            }
        }
    }

    pub(super) fn local_setup_checked(&mut self, serial: u64, plan: anyhow::Result<Plan>) {
        if let Some(setup) = &mut self.local_setup
            && setup.run == serial
            && setup.phase == Phase::Checking
        {
            setup.phase = match plan {
                Ok(plan) => Phase::Review(plan),
                Err(error) => Phase::Refused(format!("{error:#}")),
            };
        }
    }

    fn begin_local_setup(&mut self, serial: u64) {
        #[cfg(not(test))]
        let handle = self.handle.clone();
        let Some(setup) = &mut self.local_setup else {
            return;
        };
        let Phase::Review(plan) = setup.phase else {
            return;
        };
        if setup.run != serial {
            return;
        }
        #[cfg(not(test))]
        match local_install::start(plan, move |event| {
            handle.update(move |s, _| s.local_setup_event(serial, event));
        }) {
            Ok(process) => setup.process = Some(process),
            Err(error) => {
                setup.phase = Phase::Refused(format!("{error:#}"));
                return;
            }
        }
        setup.phase = Phase::Running(plan);
    }

    pub(super) fn local_setup_event(&mut self, serial: u64, event: Event) {
        let Some(setup) = &mut self.local_setup else {
            return;
        };
        if setup.run != serial || !matches!(setup.phase, Phase::Running(_) | Phase::Stopping) {
            return;
        }
        match event {
            Event::Output(text) => append_bounded(&mut setup.transcript, &text),
            Event::Exited { code } => {
                setup.process.take();
                let stopped = setup.phase == Phase::Stopping;
                setup.phase = Phase::Finished { code, stopped };
                if code == Some(0)
                    && let Some(host) = self.local_host()
                    && self.hosts.get(host).is_some_and(|h| !h.model.connected)
                {
                    self.send(host, HostCommand::Reconnect);
                }
            }
            // These commands ask nothing. One that did would wait, with Stop on offer.
            _ => {}
        }
    }

    /// Ends whatever the dialog was doing, as closing it does.
    pub(super) fn stop_local_setup(&mut self) {
        let Some(setup) = &mut self.local_setup else {
            return;
        };
        match setup.phase {
            Phase::Running(_) => {
                setup.phase = Phase::Stopping;
                if let Some(process) = &setup.process {
                    process.stop();
                }
            }
            Phase::Checking | Phase::Review(_) => self.local_setup = None,
            _ => {}
        }
    }

    /// Enter takes the safe way out, and does nothing while a command runs.
    pub(super) fn local_setup_enter(&mut self, tx: &mut Tx) {
        if !tx.key_repeat()
            && self
                .local_setup
                .as_ref()
                .is_some_and(|s| !matches!(s.phase, Phase::Running(_) | Phase::Stopping))
        {
            self.cancel_panel(tx);
        }
    }
}

fn explain(plan: Plan) -> &'static str {
    match plan {
        Plan::Install(Account::Ordinary) => {
            "Rex isn't installed for your account yet. This downloads and runs Rex's own installer, which checks what it downloads and needs no root:\n\
            • Puts rex in ~/.local/bin.\n\
            • With systemd, starts your server when something connects, including this app, and keeps it running after you log out. Without systemd, starts it once, now.\n\n\
            Rex Rune then connects to it."
        }
        Plan::Install(Account::Homed) => {
            "Rex isn't installed for your account yet. This downloads and runs Rex's own installer, which checks what it downloads and needs no root:\n\
            • Puts rex in ~/.local/bin.\n\
            • Starts your server when something connects, including this app, while you are signed in.\n\n\
            Your account uses systemd-homed, so your home folder is locked until you sign in. Rex's installer turns on lingering, which would start your services before that and keep them from being found. If lingering is off now, this turns it back off.\n\n\
            Rex Rune then connects to it."
        }
        Plan::Service(Account::Homed) => {
            "Rex is installed, but its server isn't running. This sets up your own server without root. It starts when something connects, including this app, while you are signed in.\n\n\
            Your account uses systemd-homed, so your home folder is locked until you sign in. Keep lingering off: it would start your services before that and keep them from being found.\n\n\
            Rex Rune then connects to it."
        }
        Plan::Service(Account::Ordinary) => {
            "Rex is installed, but its server isn't running. This sets up your own server without root. It starts when something connects, including this app, and keeps running after you log out.\n\n\
            Rex Rune then connects to it."
        }
        Plan::Start => {
            "Rex is installed, but its server isn't running. This computer doesn't use systemd, so this starts the server now. Start it again after a restart.\n\n\
            Rex Rune then connects to it."
        }
    }
}

pub(super) fn dialog(s: &Workspace) -> El {
    let Some(setup) = &s.local_setup else {
        return col();
    };
    let serial = setup.run;
    let paragraph = |body: &str| {
        text(body)
            .font(ui(12.))
            .color(rgb(muted_on_popover()))
            .wrap()
    };
    let heading = &s.panel.as_ref().expect("setup panel").title;
    let mut body = col()
        .gap(12.)
        .min_h(0.)
        .shrink()
        .child(text(heading).font(strong(17.)).color(rgb(ink())).wrap());
    let mut actions = row().gap(8.).justify_end();
    match &setup.phase {
        Phase::Checking => {
            body = body.child(paragraph("Checking what is installed…"));
            actions = actions.child(close("Not now"));
        }
        Phase::Refused(reason) => {
            body = body.child(
                text(reason)
                    .font(ui(12.))
                    .color(rgb(danger_on_popover()))
                    .wrap(),
            );
            actions = actions.child(close("Close"));
        }
        Phase::Review(plan) => {
            let mut details = col().gap(12.).child(paragraph(explain(*plan))).child(
                super::ssh_setup::command_well(
                    "Runs",
                    plan.command(),
                    copy("copy-local-setup", plan.command(), 3),
                ),
            );
            if matches!(plan, Plan::Install(_)) {
                details = details.child(super::ssh_setup::command_well(
                    "Or for every account: run this in a terminal instead. It asks for root.",
                    local_install::SYSTEM_COMMAND,
                    copy("copy-system-setup", local_install::SYSTEM_COMMAND, 4),
                ));
            }
            body = body.child(
                col()
                    .min_h(0.)
                    .shrink()
                    .scroll(rune::ScrollSpec {
                        stick_bottom: false,
                    })
                    .scroll_edge_fade(10.)
                    .child(details),
            );
            let label = match plan {
                Plan::Install(_) => "Install Rex",
                Plan::Service(_) => "Set up server",
                Plan::Start => "Start server",
            };
            actions = actions.child(close("Not now")).child(
                pill(
                    "begin-local-setup",
                    label,
                    Pill::Primary,
                    32.,
                    move |s: &mut Workspace, _| s.begin_local_setup(serial),
                )
                .tab_index(2),
            );
        }
        phase @ (Phase::Running(_) | Phase::Stopping | Phase::Finished { .. }) => {
            body = body.child(
                col()
                    .key("local-setup-transcript")
                    .h(210.)
                    .min_h(0.)
                    .shrink()
                    .scroll(rune::ScrollSpec { stick_bottom: true })
                    .scroll_edge_fade(10.)
                    .child(
                        text(&setup.transcript)
                            .font(ui(12.).mono())
                            .color(rgb(ink()))
                            .wrap(),
                    ),
            );
            let message = match phase {
                Phase::Running(Plan::Install(_)) => {
                    "Installing Rex… Closing this dialog stops it.".into()
                }
                Phase::Running(_) => "Setting up… Closing this dialog stops it.".into(),
                Phase::Stopping => "Stopping…".into(),
                Phase::Finished { stopped: true, .. } => {
                    "Stopped. Some of it may already be done. Running this again is safe.".into()
                }
                Phase::Finished { code: Some(0), .. } => "Done. Your server answers, and Rex Rune is connecting to it.".into(),
                Phase::Finished { code: Some(local_install::NO_ANSWER), .. } => {
                    "Rex is set up, but its server doesn't answer. What it says is above. Running this again is safe.".into()
                }
                Phase::Finished { code, .. } => format!(
                    "That didn't finish ({}). Its last lines are above. Running this again is safe.",
                    code.map_or_else(|| "no exit status".into(), |n| format!("status {n}"))
                ),
                _ => String::new(),
            };
            body = body.child(paragraph(&message));
            if matches!(phase, Phase::Finished { .. }) {
                actions = actions.child(close("Close"));
            } else if matches!(phase, Phase::Running(_)) {
                actions = actions.child(
                    pill(
                        "stop-local-setup",
                        "Stop",
                        Pill::Neutral,
                        32.,
                        |s: &mut Workspace, _| s.stop_local_setup(),
                    )
                    .tab_index(1),
                );
            }
        }
    }
    body.child(actions)
}

fn close(label: &'static str) -> El {
    super::dialogs::safe_default(pill(
        "close-local-setup",
        label,
        Pill::Neutral,
        32.,
        |s: &mut Workspace, tx: &mut Tx| s.cancel_panel(tx),
    ))
    .tab_index(1)
}

fn copy(key: &'static str, command: &'static str, tab: i32) -> El {
    pill(
        key,
        "Copy",
        Pill::Neutral,
        24.,
        move |_: &mut Workspace, tx: &mut Tx| tx.copy(command.to_owned()),
    )
    .label("Copy command")
    .tab_index(tab)
}
