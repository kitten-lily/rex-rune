//! Settings → Activity: how the By state sidebar's Activity view lists panes, and ways to show
//! a pane's subtask records (OSC 7501 ids below its own) to try out. The defaults are what
//! Activity does without them.
use super::{
    settings_kit::{card, footnote, page, section as titled, select_row},
    workspace::Workspace,
};
use rex_rune::settings::{
    ActivityView,
    interface::{ActivityBars, ActivityParentState, ActivitySubtasks},
};
use rune::{El, Tx};

const SUBTASKS: [(ActivitySubtasks, &str); 6] = [
    (ActivitySubtasks::Hidden, "Hidden"),
    (ActivitySubtasks::Nested, "Nested rows"),
    (ActivitySubtasks::NestedTrouble, "Nested, trouble only"),
    (ActivitySubtasks::Count, "Count"),
    (ActivitySubtasks::Pips, "Status dots"),
    (ActivitySubtasks::Summary, "Summary line"),
];
const PARENT: [(ActivityParentState, &str); 2] = [
    (ActivityParentState::Highest, "Highest of all"),
    (ActivityParentState::Own, "Its own record"),
];
const BARS: [(ActivityBars, &str); 3] = [
    (ActivityBars::Off, "Off"),
    (ActivityBars::Parents, "Pane rows"),
    (ActivityBars::All, "Panes and subtasks"),
];
const GROUPING: [(ActivityView, &str); 2] = [
    (ActivityView::Priority, "Priority"),
    (ActivityView::Session, "Session"),
];

fn names<T, const N: usize>(list: &[(T, &'static str); N]) -> [&'static str; N] {
    list.each_ref().map(|(_, name)| *name)
}

fn index<T: PartialEq, const N: usize>(list: &[(T, &str); N], value: &T) -> usize {
    list.iter().position(|(v, _)| v == value).unwrap_or(0)
}

fn apply(
    s: &mut Workspace,
    change: impl FnOnce(&mut rex_rune::settings::interface::InterfaceConfig),
) {
    change(&mut s.settings.interface);
    s.reveal_tab_again = true;
    s.save();
}

pub(super) fn section(s: &Workspace) -> El {
    let prefs = &s.settings.interface;
    page([
        titled(
            "Activity list",
            [card([
                select_row(
                    "activity-grouping",
                    "Group by",
                    "The sidebar's Activity view (By state, eye button) by state, or by session. The filter menu sets the same.",
                    &names(&GROUPING),
                    index(&GROUPING, &prefs.activity_grouping),
                    |s, i, _: &mut Tx| apply(s, |p| p.activity_grouping = GROUPING[i].0),
                ),
                select_row(
                    "activity-subtasks",
                    "Subtasks",
                    "A program can report subtasks under its pane's status (a swarm's workers, a build's steps). Hidden shows the pane alone.",
                    &names(&SUBTASKS),
                    index(&SUBTASKS, &prefs.activity_subtasks),
                    |s, i, _: &mut Tx| apply(s, |p| p.activity_subtasks = SUBTASKS[i].0),
                ),
                select_row(
                    "activity-parent-state",
                    "Pane state",
                    "Highest of all puts a pane under Needs you or Error when any of its subtasks is; Its own record keeps it where it reports itself.",
                    &names(&PARENT),
                    index(&PARENT, &prefs.activity_parent_state),
                    |s, i, _: &mut Tx| apply(s, |p| p.activity_parent_state = PARENT[i].0),
                ),
                select_row(
                    "activity-bars",
                    "Progress bars",
                    "A pane's bar follows its terminal progress report, else its own status percentage. Subtask bars show on nested rows.",
                    &names(&BARS),
                    index(&BARS, &prefs.activity_bars),
                    |s, i, _: &mut Tx| apply(s, |p| p.activity_bars = BARS[i].0),
                ),
            ])],
        ),
        footnote(
            "These are previews for trying ways to show subtasks, and may change. Tab pills and sidebar tabs are unchanged.",
        ),
    ])
}
