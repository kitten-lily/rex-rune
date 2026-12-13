//! The Activity view's model: one row per pane that has something to say, across hosts,
//! ranked by how much it needs the user, with the subtasks its program reports.
use super::{activity::tab_activity, terminals::Run, workspace::Workspace};
use super::{
    activity::{self, TabActivity},
    program_icons::{ProgramIcon, program_icon},
    provided::{Entry, EntryKey},
    workspace::HostId,
};
use rex_rune::connection::activity::time::Age;
use rex_rune::connection::{
    HostModel,
    activity::{ProgramState, StatusRecord, TERMINAL as TERMINAL_CREATOR},
};
use rex_rune::settings::ActivityGrouping;
use std::collections::HashSet;
use std::time::Instant;

/// Where a row leads: the pane to focus.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneRef {
    pub host: HostId,
    pub session: String,
    pub window: String,
    pub block: String,
}

/// One subtask a program reports, from a record whose ID is not empty.
#[derive(Clone, Debug, PartialEq)]
pub struct TaskLine {
    pub id: String,
    pub depth: usize,
    pub title: String,
    pub record: StatusRecord,
}

/// What a row is: a pane, or an entry a program published (#11).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowTarget {
    Pane(PaneRef),
    Provided(EntryKey),
}

impl RowTarget {
    pub fn host(&self) -> HostId {
        match self {
            Self::Pane(pane) => pane.host,
            Self::Provided(key) => key.host,
        }
    }

    /// A stable key for the row's elements: the pane's block, or the entry's identity.
    pub fn key(&self) -> String {
        match self {
            Self::Pane(pane) => pane.block.clone(),
            Self::Provided(key) => {
                format!("provided:{}:{}:{}", key.publisher, key.provider, key.id)
            }
        }
    }

    pub fn pane(&self) -> Option<&PaneRef> {
        match self {
            Self::Pane(pane) => Some(pane),
            Self::Provided(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActivityRow {
    pub target: RowTarget,
    /// A provided row that runs nothing when pressed: its program takes no clicks.
    pub inert: bool,
    /// For a provided row, the client that published it as Rex identified it, so a program's
    /// own name for itself is never the only word on who sent it.
    pub from: Option<String>,
    pub name: String,
    /// The program's identity, shown first in `detail` only beside a label the user chose.
    pub program: Option<String>,
    pub activity: TabActivity,
    pub rank: u8,
    /// "[program · ]message · location · directory", empty parts dropped.
    pub detail: String,
    /// The pane's own message, shown in `detail` and as the row's help: a subtask's words
    /// stay on the subtask's line.
    pub message: Option<String>,
    /// The tab the pane is in, by the name its pill shows.
    pub tab: String,
    /// Where that tab is, when the list does not already say: "session · host" by priority,
    /// nothing by session.
    pub place: String,
    /// `detail` without the location, for a pane drawn inside its tab's entry, which names
    /// the tab and place once.
    pub brief: String,
    pub tasks: Vec<TaskLine>,
}

impl ActivityRow {
    /// The program the row's icon shows: the one reporting, else the foreground process.
    /// Never `program`, which beside a user's label may be the terminal title.
    pub fn icon_program(&self) -> Option<&str> {
        let a = &self.activity;
        a.source.as_deref().or(a.program.as_deref())
    }

    /// The row's icon: [`Self::icon_program`], else what its script or executable is.
    pub fn icon(&self) -> &'static ProgramIcon {
        let a = &self.activity;
        program_icon(
            self.icon_program(),
            a.script.as_deref(),
            a.executable.as_deref(),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActivityGroup {
    pub title: String,
    pub rows: Vec<ActivityRow>,
}

/// How urgent a pane is, lowest first, or None when it gets no row: Blocked 0, Error 1,
/// unseen Done 2, Working or progress alone 3, seen Done 4, Idle agents 5. A pane without
/// records and progress, a plain shell, never has a row.
pub fn activity_rank(a: &TabActivity, has_records: bool, unseen_done: bool) -> Option<u8> {
    match a.state {
        ProgramState::Blocked => Some(0),
        ProgramState::Error => Some(1),
        ProgramState::Done if unseen_done => Some(2),
        ProgramState::Done => Some(4),
        ProgramState::Working => Some(3),
        ProgramState::Idle if a.progress.is_some() => Some(3),
        ProgramState::Idle if has_records => Some(5),
        ProgramState::Idle => None,
    }
}

/// Each path's last component, with as many more as it takes to tell it from a different
/// path that ends the same way.
pub fn short_dirs(paths: &[&str]) -> Vec<String> {
    let parts: Vec<Vec<&str>> = paths
        .iter()
        .map(|p| p.split('/').filter(|c| !c.is_empty()).collect())
        .collect();
    let tail = |p: &[&str], n: usize| p[p.len().saturating_sub(n)..].join("/");
    paths
        .iter()
        .zip(&parts)
        .map(|(path, mine)| {
            if mine.is_empty() {
                return "/".to_owned();
            }
            let mut n = 1;
            while n < mine.len()
                && paths
                    .iter()
                    .zip(&parts)
                    .any(|(other, p)| other != path && tail(p, n) == tail(mine, n))
            {
                n += 1;
            }
            tail(mine, n)
        })
        .collect()
}

fn priority_title(rank: u8) -> &'static str {
    match rank {
        0 | 1 => "Needs you",
        2 => "Done",
        3 => "Working",
        4 => "Finished",
        _ => "Idle",
    }
}

struct Draft {
    row: ActivityRow,
    cwd: Option<String>,
    host: usize,
    session: usize,
    group: String,
}

/// Rows for every connected host's panes and for the entries its programs published, grouped
/// by urgency or by session. `hosts` is in host order; `unseen` is the workspace's unseen Done
/// panes, by host and block; `provided` holds only entries the person allows.
pub fn activity_groups(
    hosts: &[(HostId, &str, &HostModel)],
    unseen: &HashSet<(HostId, String)>,
    provided: &[(&EntryKey, &Entry)],
    grouping: ActivityGrouping,
    show_idle: bool,
    generated: bool,
) -> Vec<ActivityGroup> {
    let mut drafts = Vec::new();
    for (host, &(id, host_label, model)) in hosts.iter().enumerate() {
        if !model.connected {
            continue;
        }
        for (session, info) in model.sessions.iter().enumerate() {
            let Some(view) = model.views.get(&info.session_id) else {
                continue;
            };
            for window in &view.windows {
                let Some(window_id) = window.window_id.as_deref() else {
                    continue;
                };
                let tab = activity::tab_name(model, window, generated);
                for block in window.layers.iter().flat_map(|l| &l.blocks) {
                    let Some(block_id) = block.block_id.as_deref() else {
                        continue;
                    };
                    if block.creator_name.as_deref() != Some(TERMINAL_CREATOR) {
                        continue;
                    }
                    let records = model.activity.get(block_id).filter(|r| !r.is_empty());
                    let a = activity::pane_activity(model, block_id);
                    let done_unseen = unseen.contains(&(id, block_id.to_owned()));
                    let Some(rank) = activity_rank(&a, records.is_some(), done_unseen) else {
                        continue;
                    };
                    if rank == 5 && !show_idle {
                        continue;
                    }
                    let program = (!activity::label_is_default(block))
                        .then(|| {
                            a.source
                                .clone()
                                .or_else(|| model.title(block_id).map(str::to_owned))
                        })
                        .flatten();
                    let place = match grouping {
                        ActivityGrouping::Priority => {
                            join([Some(info.label.as_str()), Some(host_label)])
                        }
                        ActivityGrouping::Session => String::new(),
                    };
                    let location = join([Some(tab.as_str()), Some(place.as_str())]);
                    // The pane's own words. `a` folds every record, so with subtasks its
                    // message may be a subtask's, which already has a line of its own below.
                    let own = records.and_then(|r| r.get(""));
                    let has_tasks = records.is_some_and(|r| r.keys().any(|id| !id.is_empty()));
                    let msg = if has_tasks {
                        own.and_then(|r| r.msg.clone())
                    } else {
                        a.msg.clone()
                    };
                    let brief = join([program.as_deref(), msg.as_deref()]);
                    let detail = join([Some(brief.as_str()), Some(&location)]);
                    let mut tasks: Vec<_> = records
                        .into_iter()
                        .flatten()
                        .filter(|(task, _)| !task.is_empty())
                        .map(|(task, record)| TaskLine {
                            id: task.clone(),
                            depth: task.matches('/').count(),
                            title: record
                                .title
                                .clone()
                                .unwrap_or_else(|| task.rsplit('/').next().unwrap_or(task).into()),
                            record: record.clone(),
                        })
                        .collect();
                    // Parent first: in plain string order "build-x" would sit between
                    // "build" and its child "build/test", since '-' sorts before '/'.
                    tasks.sort_by(|a, b| a.id.split('/').cmp(b.id.split('/')));
                    drafts.push(Draft {
                        row: ActivityRow {
                            target: RowTarget::Pane(PaneRef {
                                host: id,
                                session: info.session_id.clone(),
                                window: window_id.to_owned(),
                                block: block_id.to_owned(),
                            }),
                            inert: false,
                            from: None,
                            name: activity::pane_name(model, block, generated),
                            program,
                            activity: a,
                            rank,
                            detail,
                            message: msg,
                            tab: tab.clone(),
                            place,
                            brief,
                            tasks,
                        },
                        cwd: model.cwds.get(block_id).filter(|c| !c.is_empty()).cloned(),
                        host,
                        session,
                        group: format!("{} · {host_label}", info.label),
                    });
                }
            }
        }
    }
    provided_drafts(hosts, provided, grouping, show_idle, &mut drafts);
    let with_cwd: Vec<&str> = drafts.iter().filter_map(|d| d.cwd.as_deref()).collect();
    let mut short = short_dirs(&with_cwd).into_iter();
    for draft in &mut drafts {
        if draft.cwd.is_some() {
            let dir = short.next().unwrap_or_default();
            draft.row.detail = join([Some(draft.row.detail.as_str()), Some(dir.as_str())]);
            draft.row.brief = join([Some(draft.row.brief.as_str()), Some(dir.as_str())]);
        }
    }
    let mut groups: Vec<(u8, usize, usize, ActivityGroup)> = Vec::new();
    // The sort is stable, so ties keep host, session, tab and layout order.
    drafts.sort_by_key(|d| match grouping {
        ActivityGrouping::Priority => d.row.rank,
        ActivityGrouping::Session => 0,
    });
    for d in drafts {
        let title = match grouping {
            ActivityGrouping::Priority => priority_title(d.row.rank).to_owned(),
            ActivityGrouping::Session => d.group.clone(),
        };
        let at = groups.iter().position(|(_, h, s, g)| match grouping {
            ActivityGrouping::Priority => g.title == title,
            ActivityGrouping::Session => (*h, *s) == (d.host, d.session),
        });
        match at {
            Some(i) => {
                groups[i].0 = groups[i].0.min(d.row.rank);
                groups[i].3.rows.push(d.row);
            }
            None => groups.push((
                d.row.rank,
                d.host,
                d.session,
                ActivityGroup {
                    title,
                    rows: vec![d.row],
                },
            )),
        }
    }
    if grouping == ActivityGrouping::Session {
        groups.sort_by_key(|(rank, host, session, _)| (*rank, *host, *session));
    }
    groups.into_iter().map(|(.., g)| g).collect()
}

/// Drafts for the entries programs published, after the panes' drafts. An entry about a pane
/// that already has a row of its own is left out, so a thread shows once; an entry whose pane
/// has no row, because it isn't open or the filters hide it, stays.
fn provided_drafts(
    hosts: &[(HostId, &str, &HostModel)],
    provided: &[(&EntryKey, &Entry)],
    grouping: ActivityGrouping,
    show_idle: bool,
    drafts: &mut Vec<Draft>,
) {
    let shown: HashSet<(HostId, String)> = drafts
        .iter()
        .filter_map(|d| d.row.target.pane().map(|p| (p.host, p.block.clone())))
        .collect();
    let mut entries: Vec<&(&EntryKey, &Entry)> = provided.iter().collect();
    entries.sort_by_key(|(_, e)| e.order);
    for (key, entry) in entries {
        let Some((host, &(_, host_label, model))) = hosts
            .iter()
            .enumerate()
            .find(|(_, (id, _, _))| *id == key.host)
        else {
            continue;
        };
        if !model.connected
            || entry
                .block
                .as_ref()
                .is_some_and(|b| shown.contains(&(key.host, b.clone())))
        {
            continue;
        }
        let a = TabActivity {
            state: entry.state,
            msg: entry.detail.clone(),
            live: true,
            source: Some(key.provider.clone()),
            ..TabActivity::default()
        };
        let Some(rank) = activity_rank(&a, true, entry.unseen_done) else {
            continue;
        };
        if rank == 5 && !show_idle {
            continue;
        }
        let session = entry
            .session
            .as_ref()
            .and_then(|id| model.sessions.iter().position(|s| s.session_id == *id));
        let session_label = session.map(|i| model.sessions[i].label.as_str());
        let place = match grouping {
            ActivityGrouping::Priority => join([session_label, Some(host_label)]),
            ActivityGrouping::Session => String::new(),
        };
        let brief = join([Some(key.provider.as_str()), entry.detail.as_deref()]);
        let detail = join([Some(brief.as_str()), Some(place.as_str())]);
        drafts.push(Draft {
            row: ActivityRow {
                target: RowTarget::Provided((*key).clone()),
                inert: !entry.activatable,
                from: Some(entry.publisher_name.clone()),
                name: entry.title.clone(),
                program: None,
                activity: a,
                rank,
                detail,
                message: entry.detail.clone(),
                tab: String::new(),
                place,
                brief,
                tasks: Vec::new(),
            },
            cwd: None,
            host,
            // Entries outside a known session group after that host's sessions.
            session: session.unwrap_or(usize::MAX),
            group: match session_label {
                Some(label) => format!("{label} · {host_label}"),
                None => format!("Programs · {host_label}"),
            },
        });
    }
}

fn join<'a>(parts: impl IntoIterator<Item = Option<&'a str>>) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A session's activity across all its tabs, and how many panes need the user (Blocked or
/// Error). None until its view is known, and while its host is offline, whose reports are stale.
pub fn session_activity(model: &HostModel, session: &str) -> Option<(TabActivity, usize)> {
    if !model.connected {
        return None;
    }
    let view = model.views.get(session)?;
    let needing = view
        .windows
        .iter()
        .flat_map(|w| &w.layers)
        .flat_map(|l| &l.blocks)
        .filter_map(|b| b.block_id.as_deref())
        .filter(|b| {
            matches!(
                activity::pane_activity(model, b).state,
                ProgramState::Blocked | ProgramState::Error
            )
        })
        .count();
    Some((activity::view_activity(model, session)?, needing))
}

pub struct Presentation {
    pub icon: &'static ProgramIcon,
    pub place: String,
    pub tone: u32,
    pub elapsed: Option<Elapsed>,
}

pub struct TabTime {
    pub(super) epoch: u64,
    state: ProgramState,
    age: Option<Age>,
    pub(super) run: Run,
}

/// One cached window, with the position it occupies in its own session.
pub(super) struct KnownTab<'a> {
    pub host: usize,
    pub session: &'a rexrs::api::session::Session,
    pub window: &'a rexrs::api::session::Window,
    pub id: &'a str,
    pub position: usize,
}

pub struct Elapsed {
    pub text: String,
    pub label: String,
}

pub(super) fn elapsed(age: Age, state: ProgramState, now: Instant) -> Elapsed {
    let seconds = age.elapsed(now).as_secs();
    let (short, long) = if seconds < 60 {
        ("now".into(), "less than a minute".into())
    } else {
        let (n, unit, suffix) = if seconds < 3600 {
            (seconds / 60, "minute", "m")
        } else if seconds < 86400 {
            (seconds / 3600, "hour", "h")
        } else {
            (seconds / 86400, "day", "d")
        };
        (
            format!("{n}{suffix}"),
            format!("{n} {unit}{}", if n == 1 { "" } else { "s" }),
        )
    };
    let state = match state {
        ProgramState::Blocked => "waiting",
        ProgramState::Error => "in error",
        ProgramState::Working => "working",
        ProgramState::Done => "done",
        ProgramState::Idle => "idle",
    };
    if age.reported {
        Elapsed {
            text: format!("reported {short}"),
            label: format!("Known {state} from a report {long} ago; state may have begun earlier"),
        }
    } else {
        Elapsed {
            text: short,
            label: format!("Observed {state} for {long}"),
        }
    }
}

/// Oldest known current record in the winning group, or none when any record in that
/// group has no known age: an exact-looking time from one pane must not stand for a tab
/// whose other pane has been in the state for an unknown, perhaps longer, time. A
/// completion latch without a matching Done record has no timestamp. Never let a progress
/// change choose a new age.
fn tab_age(
    model: &HostModel,
    session: &str,
    id: &str,
    state: ProgramState,
    now: Instant,
) -> Option<Age> {
    let window = model
        .views
        .get(session)?
        .windows
        .iter()
        .find(|w| w.window_id.as_deref() == Some(id))?;
    window
        .layers
        .iter()
        .flat_map(|l| &l.blocks)
        .filter_map(|b| model.activity.get(b.block_id.as_deref()?))
        .flat_map(|r| r.values())
        .filter(|r| r.state == state)
        .map(|r| r.age)
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .max_by_key(|a| a.elapsed(now))
}

impl Workspace {
    /// Follow the folded tab state even while the popup is closed. Otherwise an old
    /// Working pane re-exposed by a blocked sibling finishing would look as though the
    /// tab had been in Working throughout. This cache has no notification policy.
    pub(super) fn track_activity_times_at(&mut self, index: usize, now: Instant) {
        let host = &self.hosts[index];
        let id = host.id;
        let model = &host.model;
        let mut next = Vec::new();
        if model.connected {
            for (session, view) in &model.views {
                for window in &view.windows {
                    let Some(window_id) = window.window_id.as_deref() else {
                        continue;
                    };
                    let activity = tab_activity(model, window);
                    let state = activity.state;
                    let candidate = tab_age(model, session, window_id, state, now);
                    let key = (id, window_id.to_owned());
                    let previous = self
                        .activity_times
                        .get(&key)
                        .filter(|t| t.epoch == model.activity_epoch);
                    let age = match previous {
                        // The tab's own clock, unless its records say something younger:
                        // model wakes coalesce, so a tab can leave a state and return to
                        // it between two of them, and the records then know better. With
                        // no known record age there is nothing to show.
                        Some(p) if p.state == state => match (p.age, candidate) {
                            (Some(kept), Some(record)) => {
                                Some(if record.elapsed(now) < kept.elapsed(now) {
                                    record
                                } else {
                                    kept
                                })
                            }
                            (_, record) => record,
                        },
                        Some(_) => candidate.map(|a| if a.reported { a } else { Age::live(now) }),
                        None => candidate,
                    };
                    let run = Run::update(
                        previous.map(|p| p.run),
                        &activity,
                        self.unseen_bells.contains(&key),
                        now,
                    );
                    next.push((
                        key,
                        TabTime {
                            epoch: model.activity_epoch,
                            state,
                            age,
                            run,
                        },
                    ));
                }
            }
        }
        self.activity_times
            .retain(|(h, _), _| *h != id && self.hosts.iter().any(|host| host.id == *h));
        self.activity_times.extend(next);
    }

    pub(super) fn tab_clock(
        &self,
        index: usize,
        session: &str,
        id: &str,
        state: ProgramState,
        now: Instant,
    ) -> Option<Age> {
        let host = &self.hosts[index];
        self.activity_times
            .get(&(host.id, id.to_owned()))
            .filter(|t| t.epoch == host.model.activity_epoch && t.state == state)
            .map(|t| t.age)
            .unwrap_or_else(|| tab_age(&host.model, session, id, state, now))
    }

    /// Saved host then server session/window order, including the sweep's background
    /// views. Callers decide what to do with muted tabs. Nothing is fetched or seen.
    pub(super) fn known_tabs(&self) -> impl Iterator<Item = KnownTab<'_>> {
        self.hosts
            .iter()
            .enumerate()
            .filter(|(_, h)| h.model.connected)
            .flat_map(|(host, h)| {
                h.model
                    .sessions
                    .iter()
                    .filter_map(move |session| {
                        Some((session, h.model.views.get(&session.session_id)?))
                    })
                    .flat_map(move |(session, view)| {
                        view.windows
                            .iter()
                            .enumerate()
                            .filter_map(move |(i, window)| {
                                Some(KnownTab {
                                    host,
                                    session,
                                    window,
                                    id: window.window_id.as_deref()?,
                                    position: i + 1,
                                })
                            })
                    })
            })
    }
}
impl Workspace {
    pub fn choose_activity(&mut self, target: super::notify::NoteTarget, tx: &mut rune::Tx) {
        let valid = self.host_index(target.host).is_some_and(|index| {
            let model = &self.hosts[index].model;
            model.connected
                && model
                    .views
                    .get(&target.session)
                    .is_some_and(|v| v.windows.iter().any(|w| w.window_id == target.window))
        });
        if valid {
            // The notification path owns navigation and notification closing, without
            // asking the desktop to raise a window that is already in front. Done/Bell
            // clear only after the selected view is acknowledged, through track_activity.
            self.show_noted_tab(target, tx);
        } else {
            self.inform("That tab is no longer available.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::activity::activity_word;
    use rex_rune::connection::activity::{BlockedKind, TerminalProgress};
    use rexrs::api::session;
    use std::collections::BTreeMap;

    fn record(state: ProgramState) -> StatusRecord {
        StatusRecord {
            state,
            ..Default::default()
        }
    }

    fn block(id: &str) -> session::LayerBlock {
        session::LayerBlock {
            block_id: Some(id.into()),
            creator_name: Some(TERMINAL_CREATOR.into()),
            flavor: Some(format!("{TERMINAL_CREATOR}.shell")),
            ..Default::default()
        }
    }

    fn layer(kind: &str, blocks: Vec<session::LayerBlock>) -> session::Layer {
        session::Layer {
            kind: kind.into(),
            blocks,
            ..Default::default()
        }
    }

    fn window(id: &str, layers: Vec<session::Layer>) -> session::Window {
        session::Window {
            window_id: Some(id.into()),
            label: Some(id.into()),
            layers,
            ..Default::default()
        }
    }

    /// A connected host with one session `session` holding `windows`.
    fn host(session: &str, windows: Vec<session::Window>) -> HostModel {
        let mut model = HostModel {
            connected: true,
            ..Default::default()
        };
        add_session(&mut model, session, windows);
        model
    }

    fn add_session(model: &mut HostModel, session: &str, windows: Vec<session::Window>) {
        model.sessions.push(session::Session {
            session_id: session.into(),
            label: session.into(),
        });
        model.views.insert(
            session.into(),
            session::ViewResponse {
                windows,
                ..Default::default()
            },
        );
    }

    fn tab(id: &str, blocks: &[&str]) -> session::Window {
        window(
            id,
            vec![layer("tiled", blocks.iter().map(|b| block(b)).collect())],
        )
    }

    fn report(model: &mut HostModel, block: &str, state: ProgramState) {
        model
            .activity
            .entry(block.into())
            .or_default()
            .insert(String::new(), record(state));
    }

    fn groups(
        hosts: &[(&str, &HostModel)],
        unseen: &[(u64, &str)],
        grouping: ActivityGrouping,
        show_idle: bool,
    ) -> Vec<ActivityGroup> {
        let hosts: Vec<_> = hosts
            .iter()
            .enumerate()
            .map(|(i, (label, m))| (HostId(i as u64), *label, *m))
            .collect();
        let unseen = unseen
            .iter()
            .map(|(h, w)| (HostId(*h), w.to_string()))
            .collect();
        activity_groups(&hosts, &unseen, &[], grouping, show_idle, false)
    }

    fn names(groups: &[ActivityGroup]) -> Vec<(&str, Vec<&str>)> {
        groups
            .iter()
            .map(|g| {
                (
                    g.title.as_str(),
                    g.rows.iter().map(|r| r.name.as_str()).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn rows_follow_priority_then_layout_order() {
        let mut a = host("dev", vec![tab("t1", &["a1", "a2"]), tab("t2", &["a3"])]);
        let mut b = host("ops", vec![tab("t3", &["b1", "b2"])]);
        let label = |m: &mut HostModel, id: &str, name: &str, state| {
            report(m, id, state);
            for blk in m
                .views
                .values_mut()
                .flat_map(|v| &mut v.windows)
                .flat_map(|w| &mut w.layers)
                .flat_map(|l| &mut l.blocks)
                .filter(|blk| blk.block_id.as_deref() == Some(id))
            {
                blk.label = Some(name.into());
            }
        };
        label(&mut a, "a1", "work1", ProgramState::Working);
        label(&mut a, "a2", "block1", ProgramState::Blocked);
        label(&mut a, "a3", "work2", ProgramState::Working);
        label(&mut b, "b1", "err", ProgramState::Error);
        label(&mut b, "b2", "block2", ProgramState::Blocked);
        let g = groups(
            &[("laptop", &a), ("server", &b)],
            &[],
            ActivityGrouping::Priority,
            false,
        );
        assert_eq!(
            names(&g),
            [
                ("Needs you", vec!["block1", "block2", "err"]),
                ("Working", vec!["work1", "work2"]),
            ]
        );
        assert_eq!(
            g[0].rows.iter().map(|r| r.rank).collect::<Vec<_>>(),
            [0, 0, 1]
        );
    }

    #[test]
    fn equal_panes_in_one_tab_keep_layout_order() {
        let mut m = host("dev", vec![tab("t", &["right", "left"])]);
        for b in ["left", "right"] {
            report(&mut m, b, ProgramState::Working);
        }
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        let order: Vec<_> = g[0]
            .rows
            .iter()
            .map(|r| r.target.pane().unwrap().block.as_str())
            .collect();
        assert_eq!(order, ["right", "left"]);
    }

    #[test]
    fn quiet_shells_and_idle_agents_stay_out_unless_asked() {
        let mut m = host("dev", vec![tab("t", &["shell", "agent"])]);
        report(&mut m, "agent", ProgramState::Idle);
        for show in [false, true] {
            let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, show);
            let rows: usize = g.iter().map(|g| g.rows.len()).sum();
            assert_eq!(rows, usize::from(show));
            if show {
                assert_eq!(g[0].title, "Idle");
                assert_eq!(g[0].rows[0].target.pane().unwrap().block, "agent");
            }
        }
    }

    #[test]
    fn seen_done_drops_below_working() {
        let mut m = host("dev", vec![tab("t1", &["done"]), tab("t2", &["busy"])]);
        report(&mut m, "done", ProgramState::Done);
        report(&mut m, "busy", ProgramState::Working);
        let unseen = groups(
            &[("h", &m)],
            &[(0, "done")],
            ActivityGrouping::Priority,
            false,
        );
        assert_eq!(
            unseen.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            ["Done", "Working"]
        );
        let seen = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        assert_eq!(
            seen.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            ["Working", "Finished"]
        );
        assert_eq!(seen[1].rows[0].rank, 4);
    }

    #[test]
    fn rows_name_working_and_idle() {
        let word = |m: &HostModel| {
            activity_word(&activity::pane_activity(m, "b"))
                .0
                .into_owned()
        };
        let mut m = HostModel::default();
        report(&mut m, "b", ProgramState::Working);
        assert_eq!(word(&m), "Working");
        m.activity
            .get_mut("b")
            .unwrap()
            .get_mut("")
            .unwrap()
            .progress = Some(40);
        assert_eq!(word(&m), "40%");
        report(&mut m, "b", ProgramState::Idle);
        assert_eq!(word(&m), "Idle");
        report(&mut m, "b", ProgramState::Done);
        assert_eq!(word(&m), "Done");
        let mut blocked = record(ProgramState::Blocked);
        blocked.kind = Some(BlockedKind::Permission);
        m.activity
            .insert("b".into(), BTreeMap::from([(String::new(), blocked)]));
        assert_eq!(word(&m), "Needs approval");
    }

    #[test]
    fn progress_alone_makes_a_working_row() {
        let mut m = host("dev", vec![tab("t", &["b"])]);
        m.progress
            .insert("b".into(), TerminalProgress::Set(Some(30)));
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        assert_eq!(g[0].title, "Working");
        assert_eq!(g[0].rows[0].rank, 3);
        assert_eq!(activity_word(&g[0].rows[0].activity).0, "30%");
    }

    #[test]
    fn grouping_by_session_names_session_and_host() {
        let mut laptop = host("dev", vec![tab("t1", &["a"])]);
        report(&mut laptop, "a", ProgramState::Working);
        let mut server = host("ops", vec![tab("t2", &["b"])]);
        report(&mut server, "b", ProgramState::Blocked);
        let g = groups(
            &[("laptop", &laptop), ("server", &server)],
            &[],
            ActivityGrouping::Session,
            false,
        );
        assert_eq!(
            g.iter().map(|g| g.title.as_str()).collect::<Vec<_>>(),
            ["ops · server", "dev · laptop"]
        );
        assert_eq!(g[0].rows[0].detail, "t2");
    }

    #[test]
    fn subtasks_nest_under_their_pane() {
        let mut m = host("dev", vec![tab("t", &["b"])]);
        let mut sub = record(ProgramState::Working);
        sub.title = Some("Build".into());
        m.activity.insert(
            "b".into(),
            BTreeMap::from([
                (String::new(), record(ProgramState::Working)),
                ("build".into(), sub),
                ("build/test".into(), record(ProgramState::Working)),
            ]),
        );
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        assert_eq!(g[0].rows.len(), 1);
        let tasks: Vec<_> = g[0].rows[0]
            .tasks
            .iter()
            .map(|t| (t.id.as_str(), t.depth, t.title.as_str()))
            .collect();
        assert_eq!(tasks, [("build", 0, "Build"), ("build/test", 1, "test")]);
    }

    #[test]
    fn subtasks_follow_their_parent_before_its_siblings() {
        let mut m = host("dev", vec![tab("t", &["b"])]);
        m.activity.insert(
            "b".into(),
            ["", "build", "build-x", "build/test", "build/test/unit"]
                .into_iter()
                .map(|id| (id.to_owned(), record(ProgramState::Working)))
                .collect(),
        );
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        let tasks: Vec<_> = g[0].rows[0]
            .tasks
            .iter()
            .map(|t| (t.id.as_str(), t.depth))
            .collect();
        assert_eq!(
            tasks,
            [
                ("build", 0),
                ("build/test", 1),
                ("build/test/unit", 2),
                ("build-x", 0)
            ]
        );
    }

    #[test]
    fn an_unlabelled_session_leaves_no_empty_part_in_the_location() {
        let mut m = host("dev", vec![tab("t", &["b"])]);
        m.sessions[0].label = String::new();
        report(&mut m, "b", ProgramState::Working);
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        assert_eq!(g[0].rows[0].detail, "t · h");
    }

    #[test]
    fn user_labels_keep_the_program_beside_them() {
        let mut m = host("dev", vec![tab("t", &["named", "plain"])]);
        let blocks = &mut m.views.get_mut("dev").unwrap().windows[0].layers[0].blocks;
        blocks[0].label = Some("api".into());
        let mut r = record(ProgramState::Blocked);
        r.app = Some("claude-code".into());
        r.msg = Some("Run tests?".into());
        m.activity
            .insert("named".into(), BTreeMap::from([(String::new(), r)]));
        report(&mut m, "plain", ProgramState::Working);
        m.titles
            .insert("plain".into(), ("Claude Code".into(), None));
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        let named = &g[0].rows[0];
        assert_eq!(named.name, "api");
        assert_eq!(named.program.as_deref(), Some("claude-code"));
        assert!(
            named.detail.starts_with("claude-code · Run tests?"),
            "{}",
            named.detail
        );
        let plain = &g[1].rows[0];
        assert_eq!(plain.name, "Claude Code");
        assert_eq!(plain.program, None);
        assert!(plain.detail.starts_with("t · dev · h"), "{}", plain.detail);
    }

    #[test]
    fn a_labelled_pane_without_an_app_takes_its_icon_from_its_process() {
        let mut m = host("dev", vec![tab("t", &["named"])]);
        m.views.get_mut("dev").unwrap().windows[0].layers[0].blocks[0].label = Some("api".into());
        report(&mut m, "named", ProgramState::Working);
        m.titles
            .insert("named".into(), ("Claude Code".into(), None));
        m.programs.insert("named".into(), "claude".into());
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        let row = &g[0].rows[0];
        assert_eq!(row.program.as_deref(), Some("Claude Code"), "the text");
        assert!(
            row.detail.starts_with("Claude Code · t · dev · h"),
            "the terminal title stands in for the app: {}",
            row.detail
        );
        assert_eq!(row.icon_program(), Some("claude"));
    }

    #[test]
    fn rows_carry_their_tab_and_a_detail_without_it() {
        let mut m = host("dev", vec![tab("t1", &["a", "b"])]);
        report(&mut m, "a", ProgramState::Working);
        report(&mut m, "b", ProgramState::Working);
        m.activity.get_mut("a").unwrap().get_mut("").unwrap().msg = Some("Run tests?".into());
        m.cwds.insert("a".into(), "/x/app".into());
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        let a = &g[0].rows[0];
        assert_eq!((a.tab.as_str(), a.place.as_str()), ("t1", "dev · h"));
        assert_eq!(a.detail, "Run tests? · t1 · dev · h · app");
        assert_eq!(a.brief, "Run tests? · app", "what a joined entry shows");
        assert_eq!(g[0].rows[1].brief, "");
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Session, false);
        let a = &g[0].rows[0];
        assert_eq!((a.tab.as_str(), a.place.as_str()), ("t1", ""));
        assert_eq!(a.detail, "Run tests? · t1 · app");
    }

    #[test]
    fn a_panes_detail_is_its_own_message_never_a_subtasks() {
        let mut m = host("dev", vec![tab("t", &["b"])]);
        let mut own = record(ProgramState::Working);
        own.msg = Some("Planning the change".into());
        // The subtask reports progress, so it is the record that decides the pane's word.
        let mut sub = record(ProgramState::Working);
        sub.title = Some("ssh -F conf host".into());
        sub.progress = Some(10);
        m.activity.insert(
            "b".into(),
            BTreeMap::from([(String::new(), own), ("shell1".into(), sub.clone())]),
        );
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        let row = &g[0].rows[0];
        assert_eq!(row.detail, "Planning the change · t · dev · h");
        assert_eq!(row.message.as_deref(), Some("Planning the change"));
        assert_eq!(row.tasks[0].title, "ssh -F conf host", "listed once, below");
        assert_eq!(
            activity_word(&row.activity).0,
            "10%",
            "the word still folds"
        );

        // A pane that says nothing itself does not borrow its subtask's words.
        m.activity.insert(
            "b".into(),
            BTreeMap::from([
                (String::new(), record(ProgramState::Working)),
                ("shell1".into(), sub),
            ]),
        );
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        assert_eq!(g[0].rows[0].detail, "t · dev · h");
        assert_eq!(g[0].rows[0].message, None);
    }

    #[test]
    fn panes_in_same_named_directories_are_told_apart() {
        let mut m = host("dev", vec![tab("t1", &["a"]), tab("t2", &["b"])]);
        for (block, cwd) in [("a", "/a/app"), ("b", "/b/app")] {
            report(&mut m, block, ProgramState::Working);
            m.cwds.insert(block.into(), cwd.into());
        }
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        let details: Vec<_> = g[0].rows.iter().map(|r| r.detail.as_str()).collect();
        assert!(details[0].ends_with(" · a/app"), "{details:?}");
        assert!(details[1].ends_with(" · b/app"), "{details:?}");
    }

    #[test]
    fn floating_panes_have_rows_and_disconnected_hosts_none() {
        let win = window(
            "t",
            vec![
                layer("tiled", vec![block("tiled")]),
                layer("floating", vec![block("float")]),
            ],
        );
        let mut m = host("dev", vec![win]);
        report(&mut m, "float", ProgramState::Error);
        report(&mut m, "detached", ProgramState::Error);
        let g = groups(&[("h", &m)], &[], ActivityGrouping::Priority, false);
        assert_eq!(names(&g).len(), 1);
        assert_eq!(g[0].rows.len(), 1);
        assert_eq!(g[0].rows[0].target.pane().unwrap().block, "float");
        m.connected = false;
        assert!(groups(&[("h", &m)], &[], ActivityGrouping::Priority, false).is_empty());
    }

    #[test]
    fn session_activity_counts_panes_needing_you() {
        let mut m = host("dev", vec![tab("t1", &["a", "b"]), tab("t2", &["c", "d"])]);
        for (b, s) in [
            ("a", ProgramState::Blocked),
            ("b", ProgramState::Blocked),
            ("c", ProgramState::Error),
            ("d", ProgramState::Working),
        ] {
            report(&mut m, b, s);
        }
        let (a, n) = session_activity(&m, "dev").unwrap();
        assert_eq!((a.state, n), (ProgramState::Blocked, 3));
        assert!(session_activity(&m, "other").is_none());
        m.connected = false;
        assert!(
            session_activity(&m, "dev").is_none(),
            "an offline host's reports are stale"
        );
    }

    #[test]
    fn short_dirs_disambiguate_duplicates() {
        assert_eq!(
            short_dirs(&["/a/app", "/b/app", "/c/web"]),
            ["a/app", "b/app", "web"]
        );
        assert_eq!(short_dirs(&["/x"]), ["x"]);
        assert_eq!(short_dirs(&["/"]), ["/"]);
        assert_eq!(short_dirs(&["/a/app", "/a/app"]), ["app", "app"]);
    }
}
