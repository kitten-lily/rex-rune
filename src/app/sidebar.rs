//! The optional host → session sidebar. It slides in and out; rows activate on click only
//! (keyboard session navigation is the Ctrl K switcher, so arrows never switch sessions).
use super::{
    activity::{
        TabActivity, activity_word, progress_bar, shown_progress, shown_word, shown_working,
        tab_activity, tab_name, tab_programs, working_dots,
    },
    activity_list::{ActivityGroup, ActivityRow, RowTarget, TaskLine, activity_groups},
    keycaps,
    panel::Intent,
    panes::divider_handle,
    tab_icons,
    tabs::{muted_mark, number_digits, tab_number, target_ring},
    theme::*,
    widgets::{SESSION_TILE, chrome_button, glyph, program_glyph, program_tile},
    workspace::Workspace,
};
use rex_rune::{
    connection::{
        HostCommand,
        activity::{ProgramState, TerminalProgress},
    },
    settings::{ActivityGrouping, HostFilter, SessionList, SidebarMode},
};
use rune::{Cursor, Cx, Edge, El, ScrollSpec, SpringPair, Transition, Tx, col, el, row, text};

const HOST_ROW: f32 = 28.;
const SESSION_ROW: f32 = 32.;
const NOTE_ROW: f32 = 28.;
const GROUP_GAP: f32 = 12.;
const GROUP_LABEL_ROW: f32 = 26.;
const ACTIVITY_ROW: f32 = 44.;
const TASK_ROW: f32 = 24.;
/// The line naming a tab above its panes, where two or more share an entry.
const TAB_LINE: f32 = 22.;
/// Room under a row's subtasks, inside the row.
const TASKS_PAD: f32 = 6.;
/// An Activity row's side padding, program icon and the gap after it; subtasks indent by
/// all three.
const ACTIVITY_PAD: f32 = 10.;
const ACTIVITY_ICON: f32 = 15.;
const ACTIVITY_GAP: f32 = 10.;
const SEGMENT: f32 = 26.;

fn host_header(s: &Workspace, index: usize) -> El {
    let config = &s.settings.hosts[index];
    let connected = s.hosts[index].model.connected;
    let active = index == s.active;
    // An offline host dims; its Retry connection row below says why.
    let tone = rgb(if active && connected {
        ink()
    } else {
        muted_on_rail()
    });
    let new_help = format!("New session on {}", config.label);
    // One step to a new session; offline hosts keep the slot so the column lines up.
    let plus = if connected {
        el().key(format!("host-new-session:{index}"))
            .role("button")
            .label(new_help.clone())
            .help(new_help)
            .size(22., 22.)
            .center()
            .radius(6.)
            .hover(tint(0.06))
            .press(tint(0.1))
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                s.create_session(index, None, tx);
                tx.blur();
            })
            .child(glyph(&PLUS, 13., rgb(muted_on_rail())))
    } else {
        el().key(format!("host-new-session-slot:{index}"))
            .size(22., 22.)
    };
    row()
        .key(format!("host:{index}"))
        .h(HOST_ROW)
        .pl(2.)
        // The + lines up under the panel header's +.
        .pr(1.)
        .gap(4.)
        .center_y()
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .child(
            el().key(format!("host-disclosure:{index}"))
                .role("button")
                .label(if config.collapsed {
                    "Expand host"
                } else {
                    "Collapse host"
                })
                .size(18., 22.)
                .center()
                .radius(6.)
                .hover(tint(0.06))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .help(if config.collapsed {
                    "Expand host"
                } else {
                    "Collapse host"
                })
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.clear_focus_history_walk();
                    s.settings.hosts[index].collapsed = !s.settings.hosts[index].collapsed;
                    s.save();
                    tx.blur();
                })
                .child(glyph(
                    if config.collapsed { &RIGHT } else { &CHEVRON },
                    13.,
                    rgb(muted_on_rail()),
                )),
        )
        .child(
            row()
                .key(format!("host-label:{index}"))
                .role("button")
                .label(config.label.clone())
                .grow(1.)
                .shrink()
                .h_full()
                .gap(6.)
                .center_y()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.activate_host(index, tx);
                    tx.blur();
                })
                .child(glyph(s.host_icon(index), 13., tone))
                .child(
                    text(config.label.clone())
                        .font(label_caps())
                        .text_case(rune::TextCase::Uppercase)
                        .color(tone)
                        .truncate()
                        .grow(1.)
                        .shrink(),
                ),
        )
        .child(plus)
}

/// Graphemes a flat list's host prefix keeps, before "…", while the session name shortens.
const PREFIX_KEEP: usize = 3;

/// The flat list's uppercase host prefix. It takes only the space the session name leaves
/// (no basis of its own, at most its full width), so it shortens first, down to
/// [`PREFIX_KEEP`] characters; the name truncates after that.
fn host_prefix(host: &str) -> El {
    let host = host.to_uppercase();
    let style = label_caps();
    let full = rune::text::advance(&host, style).ceil();
    let kept: String = host.chars().take(PREFIX_KEEP).collect();
    let least = if kept.len() < host.len() {
        rune::text::advance(&format!("{kept}…"), style).ceil()
    } else {
        full
    };
    text(host)
        .font(style)
        .color(rgb(muted()))
        .truncate()
        .grow(1.)
        .min_w(least.min(full))
        .max_w(full)
}

fn session_row(s: &Workspace, index: usize, id: &str, label: &str, prefixed: bool) -> El {
    use super::drag::{self, Cue, Item};
    let host = &s.hosts[index];
    let selected = index == s.active && host.model.selected.as_deref() == Some(id);
    // A count earns its place only when it says something: a session has one tab unless
    // told otherwise.
    let count = host
        .model
        .views
        .get(id)
        .map(|v| v.windows.len())
        .filter(|count| *count > 1);
    let target = id.to_owned();
    let menu_id = id.to_owned();
    // The session a session menu, its rename form or its close confirm acts on.
    let targeted = s
        .panel
        .as_ref()
        .and_then(|p| p.session.as_ref())
        .is_some_and(|t| t.host == index && t.session == id);
    let mut e = row()
        .key(format!("session:{index}:{id}"))
        .role("button")
        .label({
            let named = if prefixed {
                format!("{} · {label}", s.settings.hosts[index].label)
            } else {
                label.to_owned()
            };
            if selected {
                format!("{named} (current)")
            } else {
                named
            }
        })
        .h(if s.settings.vertical_tabs {
            24.
        } else {
            SESSION_ROW
        })
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.select(index, target.clone(), tx);
            tx.blur();
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.session_menu(index, menu_id.clone(), (p.x, p.y))
        });
    if selected && !s.settings.vertical_tabs {
        e = e.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(8.)
                .continuous_corners()
                .fill(
                    palette()
                        .surface_raised
                        .map_or_else(|| tint(0.1), |c| rgb(mix(accent(), c, 0.045))),
                )
                .border(1., palette().border_strong.map_or_else(|| tint(0.12), rgb))
                .matched("sb-current")
                .transition(no_presence())
                .motion(SNAPPY),
        );
    } else {
        e = e.hover(tint(0.05));
    }
    let name = text(label.to_owned())
        .key(format!("session-label:{index}:{id}"))
        .font(if s.settings.vertical_tabs {
            medium(11.5)
        } else if selected {
            medium(13.)
        } else {
            ui(13.)
        })
        .color(rgb(if selected && !s.settings.vertical_tabs {
            ink()
        } else {
            muted()
        }))
        .truncate()
        // On the name itself: a tooltip shows only for the text that was cut.
        .help_when_truncated(format!("{} · {label}", s.settings.hosts[index].label));
    let name = if prefixed {
        row()
            .key(format!("session-name:{index}:{id}"))
            .grow(1.)
            .shrink()
            .gap(5.)
            .center_y()
            .child(
                host_prefix(&s.settings.hosts[index].label)
                    .key(format!("session-host:{index}:{id}")),
            )
            .child(text("·").font(label_caps()).color(rgb(muted())))
            .child(name)
    } else {
        name.grow(1.).shrink()
    };
    e = e
        .child(if s.settings.vertical_tabs {
            el()
        } else {
            program_tile(s.session_icon(index, id), SESSION_TILE)
        })
        .child(name);
    if let Some((word, tone, needing)) = s.session_word(index, id) {
        e = e.child(
            text(word)
                .key(format!("session-word:{index}:{id}"))
                .font(medium(10.5))
                .color(rgb(if tone == muted() {
                    muted_on_rail()
                } else {
                    tone
                })),
        );
        if needing >= 2 {
            e = e.child(
                text(needing.to_string())
                    .key(format!("session-count:{index}:{id}"))
                    .font(medium(10.5))
                    .color(rgb(warning())),
            );
        }
    } else if let Some(count) = count {
        e = e.child(
            text(count.to_string())
                .key(format!("session-count:{index}:{id}"))
                .label(format!("{count} tabs"))
                .font(medium(10.5))
                .color(rgb(muted_on_rail())),
        );
    }
    if let Some(progress) = s.session_progress(index, id) {
        e = e.child(progress_bar(
            format!("session-progress:{index}:{id}"),
            progress,
            10.,
        ));
    }
    let transfer = matches!(&s.rearrange.cue, Some(Cue::Transfer { host: to, session })
        if *to == host.id && session == id);
    if targeted || transfer {
        // An overlay, so the outline never shifts the row; above the selected fill.
        e = e.child(
            el().key(format!("session-target:{index}:{id}"))
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(8.)
                .continuous_corners()
                .border(1.5, rgb(accent()))
                .inert()
                .motion(STILL),
        );
    }
    let item = Item::Session(host.id, id.to_owned());
    if s.rearrange.dimmed(&item) {
        e = e.opacity(drag::DIM);
    }
    drag::attach(s.rearrange.measure_item(e, item.clone()), item)
}

fn window_row(
    s: &Workspace,
    index: usize,
    session: &str,
    tab: &rexrs::api::session::Window,
    number: Option<(usize, usize)>,
) -> El {
    use super::drag::{self, Item, Rail};
    let Some(id) = tab.window_id.as_deref() else {
        return el();
    };
    let model = &s.hosts[index].model;
    let active = index == s.active
        && model.selected.as_deref() == Some(session)
        && model.is_active_window(session, id);
    let activity = tab_activity(model, tab);
    let label = tab_name(model, tab, s.generated_titles());
    let (target_session, target_window) = (session.to_owned(), id.to_owned());
    let quiet = s.tab_muted(index, id);
    let mut row = row()
        .key(format!("sidebar-tab:{index}:{session}:{id}"))
        .role("tab")
        .focus_selected(active)
        .label(if quiet {
            format!("{label} · Muted")
        } else {
            label.clone()
        })
        .h(32.)
        .ml(12.)
        .pl(10.)
        .pr(8.)
        .gap(8.)
        .center_y()
        .radius(10.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .help_when_truncated(label.clone());
    if let Some((position, digits)) = number {
        row = row.child(tab_number(
            format!("sidebar-tab-number:{index}:{session}:{id}"),
            position,
            Some(digits),
        ));
    }
    let icons = tab_icons::icons_of(
        &tab_programs(model, tab),
        s.settings.interface.tab_icon_count,
    );
    row = tab_icons::append(
        row,
        &format!("sidebar-tab-icon:{index}:{session}:{id}"),
        &icons,
        active,
        s.settings.interface.tab_icon_color,
        1.,
    )
    .child(
        text(label)
            .key(format!("sidebar-tab-name:{index}:{session}:{id}"))
            .font(if active { medium(12.5) } else { ui(12.5) })
            .color(rgb(if active { ink() } else { muted_on_rail() }))
            .truncate()
            .grow(1.)
            .min_w(0.),
    );
    row = super::toolbar::tab_actions(
        row,
        index,
        session.to_owned(),
        id.to_owned(),
        move |s, tx| {
            s.select_window(index, target_session.clone(), target_window.clone(), tx);
        },
    );
    row = pill(row, active);
    let config = &s.settings.notifications;
    if quiet {
        row = row.child(muted_mark(id));
    } else if let Some((word, tone)) = shown_word(
        config,
        &activity,
        s.unseen_on(index, id),
        s.bell_on(index, id),
    ) {
        row = row.child(text(word).font(medium(10.5)).color(rgb(tone)));
    } else if shown_working(config, &activity) {
        row = row.child(working_dots(format!("sidebar-tab-working:{index}:{id}")));
    }
    if let Some(progress) = shown_progress(config, &activity).filter(|_| !quiet) {
        row = row.child(progress_bar(format!("tab-progress:{id}"), progress, 10.));
    }
    if s.tab_targeted(index, id) {
        row = row.child(target_ring(id, 10.));
    }
    let item = Item::Tab(
        Rail::Sidebar,
        s.hosts[index].id,
        session.to_owned(),
        id.to_owned(),
    );
    if s.rearrange.dimmed(&item) {
        row = row.opacity(drag::DIM);
    }
    drag::attach(s.rearrange.measure_item(row, item.clone()), item)
}

fn note(text_: &str, color: u32) -> El {
    row().h(NOTE_ROW).px(12.).center_y().child(
        text(text_.to_owned())
            .font(ui(12.5))
            .color(rgb(color))
            .truncate(),
    )
}

fn new_session(s: &Workspace, index: usize) -> El {
    let help = format!("New session on {}", s.settings.hosts[index].label);
    row()
        .key(format!("new-session-on:{index}"))
        .role("button")
        .label(help.clone())
        .help(help)
        .h(SESSION_ROW)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .fill(tint(0.04))
        .box_shadow(inset(1., rune::Color::WHITE.alpha(0.06)))
        .hover(tint(0.08))
        .press(tint(0.12))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.perform(Intent::CreateOn(index, None), tx);
            tx.blur();
        })
        .child(glyph(&PLUS, 14., rgb(accent())))
        .child(
            text("New session")
                .font(medium(12.5))
                .color(rgb(accent()))
                .truncate(),
        )
}

/// The Find a session chip. Its shortcut shows only while it fits, so the words stay whole
/// in a narrow sidebar: the keycaps are the first thing to go.
fn session_search(s: &Workspace, width: f32) -> El {
    const LABEL: &str = "Find a session";
    let chords = s.shortcut_chords("session.switch", &serde_json::Value::Null);
    // The chip's padding and gaps, the glyph, and the words.
    let prose = 20. + 14. + 8. + rune::text::measure(LABEL, &[], ui(12.5), None).0;
    let fit = !chords.is_empty() && prose + 8. + keycaps::width(&chords) <= width;
    let mut find = chip(
        row()
            .key("session-search")
            .role("button")
            .label(LABEL)
            .h(32.)
            .px(10.)
            .gap(8.)
            .center_y()
            .hover(tint(0.08))
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(|s: &mut Workspace, tx: &mut Tx| {
                s.picker(true);
                tx.blur();
            })
            .child(glyph(&SEARCH, 14., rgb(muted_on_rail())))
            .child(
                text(LABEL)
                    .font(ui(12.5))
                    .color(rgb(muted_on_rail()))
                    .truncate()
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            ),
    );
    if fit {
        find = find.child(keycaps::keycaps(&chords, false).key("session-search-keys"));
    }
    find
}

/// What the filter button says it filters by, in its label and tooltip.
fn host_filter_label(s: &Workspace) -> String {
    match &s.settings.sidebar_host_filter {
        HostFilter::All => "Filter hosts · All Hosts".to_owned(),
        HostFilter::Online => "Filter hosts · Online Hosts".to_owned(),
        HostFilter::Selected(set) => format!("Filter hosts · {} selected", set.len()),
    }
}

/// The sidebar header's filter button. Quiet on the rail while the filter is All and in
/// `ACCENT` while it narrows the list.
fn host_filter_button(s: &Workspace) -> El {
    let active = !matches!(s.settings.sidebar_host_filter, HostFilter::All);
    let label = host_filter_label(s);
    let mut button = chip(
        row()
            .key("sidebar-host-filter")
            .role("button")
            .label(label.clone())
            .help(label)
            .size(32., 32.)
            .center()
            .radius(8.)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(|s: &mut Workspace, tx: &mut Tx| s.open_host_filter(tx))
            .child(glyph(
                &FILTER,
                16.,
                rgb(if active {
                    filter_ink()
                } else {
                    muted_on_rail()
                }),
            )),
    );
    if active {
        button = button
            .fill(tint(0.10))
            .hover(tint(0.11))
            .border(1., rgb(filter_ink()).alpha(0.55));
    } else {
        button = button.hover(tint(0.08));
    }
    button
}

/// The quiet line that says how many hosts the filter hides. No dot, no warning: the hosts
/// are saved and reconnect in the background.
fn hidden_hosts_note(s: &Workspace, hidden: usize) -> El {
    let noun = if hidden == 1 { "host" } else { "hosts" };
    let word = match s.settings.sidebar_host_filter {
        HostFilter::Online => format!("{hidden} offline {noun} hidden"),
        _ => format!("{hidden} {noun} hidden"),
    };
    note(&word, muted_on_rail())
        .key("sidebar-hidden-hosts")
        .label(word)
}

/// The tab pill's fill and hairline when `on`, else only a hover fill.
fn pill(e: El, on: bool) -> El {
    if on {
        e.fill(tint(0.11))
            .border_gradient(1., tint(0.15), tint(0.04))
    } else {
        e.hover(tint(0.05))
    }
}

/// A 26 pt pill button: a segment or a toggle, its label medium and in ink when on.
fn pill_button(key: &str, label: &'static str, on: bool) -> El {
    pill(
        row()
            .key(key.to_owned())
            .label(label)
            .h(SEGMENT)
            .px(10.)
            .center()
            .radius(8.)
            .continuous_corners()
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .child(
                text(label)
                    .font(if on { medium(12.) } else { ui(12.) })
                    .color(rgb(if on { ink() } else { muted() })),
            ),
        on,
    )
}

/// One segment of a two-way switch: the active one on the tab pill's fill and hairline,
/// selected for assistive technology, with an optional count after its label.
fn segment(
    key: &str,
    label: &'static str,
    count: Option<(usize, u32)>,
    active: bool,
    f: impl Fn(&mut Workspace) + 'static,
) -> El {
    let e = pill_button(key, label, active)
        .gap(5.)
        .role("tab")
        .label(match count {
            Some((n, _)) => format!("{label}, {n} unread"),
            None => label.to_owned(),
        })
        .focus_selected(active)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            f(s);
            tx.blur();
        });
    match count {
        Some((n, tone)) => e.child(
            text(n.to_string())
                .key("sidebar-activity-count")
                .font(medium(10.5))
                .color(rgb(tone)),
        ),
        None => e,
    }
}

fn mode_switch(s: &Workspace) -> El {
    let mode = s.settings.sidebar_mode;
    // Panes that need you or finished unseen: `WARNING` while any needs you, else `ACCENT`.
    let unread = match s.unread() {
        (0, _) => None,
        (n, true) => Some((n, warning())),
        (n, false) => Some((n, accent())),
    };
    row()
        .role("tablist")
        .gap(2.)
        .center_y()
        .child(segment(
            "sidebar-mode:sessions",
            "Sessions",
            None,
            mode == SidebarMode::Sessions,
            |s| s.set_sidebar_mode(SidebarMode::Sessions),
        ))
        .child(segment(
            "sidebar-mode:activity",
            "Activity",
            unread,
            mode == SidebarMode::Activity,
            |s| s.set_sidebar_mode(SidebarMode::Activity),
        ))
}

/// The word a subtask shows: `activity_word` for its own record alone.
fn task_word(task: &TaskLine) -> (std::borrow::Cow<'static, str>, u32) {
    let r = &task.record;
    activity_word(&TabActivity {
        state: r.state,
        kind: r.kind,
        msg: r.msg.clone(),
        progress: r
            .progress
            .filter(|_| r.state == ProgramState::Working)
            .map(|n| TerminalProgress::Set(Some(n))),
        ..TabActivity::default()
    })
}

/// A subtask inside its pane's row: its title starts under the pane's name, past the icon.
/// It has no press of its own; the row around it is the button.
fn task_line(index: usize, block: &str, task: &TaskLine) -> El {
    let (word, tone) = task_word(task);
    row()
        .key(format!("activity-task:{index}:{block}:{}", task.id))
        .h(TASK_ROW)
        .pl(ACTIVITY_PAD + ACTIVITY_ICON + ACTIVITY_GAP + 12. * task.depth as f32)
        .pr(ACTIVITY_PAD)
        .gap(8.)
        .center_y()
        .child(
            text(task.title.clone())
                .key(format!("activity-task-title:{index}:{block}:{}", task.id))
                .font(ui(11.5))
                .color(rgb(muted()))
                .truncate()
                .help_when_truncated(task.title.clone())
                .grow(1.)
                .min_w(0.),
        )
        .child(text(word).font(medium(10.5)).color(rgb(tone)))
}

/// What a pane's row is tall: its two lines, then its subtasks and a little room under them.
fn activity_row_height(row_: &ActivityRow) -> f32 {
    match row_.tasks.len() {
        0 => ACTIVITY_ROW,
        n => ACTIVITY_ROW + n as f32 * TASK_ROW + TASKS_PAD,
    }
}

/// One pane's entry: icon, name, word and detail, with its subtasks inside the same
/// button, which grows by a line for each.
///
/// `joined` is a pane inside its tab's entry ([`activity_tab`]), which has already named the
/// tab and where it is, so the detail leaves them out.
fn activity_row(index: usize, row_: &ActivityRow, joined: bool) -> El {
    let detail = if joined { &row_.brief } else { &row_.detail };
    let (word, tone) = activity_word(&row_.activity);
    let target = row_.target.clone();
    let key = row_.target.key();
    let mut line = row()
        .gap(8.)
        .center_y()
        .child(
            text(row_.name.clone())
                .key(format!("activity-name:{index}:{key}"))
                .font(medium(12.5))
                .color(rgb(ink()))
                .truncate()
                .help_when_truncated(row_.name.clone())
                .grow(1.)
                .min_w(0.),
        )
        .child(text(word.clone()).font(medium(10.5)).color(rgb(tone)));
    let help = match (&row_.message, &row_.from) {
        (Some(msg), Some(from)) => Some(format!("{msg}\nShown by {from}")),
        (None, Some(from)) => Some(format!("Shown by {from}")),
        (msg, None) => msg.clone(),
    };
    if let Some(help) = help {
        line = line.help(help);
    }
    let mut body = col().grow(1.).min_w(0.).gap(2.).child(line);
    if !detail.is_empty() {
        body = body.child(
            text(detail.clone())
                .font(ui(11.))
                .color(rgb(muted()))
                .truncate()
                .help_when_truncated(detail.clone()),
        );
    }
    let mut entry = col()
        .key(format!("activity-row:{index}:{key}"))
        .label(format!("{} · {word}", row_.name))
        .h(activity_row_height(row_))
        .radius(9.)
        .continuous_corners();
    // A program's entry that takes no clicks is information only.
    if !row_.inert {
        entry = entry
            .role("button")
            .hover(tint(0.05))
            .press(tint(0.09))
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                match &target {
                    RowTarget::Pane(pane) => s.open_pane(pane, tx),
                    RowTarget::Provided(key) => s.activate_provided(key),
                }
                tx.blur();
            });
    }
    entry = entry.child(
        row()
            .h(ACTIVITY_ROW)
            .px(ACTIVITY_PAD)
            .gap(ACTIVITY_GAP)
            .center_y()
            .child(program_glyph(row_.icon(), ACTIVITY_ICON, rgb(muted())))
            .child(body),
    );
    for task in &row_.tasks {
        entry = entry.child(task_line(index, &key, task));
    }
    entry
}

/// Whether two rows are panes of the same tab.
fn same_tab(a: &ActivityRow, b: &ActivityRow) -> bool {
    match (a.target.pane(), b.target.pane()) {
        (Some(a), Some(b)) => (a.host, &a.session, &a.window) == (b.host, &b.session, &b.window),
        // A program's entry is never in a tab.
        _ => false,
    }
}

/// What [`activity_tab`] is tall: the tab's line, its panes and a hairline between each two.
fn activity_tab_height(rows: &[ActivityRow]) -> f32 {
    TAB_LINE + rows.iter().map(activity_row_height).sum::<f32>() + (rows.len() - 1) as f32
}

/// Two or more panes of one tab as one entry: the tab's name and place on a line of their
/// own, then each pane as its own button, with a hairline between one pane and the next.
fn activity_tab(index: usize, rows: &[ActivityRow]) -> El {
    let first = &rows[0];
    let mut head = row()
        .h(TAB_LINE)
        .px(ACTIVITY_PAD)
        .pt(6.)
        .gap(6.)
        .center_y()
        .child(
            text(first.tab.clone())
                .font(medium(10.5))
                .color(rgb(ink()))
                .opacity(0.8)
                .truncate()
                .help_when_truncated(first.tab.clone())
                .shrink()
                .min_w(0.),
        );
    if !first.place.is_empty() {
        head = head.child(
            text(first.place.clone())
                .font(ui(10.5))
                .color(rgb(muted()))
                .truncate()
                .grow(1.)
                .min_w(0.),
        );
    }
    let mut entry = col()
        .key(format!(
            "activity-tab:{index}:{}",
            first.target.pane().map_or("", |p| p.window.as_str())
        ))
        .h(activity_tab_height(rows))
        .radius(9.)
        .continuous_corners()
        .fill(tint(0.035))
        .child(head);
    for (n, row_) in rows.iter().enumerate() {
        if n > 0 {
            entry = entry.child(
                el().key(format!("activity-pane-line:{index}:{}", row_.target.key()))
                    .role("separator")
                    .h(1.)
                    .mx(ACTIVITY_PAD)
                    .fill(tint(0.09)),
            );
        }
        entry = entry.child(activity_row(index, row_, true));
    }
    entry
}

fn activity_group(s: &Workspace, n: usize, group: &ActivityGroup) -> (El, f32) {
    let mut height = GROUP_LABEL_ROW;
    let mut e = col().gap(2.).child(
        row().h(GROUP_LABEL_ROW).px(10.).center_y().child(
            text(group.title.clone())
                .key(format!("activity-group:{n}"))
                .font(label_caps())
                .text_case(rune::TextCase::Uppercase)
                .color(rgb(muted()))
                .truncate()
                .help_when_truncated(group.title.clone())
                .grow(1.)
                .min_w(0.),
        ),
    );
    // Neighbouring panes of one tab are one entry; a pane alone in its tab, or apart from
    // its tab's others in another priority section, is a row as before.
    for rows in group.rows.chunk_by(same_tab) {
        let Some(index) = s.host_index(rows[0].target.host()) else {
            continue;
        };
        if let [row_] = rows {
            e = e.child(activity_row(index, row_, false));
            height += activity_row_height(row_) + 2.;
        } else {
            e = e.child(activity_tab(index, rows));
            height += activity_tab_height(rows) + 2.;
        }
    }
    (e.pb(GROUP_GAP), height + GROUP_GAP)
}

/// The panes reporting activity on every connected host, grouped as the user chose.
/// `empty_height` is the empty-state note's height as last laid out: it wraps when narrow.
fn activity_list(s: &Workspace, empty_height: Option<f32>) -> (El, f32) {
    let hosts: Vec<_> = s
        .hosts
        .iter()
        .zip(&s.settings.hosts)
        .map(|(h, config)| (h.id, config.label.as_str(), &h.model))
        .collect();
    let provided = s.allowed_provided();
    let groups = activity_groups(
        &hosts,
        &s.unseen_panes,
        &provided,
        s.settings.activity_grouping,
        s.settings.activity_show_idle,
        s.generated_titles(),
    );
    let mut list = col().key("sidebar-content").px(8.);
    if groups.is_empty() {
        let empty = row().key("activity-empty").px(10.).py(6.).child(
            text("No programs are reporting activity.")
                .font(ui(12.))
                .color(rgb(muted()))
                .wrap()
                .grow(1.)
                .min_w(0.),
        );
        return (list.child(empty), empty_height.unwrap_or(NOTE_ROW));
    }
    let mut height = 0.;
    for (n, group) in groups.iter().enumerate() {
        let (e, h) = activity_group(s, n, group);
        list = list.child(e);
        height += h;
    }
    (list, height)
}

/// The Activity list's bottom bar: grouping and whether idle agents are listed.
fn activity_bar(s: &Workspace) -> El {
    let grouping = s.settings.activity_grouping;
    let idle = s.settings.activity_show_idle;
    let set = |g: ActivityGrouping| {
        move |s: &mut Workspace| {
            s.settings.activity_grouping = g;
            s.save();
        }
    };
    let action = if idle {
        "Hide idle agents"
    } else {
        "Show idle agents"
    };
    let toggle = pill_button("activity-idle", "Idle", idle)
        .role("button")
        .label(action)
        .help(action)
        .on_press(|s: &mut Workspace, tx: &mut Tx| {
            s.settings.activity_show_idle = !s.settings.activity_show_idle;
            s.save();
            tx.blur();
        });
    row()
        .h(40.)
        .px(8.)
        .center_y()
        .justify_between()
        .child(
            row()
                .role("tablist")
                .gap(2.)
                .center_y()
                .child(segment(
                    "activity-grouping:priority",
                    "Priority",
                    None,
                    grouping == ActivityGrouping::Priority,
                    set(ActivityGrouping::Priority),
                ))
                .child(segment(
                    "activity-grouping:session",
                    "Session",
                    None,
                    grouping == ActivityGrouping::Session,
                    set(ActivityGrouping::Session),
                )),
        )
        .child(toggle)
}

/// Hosts and their sessions (and with Sidebar tab position, their tabs).
/// One host's session rows (and with Sidebar tab position, their tabs), and their height.
fn session_rows(s: &Workspace, index: usize, prefixed: bool, mut group: El) -> (El, f32) {
    let host = &s.hosts[index];
    let mut height = 0.;
    for session in &host.model.sessions {
        group = group.child(session_row(
            s,
            index,
            &session.session_id,
            &session.label,
            prefixed,
        ));
        height += if s.settings.vertical_tabs {
            26.
        } else {
            SESSION_ROW + 2.
        };
        if s.settings.vertical_tabs
            && let Some(view) = host.model.views.get(&session.session_id)
        {
            // Every row keeps room for the session's highest number.
            let digits = number_digits(view.windows.len());
            for (position, tab) in view.windows.iter().enumerate() {
                if tab.window_id.is_some() {
                    let number = s
                        .settings
                        .interface
                        .tab_numbers
                        .then_some((position + 1, digits));
                    group = group.child(window_row(s, index, &session.session_id, tab, number));
                    height += 34.;
                }
            }
        }
    }
    (group, height)
}

/// Every connected host's sessions in one list, in host order. Offline hosts are left out
/// (the switcher and the identity menu still list them), and so are hosts the host filter
/// hides; with two or more listed, each row names its host.
fn flat_session_list(s: &Workspace) -> (El, f32) {
    let (connected, filtered): (Vec<usize>, Vec<usize>) = (0..s.hosts.len())
        .filter(|&i| s.hosts[i].model.connected)
        .partition(|&i| s.host_visible_in_sidebar(i));
    let prefixed = connected.len() >= 2;
    let mut group = col().key("group:flat").gap(2.);
    let mut height = 0.;
    for &index in &connected {
        let (next, h) = session_rows(s, index, prefixed, group);
        group = next;
        height += h;
    }
    if height == 0. {
        // Nothing to list: offer a session on the active host, or wait for one to connect.
        let target = if connected.contains(&s.active) {
            Some(s.active)
        } else {
            connected.first().copied()
        };
        if let Some(index) = target {
            group = group.child(new_session(s, index));
            height += SESSION_ROW + 2.;
        } else {
            group = group.child(note("Waiting for connection…", muted()));
            height += NOTE_ROW;
        }
    }
    let mut list = col()
        .key("sidebar-content")
        .px(8.)
        .child(group.pb(GROUP_GAP));
    height += GROUP_GAP;
    if !filtered.is_empty() {
        list = list.child(hidden_hosts_note(s, filtered.len()).mb(GROUP_GAP));
        height += NOTE_ROW + GROUP_GAP;
    }
    (list, height)
}

fn session_list(s: &Workspace) -> (El, f32) {
    if s.settings.sidebar_sessions == SessionList::Flat {
        return flat_session_list(s);
    }
    let mut list = col().key("sidebar-content").px(8.);
    let mut hidden = 0;
    let mut height = 0.;
    for (index, host) in s.hosts.iter().enumerate() {
        if !s.host_visible_in_sidebar(index) {
            hidden += 1;
            continue;
        }
        let config = &s.settings.hosts[index];
        let mut group = col()
            .key(format!("group:{index}"))
            .gap(2.)
            .child(host_header(s, index));
        height += HOST_ROW;
        if !config.collapsed {
            let (next, h) = session_rows(s, index, false, group);
            group = next;
            height += h;
            if host.model.sessions.is_empty() {
                if host.model.connected {
                    group = group.child(new_session(s, index));
                    height += SESSION_ROW + 2.;
                } else {
                    group = group.child(note("Waiting for connection…", muted_on_rail()));
                    height += NOTE_ROW;
                }
            }
            if !host.model.connected {
                let status = host.model.status.clone();
                group = group.child(
                    note("Retry connection", accent())
                        .key(format!("retry-host:{index}"))
                        .role("button")
                        .radius(8.)
                        .hover(tint(0.05))
                        .cursor(Cursor::Pointer)
                        .preserve_focus_on_press(true)
                        .help(status)
                        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                            s.clear_focus_history_walk();
                            s.send(index, HostCommand::Reconnect);
                            tx.blur();
                        }),
                );
                height += NOTE_ROW;
            }
        }
        list = list.child(group.pb(GROUP_GAP));
        height += GROUP_GAP;
    }
    if hidden > 0 {
        // Zero room when nothing is hidden: the line is only there when it says something.
        list = list.child(hidden_hosts_note(s, hidden).mb(GROUP_GAP));
        height += NOTE_ROW + GROUP_GAP;
    }
    (list, height)
}

pub fn sidebar(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    let activity = s.settings.sidebar_mode == SidebarMode::Activity;
    let (list, height) = if activity {
        activity_list(s, cx.layout_size("activity-empty").map(|[_, h]| h))
    } else {
        session_list(s)
    };
    let viewport = cx.layout_size("sidebar-list").map_or(0., |[_, h]| h);
    let overflow = viewport > 0. && height > viewport + 1.;
    let width = s.sidebar.width();
    let fx = &s.sidebar_fx;
    let mut scroller = col()
        .key("sidebar-list")
        .grow(1.)
        .min_h(0.)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(12.)
        .child(list);
    scroller = s
        .rearrange
        .measure_rail(scroller, super::drag::Rail::Sidebar);
    if overflow {
        scroller =
            scroller.on_scroll_offset(fx.watch(width, viewport, move |offset, max| {
                match (activity, offset < max - 1.) {
                    (false, true) => "More sessions and hosts below".into(),
                    (false, false) => "Earlier sessions and hosts above".into(),
                    (true, true) => "More activity below".into(),
                    (true, false) => "Earlier activity above".into(),
                }
            }));
    }
    let total: usize = s.hosts.iter().map(|h| h.model.sessions.len()).sum();
    let mut area = col().grow(1.).min_h(0.).child(scroller);
    if overflow {
        area = area.child(fx.thumb_el());
    }
    // One host keeps the quiet single-host default: no filter button, no filter. With more
    // than one, the search chip and the filter button share the header.
    let find = if s.hosts.len() > 1 {
        let room = (width - MARGIN - 16.).max(0.);
        row()
            .mx(8.)
            .gap(6.)
            .center_y()
            .child(
                session_search(s, (room - 6. - 32.).max(0.))
                    .grow(1.)
                    .shrink()
                    .min_w(0.),
            )
            .child(host_filter_button(s))
    } else {
        session_search(s, (width - MARGIN - 16.).max(0.)).mx(8.)
    };
    let p = palette();
    let classic_rail = p.sidebar == p.ground;
    let mut panel = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .radius(CARD_RADIUS)
        .continuous_corners()
        .fill(if classic_rail {
            tint(0.025)
        } else {
            rgb(p.sidebar)
        })
        .border(if classic_rail { 1. } else { 0. }, tint(0.07))
        .pt(8.)
        .gap(8.)
        .child(
            row()
                .h(30.)
                .pl(8.)
                .pr(6.)
                .center_y()
                .justify_between()
                .child(mode_switch(s))
                .child(if activity {
                    el()
                } else {
                    chrome_button(
                        "new-session",
                        &PLUS,
                        "New session… · choose a host",
                        28.,
                        |s, tx| s.perform(Intent::ChooseHost(String::new()), tx),
                    )
                }),
        );
    // Activity lists panes, not sessions; ⌃K still opens the switcher there.
    if !activity {
        panel = panel.child(find);
    }
    panel = panel.child(area);
    if overflow {
        panel = panel.child(fx.hint_el());
    }
    panel = panel.child(if activity {
        activity_bar(s)
    } else {
        row()
            .h(40.)
            .px(8.)
            .center_y()
            .justify_between()
            .child(
                row()
                    .key("add-host")
                    .role("button")
                    .label("Add host")
                    .h(28.)
                    .px(8.)
                    .gap(6.)
                    .center_y()
                    .radius(8.)
                    .hover(tint(0.06))
                    .cursor(Cursor::Pointer)
                    .preserve_focus_on_press(true)
                    .on_press(|s: &mut Workspace, tx: &mut Tx| s.perform(Intent::AddHost, tx))
                    .child(glyph(&PLUS, 14., rgb(muted_on_rail())))
                    .child(text("Add host").font(ui(12.)).color(rgb(muted_on_rail()))),
            )
            .child(
                text(session_count(total))
                    .key("sidebar-session-count")
                    .font(ui(11.))
                    .color(rgb(muted_on_rail()))
                    .pr(6.),
            )
    });
    col()
        .key("sidebar")
        .fill(rgb(p.sidebar))
        .w(width)
        .h_full()
        .pb(MARGIN)
        .pl(MARGIN)
        .transition(
            Transition::move_edge(Edge::Leading)
                .combined(Transition::opacity())
                .springs(SpringPair::new(SNAPPY, SNAPPY)),
        )
        .child(panel)
        .children((!classic_rail).then(|| {
            el().pin(None, Some(0.), Some(0.), Some(0.))
                .w(1.)
                .fill(p.border_subtle.map_or_else(|| tint(0.10), rgb))
                .inert()
        }))
}

/// The sidebar's resize edge, in the gutter beside it.
pub fn sidebar_edge(s: &Workspace) -> El {
    divider_handle(
        el().key("sidebar-edge").w(10.).ml(-1.).mr(-9.).h_full(),
        true,
        s.sidebar_drag_start.is_some(),
        false,
    )
    .on_drag(|s: &mut Workspace, d, tx| {
        let start = *s.sidebar_drag_start.get_or_insert(s.sidebar.width());
        s.sidebar.drag_to(start + d.dx / s.ui_scale());
        tx.instant();
        if d.phase == rune::Phase::Up {
            s.sidebar_drag_start = None;
            s.save();
        }
    })
    .on_double_press(|s: &mut Workspace| {
        s.sidebar.reset_width();
        s.save();
    })
}

/// How many sessions the saved hosts have between them, for the footer.
fn session_count(total: usize) -> String {
    if total == 1 {
        "1 session".to_owned()
    } else {
        format!("{total} sessions")
    }
}
