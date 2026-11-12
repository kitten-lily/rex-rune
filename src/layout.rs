//! Translate authoritative Rex split trees to normalized native pane geometry.
use rexrs::api::{
    session::{Layer, ViewLayoutNode, Window},
    terminal::SetTheme,
};
use serde_json::{Value, json};

/// One new terminal block for a layout, starting `shell` when one is set (else the server
/// user's login shell), with this client's declared `theme` when it has one. Rex counts a
/// layout's theme as its creator's declaration.
pub fn shell_layout(shell: Option<&str>, theme: Option<&SetTheme>) -> Value {
    let mut block = json!({"flavor": "com.superlogical.terminal.shell"});
    if let Some(shell) = shell.map(str::trim).filter(|s| !s.is_empty()) {
        block["options"]["shell"] = json!(shell);
    }
    if let Some(theme) = theme {
        block["options"]["theme"] = json!(theme);
    }
    json!({"block": block})
}

/// Set the server-side starting directory of a new terminal, without changing shell or theme.
/// A layout that is not a single block is left alone.
pub fn with_cwd(layout: &mut Value, cwd: &str) {
    if let Some(block) = layout.get_mut("block").filter(|b| b.is_object()) {
        block["options"]["cwd"] = json!(cwd);
    }
}

/// [`shell_layout`] whose terminal runs `command` (a program and its arguments, as given)
/// instead of an interactive shell when it is not empty, and starts in `cwd` when one is set.
/// `hold` keeps the terminal open after the command exits; a shell stays open anyway.
pub fn terminal_layout(
    shell: Option<&str>,
    theme: Option<&SetTheme>,
    command: &[String],
    cwd: Option<&str>,
    hold: bool,
) -> Value {
    let mut layout = shell_layout(shell, theme);
    if !command.is_empty() {
        layout["block"]["options"]["command"] = json!(command);
        if hold {
            layout["block"]["options"]["exit"] = json!({"on_completion": false});
        }
    }
    if let Some(cwd) = cwd {
        with_cwd(&mut layout, cwd);
    }
    layout
}

#[cfg(test)]
#[test]
fn terminal_layout_adds_only_what_it_is_given() {
    let theme = SetTheme::new().background("#001528");
    assert_eq!(
        terminal_layout(Some("zsh"), Some(&theme), &[], None, false),
        shell_layout(Some("zsh"), Some(&theme))
    );
    assert_eq!(
        terminal_layout(None, None, &[], None, true),
        shell_layout(None, None),
        "an interactive shell stays open without being held"
    );
    let command = ["nano", "a b", "-x", "--", "--y"].map(String::from);
    assert_eq!(
        terminal_layout(
            Some("fish"),
            Some(&theme),
            &command,
            Some("/srv/app"),
            false
        ),
        json!({"block":{"flavor":"com.superlogical.terminal.shell","options":{
            "shell":"fish","theme":{"background":"#001528"},
            "command":["nano","a b","-x","--","--y"],"cwd":"/srv/app"}}})
    );
    assert_eq!(
        terminal_layout(None, None, &command[..1], None, true),
        json!({"block":{"flavor":"com.superlogical.terminal.shell","options":{
            "command":["nano"],"exit":{"on_completion":false}}}})
    );
    assert_eq!(
        terminal_layout(None, None, &[], Some("/srv/app"), false),
        json!({"block":{"flavor":"com.superlogical.terminal.shell","options":{"cwd":"/srv/app"}}})
    );
}

#[cfg(test)]
#[test]
fn with_cwd_keeps_the_shell_and_theme_and_leaves_splits_alone() {
    let theme = SetTheme::new().background("#001528");
    let mut layout = shell_layout(Some("zsh"), Some(&theme));
    with_cwd(&mut layout, "/srv/app");
    assert_eq!(
        layout["block"]["options"],
        json!({"shell":"zsh","theme":{"background":"#001528"},"cwd":"/srv/app"})
    );
    let mut bare = shell_layout(None, None);
    with_cwd(&mut bare, "/srv/app");
    assert_eq!(bare["block"]["options"], json!({"cwd":"/srv/app"}));
    let mut split = json!({"split":{}});
    with_cwd(&mut split, "/srv/app");
    assert_eq!(split, json!({"split":{}}));

    let mut exact = shell_layout(Some("zsh"), None);
    with_cwd(&mut exact, "/srv/source project ");
    assert_eq!(
        exact["block"]["options"],
        json!({"shell":"zsh","cwd":"/srv/source project "})
    );
}

#[cfg(test)]
#[test]
fn shell_layout_sets_the_shell_and_theme_only_when_given() {
    assert_eq!(
        shell_layout(None, None),
        json!({"block":{"flavor":"com.superlogical.terminal.shell"}})
    );
    assert_eq!(shell_layout(Some("  "), None), shell_layout(None, None));
    assert_eq!(
        shell_layout(Some("zsh"), None)["block"]["options"],
        json!({"shell":"zsh"})
    );
    let theme = SetTheme::new().background("#001528");
    assert_eq!(
        shell_layout(Some("zsh"), Some(&theme))["block"]["options"],
        json!({"shell":"zsh","theme":{"background":"#001528"}})
    );
    assert_eq!(
        shell_layout(None, Some(&SetTheme::new()))["block"]["options"],
        json!({"theme":{}}),
        "Rex's own colours"
    );
}

#[derive(Clone, Debug)]
pub struct Placement {
    pub block: String,
    pub rect: [f64; 4],
    pub layer_index: usize,
    /// The sides (left, top, right, bottom) where it meets another card rather than the edge
    /// of its window or strip.
    pub inner: [bool; 4],
}
#[derive(Clone, Debug)]
pub struct Divider {
    pub before: String,
    pub after: String,
    pub horizontal: bool,
    pub rect: [f64; 4],
    pub ratio: f64,
    pub layer_index: usize,
}
impl Divider {
    pub fn key(&self) -> String {
        format!("{}:{}", self.before, self.after)
    }
}
/// The block zoomed over the entire window (in front of every layer).
///
/// Covers both legacy API 0-20 zoom (`tiled_zoomed_block_id` is absent) and API 21 floating
/// layer zoom (`zoomed_block_id` differs from `tiled_zoomed_block_id`). Returns `None` if the
/// named block does not exist in a non-minimized layer.
pub fn full_window_zoom(window: &Window) -> Option<&str> {
    full_window_zoom_layer(window).map(|(block, _)| block)
}

/// [`full_window_zoom`]'s block and the index of the non-minimized layer that holds it.
fn full_window_zoom_layer(window: &Window) -> Option<(&str, usize)> {
    if window.zoomed_block_id == window.tiled_zoomed_block_id {
        return None;
    }
    let block = window.zoomed_block_id.as_deref()?;
    let layer_index = window.layers.iter().position(|layer| {
        layer.state.as_deref() != Some("minimized") && layer_contains(layer, block)
    })?;
    Some((block, layer_index))
}

fn node_contains(node: &ViewLayoutNode, block: &str) -> bool {
    if node.block_id.as_deref() == Some(block) {
        return true;
    }
    node.split.as_ref().is_some_and(|split| {
        split
            .before
            .as_deref()
            .is_some_and(|b| node_contains(b, block))
            || split
                .after
                .as_deref()
                .is_some_and(|a| node_contains(a, block))
    })
}

fn layer_contains(layer: &Layer, block: &str) -> bool {
    layer
        .blocks
        .iter()
        .any(|b| b.block_id.as_deref() == Some(block))
        || layer
            .layout
            .as_ref()
            .is_some_and(|node| node_contains(node, block))
}

/// The block zoomed on the tiled layer behind all non-minimized floating layers (API 21).
/// Returns `None` while a full-window zoom covers everything, or if the named block does not
/// exist in a non-minimized tiled layer.
pub fn tiled_zoom(window: &Window) -> Option<&str> {
    if full_window_zoom(window).is_some() {
        return None;
    }
    let block = window.tiled_zoomed_block_id.as_deref()?;
    window
        .layers
        .iter()
        .any(|layer| {
            layer.kind == "tiled"
                && layer.state.as_deref() != Some("minimized")
                && layer_contains(layer, block)
        })
        .then_some(block)
}

/// Whether `block` is zoomed (either full-window or on the tiled layer).
pub fn is_zoomed(window: &Window, block: &str) -> bool {
    full_window_zoom(window) == Some(block) || tiled_zoom(window) == Some(block)
}

/// Whether any block in `window` is zoomed (full-window or tiled).
pub fn any_zoomed(window: &Window) -> bool {
    full_window_zoom(window).is_some() || tiled_zoom(window).is_some()
}

/// Whether `block` in `layer` is visible under `window`'s current zoom and layer state.
pub fn block_visible(window: &Window, layer: &Layer, block: &str) -> bool {
    if let Some(zoom) = full_window_zoom(window) {
        return zoom == block;
    }
    if layer.state.as_deref() == Some("minimized") {
        return false;
    }
    if let Some(zoom) = tiled_zoom(window)
        && layer.kind == "tiled"
    {
        return zoom == block;
    }
    true
}

type Layout = (Vec<Placement>, Vec<Divider>);
const EPSILON: f64 = 1e-6;

pub fn placements(window: &Window, drag: Option<(&str, f64)>) -> Layout {
    arranged(window, drag, None)
}

/// [`placements`], with the tiled layer drawn as `strip`'s columns seen from an offset.
fn arranged(
    window: &Window,
    drag: Option<(&str, f64)>,
    strip: Option<(&Strip<'_>, f64)>,
) -> Layout {
    if let Some((block, layer_index)) = full_window_zoom_layer(window) {
        return (
            vec![Placement {
                block: block.to_owned(),
                rect: [0., 0., 1., 1.],
                layer_index,
                inner: [false; 4],
            }],
            vec![],
        );
    }
    let tiled_zoomed = tiled_zoom(window);
    let mut layout = (Vec::new(), Vec::new());
    for (layer_index, layer) in window.layers.iter().enumerate() {
        // Its blocks keep running, but a minimized layer isn't drawn. Unknown states draw.
        if layer.state.as_deref() == Some("minimized") {
            continue;
        }
        if layer.kind == "tiled"
            && let Some(block) = tiled_zoomed
        {
            layout.0.push(Placement {
                block: block.to_owned(),
                rect: [0., 0., 1., 1.],
                layer_index,
                inner: [false; 4],
            });
            continue;
        }
        if let Some((strip, offset)) = strip
            && strip.layer_index == layer_index
        {
            let span = [-offset, strip.extent - offset];
            let [top, height] = strip.rows;
            for c in &strip.columns {
                let rect = [c.left - offset, top, c.width, height];
                place(c.node, rect, span, layer_index, drag, &mut layout);
            }
            continue;
        }
        if let Some(node) = &layer.layout {
            place(
                node,
                bounds(layer),
                [0., 1.],
                layer_index,
                drag,
                &mut layout,
            );
        }
    }
    layout
}

/// Scrolling-column widths, in window widths.
pub const DEFAULT_COLUMN_WIDTH: f64 = 0.5;
pub const MIN_COLUMN_WIDTH: f64 = 0.1;
pub const MAX_COLUMN_WIDTH: f64 = 1.0;
pub const COLUMN_WIDTH_PRESETS: [f64; 3] = [1. / 3., 0.5, 2. / 3.];

/// A scrolling layout: the tiled layer's top-level side-by-side parts are columns of a strip
/// that scrolls sideways. This client sizes the columns, ignoring the server's ratios between
/// them; inside a column the server's splits stand. Positions along the strip are in window
/// widths.
pub struct Strip<'a> {
    window: &'a Window,
    /// The tiled layer the columns are in.
    layer_index: usize,
    columns: Vec<Column<'a>>,
    /// The tiled layer's top and height.
    rows: [f64; 2],
    /// The strip's whole width.
    pub extent: f64,
}
struct Column<'a> {
    id: &'a str,
    node: &'a ViewLayoutNode,
    left: f64,
    width: f64,
}

/// A draggable boundary between two scrolling columns, in the visible window's units.
pub struct ColumnEdge<'a> {
    pub before: &'a str,
    pub after: &'a str,
    pub x: f64,
}
impl<'a> Strip<'a> {
    /// `window`'s strip with every column `width` wide; a lone column fills the window.
    pub fn new(window: &'a Window, width: f64) -> Self {
        Self::with_widths(window, |_| width)
    }

    /// `window`'s strip with client-local widths returned by `width_for`.
    pub fn with_widths(window: &'a Window, mut width_for: impl FnMut(&str) -> f64) -> Self {
        let layer_index = window.layers.iter().position(|l| l.kind == "tiled");
        let tiled = layer_index.map(|index| &window.layers[index]);
        let mut nodes = Vec::new();
        if let Some(node) = tiled.and_then(|l| l.layout.as_ref()) {
            columns(node, &mut nodes);
        }
        let lone = nodes.len() == 1;
        let mut extent = 0.;
        let columns = nodes
            .into_iter()
            .filter_map(|node| {
                let id = column_id(node)?;
                let left = extent;
                let width = if lone {
                    1.
                } else {
                    width_for(id).clamp(MIN_COLUMN_WIDTH, MAX_COLUMN_WIDTH)
                };
                extent += width;
                Some(Column {
                    id,
                    node,
                    left,
                    width,
                })
            })
            .collect();
        let rows = tiled.map_or([0., 1.], |l| {
            let [_, y, _, h] = bounds(l);
            [y, h]
        });
        Self {
            window,
            layer_index: layer_index.unwrap_or_default(),
            columns,
            rows,
            extent,
        }
    }

    /// The offset nearest `offset` that keeps the window on the strip.
    pub fn clamp(&self, offset: f64) -> f64 {
        offset.clamp(0., (self.extent - 1.).max(0.))
    }

    pub fn column_ids(&self) -> impl Iterator<Item = &'a str> + '_ {
        self.columns.iter().map(|column| column.id)
    }

    /// Align the viewport's left edge with the nearest column edge, including the strip end.
    pub fn snap(&self, offset: f64) -> f64 {
        let offset = self.clamp(offset);
        self.columns
            .iter()
            .map(|column| self.clamp(column.left))
            .chain(std::iter::once(self.clamp(self.extent)))
            .min_by(|a, b| (a - offset).abs().total_cmp(&(b - offset).abs()))
            .unwrap_or(offset)
    }
    /// The ID and span of the column containing `block`, in strip units.
    pub fn column(&self, block: &str) -> Option<(&'a str, [f64; 2])> {
        self.columns
            .iter()
            .find(|c| contains(c.node, block))
            .map(|c| (c.id, [c.left, c.width]))
    }

    pub fn column_span(&self, block: &str) -> Option<[f64; 2]> {
        self.column(block).map(|(_, span)| span)
    }
    pub fn column_width(&self, column: &str) -> Option<f64> {
        self.columns
            .iter()
            .find(|c| c.id == column)
            .map(|c| c.width)
    }

    /// The block or split the server accepts as the anchor for a new column beside `block`.
    pub fn column_anchor(&self, block: &str) -> Option<&'a str> {
        self.columns
            .iter()
            .find(|c| contains(c.node, block))
            .map(|c| c.id)
    }

    /// The single block in an adjacent single-pane column.
    pub fn swap_target(&self, block: &str, direction: i8) -> Option<&'a str> {
        let index = self.columns.iter().position(|c| contains(c.node, block))?;
        let current = self.columns.get(index)?.node.block_id.as_deref()?;
        (current == block).then_some(())?;
        self.columns
            .get(neighbor(index, self.columns.len(), direction)?)?
            .node
            .block_id
            .as_deref()
    }

    /// A block in the adjacent column that `block` can be consumed beside.
    pub fn consume_anchor(&self, block: &str, direction: i8) -> Option<&'a str> {
        let index = self.columns.iter().position(|c| contains(c.node, block))?;
        first(
            self.columns
                .get(neighbor(index, self.columns.len(), direction)?)?
                .node,
        )
    }

    /// The other block in a two-pane column. Removing either pane collapses that column to the
    /// anchor, so moving the pane horizontally beside it creates a top-level column.
    pub fn expel_anchor(&self, block: &str) -> Option<&'a str> {
        let column = self.columns.iter().find(|c| contains(c.node, block))?;
        (block_count(column.node) == 2)
            .then(|| another(column.node, block))
            .flatten()
    }

    /// Center `block`'s column in the window, clamped at the strip's ends.
    pub fn center(&self, block: &str) -> Option<f64> {
        let [left, width] = self.column_span(block)?;
        Some(self.clamp(left + width / 2. - 0.5))
    }

    /// Visible boundaries between adjacent columns.
    pub fn column_edges(&self, offset: f64) -> Vec<ColumnEdge<'a>> {
        let offset = self.clamp(offset);
        self.columns
            .windows(2)
            .filter_map(|pair| {
                let x = pair[0].left + pair[0].width - offset;
                (-EPSILON..=1. + EPSILON)
                    .contains(&x)
                    .then_some(ColumnEdge {
                        before: pair[0].id,
                        after: pair[1].id,
                        x,
                    })
            })
            .collect()
    }

    /// The offset nearest `offset` that shows all of `block`'s column.
    pub fn reveal(&self, offset: f64, block: &str) -> f64 {
        let Some(column) = self.columns.iter().find(|c| contains(c.node, block)) else {
            return self.clamp(offset);
        };
        let right = column.left + column.width;
        let offset = if right > offset + 1. {
            right - 1.
        } else {
            offset
        };
        self.clamp(offset.min(column.left))
    }

    /// The strip seen from `offset`, in window units: columns shifted along it, floating layers
    /// where the server puts them, and a zoomed pane filling what it is zoomed over.
    pub fn placements(&self, offset: f64, drag: Option<(&str, f64)>) -> Layout {
        arranged(self.window, drag, Some((self, self.clamp(offset))))
    }
}

/// The top-level side-by-side parts of `node`, left to right.
fn columns<'a>(node: &'a ViewLayoutNode, out: &mut Vec<&'a ViewLayoutNode>) {
    if let Some(split) = &node.split
        && split.direction != rexrs::api::Direction::Vertical
        && let (Some(before), Some(after)) = (&split.before, &split.after)
    {
        columns(before, out);
        columns(after, out);
    } else if first(node).is_some() {
        out.push(node);
    }
}
fn column_id(node: &ViewLayoutNode) -> Option<&str> {
    node.split
        .as_ref()
        .and_then(|split| split.split_id.as_deref())
        .or_else(|| first(node))
}
fn contains(node: &ViewLayoutNode, block: &str) -> bool {
    node.block_id.as_deref() == Some(block)
        || node.split.as_ref().is_some_and(|s| {
            [&s.before, &s.after]
                .into_iter()
                .flatten()
                .any(|n| contains(n, block))
        })
}
fn neighbor(index: usize, len: usize, direction: i8) -> Option<usize> {
    match direction.cmp(&0) {
        std::cmp::Ordering::Less => index.checked_sub(1),
        std::cmp::Ordering::Greater => (index + 1 < len).then_some(index + 1),
        std::cmp::Ordering::Equal => None,
    }
}
fn block_count(node: &ViewLayoutNode) -> usize {
    usize::from(node.block_id.is_some())
        + node.split.as_ref().map_or(0, |split| {
            split.before.as_deref().map_or(0, block_count)
                + split.after.as_deref().map_or(0, block_count)
        })
}

fn another<'a>(node: &'a ViewLayoutNode, block: &str) -> Option<&'a str> {
    if let Some(candidate) = node.block_id.as_deref() {
        return (candidate != block).then_some(candidate);
    }
    let split = node.split.as_ref()?;
    [&split.before, &split.after]
        .into_iter()
        .flatten()
        .find_map(|node| another(node, block))
}
fn bounds(layer: &Layer) -> [f64; 4] {
    layer
        .bounds
        .as_slice()
        .try_into()
        .unwrap_or([0., 0., 1., 1.])
}

/// Lay `node` out in `rect`. Its cards meet the edge at the window's top and bottom and where
/// they reach `span`'s left and right.
fn place(
    node: &ViewLayoutNode,
    rect: [f64; 4],
    span: [f64; 2],
    layer_index: usize,
    drag: Option<(&str, f64)>,
    (panes, dividers): &mut Layout,
) {
    let start = panes.len();
    walk(node, rect, layer_index, drag, panes, dividers);
    for pane in &mut panes[start..] {
        let [x, y, w, h] = pane.rect;
        pane.inner = [
            x > span[0] + EPSILON,
            y > EPSILON,
            x + w < span[1] - EPSILON,
            y + h < 1. - EPSILON,
        ];
    }
}

fn first(node: &ViewLayoutNode) -> Option<&str> {
    node.block_id
        .as_deref()
        .or_else(|| first(node.split.as_ref()?.before.as_deref()?))
}
fn walk(
    node: &ViewLayoutNode,
    rect: [f64; 4],
    layer_index: usize,
    drag: Option<(&str, f64)>,
    panes: &mut Vec<Placement>,
    dividers: &mut Vec<Divider>,
) {
    if let Some(block) = &node.block_id {
        panes.push(Placement {
            block: block.clone(),
            rect,
            layer_index,
            inner: [false; 4],
        });
        return;
    }
    let Some(split) = &node.split else {
        return;
    };
    let (Some(before), Some(after)) = (&split.before, &split.after) else {
        return;
    };
    let horizontal = split.direction != rexrs::api::Direction::Vertical;
    let key = format!(
        "{}:{}",
        first(before).unwrap_or(""),
        first(after).unwrap_or("")
    );
    let ratio = drag
        .filter(|(id, _)| *id == key)
        .map_or(split.ratio, |(_, r)| r);
    if let (Some(before), Some(after)) = (first(before), first(after)) {
        dividers.push(Divider {
            before: before.into(),
            after: after.into(),
            horizontal,
            rect,
            ratio,
            layer_index,
        });
    }
    let [x, y, w, h] = rect;
    let (a, b) = if horizontal {
        (
            [x, y, w * ratio, h],
            [x + w * ratio, y, w * (1. - ratio), h],
        )
    } else {
        (
            [x, y, w, h * ratio],
            [x, y + h * ratio, w, h * (1. - ratio)],
        )
    };
    walk(before, a, layer_index, drag, panes, dividers);
    walk(after, b, layer_index, drag, panes, dividers);
}

/// Proposed resize requests that give each branch in a same-direction chain equal space.
/// A perpendicular subtree occupies one slot; it is balanced independently. Only the returned
/// ratios are sent to the server: the caller must not install the proposed layout locally.
pub fn balanced(window: &Window) -> Vec<Divider> {
    fn slots(node: &ViewLayoutNode, direction: rexrs::api::Direction) -> usize {
        if node.block_id.is_none()
            && let Some(split) = &node.split
            && split.direction == direction
            && let (Some(before), Some(after)) = (&split.before, &split.after)
        {
            slots(before, direction) + slots(after, direction)
        } else {
            1
        }
    }
    fn balance(node: &mut ViewLayoutNode) {
        if node.block_id.is_some() {
            return;
        }
        let Some(split) = &mut node.split else {
            return;
        };
        let (Some(before), Some(after)) = (&mut split.before, &mut split.after) else {
            return;
        };
        let a = slots(before, split.direction);
        let b = slots(after, split.direction);
        split.ratio = a as f64 / (a + b) as f64;
        balance(before);
        balance(after);
    }
    let mut proposal = window.clone();
    proposal.zoomed_block_id = None;
    proposal.tiled_zoomed_block_id = None;
    for layer in &mut proposal.layers {
        if let Some(node) = &mut layer.layout {
            balance(node);
        }
    }
    placements(&proposal, None).1
}

/// A side of a pane: where its neighbour is, or which way one of its borders moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Up,
    Down,
}

impl Side {
    /// In the order menus list them.
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Up, Side::Down];

    /// The `direction` argument of an action that names a side.
    pub fn arg(self) -> &'static str {
        match self {
            Side::Left => "left",
            Side::Right => "right",
            Side::Up => "up",
            Side::Down => "down",
        }
    }

    pub fn parse(arg: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|side| side.arg() == arg)
    }

    fn sideways(self) -> bool {
        matches!(self, Side::Left | Side::Right)
    }
}

/// How far a keyboard resize moves a border: this fraction of its split.
pub const RESIZE_STEP: f64 = 0.05;
/// The ratios a border can be given, as a divider drag has them.
pub const RATIO_RANGE: (f64, f64) = (0.1, 0.9);
/// Rects are fractions of the window; two edges this close are the same edge.
const SAME: f64 = 1e-6;

/// The panes and borders of the layer `block` is in, as the server laid them out. None while
/// a full-window zoom is active, while `block` is in a zoomed tiled layer, or while its layer
/// is minimized.
fn beside(window: &Window, block: &str) -> Option<(Vec<Placement>, Vec<Divider>)> {
    if full_window_zoom(window).is_some() {
        return None;
    }
    let tiled_zoomed = tiled_zoom(window).is_some();
    window
        .layers
        .iter()
        .enumerate()
        .find_map(|(layer_index, layer)| {
            if layer.state.as_deref() == Some("minimized") {
                return None;
            }
            if tiled_zoomed && layer.kind == "tiled" {
                return None;
            }
            let (mut panes, mut dividers) = (Vec::new(), Vec::new());
            // Only how panes lie against each other matters here, so the layer's own bounds do not.
            walk(
                layer.layout.as_ref()?,
                [0., 0., 1., 1.],
                layer_index,
                None,
                &mut panes,
                &mut dividers,
            );
            panes
                .iter()
                .any(|pane| pane.block == block)
                .then_some((panes, dividers))
        })
}

/// The pane that lies against `side` of `block` in the server's layout: of several, the one
/// that shares the most of that edge, and of equals the first in layout order.
pub fn neighbour(window: &Window, block: &str, side: Side) -> Option<String> {
    let (panes, _) = beside(window, block)?;
    let [x, y, w, h] = panes.iter().find(|pane| pane.block == block)?.rect;
    let mut best: Option<(f64, &Placement)> = None;
    for pane in panes.iter().filter(|pane| pane.block != block) {
        let [px, py, pw, ph] = pane.rect;
        let touches = match side {
            Side::Left => (px + pw - x).abs() < SAME,
            Side::Right => (px - (x + w)).abs() < SAME,
            Side::Up => (py + ph - y).abs() < SAME,
            Side::Down => (py - (y + h)).abs() < SAME,
        };
        let shared = if side.sideways() {
            (py + ph).min(y + h) - py.max(y)
        } else {
            (px + pw).min(x + w) - px.max(x)
        };
        if touches && shared > SAME && best.is_none_or(|(most, _)| shared > most + SAME) {
            best = Some((shared, pane));
        }
    }
    best.map(|(_, pane)| pane.block.clone())
}

/// The border of `block` a keyboard resize toward `side` moves, with the ratio that moves it
/// one step that way: the border on the pane's right (or under it), or the one on its left
/// (or above it) for a pane that has none there. None when the pane has no such border, or
/// the border is already as far that way as a ratio goes.
pub fn resized(window: &Window, block: &str, side: Side) -> Option<Divider> {
    resized_by(window, block, side, RESIZE_STEP)
}

/// Resize by a fraction of the containing split, from its last server-reported ratio.
pub fn resized_by(window: &Window, block: &str, side: Side, amount: f64) -> Option<Divider> {
    if !amount.is_finite() || amount <= 0. {
        return None;
    }
    let (panes, dividers) = beside(window, block)?;
    let [x, y, w, h] = panes.iter().find(|pane| pane.block == block)?.rect;
    let sideways = side.sideways();
    // A border of the pane: a split the right way round, as long as the pane or longer,
    // whose dividing line is on the pane's edge at `at`.
    let border = |at: f64| {
        dividers.iter().find(|divider| {
            let [dx, dy, dw, dh] = divider.rect;
            let (line, from, to, start, end) = if sideways {
                (dx + dw * divider.ratio, dy, dy + dh, y, y + h)
            } else {
                (dy + dh * divider.ratio, dx, dx + dw, x, x + w)
            };
            divider.horizontal == sideways
                && (line - at).abs() < SAME
                && from < start + SAME
                && to > end - SAME
        })
    };
    let (far, near) = if sideways { (x + w, x) } else { (y + h, y) };
    let mut divider = border(far).or_else(|| border(near))?.clone();
    let step = match side {
        Side::Left | Side::Up => -amount,
        Side::Right | Side::Down => amount,
    };
    // Whole steps, so a ratio does not gather rounding noise as it is stepped.
    let ratio = ((divider.ratio + step) * 1e4).round() / 1e4;
    let ratio = ratio.clamp(RATIO_RANGE.0, RATIO_RANGE.1);
    // A ratio the server holds outside that range (any client may set one between 0 and 1)
    // is left alone rather than pulled back in, which would move the border the other way.
    if (ratio - divider.ratio) * step.signum() < SAME {
        return None;
    }
    divider.ratio = ratio;
    Some(divider)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn nested_layout_and_drag_keep_server_order_and_area() {
        let window: Window = serde_json::from_value(json!({"layers":[{"kind":"tiled","bounds":[0,0,1,1],"layout":{"split":{"direction":"horizontal","ratio":0.6,"before":{"block_id":"a"},"after":{"split":{"direction":"vertical","ratio":0.4,"before":{"block_id":"b"},"after":{"block_id":"c"}}}}},"blocks":[]}]})).unwrap();
        let (panes, borders) = placements(&window, None);
        assert_eq!(
            panes.iter().map(|p| p.block.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        assert_eq!(panes[1].rect, [0.6, 0., 0.4, 0.4]);
        let key = borders[0].key();
        let (panes, _) = placements(&window, Some((&key, 0.7)));
        assert_eq!(panes[0].rect, [0., 0., 0.7, 1.]);
        assert!((panes.iter().map(|p| p.rect[2] * p.rect[3]).sum::<f64>() - 1.).abs() < 1e-9);
    }
    #[test]
    fn zoom_and_floating_layers_use_window_coordinates() {
        let mut window: Window = serde_json::from_value(json!({"layers":[{"kind":"floating","bounds":[0.2,0.1,0.5,0.6],"layout":{"block_id":"floating"}}]})).unwrap();
        assert_eq!(placements(&window, None).0[0].rect, [0.2, 0.1, 0.5, 0.6]);
        window.zoomed_block_id = Some("floating".into());
        assert_eq!(placements(&window, None).0[0].rect, [0., 0., 1., 1.]);
        assert!(placements(&window, None).1.is_empty());
    }
    #[test]
    fn a_strip_makes_top_level_side_by_side_parts_columns_and_keeps_splits_inside_them() {
        // The server's 0.7 and 0.3 between columns are ignored; the 0.4 inside one stands.
        let window: Window = serde_json::from_value(json!({"layers":[
            {"kind":"tiled","bounds":[0,0,1,1],"layout":{"split":{"direction":"horizontal","ratio":0.7,
                "before":{"split":{"direction":"horizontal","ratio":0.3,"before":{"block_id":"a"},
                    "after":{"split":{"direction":"vertical","ratio":0.4,"before":{"block_id":"b"},"after":{"block_id":"c"}}}}},
                "after":{"block_id":"d"}}}},
            {"kind":"floating","bounds":[0.2,0.1,0.5,0.6],"layout":{"block_id":"f"}}]})).unwrap();
        let strip = Strip::new(&window, 0.5);
        assert_eq!(strip.extent, 1.5);
        let (panes, dividers) = strip.placements(0.5, None);
        let at = |block: &str| panes.iter().find(|p| p.block == block).unwrap();
        assert_eq!(at("a").rect, [-0.5, 0., 0.5, 1.]);
        assert_eq!(at("a").inner, [false, false, true, false]);
        assert_eq!(at("b").rect, [0., 0., 0.5, 0.4]);
        assert_eq!(at("b").inner, [true, false, true, true]);
        assert_eq!(at("c").rect, [0., 0.4, 0.5, 0.6]);
        assert_eq!(at("d").rect, [0.5, 0., 0.5, 1.]);
        assert_eq!(
            at("d").inner,
            [true, false, false, false],
            "the strip ends here"
        );
        assert_eq!(
            at("f").rect,
            [0.2, 0.1, 0.5, 0.6],
            "floating layers don't scroll"
        );
        assert_eq!(dividers.len(), 1, "no dividers between columns");
        assert_eq!(
            (dividers[0].key(), dividers[0].rect),
            ("b:c".into(), [0., 0., 0.5, 1.])
        );
        // An offset past either end is held to the strip.
        assert_eq!(strip.placements(9., None).0[0].rect, [-0.5, 0., 0.5, 1.]);
        assert_eq!((strip.clamp(-1.), strip.clamp(9.)), (0., 0.5));
    }
    #[test]
    fn revealing_a_pane_scrolls_only_as_far_as_its_column_needs() {
        let window: Window = serde_json::from_value(json!({"layers":[{"kind":"tiled","layout":{"split":{"direction":"horizontal","ratio":0.5,
            "before":{"split":{"direction":"horizontal","ratio":0.5,"before":{"block_id":"a"},"after":{"block_id":"b"}}},
            "after":{"split":{"direction":"vertical","ratio":0.5,"before":{"block_id":"c"},"after":{"block_id":"d"}}}}}}]})).unwrap();
        let strip = Strip::new(&window, 0.5);
        assert_eq!(strip.swap_target("a", 1), Some("b"));
        assert_eq!(strip.swap_target("b", -1), Some("a"));
        assert_eq!(
            strip.swap_target("b", 1),
            None,
            "the next column has two panes"
        );
        assert_eq!(strip.consume_anchor("b", 1), Some("c"));
        assert_eq!(strip.consume_anchor("c", -1), Some("b"));
        assert_eq!(strip.expel_anchor("c"), Some("d"));
        assert_eq!(strip.expel_anchor("a"), None);
        let three: Window = serde_json::from_value(json!({"layers":[{"kind":"tiled","layout":
            {"split":{"direction":"vertical","ratio":0.5,
                "before":{"block_id":"x"},
                "after":{"split":{"direction":"vertical","ratio":0.5,
                    "before":{"block_id":"y"},"after":{"block_id":"z"}}}}}}]}))
        .unwrap();
        assert_eq!(
            Strip::new(&three, 0.5).expel_anchor("x"),
            None,
            "a pane is only expellable when removing it collapses the column"
        );
        assert_eq!(strip.column_span("d"), Some([1., 0.5]));
        assert_eq!(strip.reveal(0., "d"), 0.5, "the right edge comes into view");
        assert_eq!(strip.reveal(0.5, "b"), 0.5, "already in view");
        assert_eq!(strip.reveal(0.5, "a"), 0., "the left edge comes into view");
        assert_eq!(strip.reveal(0.25, "gone"), 0.25);
    }
    #[test]
    fn local_widths_edges_center_and_column_anchors_follow_column_ids() {
        let window: Window = serde_json::from_value(json!({"layers":[{"kind":"tiled","layout":
            {"split":{"direction":"horizontal","ratio":0.5,
                "before":{"split":{"direction":"horizontal","ratio":0.5,
                    "before":{"block_id":"a"},
                    "after":{"split":{"split_id":"column:bc","direction":"vertical","ratio":0.5,
                        "before":{"block_id":"b"},"after":{"block_id":"c"}}}}},
                "after":{"block_id":"d"}}}}]}))
        .unwrap();
        let strip = Strip::with_widths(&window, |column| match column {
            "a" => 0.3,
            "column:bc" => 0.6,
            "d" => 0.4,
            _ => unreachable!(),
        });
        assert!((strip.extent - 1.3).abs() < EPSILON);
        assert_eq!(strip.column("c"), Some(("column:bc", [0.3, 0.6])));
        assert_eq!(strip.column_anchor("c"), Some("column:bc"));
        assert_eq!(strip.column_width("d"), Some(0.4));
        assert!((strip.center("b").unwrap() - 0.1).abs() < EPSILON);
        assert!((strip.center("d").unwrap() - 0.3).abs() < EPSILON);
        assert_eq!(
            strip.column_ids().collect::<Vec<_>>(),
            ["a", "column:bc", "d"]
        );
        assert!((strip.snap(0.14) - 0.).abs() < EPSILON);
        assert!((strip.snap(0.16) - 0.3).abs() < EPSILON);
        let edges = strip.column_edges(0.2);
        assert_eq!(
            edges
                .iter()
                .map(|edge| (edge.before, edge.after))
                .collect::<Vec<_>>(),
            [("a", "column:bc"), ("column:bc", "d")]
        );
        assert!((edges[0].x - 0.1).abs() < EPSILON);
        assert!((edges[1].x - 0.7).abs() < EPSILON);
    }
    #[test]
    fn a_lone_column_fills_the_window_and_zoom_still_wins() {
        let mut window: Window = serde_json::from_value(
            json!({"layers":[{"kind":"tiled","layout":{"split":{"direction":"vertical","ratio":0.5,
            "before":{"block_id":"a"},"after":{"block_id":"b"}}}}]}),
        )
        .unwrap();
        let strip = Strip::new(&window, 0.5);
        assert_eq!((strip.extent, strip.clamp(0.4)), (1., 0.));
        assert_eq!(strip.placements(0., None).0[1].rect, [0., 0.5, 1., 0.5]);
        window.zoomed_block_id = Some("b".into());
        let strip = Strip::new(&window, 0.5);
        let (panes, dividers) = strip.placements(0., None);
        assert_eq!(
            (panes[0].block.as_str(), panes[0].rect),
            ("b", [0., 0., 1., 1.])
        );
        assert!(dividers.is_empty());
    }
    #[test]
    fn minimized_layers_are_not_drawn_and_unknown_states_are() {
        let window: Window = serde_json::from_value(json!({"layers":[
            {"kind":"tiled","bounds":[0,0,1,1],"layout":{"block_id":"tiled"}},
            {"kind":"floating","state":"minimized","bounds":[0.2,0.1,0.5,0.6],"layout":{"block_id":"hidden"}},
            {"kind":"floating","state":"docked","bounds":[0.2,0.1,0.5,0.6],"layout":{"block_id":"later"}}
        ]}))
        .unwrap();
        let (panes, _) = placements(&window, None);
        assert_eq!(
            panes.iter().map(|p| p.block.as_str()).collect::<Vec<_>>(),
            ["tiled", "later"]
        );
    }
    /// `a` on the left 60%; on the right `b` (the top 40%) over `c` beside `d`. A floating
    /// pane lies over them.
    fn three_by_two() -> Window {
        serde_json::from_value(json!({"layers":[
            {"kind":"tiled","bounds":[0,0,1,1],"layout":{"split":{"direction":"horizontal","ratio":0.6,
                "before":{"block_id":"a"},
                "after":{"split":{"direction":"vertical","ratio":0.4,
                    "before":{"block_id":"b"},
                    "after":{"split":{"direction":"horizontal","ratio":0.5,
                        "before":{"block_id":"c"},"after":{"block_id":"d"}}}}}}}},
            {"kind":"floating","bounds":[0.2,0.1,0.5,0.6],"layout":{"block_id":"float"}}
        ]}))
        .unwrap()
    }
    #[test]
    fn balance_equalizes_three_pane_chains_without_mutating_server_geometry() {
        for direction in ["horizontal", "vertical"] {
            let window: Window = serde_json::from_value(json!({"layers":[{
                "kind":"tiled", "bounds":[0,0,1,1],
                "layout":{"split":{"direction":direction,"ratio":0.5,
                    "before":{"block_id":"a"},
                    "after":{"split":{"direction":direction,"ratio":0.7,
                        "before":{"block_id":"b"},"after":{"block_id":"c"}}}}}
            }]}))
            .unwrap();
            let borders = balanced(&window);
            assert_eq!(borders.len(), 2);
            assert_eq!((&*borders[0].before, &*borders[0].after), ("a", "b"));
            assert_eq!(borders[0].ratio, 1. / 3.);
            assert_eq!(borders[1].ratio, 0.5);
            assert_eq!(borders[0].horizontal, direction == "horizontal");
            let original = placements(&window, None).1;
            assert_eq!(original[0].ratio, 0.5);
            assert_eq!(original[1].ratio, 0.7);
        }
        let mut mixed = three_by_two();
        mixed.zoomed_block_id = Some("a".into());
        let borders = balanced(&mixed);
        assert_eq!(borders.len(), 3);
        assert!(borders.iter().all(|d| d.ratio == 0.5));
        mixed.layers[0].state = Some("minimized".into());
        assert!(balanced(&mixed).is_empty());
    }

    #[test]
    fn a_neighbour_is_the_pane_against_that_side_sharing_the_most_edge() {
        let window = three_by_two();
        let beside = |block: &str, side| neighbour(&window, block, side);
        assert_eq!(beside("a", Side::Left), None);
        assert_eq!(beside("a", Side::Up), None);
        // `a` meets `b` along 40% of its right edge and `c` along 60%.
        assert_eq!(beside("a", Side::Right).as_deref(), Some("c"));
        assert_eq!(beside("b", Side::Left).as_deref(), Some("a"));
        // Equal shares: the first in layout order.
        assert_eq!(beside("b", Side::Down).as_deref(), Some("c"));
        assert_eq!(beside("c", Side::Up).as_deref(), Some("b"));
        assert_eq!(beside("c", Side::Right).as_deref(), Some("d"));
        assert_eq!(beside("d", Side::Left).as_deref(), Some("c"));
        assert_eq!(beside("d", Side::Right), None);
        assert_eq!(beside("d", Side::Down), None);
        // A floating pane has no neighbour in the tiled layer, nor a tiled pane in it.
        for side in Side::ALL {
            assert_eq!(beside("float", side), None);
            assert_ne!(beside("a", side).as_deref(), Some("float"));
            assert_eq!(beside("missing", side), None);
            assert_eq!(Side::parse(side.arg()), Some(side));
        }
        assert_eq!(Side::parse("sideways"), None);
        let mut zoomed = window.clone();
        zoomed.zoomed_block_id = Some("b".into());
        assert_eq!(neighbour(&zoomed, "b", Side::Left), None);
        assert!(resized(&zoomed, "b", Side::Left).is_none());
    }
    #[test]
    fn a_resize_steps_the_border_after_the_pane_or_else_the_one_before_it() {
        let window = three_by_two();
        let step = |block: &str, side| {
            resized(&window, block, side).map(|d| (d.before, d.after, d.horizontal, d.ratio))
        };
        let border = |before: &str, after: &str, horizontal, ratio| {
            Some((before.to_owned(), after.to_owned(), horizontal, ratio))
        };
        // `a` has a border on its right only, and none above or below.
        assert_eq!(step("a", Side::Left), border("a", "b", true, 0.55));
        assert_eq!(step("a", Side::Right), border("a", "b", true, 0.65));
        assert_eq!(step("a", Side::Up), None);
        assert_eq!(step("a", Side::Down), None);
        // `b` reaches the right edge: sideways it moves the border on its left.
        assert_eq!(step("b", Side::Right), border("a", "b", true, 0.65));
        assert_eq!(step("b", Side::Down), border("b", "c", false, 0.45));
        assert_eq!(step("b", Side::Up), border("b", "c", false, 0.35));
        // `c`: the border it shares with `d`, not the outer one on its left; `d` has that
        // one alone. Up and down, both have only the border above them.
        assert_eq!(step("c", Side::Left), border("c", "d", true, 0.45));
        assert_eq!(step("d", Side::Left), border("c", "d", true, 0.45));
        assert_eq!(step("d", Side::Up), border("b", "c", false, 0.35));
        assert_eq!(step("float", Side::Left), None);
    }
    #[test]
    fn a_resize_stops_at_the_ratios_a_drag_stops_at() {
        let at = |ratio: f64| -> Window {
            serde_json::from_value(json!({"layers":[{"kind":"tiled","bounds":[0,0,1,1],
                "layout":{"split":{"direction":"horizontal","ratio":ratio,
                    "before":{"block_id":"a"},"after":{"block_id":"b"}}}}]}))
            .unwrap()
        };
        assert_eq!(resized(&at(0.12), "a", Side::Left).unwrap().ratio, 0.1);
        assert!(resized(&at(0.1), "a", Side::Left).is_none());
        assert_eq!(resized(&at(0.1), "a", Side::Right).unwrap().ratio, 0.15);
        assert_eq!(resized(&at(0.88), "b", Side::Right).unwrap().ratio, 0.9);
        assert!(resized(&at(0.9), "b", Side::Right).is_none());
        // A ratio another client set past those stops never moves back against the key.
        assert!(resized(&at(0.95), "a", Side::Right).is_none());
        assert!(resized(&at(0.05), "a", Side::Left).is_none());
        assert_eq!(resized(&at(0.95), "a", Side::Left).unwrap().ratio, 0.9);
        assert_eq!(resized(&at(0.05), "a", Side::Right).unwrap().ratio, 0.1);
        // Stepping there and back leaves no rounding noise in the ratio.
        assert_eq!(resized(&at(0.3), "a", Side::Right).unwrap().ratio, 0.35);
        assert_eq!(resized(&at(0.35), "a", Side::Left).unwrap().ratio, 0.3);
    }

    #[test]
    fn placements_and_dividers_carry_their_layer_index() {
        let window: Window = serde_json::from_value(json!({"layers":[
            {"kind":"tiled","bounds":[0,0,1,1],
             "layout":{"split":{"direction":"horizontal","ratio":0.5,
                "before":{"block_id":"t1"},"after":{"block_id":"t2"}}}},
            {"kind":"floating","state":"minimized","bounds":[0.1,0.1,0.4,0.4],
             "layout":{"block_id":"hidden"}},
            {"kind":"floating","bounds":[0.2,0.15,0.6,0.6],
             "layout":{"split":{"direction":"vertical","ratio":0.5,
                "before":{"block_id":"f1"},"after":{"block_id":"f2"}}}}
        ]}))
        .unwrap();
        let (panes, dividers) = placements(&window, None);
        let pane_layers: Vec<(&str, usize)> = panes
            .iter()
            .map(|p| (p.block.as_str(), p.layer_index))
            .collect();
        assert_eq!(pane_layers, [("t1", 0), ("t2", 0), ("f1", 2), ("f2", 2)]);
        let divider_layers: Vec<(String, usize)> =
            dividers.iter().map(|d| (d.key(), d.layer_index)).collect();
        assert_eq!(divider_layers, [("t1:t2".into(), 0), ("f1:f2".into(), 2)]);
    }

    #[test]
    fn dual_zoom_covers_all_four_cases() {
        let base: Window = serde_json::from_value(json!({"layers":[
            {"kind":"tiled","bounds":[0,0,1,1],
             "layout":{"split":{"direction":"horizontal","ratio":0.5,
                "before":{"block_id":"t1"},"after":{"block_id":"t2"}}},
             "blocks":[{"block_id":"t1"},{"block_id":"t2"}]},
            {"kind":"floating","state":"minimized","bounds":[0.05,0.05,0.4,0.4],
             "layout":{"block_id":"hidden"},
             "blocks":[{"block_id":"hidden"}]},
            {"kind":"floating","bounds":[0.2,0.15,0.6,0.6],
             "layout":{"split":{"direction":"vertical","ratio":0.5,
                "before":{"block_id":"f1"},"after":{"block_id":"f2"}}},
             "blocks":[{"block_id":"f1"},{"block_id":"f2"}]}
        ]}))
        .unwrap();

        // 1. No zoom.
        assert_eq!(full_window_zoom(&base), None);
        assert_eq!(tiled_zoom(&base), None);
        assert!(!any_zoomed(&base));
        assert!(!is_zoomed(&base, "t1"));
        assert!(block_visible(&base, &base.layers[0], "t1"));
        assert!(block_visible(&base, &base.layers[0], "t2"));
        assert!(!block_visible(&base, &base.layers[1], "hidden"));
        assert!(block_visible(&base, &base.layers[2], "f1"));

        // 2. Legacy API 0-20 zoom (`zoomed_block_id` set, `tiled_zoomed_block_id` absent).
        let mut legacy = base.clone();
        legacy.zoomed_block_id = Some("t1".into());
        assert_eq!(full_window_zoom(&legacy), Some("t1"));
        assert_eq!(tiled_zoom(&legacy), None);
        assert!(any_zoomed(&legacy));
        assert!(is_zoomed(&legacy, "t1"));
        assert!(!is_zoomed(&legacy, "f1"));
        let (panes, dividers) = placements(&legacy, None);
        assert_eq!(panes.len(), 1);
        assert_eq!(panes[0].block, "t1");
        assert_eq!(panes[0].rect, [0., 0., 1., 1.]);
        assert!(dividers.is_empty());
        assert!(block_visible(&legacy, &legacy.layers[0], "t1"));
        assert!(!block_visible(&legacy, &legacy.layers[0], "t2"));
        assert!(!block_visible(&legacy, &legacy.layers[2], "f1"));
        assert_eq!(neighbour(&legacy, "f1", Side::Down), None);

        // 3. API 21 tiled zoom: both when tiled block is focused (`zoomed == tiled_zoomed`)
        //    and when a floating block is focused (`zoomed == None`, `tiled_zoomed == Some`).
        for zoomed_field in [Some("t1".into()), None] {
            let mut tiled_only = base.clone();
            tiled_only.zoomed_block_id = zoomed_field;
            tiled_only.tiled_zoomed_block_id = Some("t1".into());
            assert_eq!(full_window_zoom(&tiled_only), None);
            assert_eq!(tiled_zoom(&tiled_only), Some("t1"));
            assert!(any_zoomed(&tiled_only));
            assert!(is_zoomed(&tiled_only, "t1"));
            assert!(!is_zoomed(&tiled_only, "t2"));
            assert!(!is_zoomed(&tiled_only, "f1"));

            let (panes, dividers) = placements(&tiled_only, None);
            assert_eq!(
                panes
                    .iter()
                    .map(|p| (p.block.as_str(), p.layer_index))
                    .collect::<Vec<_>>(),
                [("t1", 0), ("f1", 2), ("f2", 2)]
            );
            assert_eq!(panes[0].rect, [0., 0., 1., 1.]);
            for (got, want) in panes[1].rect.iter().zip([0.2, 0.15, 0.6, 0.3]) {
                assert!((got - want).abs() < 1e-9, "{got} != {want}");
            }
            for (got, want) in panes[2].rect.iter().zip([0.2, 0.45, 0.6, 0.3]) {
                assert!((got - want).abs() < 1e-9, "{got} != {want}");
            }
            assert_eq!(
                dividers
                    .iter()
                    .map(|d| (d.key(), d.layer_index))
                    .collect::<Vec<_>>(),
                [("f1:f2".into(), 2)]
            );
            assert!(block_visible(&tiled_only, &tiled_only.layers[0], "t1"));
            assert!(!block_visible(&tiled_only, &tiled_only.layers[0], "t2"));
            assert!(!block_visible(&tiled_only, &tiled_only.layers[1], "hidden"));
            assert!(block_visible(&tiled_only, &tiled_only.layers[2], "f1"));
            assert!(block_visible(&tiled_only, &tiled_only.layers[2], "f2"));
            // Tiled neighbours/resize are blocked; floating split neighbours/resize still work.
            assert_eq!(neighbour(&tiled_only, "t1", Side::Right), None);
            assert!(resized(&tiled_only, "t1", Side::Right).is_none());
            assert_eq!(
                neighbour(&tiled_only, "f1", Side::Down).as_deref(),
                Some("f2")
            );
            assert!(resized(&tiled_only, "f1", Side::Down).is_some());
            // `balanced` clears both zoom fields and balances every visible layer.
            let bal = balanced(&tiled_only);
            assert_eq!(bal.len(), 2);
        }

        // 4. API 21 floating zoom (with or without a tiled zoom behind it) covers every layer.
        for tiled_field in [None, Some("t1".into())] {
            let mut float_zoom = base.clone();
            float_zoom.zoomed_block_id = Some("f1".into());
            float_zoom.tiled_zoomed_block_id = tiled_field;
            assert_eq!(full_window_zoom(&float_zoom), Some("f1"));
            assert_eq!(tiled_zoom(&float_zoom), None);
            assert!(any_zoomed(&float_zoom));
            assert!(is_zoomed(&float_zoom, "f1"));
            let (panes, dividers) = placements(&float_zoom, None);
            assert_eq!(panes.len(), 1);
            assert_eq!(panes[0].block, "f1");
            assert_eq!(panes[0].layer_index, 2);
            assert_eq!(panes[0].rect, [0., 0., 1., 1.]);
            assert!(dividers.is_empty());
            assert!(!block_visible(&float_zoom, &float_zoom.layers[0], "t1"));
            assert!(block_visible(&float_zoom, &float_zoom.layers[2], "f1"));
            assert!(!block_visible(&float_zoom, &float_zoom.layers[2], "f2"));
            assert_eq!(neighbour(&float_zoom, "f1", Side::Down), None);
        }
    }

    #[test]
    fn stale_tiled_zoomed_block_id_falls_back_to_tiled_layout() {
        let base: Window = serde_json::from_value(json!({"layers":[
            {"kind":"tiled","bounds":[0,0,1,1],
             "layout":{"split":{"direction":"horizontal","ratio":0.5,
                "before":{"block_id":"t1"},"after":{"block_id":"t2"}}}},
            {"kind":"floating","bounds":[0.2,0.15,0.6,0.6],
             "layout":{"block_id":"f1"}}
        ]}))
        .unwrap();

        // Works when `blocks` is omitted and the block exists in the tiled layout tree.
        let mut valid_from_tree = base.clone();
        valid_from_tree.tiled_zoomed_block_id = Some("t1".into());
        assert_eq!(tiled_zoom(&valid_from_tree), Some("t1"));

        // Stale block ID (missing from tiled layer) or ID belonging only to a floating layer
        // must fall back cleanly to the normal tiled layout instead of hiding every tiled pane.
        for (zoomed, stale) in [(None, "gone"), (Some("gone"), "gone"), (None, "f1")] {
            let mut window = base.clone();
            window.zoomed_block_id = zoomed.map(str::to_owned);
            window.tiled_zoomed_block_id = Some(stale.into());
            assert_eq!(tiled_zoom(&window), None);
            assert!(!any_zoomed(&window));
            assert!(!is_zoomed(&window, stale));
            let (panes, dividers) = placements(&window, None);
            assert_eq!(
                panes.iter().map(|p| p.block.as_str()).collect::<Vec<_>>(),
                ["t1", "t2", "f1"]
            );
            assert_eq!(dividers.len(), 1);
            assert!(block_visible(&window, &window.layers[0], "t1"));
            assert!(block_visible(&window, &window.layers[0], "t2"));
            assert_eq!(neighbour(&window, "t1", Side::Right).as_deref(), Some("t2"));
        }

        // Minimized tiled layer does not satisfy tiled_zoom either.
        let mut min_tiled = base.clone();
        min_tiled.layers[0].state = Some("minimized".into());
        min_tiled.tiled_zoomed_block_id = Some("t1".into());
        assert_eq!(tiled_zoom(&min_tiled), None);
    }

    #[test]
    fn stale_or_minimized_full_window_zoom_falls_back_to_the_layers() {
        let base: Window = serde_json::from_value(json!({"layers":[
            {"kind":"tiled","bounds":[0,0,1,1],
             "layout":{"split":{"direction":"horizontal","ratio":0.5,
                "before":{"block_id":"t1"},"after":{"block_id":"t2"}}}},
            {"kind":"floating","state":"minimized","bounds":[0.05,0.05,0.4,0.4],
             "layout":{"block_id":"hidden"}},
            {"kind":"floating","bounds":[0.2,0.15,0.6,0.6],
             "layout":{"block_id":"f1"}}
        ]}))
        .unwrap();

        // A removed block (legacy or beside an API 21 tiled zoom) or one only in a minimized
        // floating layer zooms nothing: every visible layer draws as if unzoomed.
        for zoomed in ["gone", "hidden"] {
            for tiled in [None, Some("t1")] {
                let mut window = base.clone();
                window.zoomed_block_id = Some(zoomed.into());
                window.tiled_zoomed_block_id = tiled.map(str::to_owned);
                assert_eq!(full_window_zoom(&window), None);
                assert!(!is_zoomed(&window, zoomed));
                assert_eq!(tiled_zoom(&window), tiled);
                assert_eq!(any_zoomed(&window), tiled.is_some());
                let (panes, dividers) = placements(&window, None);
                let blocks: Vec<(&str, usize)> = panes
                    .iter()
                    .map(|p| (p.block.as_str(), p.layer_index))
                    .collect();
                if tiled.is_some() {
                    assert_eq!(blocks, [("t1", 0), ("f1", 2)]);
                    assert!(dividers.is_empty());
                } else {
                    assert_eq!(blocks, [("t1", 0), ("t2", 0), ("f1", 2)]);
                    assert_eq!(dividers.len(), 1);
                }
                assert!(block_visible(&window, &window.layers[0], "t1"));
                assert!(block_visible(&window, &window.layers[2], "f1"));
                assert!(!block_visible(&window, &window.layers[1], "hidden"));
            }
        }

        // A zoomed block named only by the layout tree (no `blocks` list) is still found, with
        // the index of the layer that holds it.
        let mut float_zoom = base.clone();
        float_zoom.zoomed_block_id = Some("f1".into());
        assert_eq!(full_window_zoom(&float_zoom), Some("f1"));
        let (panes, dividers) = placements(&float_zoom, None);
        assert_eq!(panes.len(), 1);
        assert_eq!((panes[0].block.as_str(), panes[0].layer_index), ("f1", 2));
        assert!(dividers.is_empty());
        let mut legacy = base.clone();
        legacy.zoomed_block_id = Some("t2".into());
        assert_eq!(full_window_zoom(&legacy), Some("t2"));
        assert_eq!(placements(&legacy, None).0[0].layer_index, 0);
    }

    #[test]
    fn a_strip_keeps_floating_layers_and_both_kinds_of_zoom() {
        let split = json!({"split": {"direction": "horizontal", "ratio": 0.5,
            "before": {"block_id": "a"},
            "after": {"split": {"direction": "horizontal", "ratio": 0.5,
                "before": {"block_id": "b"}, "after": {"block_id": "c"}}}}});
        let window = |zoomed: Option<&str>, tiled: Option<&str>| -> Window {
            serde_json::from_value(json!({
            "zoomed_block_id": zoomed, "tiled_zoomed_block_id": tiled,
            "layers": [
                {"kind": "tiled", "layout": split, "blocks":
                    [{"block_id": "a"}, {"block_id": "b"}, {"block_id": "c"}]},
                {"kind": "floating", "bounds": [0.2, 0.2, 0.5, 0.5],
                 "layout": {"block_id": "f"}, "blocks": [{"block_id": "f"}]}
            ]}))
            .unwrap()
        };
        let drawn = |window: &Window| -> Vec<(String, [f64; 4], usize)> {
            Strip::new(window, 0.5)
                .placements(0.5, None)
                .0
                .into_iter()
                .map(|p| (p.block, p.rect, p.layer_index))
                .collect()
        };
        let float = ("f".to_owned(), [0.2, 0.2, 0.5, 0.5], 1);
        let whole = [0., 0., 1., 1.];
        assert_eq!(
            drawn(&window(None, None)),
            [
                ("a".to_owned(), [-0.5, 0., 0.5, 1.], 0),
                ("b".to_owned(), [0., 0., 0.5, 1.], 0),
                ("c".to_owned(), [0.5, 0., 0.5, 1.], 0),
                float.clone(),
            ],
            "the strip scrolls under a floating layer that stays put"
        );
        // Zoomed on the tiled layer, a pane fills it and the floating one stays in front.
        assert_eq!(
            drawn(&window(Some("b"), Some("b"))),
            [("b".to_owned(), whole, 0), float]
        );
        // Zoomed over the window, the floating pane is all there is.
        assert_eq!(
            drawn(&window(Some("f"), None)),
            [("f".to_owned(), whole, 1)]
        );
    }
}
