//! Sidebar Activity rows: 44 pt rows on the rail, no status dots, using DESIGN.md's state
//! words, program glyphs and current-row fill.
use super::subtasks::{Subtask, summary};
use super::{Process, Workspace, pane_key, sanitize_text};
use crate::app::{
    activity::{blocked_word, dots_for, working_dots},
    activity_list::elapsed,
    panel::Intent,
    sidebar::{self, host_header},
    tab_icons,
    tabs::{TabAction, muted_mark, target_ring},
    terminal_list,
    theme::*,
    widgets::glyph,
};
use rex_rune::{
    connection::activity::ProgramState,
    settings::{
        ActivityView,
        interface::{ActivityBars, ActivitySubtasks},
    },
};
use rune::{Cursor, El, PointerButton, Tx, col, el, row, text};
use std::{borrow::Cow, time::Instant};

const ROW_HEIGHT: f32 = 44.;
const GAP: f32 = 2.;
const BETWEEN: f32 = 12.;
/// The widest a nested subtask's name column grows before names truncate.
const SUBTASK_NAME_MAX: f32 = 96.;
/// A nested subtask's name, against its message in `MUTED`.
const SUBTASK_NAME_ALPHA: f32 = 0.7;

impl Process {
    fn state_word(&self, by_session: bool) -> Option<(Cow<'static, str>, u32)> {
        match self.state {
            ProgramState::Blocked => Some((Cow::Borrowed(blocked_word(self.kind)), warning())),
            ProgramState::Error => Some((Cow::Borrowed("Error"), danger())),
            ProgramState::Done if self.unread => Some((Cow::Borrowed("Done"), accent())),
            ProgramState::Done if by_session => Some((Cow::Borrowed("Done"), muted_on_rail())),
            ProgramState::Working if by_session => {
                Some((Cow::Borrowed("Working"), muted_on_rail()))
            }
            ProgramState::Idle if by_session => Some((Cow::Borrowed("Idle"), muted_on_rail())),
            _ => None,
        }
    }

    fn spoken_state(&self) -> &'static str {
        match self.state {
            ProgramState::Blocked => blocked_word(self.kind),
            ProgramState::Error => "Error",
            ProgramState::Done => "Done",
            ProgramState::Working => "Working",
            ProgramState::Idle => "Idle",
        }
    }

    fn second_line(&self, s: &Workspace, by_session: bool) -> String {
        let host = sanitize_text(&s.settings.hosts[self.host].label, 160);
        let mut parts: Vec<&str> = Vec::new();
        if let Some(tab) = self.tab_name.as_deref() {
            parts.push(tab);
        }
        if !by_session {
            let matches_tab = self.tab_name.as_deref() == Some(self.session.as_str());
            if !matches_tab && self.session != self.name {
                parts.push(&self.session);
            }
            parts.push(&host);
        }
        let summary = (s.settings.interface.activity_subtasks == ActivitySubtasks::Summary
            && !self.muted
            && !self.subtasks.is_empty())
        .then(|| summary(&self.subtasks));
        let message = self
            .message
            .as_deref()
            .filter(|m| !self.repeats_a_nested_subtask(s, m));
        if let Some(line) = summary.as_deref().or(message) {
            parts.push(line);
        }
        if parts.is_empty() {
            self.program.icon().name.to_owned()
        } else {
            parts.join(" · ")
        }
    }

    /// The subtasks listed under the row, by Settings → Activity's choice.
    fn nested(&self, s: &Workspace) -> impl Iterator<Item = &Subtask> {
        let mode = s.settings.interface.activity_subtasks;
        let shown = !self.muted
            && matches!(
                mode,
                ActivitySubtasks::Nested | ActivitySubtasks::NestedTrouble
            );
        self.subtasks.iter().filter(move |t| {
            shown
                && (mode == ActivitySubtasks::Nested
                    || matches!(t.state, ProgramState::Blocked | ProgramState::Error))
        })
    }

    /// Whether the row's message only repeats a subtask listed under it, as Axel's thread
    /// record says "adora: Run Terminal" over its adora record's "Run Terminal".
    pub(in crate::app) fn repeats_a_nested_subtask(&self, s: &Workspace, message: &str) -> bool {
        self.nested(s).any(|t| {
            let Some(said) = t.message.as_deref() else {
                return false;
            };
            let rest = message
                .strip_prefix(t.name.as_str())
                .and_then(|m| m.strip_prefix(": "))
                .unwrap_or(message);
            !rest.is_empty() && (rest == said || said.starts_with(rest) || rest.starts_with(said))
        })
    }

    fn item(&self, s: &Workspace, now: Instant, place: [usize; 3], viewport: [f32; 4]) -> El {
        let by_session = s.settings.interface.activity_grouping == ActivityView::Session;
        let key = pane_key(self.target.tab.host, self.target.epoch, &self.target.block);
        let active = self.focused;
        let bright = active
            || matches!(self.state, ProgramState::Blocked | ProgramState::Error)
            || (self.state == ProgramState::Done && self.unread);
        let count = s.settings.interface.tab_icon_count.min(1);
        let icons = tab_icons::icons_of(std::slice::from_ref(&self.program), count);
        let indent = tab_icons::leading_width(icons.len());
        let word = (!self.muted).then(|| self.state_word(by_session)).flatten();

        let mut first = tab_icons::append(
            row().h(16.).gap(8.).center_y(),
            &format!("{key}:icon"),
            &icons,
            active,
            &s.settings.interface,
            1.,
        )
        .child(
            text(self.name.clone())
                .key(format!("{key}:name"))
                .font(if active { medium(12.5) } else { ui(12.5) })
                .color(rgb(if bright { ink() } else { muted_on_rail() }))
                .truncate()
                .help_when_truncated(self.name.clone())
                .grow(1.)
                .min_w(0.),
        );
        if !self.muted && !self.subtasks.is_empty() {
            match s.settings.interface.activity_subtasks {
                ActivitySubtasks::Count => first = first.child(count_chip(&key, &self.subtasks)),
                ActivitySubtasks::Pips => first = first.child(pips(&key, &self.subtasks)),
                _ => {}
            }
        }
        if let Some((word, tone)) = &word {
            first = first.child(
                text(word.to_string())
                    .key(format!("{key}:word"))
                    .font(medium(10.5))
                    .color(rgb(activity_ink(*tone, muted_on_rail()))),
            );
        }
        if self.muted
            && let Some(window) = self.target.tab.window.as_deref()
        {
            first = first.child(muted_mark(window).key(format!("{key}:muted")));
        }

        let line = self.second_line(s, by_session);
        let mut second = row().h(13.).pl(indent).gap(8.).center_y().child(
            text(line.clone())
                .font(ui(11.))
                .color(rgb(muted_on_rail()))
                .truncate()
                .help_when_truncated(line.clone())
                .grow(1.)
                .min_w(0.),
        );
        if let Some(age) = self.age {
            let time = elapsed(age, self.state, now);
            second = second.child(
                text(time.text)
                    .help(time.label)
                    .font(ui(11.))
                    .color(rgb(muted_on_rail())),
            );
        }

        let host = sanitize_text(&s.settings.hosts[self.host].label, 160);
        let label = format!(
            "{} · {} · {host} · {}",
            self.name,
            self.session,
            if self.muted {
                "Muted"
            } else {
                self.spoken_state()
            }
        );
        let target = self.target.clone();
        let rename = target.clone();
        let menu = target.clone();
        let mut item = col()
            .key(key.clone())
            .role("tab")
            .focus_selected(active)
            .label(label.clone())
            .help(label)
            .h(ROW_HEIGHT)
            .px(10.)
            .pt(6.)
            .gap(3.)
            .radius(8.)
            .continuous_corners()
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .pointer_buttons([PointerButton::Middle])
            .motion(STILL)
            .frame_motion(STILL)
            .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                if tx.button() == PointerButton::Middle {
                    if let Some(host) = s.reporting_window(&target)
                        && let Some(window) = target.tab.window.as_deref()
                        && let Some(tab) = s.tab_target(host, &target.tab.session, window)
                    {
                        s.perform(Intent::Window(tab, TabAction::Close), tx);
                    }
                } else {
                    s.choose_activity_pane(target.clone(), tx);
                    tx.blur();
                }
            })
            .on_double_press(move |s: &mut Workspace, tx: &mut Tx| {
                if let Some(host) = s.reporting_window(&rename)
                    && let Some(window) = rename.tab.window.as_deref()
                    && let Some(tab) = s.tab_target(host, &rename.tab.session, window)
                {
                    s.perform(Intent::Window(tab, TabAction::Rename), tx);
                }
            })
            .on_secondary_press(move |s: &mut Workspace, p, _| {
                if let Some(host) = s.reporting_window(&menu)
                    && let Some(window) = menu.tab.window.as_deref()
                {
                    s.tab_menu(host, &menu.tab.session, window, (p.x, p.y));
                }
            });
        if let Some(window) = self.target.tab.window.as_deref()
            && s.tab_targeted(self.host, window)
        {
            item = item.child(target_ring(window, 8.).key(format!("{key}:target")));
        } else if active {
            item = item.child(sidebar::current_fill("sidebar-current"));
            // An ordinary scroll changes the rect but leaves the row's place alone.
            // Follow a regroup only when the person could see the row before it moved.
            let row_key = key.clone();
            item = item.on_layout_tx(move |s: &mut Workspace, [_, y, _, h], tx| {
                let top = viewport[1];
                let visible = y + h > top && y < top + viewport[3];
                let previous = s
                    .followed_activity
                    .replace((row_key.clone(), place, visible));
                if !visible
                    && previous
                        .is_some_and(|(prev, old, seen)| seen && prev == row_key && old != place)
                {
                    tx.scroll_into_view(row_key.clone());
                } else {
                    tx.live_only();
                }
            });
        } else {
            item = item.hover(tint(0.06));
        }
        if s.settings.interface.activity_bars != ActivityBars::Off
            && let Some(progress) = self.progress
        {
            item = item.child(bar(format!("{key}:progress"), progress, 10. + indent));
        }
        item.child(first).child(second)
    }

    /// Settings → Activity's nested subtask rows, under a guide from the row's icon; None
    /// when there are none to show.
    pub(super) fn subtask_rows(&self, s: &Workspace, now: Instant) -> Option<El> {
        let prefs = &s.settings.interface;
        let shown: Vec<&Subtask> = self.nested(s).collect();
        if shown.is_empty() {
            return None;
        }
        let key = pane_key(self.target.tab.host, self.target.epoch, &self.target.block);
        let count = prefs.tab_icon_count.min(1);
        let indent = tab_icons::leading_width(
            tab_icons::icons_of(std::slice::from_ref(&self.program), count).len(),
        );
        let guide = 10. + (indent - 8.).max(0.) / 2.;
        let bars = prefs.activity_bars == ActivityBars::All;
        // One name column, so the messages start together; a long name truncates in it.
        let names = shown
            .iter()
            .map(|t| rune::text::advance(&t.name, ui(11.)))
            .fold(0., f32::max)
            .ceil()
            .min(SUBTASK_NAME_MAX);
        let mut rows = col().key(format!("{key}:subtasks")).child(
            // From 2 pt under the pane's icon (6 pt top padding, 16 pt first line) to the
            // last subtask's dot.
            el().pin(
                Some(guide - 0.5),
                Some(-(ROW_HEIGHT - 6. - 16. - 2. + GAP)),
                None,
                Some(12.),
            )
            .w(1.)
            .fill(border_strong())
            .inert(),
        );
        for (i, task) in shown.into_iter().enumerate() {
            rows =
                rows.child(self.subtask_row(s, &key, i, task, [indent, guide, names], bars, now));
        }
        Some(rows)
    }

    /// A nested subtask row. `[indent, guide, names]`: where the text starts, the guide's x and
    /// the shared name column's width.
    #[allow(clippy::too_many_arguments)]
    fn subtask_row(
        &self,
        s: &Workspace,
        key: &str,
        i: usize,
        task: &Subtask,
        [indent, guide, names]: [f32; 3],
        bars: bool,
        now: Instant,
    ) -> El {
        let bright = matches!(task.state, ProgramState::Blocked | ProgramState::Error);
        let (word, ink_tone) = match task.state {
            ProgramState::Blocked => (blocked_word(task.kind), warning()),
            ProgramState::Error => ("Error", danger()),
            ProgramState::Working => ("Working", muted_on_rail()),
            ProgramState::Done if task.unread => ("Done", accent()),
            ProgramState::Done => ("Done", muted_on_rail()),
            ProgramState::Idle => ("Idle", muted_on_rail()),
        };
        let since = task.age.map(|age| elapsed(age, task.state, now));
        let key = format!("{key}:subtask:{i}");
        let target = self.target.clone();
        let message = task.message.clone();
        let mut line = row()
            .key(key.clone())
            .h(24.)
            .pl(10. + indent)
            .pr(10.)
            .gap(6.)
            .center_y()
            .radius(6.)
            .cursor(Cursor::Pointer)
            .hover(tint(0.06))
            .label(format!("{}: {word}", task.name))
            .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                s.reveal_subtask(target.clone(), message.as_deref(), tx);
                tx.blur();
            })
            .child(
                el().pin(Some(guide - 3.), Some(9.), None, None)
                    .size(6., 6.)
                    .radius(3.)
                    .fill(rgb(palette().surface_rail))
                    .border(1., rgb(tone(task.state)))
                    .inert(),
            )
            .child(
                // The message's size, so the two share a baseline.
                text(task.name.clone())
                    .font(ui(11.))
                    // A step quieter than the message beside it, unless it needs you or failed.
                    // An Axel agent in its own colour, from this machine's Axel.
                    .color(if bright {
                        rgb(ink())
                    } else if let Some(color) =
                        task.axel.then(|| s.agent_color(&task.name)).flatten()
                    {
                        rgb(color)
                    } else {
                        rgb(muted_on_rail()).alpha(SUBTASK_NAME_ALPHA)
                    })
                    .truncate()
                    .help_when_truncated(task.name.clone())
                    .w(names)
                    .shrink(),
            )
            .child(
                text(task.message.clone().unwrap_or_default())
                    .font(ui(11.))
                    .color(rgb(muted_on_rail()))
                    .truncate()
                    .help_when_truncated(task.message.clone().unwrap_or_default())
                    .grow(1.)
                    .min_w(0.),
            );
        // The agent's state, not when it last reported: the time is the word's tooltip.
        let tooltip = since
            .as_ref()
            .map(|since| format!("{} ({})", since.label, since.text));
        // Settings → Notifications' activity dots stand in for Working here too.
        let state = if dots_for(&s.settings.notifications, word) {
            working_dots(
                format!("{key}:word"),
                rgb(muted_on_rail()),
                tooltip.clone().unwrap_or_else(|| word.to_owned()),
            )
        } else {
            text(word)
                .key(format!("{key}:word"))
                .font(medium(10.5))
                .color(rgb(activity_ink(ink_tone, muted_on_rail())))
        };
        line = line.child(match tooltip {
            Some(tooltip) => state.help(tooltip),
            None => state,
        });
        if bars && let Some(n) = task.progress {
            line = line.child(bar(
                format!("{key}:progress"),
                (Some(n), accent()),
                10. + indent,
            ));
        }
        line
    }
}

/// The colour that stands for a subtask's state in its pip and nested dot.
fn tone(state: ProgramState) -> u32 {
    match state {
        ProgramState::Blocked => warning(),
        ProgramState::Error => danger(),
        ProgramState::Done => accent(),
        ProgramState::Working => ink(),
        ProgramState::Idle => muted_on_rail(),
    }
}

/// "2/3": a pane's done subtasks of all, beside its name.
fn count_chip(key: &str, subtasks: &[Subtask]) -> El {
    let done = subtasks
        .iter()
        .filter(|t| t.state == ProgramState::Done)
        .count();
    row()
        .key(format!("{key}:subtask-count"))
        .h(14.)
        .px(4.)
        .radius(4.)
        .border(1., border_strong())
        .center_y()
        .child(
            text(format!("{done}/{}", subtasks.len()))
                .font(medium(10.))
                .color(rgb(muted_on_rail())),
        )
}

/// A dot per subtask, in its state's colour, beside the pane's name.
fn pips(key: &str, subtasks: &[Subtask]) -> El {
    let mut dots = row().key(format!("{key}:subtask-pips")).gap(3.).center_y();
    for (i, task) in subtasks.iter().take(8).enumerate() {
        let dot = el().key(format!("{key}:pip:{i}")).size(6., 6.).radius(3.);
        dots = dots.child(if task.state == ProgramState::Idle {
            dot.fill(tint(0.14))
        } else {
            dot.fill(rgb(tone(task.state)))
        });
    }
    dots
}

/// A 2 pt bar along the bottom of a row, from its text to its right inset.
fn bar(key: String, (percent, color): (Option<u8>, u32), left: f32) -> El {
    let line = row()
        .key(key)
        .pin(Some(left), None, Some(10.), Some(3.))
        .h(2.)
        .radius(1.)
        .inert();
    match percent {
        Some(percent) => {
            let fraction = (f32::from(percent.min(100)) / 100.).max(0.02);
            line.fill(tint(0.08))
                .child(el().grow(fraction).h_full().radius(1.).fill(rgb(color)))
                .child(el().grow(1. - fraction))
        }
        None => line.fill(rgb(color)).opacity(0.35),
    }
}

fn session_header(s: &Workspace, section: &[Process]) -> El {
    let p = &section[0];
    let label = if s.hosts.len() > 1 {
        format!(
            "{} · {}",
            p.session,
            sanitize_text(&s.settings.hosts[p.host].label, 160)
        )
    } else {
        p.session.clone()
    };
    let mut line = row()
        .h(28.)
        .pt(1.)
        .px(10.)
        .gap(6.)
        .center_y()
        .child(glyph(s.host_icon(p.host), 13., rgb(muted_on_rail())))
        .child(
            text(label.clone())
                .font(medium(11.5))
                .color(rgb(muted_on_rail()))
                .truncate()
                .help_when_truncated(label)
                .grow(1.)
                .min_w(0.)
                .shrink(),
        )
        .child(
            text(section.len().to_string())
                .font(medium(10.5))
                .color(rgb(muted_on_rail())),
        );
    line = line.motion(STILL);
    line
}

pub(in crate::app) fn list(s: &Workspace, mut list: El, viewport: [f32; 4]) -> (El, usize, usize) {
    let prefs = &s.settings.interface;
    let rows = s.activity_processes();
    let by_session = prefs.activity_grouping == ActivityView::Session;
    let hidden = (0..s.hosts.len())
        .filter(|&i| !s.host_visible_in_sidebar(i))
        .count();
    let now = Instant::now();
    list = list.instant_changes();
    if rows.is_empty() && s.activity_coverage().is_empty() {
        list = list.child(
            text(if prefs.hide_idle_activity {
                "No activity to show. Idle tabs are hidden."
            } else {
                "No panes are reporting activity."
            })
            .key("activity-empty")
            .mx(10.)
            .mt(8.)
            .mb(BETWEEN)
            .font(ui(12.))
            .color(rgb(muted_on_rail()))
            .wrap(),
        );
    }
    for (i, section) in rows
        .chunk_by(|a, b| {
            if by_session {
                a.same_session(b)
            } else {
                a.section() == b.section()
            }
        })
        .enumerate()
    {
        let p = &section[0];
        let (group_key, heading) = if by_session {
            (
                format!(
                    "activity-session:{}:{}",
                    p.target.tab.host.0, p.target.tab.session
                ),
                session_header(s, section),
            )
        } else {
            let label = p.section().label();
            (
                format!("activity-section:{label}"),
                terminal_list::header(label, Some(section.len())),
            )
        };
        let mut group = col().key(group_key).gap(GAP).child(heading);
        for (index, process) in section.iter().enumerate() {
            let place = [i, index, process.section() as usize];
            group = group.child(process.item(s, now, place, viewport));
            if let Some(rows) = process.subtask_rows(s, now) {
                group = group.child(rows);
            }
        }
        list = list.child(group.pb(BETWEEN));
    }
    // Disconnected hosts have no cached activity rows to supply a Retry control.
    let offline: Vec<usize> = (0..s.hosts.len())
        .filter(|&i| !s.hosts[i].model.connected && s.host_visible_in_sidebar(i) && !s.first_run())
        .collect();
    if !offline.is_empty() {
        let mut machines = col()
            .key("machines")
            .gap(2.)
            .child(terminal_list::header("Machines", None));
        for index in offline {
            let header = host_header(s, index, None);
            machines = machines.child(crate::app::drag::host(s, index, header));
        }
        list = list.child(machines.pb(BETWEEN));
    }
    (list, hidden, rows.len())
}
