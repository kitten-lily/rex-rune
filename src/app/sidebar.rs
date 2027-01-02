//! The optional sidebar. Ctrl K searches sessions or, in By state, terminals.
mod filters;
pub(super) use filters::Filter;

use super::{
    activity::{
        dots_for, progress_bar, tab_activity, tab_name, tab_programs, tab_progress,
        tab_word_with_working, working_dots,
    },
    drag::{self, Item},
    keycaps,
    panel::Intent,
    panes::divider_handle,
    tab_icons,
    tabs::{TabAction, muted_mark, number_digits, tab_number, target_ring},
    theme::*,
    widgets::{SESSION_TILE, chrome_button, chrome_button_in, glyph, offline_word, program_tile},
    workspace::Workspace,
};
use rex_rune::{
    connection::{HostCommand, perform::sanitize_text},
    settings::HostFilter,
};
use rune::{Cursor, Cx, Edge, El, PointerButton, ScrollSpec, Transition, Tx, col, el, row, text};

/// One height for every row of the session list: host headers, sessions and their tabs.
const ROW: f32 = 32.;
const HOST_ROW: f32 = ROW;
const NOTE_ROW: f32 = ROW;
pub(super) const GROUP_GAP: f32 = 12.;
const TAB_INDENT: f32 = 14.;

/// Keep the rail docked even at 640 pt, leaving 440 pt for the canvas.
/// A temporary width constraint never overwrites the saved preference.
fn max_width(s: &Workspace) -> f32 {
    (s.viewport[0] / s.ui_scale() - 440.).max(200.)
}

pub(super) fn width(s: &Workspace) -> f32 {
    s.sidebar.width().min(max_width(s))
}

impl Workspace {
    /// Pane rectangles are computed before Rune reports the new flex layout. Apply the
    /// sidebar inset to the last measured row now so splits never use the previous width.
    pub(super) fn layout_sidebar(&mut self) {
        let [x, y, w, h] = self.slots.area;
        let left = if self.sidebar.is_open() {
            width(self)
        } else {
            0.
        };
        if w > 0. && x != left {
            self.on_workspace_layout([left, y, (x + w - left).max(0.), h]);
        }
    }
}

/// A host heads its sessions, or has a terminal count in Machines. While the sidebar lists
/// more than one, it is also the handle that carries the host among the others.
pub(super) fn host_header(s: &Workspace, index: usize, terminals: Option<usize>) -> El {
    let config = &s.settings.hosts[index];
    let model = &s.hosts[index].model;
    let connected = model.connected;
    // A first launch's host is not yet expected to connect: no failure words on it.
    let first_run = index == s.active && s.first_run();
    let collapsed = terminals.is_none() && config.collapsed;
    let tone = rgb(if index == s.active && connected {
        ink()
    } else {
        muted_on_rail()
    });
    // Keep exactly one creation path in an empty group. A collapsed group and
    // a machine in By state have no inline New session row.
    let action = if first_run {
        None
    } else if !connected {
        Some(
            row()
                .key(format!("retry-host:{index}"))
                .role("button")
                .label(format!("Retry connection to {}", config.label))
                .help(model.status_line())
                .h(24.)
                .px(6.)
                .center()
                .radius(6.)
                .fill(rgb(warning()).alpha(0.08))
                .hover(tint(0.06))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.clear_focus_history_walk();
                    s.send(index, HostCommand::Reconnect);
                    tx.blur();
                })
                .child(text("Retry").font(medium(11.5)).color(rgb(ink()))),
        )
    } else if collapsed || terminals.is_some() || !model.sessions.is_empty() {
        let label = format!("New session on {}", config.label);
        Some(chrome_button_in(
            format!("host-new-session:{index}"),
            &PLUS,
            &label,
            &label,
            28.,
            rgb(muted_on_rail()),
            move |s, tx| s.create_session(index, None, tx),
        ))
    } else {
        None
    };
    let summary = if first_run {
        None
    } else if !connected {
        Some(
            text(offline_word(model, "Offline"))
                .key(format!("host-offline:{index}"))
                .help(model.status_line())
                .font(medium(10.5))
                .color(rgb(palette().warning_on_chip)),
        )
    } else if collapsed {
        s.collapsed_word(index).map(|(word, color, tab)| {
            if dots_for(&s.settings.notifications, &word) {
                return working_dots(
                    format!("host-word:{index}"),
                    rgb(activity_ink(accent(), muted_on_rail())),
                    format!("{word}: {tab}"),
                )
                .help(tab);
            }
            text(word.to_string())
                .key(format!("host-word:{index}"))
                .label(format!("{word}: {tab}"))
                .help(tab)
                .font(medium(10.5))
                .color(rgb(activity_ink(color, muted_on_rail())))
        })
    } else {
        None
    };
    let count_margin = if summary.is_some() { 2. } else { 0. };
    // The name is a button of its own, so it is a handle as well as the row around it. The
    // buttons beside it are not.
    let handle = (s.sidebar_hosts().len() > 1).then(|| Item::Host(s.hosts[index].id));
    let handle = move |e: El| match &handle {
        Some(item) => drag::attach(e, item.clone()),
        None => e,
    };
    let header = row()
        .key(format!("host:{index}"))
        .h(HOST_ROW)
        .pl(if terminals.is_some() { 10. } else { 0. })
        .gap(4.)
        .center_y()
        .on_secondary_press(move |s: &mut Workspace, p, _| s.host_menu(index, (p.x, p.y)))
        .children(terminals.is_none().then(|| {
            el().key(format!("host-disclosure:{index}"))
                .role("button")
                .label(if config.collapsed {
                    "Expand host"
                } else {
                    "Collapse host"
                })
                .size(28., 28.)
                .center()
                .radius(6.)
                .hover(tint(0.06))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .help(if config.collapsed {
                    "Expand host"
                } else {
                    "Collapse host"
                })
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.clear_focus_history_walk();
                    s.settings.hosts[index].collapsed = !s.settings.hosts[index].collapsed;
                    s.save_state();
                    tx.blur();
                })
                .child(glyph(
                    if config.collapsed { &RIGHT } else { &CHEVRON },
                    13.,
                    rgb(muted_on_rail()),
                ))
        }))
        .child(handle(
            row()
                .key(format!("host-label:{index}"))
                .role("button")
                .label(config.label.clone())
                .grow(1.)
                .shrink()
                .min_w(0.)
                .h_full()
                .gap(4.)
                .center_y()
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.activate_host(index, tx);
                    tx.blur();
                })
                .child(host_glyph(
                    s,
                    format!("sidebar-host-icon:{index}"),
                    &config.endpoint,
                    palette().surface_rail,
                ))
                .child(
                    if terminals.is_some() {
                        text(config.label.clone()).font(ui(12.5))
                    } else {
                        text(config.label.clone())
                            .font(label_caps())
                            .text_case(rune::TextCase::Uppercase)
                    }
                    .color(tone)
                    .truncate()
                    .help_when_truncated(config.label.clone())
                    .grow(1.)
                    .min_w(0.)
                    .shrink(),
                ),
        ))
        .children(summary)
        .children((connected && collapsed).then(|| {
            text(model.sessions.len().to_string())
                .key(format!("host-count:{index}"))
                .ml(count_margin)
                .label(count_words(model.sessions.len(), "session"))
                .font(medium(10.5))
                .color(rgb(muted_on_rail()))
        }))
        .children(
            terminals
                .filter(|_| connected && !s.hosts[index].model.activity_reading)
                .map(|count| {
                    text(count.to_string())
                        .key(format!("machine-count:{index}"))
                        .label(count_words(count, "terminal"))
                        .font(medium(10.5))
                        .color(rgb(muted_on_rail()))
                }),
        )
        .children(action);
    handle(header)
}

/// The sidebar's Workspaces header: its glyph and caps, and New workspace.
fn workspaces_header(empty: bool) -> El {
    row()
        .key("workspaces-header")
        .h(HOST_ROW)
        .gap(4.)
        .center_y()
        .child(el().size(28., 28.).center().child(glyph(
            &WORKSPACE_GRID,
            13.,
            rgb(muted_on_rail()),
        )))
        .child(
            text("Workspaces")
                .font(label_caps())
                .text_case(rune::TextCase::Uppercase)
                .color(rgb(muted_on_rail()))
                .truncate()
                .grow(1.)
                .shrink(),
        )
        .children((!empty).then(|| {
            chrome_button("workspace-new", &PLUS, "New workspace", 28., |s, tx| {
                s.new_workspace(tx)
            })
        }))
}

/// With no workspaces yet, the way to make one, as a host with no sessions offers one.
fn new_workspace_row() -> El {
    row()
        .key("workspace-new-row")
        .role("button")
        .label("New workspace")
        .h(ROW)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .fill(tint(0.04))
        .hover(tint(0.08))
        .press(tint(0.12))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(|s: &mut Workspace, tx: &mut Tx| {
            s.new_workspace(tx);
            tx.blur();
        })
        .child(glyph(&PLUS, 14., rgb(palette().accent_on_list)))
        .child(
            text("New workspace")
                .font(medium(12.5))
                .color(rgb(palette().accent_on_list))
                .truncate(),
        )
}

/// How many slots of workspace `ws` show something: the open one as it is now.
fn workspace_slots(s: &Workspace, ws: &rex_rune::settings::workspaces::SavedWorkspace) -> usize {
    if s.slots.workspace_id() == Some(ws.id.as_str()) {
        s.slots
            .leaves
            .iter()
            .filter(|slot| slot.session.is_some() || slot.saved.is_some())
            .count()
    } else {
        ws.slot_count()
    }
}

fn workspace_row(s: &Workspace, ws: &rex_rune::settings::workspaces::SavedWorkspace) -> El {
    use super::{panel::PanelKind, slots::WorkspaceAction};
    let open = s.slots.workspace_id() == Some(ws.id.as_str());
    let count = workspace_slots(s, ws);
    let targeted = s.panel.as_ref().is_some_and(|p| match &p.kind {
        PanelKind::WorkspaceRow(id) | PanelKind::DeleteWorkspace(id) => *id == ws.id,
        PanelKind::Form(super::panel::Form::RenameWorkspace(id)) => *id == ws.id,
        _ => false,
    });
    let (go, rename, menu) = (ws.id.clone(), ws.id.clone(), ws.id.clone());
    let mut e = row()
        .key(format!("workspace-row:{}", ws.id))
        .role("button")
        .label(if open {
            format!("{} (current)", ws.name)
        } else {
            ws.name.clone()
        })
        .h(ROW)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.perform(Intent::WorkspaceRow(go.clone(), WorkspaceAction::Open), tx);
            tx.blur();
        })
        .on_double_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.perform(
                Intent::WorkspaceRow(rename.clone(), WorkspaceAction::Rename),
                tx,
            );
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.open_workspace_row_menu(&menu, (p.x, p.y))
        });
    if open && !targeted {
        e = e.child(current_fill("workspace-current"));
    } else if !targeted {
        e = e.hover(tint(0.05));
    }
    e = e
        .child(glyph(
            &WORKSPACE_GRID,
            14.,
            rgb(if open { ink() } else { muted_on_rail() }),
        ))
        .child(
            text(ws.name.clone())
                .font(if open { medium(13.) } else { ui(13.) })
                .color(rgb(if open { ink() } else { muted_on_rail() }))
                .truncate()
                .help_when_truncated(ws.name.clone())
                .grow(1.)
                .shrink(),
        );
    if count > 0 {
        e = e.child(
            text(count.to_string())
                .key(format!("workspace-count:{}", ws.id))
                .label(super::slots::workspaces::slot_count_words(count).to_lowercase())
                .font(medium(10.5))
                .color(rgb(muted_on_rail())),
        );
    }
    if targeted {
        e = e.child(
            el().key(format!("workspace-target:{}", ws.id))
                .pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .radius(8.)
                .continuous_corners()
                .border(1.5, rgb(accent()))
                .inert()
                .motion(STILL),
        );
    }
    e
}

/// The raised fill of the row on screen, which moves from row to row.
pub(super) fn current_fill(id: &'static str) -> El {
    el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
        .radius(8.)
        .continuous_corners()
        .key(id)
        .fill(tint(0.10))
        .border(1., border_strong())
        .inert()
        .matched(id)
        .matched_in_place()
        .transition(no_presence())
        .motion(chrome_motion())
}

/// The Workspaces group at the top of the list.
fn workspaces_group(s: &Workspace) -> El {
    let mut group = col()
        .key("group:workspaces")
        .gap(2.)
        .child(workspaces_header(s.settings.workspaces.is_empty()));
    if s.settings.workspaces.is_empty() {
        group = group.child(new_workspace_row());
    }
    for ws in &s.settings.workspaces {
        group = group.child(workspace_row(s, ws));
    }
    group.pb(GROUP_GAP).child(
        el().key("workspaces-separator")
            .h(1.)
            .mx(4.)
            .mt(GROUP_GAP - 2.)
            .fill(border_subtle())
            .inert(),
    )
}

/// Characters a flat list's host prefix keeps, before "…", while the session name shortens.
const PREFIX_KEEP: usize = 3;

/// The flat list's uppercase host prefix. It takes only the room the session name leaves
/// (no basis of its own, at most its full width), so it shortens first, down to
/// [`PREFIX_KEEP`] characters; the name truncates after that.
fn host_prefix(host: &str, color: u32) -> El {
    let host = host.to_uppercase();
    let style = label_caps();
    let full = rune::text::advance(&host, style).ceil();
    let kept: String = host.chars().take(PREFIX_KEEP).collect();
    let least = if kept.chars().count() < host.chars().count() {
        rune::text::advance(&format!("{kept}…"), style).ceil()
    } else {
        full
    };
    text(host)
        .font(style)
        .color(rgb(color))
        .truncate()
        .grow(1.)
        .min_w(least.min(full))
        .max_w(full)
}

/// A session's row. `prefixed` starts it with its host's name, as the flat list does while
/// two or more hosts are connected.
fn session_row(s: &Workspace, index: usize, id: &str, label: &str, prefixed: bool) -> El {
    use super::drag::{self, Cue, Item};
    let host = &s.hosts[index];
    // In a workspace, the workspace is what is on screen; a session one of its slots shows
    // is named in ink.
    let selected =
        !s.slots.in_workspace() && index == s.active && host.model.selected.as_deref() == Some(id);
    let secondary = if host.model.connected || selected {
        muted_on_rail()
    } else {
        palette().stale_on_rail
    };
    let in_slot = s.slots.in_workspace()
        && s.slots
            .leaves
            .iter()
            .any(|slot| slot.host == host.id && slot.session.as_deref() == Some(id));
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
    let transfer = matches!(&s.rearrange.cue, Some(Cue::Transfer { host: to, session })
        if *to == host.id && session == id);
    // While the sidebar lists tabs, a session heads them and can fold them away.
    let heading = s.settings.vertical_tabs;
    let collapsed = heading && s.session_collapsed(index, id);
    let show_new_tab = s.settings.vertical_tabs && host.model.connected && !transfer;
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
        .h(ROW)
        .pl(if heading { 2. } else { 10. })
        .pr(if show_new_tab { 2. } else { 10. })
        .gap(if heading { 6. } else { 10. })
        .center_y()
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.leave_for_server(tx);
            s.select(index, target.clone(), tx);
            tx.blur();
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.session_menu(index, menu_id.clone(), (p.x, p.y))
        });
    if transfer {
        e = e.fill(rgb(accent()).alpha(0.10)).motion(STILL);
    } else if !targeted {
        e = if selected && !s.settings.vertical_tabs {
            e.child(current_fill("sidebar-current"))
        } else {
            e.hover(tint(0.05))
        };
    }
    let toggle = id.to_owned();
    e = e
        .children(heading.then(|| {
            let words = if collapsed {
                "Expand session"
            } else {
                "Collapse session"
            };
            el().key(format!("session-disclosure:{index}:{id}"))
                .role("button")
                .label(words)
                .help(words)
                .size(20., 20.)
                .center()
                .radius(5.)
                .hover(tint(0.06))
                .cursor(Cursor::Pointer)
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.clear_focus_history_walk();
                    s.toggle_session_collapsed(index, &toggle);
                    tx.blur();
                })
                .child(glyph(
                    if collapsed { &RIGHT } else { &CHEVRON },
                    11.,
                    rgb(muted_on_rail()),
                ))
        }))
        .children((!s.settings.vertical_tabs).then(|| {
            program_tile(s.session_icon(index, id), SESSION_TILE).opacity(if host.model.connected {
                1.
            } else {
                0.65
            })
        }))
        .child({
            let name = text(label.to_owned())
                .key(format!("session-label:{index}:{id}"))
                .font(if s.settings.vertical_tabs {
                    medium(11.)
                } else if selected {
                    medium(13.)
                } else {
                    ui(13.)
                })
                .color(rgb(
                    if host.model.connected && !s.settings.vertical_tabs && (selected || in_slot) {
                        ink()
                    } else {
                        secondary
                    },
                ))
                .truncate()
                // On the name itself: a tooltip shows only for the text that was cut, and
                // a word beside the name leaves it less room.
                .help_when_truncated(format!("{} · {label}", s.settings.hosts[index].label));
            if prefixed {
                row()
                    .key(format!("session-name:{index}:{id}"))
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .gap(5.)
                    .center_y()
                    .child(
                        host_prefix(&s.settings.hosts[index].label, secondary)
                            .key(format!("session-host:{index}:{id}")),
                    )
                    .child(text("·").font(label_caps()).color(rgb(secondary)))
                    .child(name.shrink())
            } else {
                name.grow(1.).shrink()
            }
        });
    // A session on screen speaks through its tabs, and so does one whose tabs are listed
    // under it; any other, a collapsed one included, says the most pressing thing one of
    // its tabs would.
    if (collapsed || (!selected && !heading))
        && !transfer
        && let Some((word, tone, tab)) = s.session_word(index, id)
    {
        e = e.child(if dots_for(&s.settings.notifications, &word) {
            working_dots(
                format!("session-word:{index}:{id}"),
                rgb(activity_ink(accent(), muted_on_rail())),
                format!("{word}: {tab}"),
            )
            .help(tab)
        } else {
            text(word.to_string())
                .key(format!("session-word:{index}:{id}"))
                .label(format!("{word}: {tab}"))
                .help(tab)
                .font(medium(10.5))
                .color(rgb(activity_ink(tone, muted_on_rail())))
        });
    }
    // Like the word, a bar for a session whose tabs are out of sight, collapsed included.
    if (collapsed || (!selected && !heading))
        && !transfer
        && let Some(progress) = s.session_progress(index, id)
    {
        e = e.child(progress_bar(
            format!("session-progress:{index}:{id}"),
            progress,
            10.,
        ));
    }
    if let Some(count) = count {
        e = e.child(
            text(count.to_string())
                .key(format!("session-count:{index}:{id}"))
                .label(format!("{count} tabs"))
                .font(medium(10.5))
                .color(rgb(secondary)),
        );
    }
    if show_new_tab {
        let host_id = host.id;
        let session_id = id.to_owned();
        let new_tab_label = format!("New tab in {label}");
        let new_tab_help = if selected {
            s.shortcut_help(&new_tab_label, "client.tab.new")
        } else {
            new_tab_label.clone()
        };
        e = e.child(
            row()
                .key(format!("session-new-tab:{index}:{id}"))
                .role("button")
                .label(new_tab_label)
                .help(new_tab_help)
                .size(24., 24.)
                .center()
                .radius(6.)
                .continuous_corners()
                .cursor(Cursor::Pointer)
                .hover_group()
                .hover(tint(0.08))
                .press(tint(0.12))
                .preserve_focus_on_press(true)
                .tab_index(-1)
                .on_press(move |s: &mut Workspace, tx: &mut Tx| {
                    s.open_new_tab_for_session(host_id, &session_id, tx);
                    tx.blur();
                })
                .child(glyph(&PLUS, 14., rgb(muted_on_rail())).group_color(rgb(ink()))),
        );
    }
    if transfer {
        e = e.child(
            row()
                .key(format!("session-move:{index}:{id}"))
                .h(18.)
                .px(6.)
                .center()
                .radius(6.)
                .fill(rgb(accent()))
                .inert()
                .child(text("Move").font(medium(10.5)).color(rgb(on_accent()))),
        );
    }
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
    use super::drag::Rail;
    let Some(id) = tab.window_id.as_deref() else {
        return el();
    };
    let model = &s.hosts[index].model;
    let host_id = s.hosts[index].id;
    // In a workspace no tab row is the one on screen; those its slots show are in ink.
    let active = !s.slots.in_workspace()
        && index == s.active
        && model.selected.as_deref() == Some(session)
        && model.is_active_window(session, id);
    let in_slot = s.slots.in_workspace()
        && s.slots.leaves.iter().any(|slot| {
            slot.host == host_id
                && slot.session.as_deref() == Some(session)
                && s.slot_ctx(Some(slot.id))
                    .and_then(|cx| cx.window)
                    .and_then(|w| w.window_id.as_deref())
                    == Some(id)
        });
    let activity = tab_activity(model, tab);
    let label = tab_name(model, tab, s.generated_titles());
    let (target_session, target_window) = (session.to_owned(), id.to_owned());
    let (rename_session, rename_window) = (session.to_owned(), id.to_owned());
    let (menu_session, menu_window) = (session.to_owned(), id.to_owned());
    let shown = s.tab_activity_shown(index, id);
    let quiet = s.tab_muted(index, id);
    let working = shown && model.connected && s.settings.notifications.show_working_in_tabs;
    let word = shown
        .then(|| {
            tab_word_with_working(
                &activity,
                s.unseen_on(index, id),
                s.bell_on(index, id),
                working,
            )
        })
        .flatten();
    let show_close = model.connected;
    let trailing_pad = if show_close { 2. } else { 8. };
    let hover_key = (host_id, session.to_owned(), id.to_owned());
    let hovered = s.hovered_sidebar_tab.as_ref() == Some(&hover_key);
    let mut row = row()
        .key(format!("sidebar-tab:{index}:{session}:{id}"))
        .role("tab")
        .focus_selected(active)
        .label(match (&word, quiet) {
            (Some((word, _)), _) => format!("{label} · {word}"),
            (None, true) => format!("{label} · Muted"),
            (None, false) => label.clone(),
        })
        .h(ROW)
        .ml(TAB_INDENT)
        .pl(10.)
        .pr(trailing_pad)
        .gap(8.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .hover_group()
        .preserve_focus_on_press(true)
        .help_when_truncated(label.clone())
        .tab_index(-1)
        .pointer_buttons([PointerButton::Middle])
        .on_hover_change(move |s: &mut Workspace, inside, _| {
            if inside {
                s.hovered_sidebar_tab = Some(hover_key.clone());
            } else if s.hovered_sidebar_tab.as_ref() == Some(&hover_key) {
                s.hovered_sidebar_tab = None;
            }
        })
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            // Middle-click closes, behind the same confirmation as Close tab.
            if tx.button() == PointerButton::Middle {
                if let Some(target) = s.tab_target(index, &target_session, &target_window) {
                    s.perform(Intent::Window(target, TabAction::Close), tx);
                }
            } else {
                s.leave_for_server(tx);
                s.select_window(index, target_session.clone(), target_window.clone(), tx);
                tx.blur();
            }
        })
        .on_double_press(move |s: &mut Workspace, tx: &mut Tx| {
            if let Some(target) = s.tab_target(index, &rename_session, &rename_window) {
                s.perform(Intent::Window(target, TabAction::Rename), tx);
            }
        })
        .on_secondary_press(move |s: &mut Workspace, p, _| {
            s.open_tab_menu(index, &menu_session, &menu_window, (p.x, p.y), true)
        });
    let targeted = s.tab_targeted(index, id);
    row = if targeted {
        row
    } else if active {
        row.child(current_fill("sidebar-current"))
    } else {
        row.hover(tint(if model.connected { 0.06 } else { 0.05 }))
    };
    if let Some((position, digits)) = number {
        row = row.child(tab_number(
            format!("sidebar-tab-number:{index}:{session}:{id}"),
            position,
            Some(digits),
        ));
    }
    // First tighten spacing around a large icon set. Keep a reported word and the inline close
    // button whole even with numbers, five program icons and a 200 pt rail.
    let mut icons = tab_icons::icons_of(
        &tab_programs(model, tab),
        s.settings.interface.tab_icon_count,
    );
    let mark = word
        .as_ref()
        .map(|(word, _)| rune::text::measure(word, &[], medium(10.5), None).0)
        .or(quiet.then_some(14.));
    let numbers = number.map_or(0., |(_, digits)| super::tabs::number_width(digits) + 8.);
    let trailing_normal = match (mark, show_close) {
        (Some(w), true) => w + 4. + 24. + 8.,
        (Some(w), false) => w + 8.,
        (None, true) => 24. + 4.,
        (None, false) => 0.,
    };
    let room = width(s) - 16. - TAB_INDENT - numbers - trailing_normal;
    let compact = room < 10. + trailing_pad + tab_icons::leading_width(icons.len()) + 12.;
    let mut overlay_close = false;
    let close_size = if compact { 18. } else { 24. };
    if compact {
        let trailing_without_close = mark.map_or(0., |w| w + 2.);
        let trailing_with_close = match (mark, show_close) {
            (Some(w), true) => w + 2. + close_size + 2.,
            (Some(w), false) => w + 2.,
            (None, true) => close_size + 2.,
            (None, false) => 0.,
        };
        let row_w = width(s) - 16. - TAB_INDENT - numbers;
        let max_with_close =
            ((row_w - trailing_with_close - 4. - trailing_pad) / 17.).max(0.) as usize;
        let max_without_close = ((row_w - trailing_without_close - 8.) / 17.).max(0.) as usize;
        if show_close
            && mark.is_some()
            && icons.len() > max_with_close
            && max_without_close > max_with_close
        {
            // When a row packs multiple icons and a status word into a 200 pt rail, keep all
            // icons and the status word intact at rest and swap in the close button on hover
            // at the trailing edge so nothing clips or overlaps.
            overlay_close = true;
            row = row.px(4.).gap(2.);
            icons.truncate(max_without_close);
        } else {
            row = row.pl(4.).pr(trailing_pad).gap(2.);
            icons.truncate(max_with_close);
        }
    }
    let secondary = if model.connected || active {
        muted_on_rail()
    } else {
        palette().stale_on_rail
    };
    row = tab_icons::append(
        row,
        &format!("sidebar-tab-icon:{index}:{session}:{id}"),
        &icons,
        active,
        &s.settings.interface,
        if model.connected { 1. } else { 0.65 },
    )
    .child(
        text(label.clone())
            .key(format!("sidebar-tab-name:{index}:{session}:{id}"))
            .font(if active { medium(12.5) } else { ui(12.5) })
            .color(rgb(if model.connected && (active || in_slot) {
                ink()
            } else {
                secondary
            }))
            .truncate()
            .grow(1.)
            .min_w(0.),
    );
    let always_visible = !overlay_close && (active || targeted);
    let close_revealed = always_visible || hovered;
    let close = show_close.then(|| {
        let size = if overlay_close { 24. } else { close_size };
        if close_revealed {
            tab_close_button(s, index, session, id, &label, active, always_visible, size)
        } else {
            el().size(size, size).inert()
        }
    });
    if word.is_some() || quiet {
        let mut trailing = rune::row().gap(if compact { 2. } else { 4. }).center_y();
        if let Some((word, tone)) = word {
            let mut w = if dots_for(&s.settings.notifications, &word) {
                working_dots(
                    format!("sidebar-tab-working:{index}:{id}"),
                    rgb(activity_ink(accent(), muted_on_rail())),
                    word.into_owned(),
                )
            } else {
                text(word).font(medium(10.5)).color(rgb(if model.connected {
                    activity_ink(tone, muted_on_rail())
                } else {
                    secondary
                }))
            };
            if overlay_close && hovered {
                w = w.opacity(0.);
            }
            trailing = trailing.child(w);
        }
        if quiet {
            let mut mark = muted_mark(id);
            if overlay_close && hovered {
                mark = mark.opacity(0.);
            }
            trailing = trailing.child(mark);
        }
        if overlay_close {
            row = row.child(trailing);
            if hovered && let Some(close) = close {
                row = row.child(close.pin(None, Some(4.), Some(2.), Some(4.)));
            }
        } else {
            row = row.child(trailing.children(close));
        }
    } else if let Some(close) = close {
        row = row.child(if compact { close } else { close.ml(-4.) });
    }
    if shown && let Some(progress) = tab_progress(&activity) {
        row = row.child(progress_bar(format!("tab-progress:{id}"), progress, 10.));
    }
    if targeted {
        row = row.child(target_ring(id, 8.));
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

/// The inline close (`×`) button on the right edge of a vertical tab row: always visible on the
/// active or targeted tab and mounted on hover for inactive tabs without shifting layout.
#[allow(clippy::too_many_arguments)]
fn tab_close_button(
    s: &Workspace,
    index: usize,
    session: &str,
    window: &str,
    label: &str,
    active: bool,
    always_visible: bool,
    size: f32,
) -> El {
    let host_id = s.hosts[index].id;
    let session_id = session.to_owned();
    let window_id = window.to_owned();
    let close_label = format!("Close {label}");
    let help = if active {
        s.shortcut_help(&close_label, "client.tab.close")
    } else {
        close_label.clone()
    };
    let inner = (size - 2.).max(14.);
    let icon_size = if size < 24. { 12. } else { 15. };
    row()
        .key(format!("sidebar-tab-close:{index}:{session}:{window}"))
        .role("button")
        .label(close_label)
        .help(help)
        .size(size, size)
        .center()
        .radius(6.)
        .continuous_corners()
        .cursor(Cursor::Pointer)
        .hover_group()
        .press_scale(0.96)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            let Some(host) = s.host_index(host_id) else {
                return;
            };
            if !s.hosts[host].model.connected {
                return;
            }
            // First-contact touch on an unrevealed close area selects the tab instead of closing it.
            if !always_visible && tx.touch_tap() {
                s.leave_for_server(tx);
                s.select_window(host, session_id.clone(), window_id.clone(), tx);
                tx.blur();
                return;
            }
            if let Some(target) = s.tab_target(host, &session_id, &window_id) {
                s.perform(Intent::Window(target, TabAction::Close), tx);
            }
            if s.panel.is_none() {
                tx.blur();
            }
        })
        .child(
            el().size(inner, inner)
                .radius(6.)
                .continuous_corners()
                .center()
                .group_fill(rgb(danger()).alpha(0.22))
                .child(glyph(&CLOSE, icon_size, rgb(muted_on_rail())).group_color(rgb(ink()))),
        )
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
        .h(ROW)
        .px(10.)
        .gap(10.)
        .center_y()
        .radius(8.)
        .continuous_corners()
        .fill(tint(0.04))
        .hover(tint(0.08))
        .press(tint(0.12))
        .cursor(Cursor::Pointer)
        .preserve_focus_on_press(true)
        .tab_index(-1)
        .on_press(move |s: &mut Workspace, tx: &mut Tx| {
            s.perform(Intent::CreateOn(index, None), tx);
            tx.blur();
        })
        .child(glyph(&PLUS, 14., rgb(palette().accent_on_list)))
        .child(
            text("New session")
                .font(medium(12.5))
                .color(rgb(palette().accent_on_list))
                .truncate(),
        )
}

/// The Find a session chip. Its shortcut shows only while it fits, so the words stay whole
/// in a narrow sidebar: the keycaps are the first thing to go.
fn session_search(s: &Workspace, width: f32) -> El {
    let label = if s.by_state() {
        "Find a terminal"
    } else {
        "Find a session"
    };
    let chords = s.shortcut_chords("session.switch", &serde_json::Value::Null);
    // The chip's padding and gaps, the glyph, and the words.
    let prose = 20. + 14. + 8. + rune::text::measure(label, &[], ui(12.5), None).0;
    let fit = !chords.is_empty() && prose + 8. + keycaps::width(&chords) <= width;
    let mut find = chip(
        row()
            .key("session-search")
            .role("button")
            .label(label)
            .h(32.)
            .px(10.)
            .gap(8.)
            .center_y()
            .hover(tint(0.08))
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .tab_index(-1)
            .on_press(|s: &mut Workspace, tx: &mut Tx| {
                s.switch_or_find();
                if let Some(panel) = s.panel.as_mut()
                    && matches!(panel.kind, super::panel::PanelKind::Picker(true))
                {
                    panel.anchor_to = Some("session-search".into());
                }
                tx.blur();
            })
            .child(glyph(&SEARCH, 14., rgb(muted_on_rail())))
            .child(
                text(label)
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

fn activity_eye(s: &Workspace) -> El {
    let active = s.activity_sidebar();
    let action = if active {
        "Show All Tabs"
    } else {
        "Show Activity"
    };
    let help = s.shortcut_help(action, super::actions::SIDEBAR_ACTIVITY_TOGGLE);
    let eye = chrome_button_in(
        "sidebar-activity-eye",
        &EYE,
        action,
        &help,
        28.,
        rgb(muted_on_rail()),
        |s, tx| s.toggle_sidebar_activity(tx),
    );
    if active {
        eye.fill(tint(0.13)).hover(tint(0.18))
    } else {
        eye
    }
}

/// The sidebar header's filter button. Quiet on the rail while at default and in
/// `ACCENT` while it narrows or regroups the list.
fn host_filter_button(s: &Workspace) -> El {
    let active = s.sidebar_filter_active();
    let label = if s.by_state() {
        let title = s.sidebar_filter_title();
        match &s.settings.sidebar_host_filter {
            HostFilter::All => title.to_owned(),
            HostFilter::Online => format!("{title} · Online Hosts"),
            HostFilter::Selected(set) => format!("{title} · {} selected", set.len()),
        }
    } else {
        host_filter_label(s)
    };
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

/// One host's session rows, and with Sidebar tab position each session's tabs under it.
fn host_sessions(s: &Workspace, index: usize, prefixed: bool, mut group: El) -> El {
    let host = &s.hosts[index];
    for (i, session) in host.model.sessions.iter().enumerate() {
        let id = &session.session_id;
        let mut heading = session_row(s, index, id, &sanitize_text(&session.label, 160), prefixed);
        if i > 0 && s.settings.vertical_tabs {
            heading = heading.mt(6.);
        }
        group = group.child(heading);
        // A collapsed session keeps only the tab on screen in sight.
        let collapsed = s.settings.vertical_tabs && s.session_collapsed(index, id);
        let listed = |tab: &rexrs::api::session::Window| {
            tab.window_id.as_deref().is_some_and(|window| {
                !collapsed
                    || (index == s.active
                        && !s.slots.in_workspace()
                        && host.model.selected.as_deref() == Some(id.as_str())
                        && host.model.is_active_window(id, window))
            })
        };
        if s.settings.vertical_tabs
            && let Some(view) = host.model.views.get(id)
            && view.windows.iter().any(listed)
        {
            // One continuous guide, outside the measured tab hit areas.
            let mut tabs = col().gap(2.).child(
                el().key(format!("sidebar-guide:{index}:{id}"))
                    .pin(Some(11.5), Some(0.), None, Some(0.))
                    .w(1.)
                    .fill(border_subtle())
                    .inert(),
            );
            let digits = number_digits(view.windows.len());
            for (position, tab) in view.windows.iter().enumerate() {
                if listed(tab) {
                    let number = s
                        .settings
                        .interface
                        .tab_numbers
                        .then_some((position + 1, digits));
                    tabs = tabs.child(window_row(s, index, id, tab, number));
                }
            }
            group = group.child(tabs);
        }
    }
    group
}

fn sessions(s: &Workspace, mut list: El) -> (El, usize) {
    if s.flat_session_list() {
        return flat_sessions(s, list);
    }
    let mut hidden = 0;
    for (index, host) in s.hosts.iter().enumerate() {
        if !s.host_visible_in_sidebar(index) {
            hidden += 1;
            continue;
        }
        let config = &s.settings.hosts[index];
        let mut group = col()
            .key(format!("group:{index}"))
            .gap(2.)
            .child(host_header(s, index, None));
        if !config.collapsed {
            group = host_sessions(s, index, false, group);
            if host.model.sessions.is_empty() {
                if host.model.connected {
                    group = group.child(new_session(s, index));
                } else if !(index == s.active && s.first_run()) {
                    group = group.child(note(
                        if host.model.awaits_retry() {
                            "Automatic retries paused"
                        } else {
                            "Waiting for connection…"
                        },
                        muted_on_rail(),
                    ));
                }
            }
        }
        // A margin, so what is measured for a drag ends at the group's last row.
        list = list.child(drag::host(s, index, group).mb(GROUP_GAP));
    }
    (list, hidden)
}

/// Every connected host's sessions in one list, in host order, without host headers.
/// Offline hosts are left out (the switcher and the identity menu still list them); with two
/// or more connected, each row names its host. Hosts the filter hides stay hidden.
fn flat_sessions(s: &Workspace, list: El) -> (El, usize) {
    let hidden = (0..s.hosts.len())
        .filter(|&i| !s.host_visible_in_sidebar(i))
        .count();
    let connected: Vec<usize> = (0..s.hosts.len())
        .filter(|&i| s.hosts[i].model.connected && s.host_visible_in_sidebar(i))
        .collect();
    let prefixed = connected.len() >= 2;
    let mut group = col().key("group:flat").gap(2.);
    for &index in &connected {
        group = host_sessions(s, index, prefixed, group);
    }
    if connected
        .iter()
        .all(|&i| s.hosts[i].model.sessions.is_empty())
    {
        // Nothing to list: offer a session on the active host, or wait for one to connect.
        let target = if connected.contains(&s.active) {
            Some(s.active)
        } else {
            connected.first().copied()
        };
        group = match target {
            Some(index) => group.child(new_session(s, index)),
            None if !s.first_run() => group.child(note("Waiting for connection…", muted_on_rail())),
            None => group,
        };
    }
    (list.child(group.pb(GROUP_GAP)), hidden)
}

pub fn sidebar(s: &Workspace, cx: &mut Cx<Workspace>) -> El {
    let mut list = col().key("sidebar-content").px(8.);
    if s.multi_server_enabled() {
        list = list.child(workspaces_group(s));
    }
    let by_state = s.by_state();
    let activity = s.activity_sidebar();
    let [inner, viewport] = cx.layout_size("sidebar-list").unwrap_or_default();
    let (mut list, hidden, total) = if activity {
        super::activity_sidebar::list(s, list, cx.layout("sidebar-list").unwrap_or_default())
    } else if by_state {
        super::terminal_list::list(s, list)
    } else {
        let (list, hidden) = sessions(s, list);
        let total = s.hosts.iter().map(|h| h.model.sessions.len()).sum();
        (list, hidden, total)
    };
    if hidden > 0 {
        list = list.child(hidden_hosts_note(s, hidden).mb(GROUP_GAP));
    }
    let width = width(s);
    // Measure without the overflow hint so it can disappear when the list shrinks.
    let overflow = cx
        .layout_size("sidebar-content")
        .zip(cx.layout_size("sidebar-area"))
        .is_some_and(|([_, content], [_, available])| available > 0. && content > available + 1.);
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
        scroller = scroller.on_scroll_offset(fx.watch(inner, viewport, move |offset, max| {
            if activity {
                return if offset < max - 1. {
                    "More activity below".into()
                } else {
                    "Earlier activity above".into()
                };
            }
            match (by_state, offset < max - 1.) {
                (true, true) => "More terminals below".into(),
                (true, false) => "Earlier terminals above".into(),
                (false, true) => "More sessions and hosts below".into(),
                (false, false) => "Earlier sessions and hosts above".into(),
            }
        }));
    }
    let mut area = col().key("sidebar-area").grow(1.).min_h(0.).child(scroller);
    if overflow {
        area = area
            .child(fx.thumb_el().key("sidebar-thumb").inert())
            .child(fx.hint_with_ink(muted_on_rail()).mt(8.));
    }
    // One host in the session sidebar keeps the quiet single-host default: no filter button,
    // no filter. By state and multi-host sidebars share the header with the filter button.
    let find = if s.has_sidebar_filters() {
        let room = (width - 16.).max(0.);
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
        session_search(s, (width - 16.).max(0.)).mx(8.)
    };
    let p = palette();
    let translucent = s.background_opacity() < 1.0;
    let mut panel = col()
        .w_full()
        .grow(1.)
        .min_h(0.)
        .pt(8.)
        .gap(8.)
        .child(
            row()
                .key("sidebar-heading")
                .h(30.)
                .pl(14.)
                .pr(8.)
                .center_y()
                .child(
                    text(if activity {
                        "Activity"
                    } else if by_state {
                        "All Tabs"
                    } else {
                        "Sessions"
                    })
                    .font(strong(13.))
                    .color(rgb(ink()))
                    .grow(1.),
                )
                .children(by_state.then(|| activity_eye(s)))
                .child(chrome_button(
                    "new-session",
                    &PLUS,
                    "New session… · choose a host",
                    28.,
                    |s, tx| s.perform(Intent::ChooseHost(String::new()), tx),
                )),
        )
        .child(find);
    if by_state
        && !s.first_run()
        && let coverage = s.activity_coverage()
        && !coverage.is_empty()
    {
        panel = panel.child(
            text(coverage)
                .key("terminal-coverage")
                .mx(18.)
                .font(ui(11.))
                .color(rgb(muted_on_rail()))
                .wrap(),
        );
    }
    panel = panel.child(area).child(
        row()
            .key("sidebar-footer")
            .h(38.)
            .child(
                el().pin(Some(0.), Some(0.), Some(0.), None)
                    .h(1.)
                    .fill(border_subtle())
                    .inert(),
            )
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
                    .tab_index(-1)
                    .on_press(|s: &mut Workspace, tx: &mut Tx| s.perform(Intent::AddHost, tx))
                    .child(glyph(&PLUS, 14., rgb(muted_on_rail())))
                    .child(text("Add host").font(ui(12.)).color(rgb(muted_on_rail()))),
            )
            .child(
                text(count_words(
                    total,
                    if activity {
                        "pane"
                    } else if by_state {
                        "terminal"
                    } else {
                        "session"
                    },
                ))
                .key("sidebar-session-count")
                .font(ui(11.))
                .color(rgb(muted_on_rail()))
                .pr(6.),
            ),
    );
    let mut rail = col()
        .key("sidebar")
        .w(width)
        .h_full()
        .motion(STILL)
        .transition(Transition::move_edge(Edge::Leading).springs(chrome_pair()));
    if !translucent {
        rail = rail.fill(rgb(p.surface_rail));
    } else if p.surface_rail != p.ground {
        // Replace the translucent window ground with the sidebar's colour while keeping
        // the window's alpha intact (no double-blending).
        rail = rail.child(
            el().pin(Some(0.), Some(0.), Some(0.), Some(0.))
                .fill(rgb(p.surface_rail))
                .blend_mode(rune::BlendMode::SrcAtop)
                .inert(),
        );
    }
    rail.child(panel).child(
        el().pin(None, Some(0.), Some(0.), Some(0.))
            .w(1.)
            .fill(border_subtle())
            .inert(),
    )
}

/// The sidebar's resize edge, in the gutter beside it.
pub fn sidebar_edge(s: &Workspace) -> El {
    divider_handle(
        el().key("sidebar-edge")
            .w(10.)
            .mx(-5.)
            .h_full()
            .motion(STILL)
            .transition(Transition::offset(-width(s), 0.).springs(chrome_pair())),
        true,
        s.sidebar_drag_start.is_some(),
        false,
    )
    .on_drag(|s: &mut Workspace, d, tx| {
        // Drag from the visible edge. Returning to a constrained edge
        // restores the full preference, even after a narrower preview.
        let saved = *s.sidebar_drag_start.get_or_insert(s.sidebar.width());
        let limit = max_width(s);
        let next = saved.min(limit) + d.dx / s.ui_scale();
        s.sidebar.drag_to(next.min(limit));
        // At minimum width even a leftward drag can leave the edge still.
        // Keep drag_to's collapse behavior, but don't save an invisible resize.
        if saved > limit && (next >= limit || s.sidebar.width() >= limit) {
            s.sidebar.set_width(saved);
        }
        s.layout_sidebar();
        tx.instant();
        if d.phase == rune::Phase::Up {
            s.sidebar_drag_start = None;
            s.save_state();
        }
    })
    .on_double_press(|s: &mut Workspace| {
        s.sidebar.reset_width();
        s.layout_sidebar();
        s.save_state();
    })
}

fn count_words(total: usize, noun: &str) -> String {
    format!("{total} {noun}{}", if total == 1 { "" } else { "s" })
}
