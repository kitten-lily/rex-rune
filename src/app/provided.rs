//! Activity entries that programs publish (#11). A program such as Axel finds this client by
//! the actions it declares and calls `client.activity.put` and `client.activity.withdraw` on
//! it with `client.perform`. Each entry is a lease: it lasts `ttl_s` unless the program puts
//! it again. A click asks the program that published the entry, with
//! `client.activity.activate`, and shows the tab it answers with.
//!
//! Entries belong to the client Rex says sent them, so a second program can't replace or
//! withdraw another's by using the same provider name. They are kept only in memory, per
//! host, and only while the person allows that host's programs to publish.
use super::{
    navigation::Visit,
    remote::REMOTE_OFF_ACTIVITY,
    workspace::{HostId, Workspace},
};
use rex_rune::connection::{
    HostCommand,
    activate::{self, Outcome as Answer},
    activity::ProgramState,
    perform::{Outcome, Pending, sanitize_text},
};
use rune::Tx;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

pub const PUT: &str = "client.activity.put";
pub const WITHDRAW: &str = "client.activity.withdraw";
/// Entries one host's programs may have at once.
pub const MAX_ENTRIES: usize = 64;
pub const DEFAULT_TTL: Duration = Duration::from_secs(300);
const MIN_TTL_S: u64 = 30;
const MAX_TTL_S: u64 = 900;
const MAX_ID: usize = 128;
const MAX_TITLE: usize = 80;
const MAX_DETAIL: usize = 200;

/// Which entry: its host, the client that published it, and the program's own names.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntryKey {
    pub host: HostId,
    pub publisher: String,
    pub provider: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub state: ProgramState,
    pub detail: Option<String>,
    /// Where the program says the entry belongs, for grouping only.
    pub session: Option<String>,
    /// The pane the entry is about, if it has one: while that pane has an Activity row of its
    /// own, this entry is left out.
    pub block: Option<String>,
    pub activatable: bool,
    /// Who published it, as Rex identified the client, for the row's help text.
    pub publisher_name: String,
    pub expires: Instant,
    /// Put order, kept across renewals so a refresh never reorders the list.
    pub order: u64,
    /// Done and not yet clicked.
    pub unseen_done: bool,
    /// A click is waiting for the program's answer.
    pub activating: bool,
}

#[derive(Default)]
pub struct ProvidedState {
    pub entries: BTreeMap<EntryKey, Entry>,
    next_order: u64,
    next_click: u64,
    /// Clicks waiting for an answer, by click id.
    clicks: BTreeMap<u64, EntryKey>,
}

impl ProvidedState {
    /// The next instant an entry expires, to wake for it.
    pub fn next_expiry(&self) -> Option<Instant> {
        self.entries.values().map(|e| e.expires).min()
    }

    fn forget_host(&mut self, host: HostId) {
        self.entries.retain(|key, _| key.host != host);
        self.clicks.retain(|_, key| key.host != host);
    }
}

/// An identifier the program chose: non-empty, short, printable ASCII without spaces.
fn identifier(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|v| !v.is_empty() && v.len() <= MAX_ID && v.bytes().all(|b| b.is_ascii_graphic()))
}

fn state(value: &Value) -> Option<ProgramState> {
    Some(match value.as_str()? {
        "working" => ProgramState::Working,
        "blocked" => ProgramState::Blocked,
        "error" => ProgramState::Error,
        "done" => ProgramState::Done,
        "idle" => ProgramState::Idle,
        _ => return None,
    })
}

/// The argument schemas declared to Rex, which checks them before a request reaches this
/// client. [`put_args`] and [`withdraw_args`] check them again.
pub fn put_schema() -> Value {
    let id = json!({"type": "string", "minLength": 1, "maxLength": MAX_ID});
    json!({
        "type": "object",
        "properties": {
            "provider": id, "id": id,
            "title": {"type": "string", "minLength": 1, "maxLength": 1024},
            "state": {"type": "string", "enum": ["working", "blocked", "error", "done", "idle"]},
            "detail": {"type": "string", "maxLength": 2048},
            "session_id": id, "block_id": id,
            "activatable": {"type": "boolean"},
            "ttl_s": {"type": "integer", "minimum": MIN_TTL_S, "maximum": MAX_TTL_S},
        },
        "required": ["provider", "id", "title", "state"],
        "additionalProperties": false,
    })
}

pub fn withdraw_schema() -> Value {
    let id = json!({"type": "string", "minLength": 1, "maxLength": MAX_ID});
    json!({
        "type": "object",
        "properties": {"provider": id, "id": id},
        "required": ["provider"],
        "additionalProperties": false,
    })
}

const PUT_KEYS: [&str; 9] = [
    "provider",
    "id",
    "title",
    "state",
    "detail",
    "session_id",
    "block_id",
    "activatable",
    "ttl_s",
];

/// A valid put, read: everything but the time it expires and its order.
pub struct Put {
    pub provider: String,
    pub id: String,
    pub title: String,
    pub state: ProgramState,
    pub detail: Option<String>,
    pub session: Option<String>,
    pub block: Option<String>,
    pub activatable: bool,
    pub ttl: Duration,
}

pub fn put_args(args: &Value) -> Option<Put> {
    let object = args.as_object()?;
    if !object.keys().all(|k| PUT_KEYS.contains(&k.as_str())) {
        return None;
    }
    let optional_id = |key: &str| match args.get(key) {
        None => Some(None),
        Some(value) => identifier(value).map(|v| Some(v.to_owned())),
    };
    let title = sanitize_text(args["title"].as_str()?, MAX_TITLE);
    if title.is_empty() {
        return None;
    }
    let detail = match args.get("detail") {
        None => None,
        Some(value) => Some(sanitize_text(value.as_str()?, MAX_DETAIL)).filter(|d| !d.is_empty()),
    };
    let activatable = match args.get("activatable") {
        None => false,
        Some(value) => value.as_bool()?,
    };
    let ttl = match args.get("ttl_s") {
        None => DEFAULT_TTL,
        Some(value) => {
            let seconds = value
                .as_u64()
                .filter(|s| (MIN_TTL_S..=MAX_TTL_S).contains(s))?;
            Duration::from_secs(seconds)
        }
    };
    Some(Put {
        provider: identifier(&args["provider"])?.to_owned(),
        id: identifier(&args["id"])?.to_owned(),
        title,
        state: state(&args["state"])?,
        detail,
        session: optional_id("session_id")?,
        block: optional_id("block_id")?,
        activatable,
        ttl,
    })
}

/// A valid withdraw: the provider, and one entry or all of that provider's.
pub fn withdraw_args(args: &Value) -> Option<(String, Option<String>)> {
    let object = args.as_object()?;
    if !object.keys().all(|k| k == "provider" || k == "id") {
        return None;
    }
    let id = match args.get("id") {
        None => None,
        Some(value) => Some(identifier(value)?.to_owned()),
    };
    Some((identifier(&args["provider"])?.to_owned(), id))
}

impl Workspace {
    /// Whether host `index`'s programs may publish Activity entries.
    pub fn activity_from_programs(&self, index: usize) -> bool {
        self.settings
            .hosts
            .get(index)
            .is_some_and(|h| self.settings.activity_from_programs.contains(&h.endpoint))
    }

    /// Turn Activity from programs on or off for host `index`. Off drops its entries at once.
    pub fn toggle_activity_from_programs(&mut self, index: usize) {
        let Some(host) = self.settings.hosts.get(index) else {
            return;
        };
        let endpoint = host.endpoint.clone();
        if !self.settings.activity_from_programs.remove(&endpoint) {
            self.settings.activity_from_programs.insert(endpoint);
        } else {
            let id = self.hosts[index].id;
            self.provided.forget_host(id);
        }
        // Forget hosts that are gone or have moved to another endpoint.
        let endpoints: Vec<String> = self
            .settings
            .hosts
            .iter()
            .map(|h| h.endpoint.clone())
            .collect();
        self.settings
            .activity_from_programs
            .retain(|e| endpoints.contains(e));
        self.save();
    }

    /// The entries to list: those of hosts whose programs may publish now.
    pub fn allowed_provided(&self) -> Vec<(&EntryKey, &Entry)> {
        self.provided
            .entries
            .iter()
            .filter(|(key, _)| {
                self.host_index(key.host)
                    .is_some_and(|i| self.activity_from_programs(i))
            })
            .collect()
    }

    pub(super) fn forget_provided(&mut self, host: HostId) {
        self.provided.forget_host(host);
    }

    /// Refuse a put or withdraw this host's programs may not make now, before anything
    /// changes: not allowed, disconnected, from an earlier connection, or waited too long.
    pub(super) fn provided_gate(
        &mut self,
        index: usize,
        pending: &Pending,
    ) -> Result<String, Outcome> {
        let model = &self.hosts[index].model;
        if pending.epoch != model.connection_epoch
            || !model.connected
            || pending.received.elapsed() >= rex_rune::connection::perform::MAX_WAIT
        {
            return Err(Outcome::error(
                "internal",
                "Rex Rune did not act in time or the host disconnected; nothing was done.",
            ));
        }
        if !self.activity_from_programs(index) {
            if self.activity_off_notices.insert(self.hosts[index].id) {
                self.inform(format!(
                    "{} on {} wants to show Activity. Allow it in Settings → Remote Hosts → Activity from programs.",
                    pending.request.requester, self.settings.hosts[index].label
                ));
            }
            return Err(Outcome::error("refused", REMOTE_OFF_ACTIVITY));
        }
        let publisher = pending.request.requester.client_id.clone();
        if publisher.is_empty() {
            return Err(Outcome::error(
                "bad_request",
                "Rex did not say which client sent this; nothing was done.",
            ));
        }
        Ok(publisher)
    }

    /// Apply a `client.activity.put` that passed [`Self::provided_gate`].
    pub(super) fn provided_put(
        &mut self,
        index: usize,
        pending: &Pending,
        publisher: String,
    ) -> Outcome {
        let Some(put) = put_args(&pending.request.args) else {
            return Outcome::error(
                "bad_request",
                "Invalid arguments for client.activity.put; nothing was done.",
            );
        };
        let now = Instant::now();
        self.expire_provided(now);
        let key = EntryKey {
            host: self.hosts[index].id,
            publisher,
            provider: put.provider,
            id: put.id,
        };
        let on_host = self
            .provided
            .entries
            .keys()
            .filter(|k| k.host == key.host)
            .count();
        let existing = self.provided.entries.get(&key);
        if existing.is_none() && on_host >= MAX_ENTRIES {
            return Outcome::error(
                "refused",
                format!(
                    "This host already shows {MAX_ENTRIES} entries from programs; withdraw some first."
                ),
            );
        }
        let (order, unseen_done, activating) = match existing {
            Some(old) => (
                old.order,
                // Done becomes unseen only when it changes to Done, not on each renewal.
                if put.state == ProgramState::Done {
                    old.unseen_done || old.state != ProgramState::Done
                } else {
                    false
                },
                old.activating,
            ),
            None => {
                self.provided.next_order += 1;
                (
                    self.provided.next_order,
                    put.state == ProgramState::Done,
                    false,
                )
            }
        };
        let entry = Entry {
            title: put.title,
            state: put.state,
            detail: put.detail,
            session: put.session,
            block: put.block,
            activatable: put.activatable,
            publisher_name: pending.request.requester.to_string(),
            expires: now + put.ttl,
            order,
            unseen_done,
            activating,
        };
        self.provided.entries.insert(key, entry);
        Outcome::Performed
    }

    /// Apply a `client.activity.withdraw` that passed [`Self::provided_gate`]. Withdrawing
    /// what isn't there succeeds: a refresh may race an expiry.
    pub(super) fn provided_withdraw(
        &mut self,
        index: usize,
        pending: &Pending,
        publisher: String,
    ) -> Outcome {
        let Some((provider, id)) = withdraw_args(&pending.request.args) else {
            return Outcome::error(
                "bad_request",
                "Invalid arguments for client.activity.withdraw; nothing was done.",
            );
        };
        let host = self.hosts[index].id;
        self.provided.entries.retain(|key, _| {
            !(key.host == host
                && key.publisher == publisher
                && key.provider == provider
                && id.as_ref().is_none_or(|id| *id == key.id))
        });
        Outcome::Performed
    }

    /// Drop expired entries. Returns whether any went.
    pub fn expire_provided(&mut self, now: Instant) -> bool {
        let before = self.provided.entries.len();
        self.provided.entries.retain(|_, e| e.expires > now);
        self.provided.entries.len() != before
    }

    /// A click on a provided row: ask the program that published it. Rechecks that the entry
    /// is still there, still allowed and its host still connected.
    pub fn activate_provided(&mut self, key: &EntryKey) {
        let now = Instant::now();
        self.expire_provided(now);
        let Some(index) = self.host_index(key.host) else {
            return;
        };
        if !self.hosts[index].model.connected {
            let label = self.settings.hosts[index].label.clone();
            self.inform(format!("{label} is offline."));
            return;
        }
        if !self.activity_from_programs(index) {
            return;
        }
        let Some(entry) = self.provided.entries.get_mut(key) else {
            self.inform("That entry is no longer shown.");
            return;
        };
        entry.unseen_done = false;
        if !entry.activatable || entry.activating {
            return;
        }
        entry.activating = true;
        self.provided.next_click += 1;
        let id = self.provided.next_click;
        self.provided.clicks.insert(id, key.clone());
        let session = self.hosts[index].model.selected.clone();
        let epoch = self.hosts[index].model.connection_epoch;
        self.send(
            index,
            HostCommand::Activate(activate::Request {
                id,
                epoch,
                client_id: key.publisher.clone(),
                provider: key.provider.clone(),
                entry: key.id.clone(),
                session,
            }),
        );
    }

    /// The program's answers to clicks on host `index`: show the tab it names, or say why not.
    pub(super) fn finish_activations(
        &mut self,
        index: usize,
        answers: Vec<(u64, Answer)>,
        tx: &mut Tx,
    ) {
        for (id, answer) in answers {
            let Some(key) = self.provided.clicks.remove(&id) else {
                continue;
            };
            if key.host != self.hosts[index].id {
                continue;
            }
            let title = match self.provided.entries.get_mut(&key) {
                Some(entry) => {
                    entry.activating = false;
                    entry.title.clone()
                }
                None => key.id.clone(),
            };
            match answer {
                Answer::Target {
                    session, window, ..
                } => self.navigate_to(
                    Visit {
                        host: key.host,
                        session,
                        window: Some(window),
                    },
                    tx,
                ),
                Answer::Acknowledged => {}
                Answer::Failed { code, message } => {
                    // A program that has gone for good can't answer any of its entries.
                    if code.as_deref() == Some("not_found") {
                        self.provided
                            .entries
                            .retain(|k, _| !(k.host == key.host && k.publisher == key.publisher));
                        self.inform(format!(
                            "The program that showed {title} has gone, so its Activity entries were removed."
                        ));
                    } else {
                        let message = sanitize_text(&message, 200);
                        self.notify(format!("Could not open {title}: {message}"));
                    }
                }
            }
        }
    }
}
