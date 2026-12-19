//! Which changes in a pane are news for a desktop notification.
//!
//! A tab shows its most pressing pane, so a split whose other pane still works never leaves
//! Working there; a pane that finishes beside it is still news. Each pane is compared with
//! its own last state instead, by stable block ID:
//!
//! - A pane seen for the first time is a baseline. Queried records are never news, and a
//!   queried Done counts as already announced; a live record is news, as for a tab.
//! - Finishing is news once. A Done announced, or a pane that stopped working, isn't
//!   announced again until the pane works, waits or fails anew: a record cleared and sent
//!   again, or a Done record after the working one went away, notifies once.
//! - A pane that leaves its tab is forgotten, so one that comes back, or a block ID reused
//!   after removal, starts from a baseline again.
use super::{activity::TabActivity, workspace::HostId};
use rex_rune::connection::activity::ProgramState;
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub struct PaneNews {
    panes: HashMap<(HostId, String), Pane>,
}

#[derive(Clone, Copy)]
struct Pane {
    state: ProgramState,
    /// Its finish was announced, or was already true when first seen.
    done_told: bool,
}

impl PaneNews {
    /// What `block`'s activity now says that is news: the state to announce, if any.
    pub fn observe(
        &mut self,
        host: HostId,
        block: &str,
        activity: &TabActivity,
    ) -> Option<ProgramState> {
        let state = activity.state;
        let before = self.panes.get(&(host, block.to_owned())).copied();
        let finished = before.is_some_and(|b| super::activity::finished(b.state, state));
        let mut news = before.map(|b| b.state) != Some(state)
            && (finished || (activity.live && state != ProgramState::Idle));
        let shown = if finished { ProgramState::Done } else { state };
        let busy = matches!(
            state,
            ProgramState::Working | ProgramState::Blocked | ProgramState::Error
        );
        // A Done a query restored was already true; a live one on a new pane is still news.
        let mut done_told = before.map_or(state == ProgramState::Done && !activity.live, |b| {
            b.done_told && !busy
        });
        if news && shown == ProgramState::Done {
            news = !done_told;
            done_told = true;
        }
        self.panes
            .insert((host, block.to_owned()), Pane { state, done_told });
        news.then_some(shown)
    }

    /// Keep `host`'s panes that are still in one of its tabs.
    pub fn retain(&mut self, host: HostId, shown: &HashSet<String>) {
        self.panes
            .retain(|(h, block), _| *h != host || shown.contains(block));
    }

    /// Start `host` over: it reconnected, or was removed.
    pub fn forget(&mut self, host: HostId) {
        self.panes.retain(|(h, _), _| *h != host);
    }
}
