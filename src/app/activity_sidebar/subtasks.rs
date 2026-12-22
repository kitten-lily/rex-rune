//! Settings → Activity: a pane's subtask records (OSC 7501 ids below its own record) and the
//! progress bar of its row. Records are keyed by id; the root record's id is empty.
use crate::app::theme::{accent, danger, warning};
use rex_rune::connection::{
    HostModel,
    activity::{BlockedKind, ProgramState, StatusRecord, TerminalProgress, time::Age},
    perform::sanitize_text,
};
use rex_rune::settings::interface::ActivityParentState;
use std::collections::BTreeMap;

use super::deciding;

/// One subtask record, for the row's subtask display.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::app) struct Subtask {
    /// Its record id, as the pane's finished reports are kept by.
    pub id: String,
    /// Its title, else the last segment of its id.
    pub name: String,
    pub state: ProgramState,
    pub kind: Option<BlockedKind>,
    pub message: Option<String>,
    pub progress: Option<u8>,
    pub age: Option<Age>,
    /// Reported by Axel (`app=axel`), so its name is an agent's.
    pub axel: bool,
    /// A Done not yet seen, as a tab's accent Done.
    pub unread: bool,
}

fn depth(id: &str) -> usize {
    if id.is_empty() {
        0
    } else {
        id.split('/').count()
    }
}

/// The pane's own record: the shallowest, and among several at that depth the one
/// [`deciding`] picks. Its id comes back with it.
pub(in crate::app) fn own_record(
    records: &BTreeMap<String, StatusRecord>,
) -> Option<(&String, &StatusRecord)> {
    let top = records.keys().map(|id| depth(id)).min()?;
    let chosen = deciding(
        records
            .iter()
            .filter(|(id, _)| depth(id) == top)
            .map(|(_, r)| r),
    )?;
    records.iter().find(|(_, r)| std::ptr::eq(*r, chosen))
}

/// The record that speaks for a pane's row: today's highest state over every record, or the
/// pane's own.
pub(in crate::app) fn row_record<'a>(
    model: &'a HostModel,
    block: &str,
    rule: ActivityParentState,
) -> Option<&'a StatusRecord> {
    let records = model.activity.get(block)?;
    match rule {
        ActivityParentState::Highest => deciding(records.values()),
        ActivityParentState::Own => own_record(records).map(|(_, r)| r),
    }
}

/// Every record but the pane's own, in id order.
pub(in crate::app) fn subtasks(model: &HostModel, block: &str, muted: bool) -> Vec<Subtask> {
    let Some(records) = model.activity.get(block) else {
        return Vec::new();
    };
    let own = own_record(records).map(|(id, _)| id.as_str());
    records
        .iter()
        .filter(|(id, _)| Some(id.as_str()) != own)
        .map(|(id, r)| Subtask {
            id: id.clone(),
            name: r
                .title
                .as_deref()
                .map(|t| sanitize_text(t, 80))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| id.rsplit('/').next().unwrap_or(id).to_owned()),
            state: r.state,
            kind: r.kind,
            message: (!muted)
                .then(|| {
                    r.msg
                        .as_deref()?
                        .lines()
                        .next()
                        .map(|m| sanitize_text(m, 160))
                        .filter(|m| !m.is_empty())
                })
                .flatten(),
            progress: r.progress.filter(|_| r.state == ProgramState::Working),
            age: r.age.filter(|_| !muted),
            axel: r.app.as_deref() == Some("axel"),
            unread: false,
        })
        .collect()
}

/// The row's bar: the pane's OSC 9;4 report, else its own record's percentage while it works.
/// None while the row needs you or failed, as a tab pill has no bar then.
pub(in crate::app) fn row_progress(
    model: &HostModel,
    block: &str,
    state: ProgramState,
) -> Option<(Option<u8>, u32)> {
    if matches!(state, ProgramState::Blocked | ProgramState::Error) {
        return None;
    }
    if let Some(report) = model.progress.get(block) {
        return Some(match *report {
            TerminalProgress::Set(n) => (n, accent()),
            TerminalProgress::Indeterminate => (None, accent()),
            TerminalProgress::Paused(n) => (n, warning()),
            TerminalProgress::Error(n) => (n, danger()),
        });
    }
    let (_, own) = own_record(model.activity.get(block)?)?;
    (own.state == ProgramState::Working)
        .then_some(own.progress)
        .flatten()
        .map(|n| (Some(n), accent()))
}

/// "1 of 3 done · 1 needs you · 1 failed".
pub(in crate::app) fn summary(subtasks: &[Subtask]) -> String {
    let count = |state| subtasks.iter().filter(|t| t.state == state).count();
    let mut parts = vec![format!(
        "{} of {} done",
        count(ProgramState::Done),
        subtasks.len()
    )];
    let blocked = count(ProgramState::Blocked);
    if blocked > 0 {
        parts.push(format!("{blocked} needs you"));
    }
    let failed = count(ProgramState::Error);
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    parts.join(" · ")
}
