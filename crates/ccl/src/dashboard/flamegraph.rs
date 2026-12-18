//! `FlameGraph`: a hierarchical time-bar chart (a flame graph, or an icicle
//! chart upside down) for profiles and traces.  A frame's width is its
//! share of the whole; its children sit on the next level.  Hovering shows
//! the frame's name, total and self value in a callout, a click selects it
//! and fires `OnFrameClick`, a double-click (or Ctrl+click, Enter) zooms
//! into it, Escape, Backspace or a right-click zooms out, and `SearchText`
//! highlights the frames whose names contain it.
//!
//! ```text
//! object FlameGraph1: FlameGraph
//!   Icicle = False
//!   SearchText = 'parse'
//!   ValueFormat = '0 ms'
//! end
//! ```
//!
//! The data is a tree of [`FlameFrame`]s set from code with
//! [`FlameGraph::set_root`]; it is not streamed.

use crate::app::App;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, round_rect_path};
use crate::messages::*;
use crate::types::*;

use super::{format_value, muted_text_color};

/// A frame of the data: a function, a span, a stage.  Its total value is
/// its own (self) value plus its children's.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FlameFrame {
    pub name: String,
    /// The value spent in this frame itself, not in its children.
    pub self_value: f64,
    /// Frames drawn above (flame) or below (icicle) this one, in order.
    pub children: Vec<FlameFrame>,
    /// Frames with the same key get the same color (a module, a thread);
    /// 0 takes the name's hash.
    pub color_key: u32,
    /// The caller's own number for the frame (a symbol index), passed back
    /// in the events.
    pub tag: i64,
}

impl FlameFrame {
    pub fn new(name: impl Into<String>, self_value: f64) -> FlameFrame {
        FlameFrame {
            name: name.into(),
            self_value,
            ..FlameFrame::default()
        }
    }
    /// A frame with a known `total` over its `children` (the self value is
    /// what the children leave).
    pub fn with_total(
        name: impl Into<String>,
        total: f64,
        children: Vec<FlameFrame>,
    ) -> FlameFrame {
        let kids: f64 = children.iter().map(FlameFrame::total).sum();
        FlameFrame {
            name: name.into(),
            self_value: (total - kids).max(0.0),
            children,
            ..FlameFrame::default()
        }
    }
    pub fn child(mut self, c: FlameFrame) -> FlameFrame {
        self.children.push(c);
        self
    }
    pub fn color_key(mut self, key: u32) -> FlameFrame {
        self.color_key = key;
        self
    }
    pub fn tag(mut self, tag: i64) -> FlameFrame {
        self.tag = tag;
        self
    }
    /// The self value plus the children's totals.
    pub fn total(&self) -> f64 {
        self.self_value.max(0.0) + self.children.iter().map(FlameFrame::total).sum::<f64>()
    }
}

/// `OnFrameClick` / `OnFrameDblClick` / `OnZoomChange`: the frame (`id`
/// -1: none, for a zoom back out to the whole).
#[derive(Clone, Debug, PartialEq)]
pub struct FlameFrameArgs {
    /// The frame's position in the tree, depth first (the root is 0).
    pub id: i32,
    pub name: String,
    pub total: f64,
    pub self_value: f64,
    /// Of the whole graph's total.
    pub percent: f64,
    pub tag: i64,
}

impl Default for FlameFrameArgs {
    fn default() -> Self {
        FlameFrameArgs {
            id: -1,
            name: String::new(),
            total: 0.0,
            self_value: 0.0,
            percent: 0.0,
            tag: 0,
        }
    }
}

/// A frame laid out: its tree depth and its horizontal span as fractions
/// of the control's width.
/// A frame as a character grid draws it.
#[cfg(feature = "tui")]
#[derive(Clone, Debug)]
pub(crate) struct CellBar {
    pub x: f64,
    pub w: f64,
    pub level: usize,
    pub name: String,
    pub color: Color,
    pub selected: bool,
    pub hit: bool,
    pub dim: bool,
    pub hot: bool,
    pub icicle: bool,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlameBar {
    pub id: usize,
    pub depth: usize,
    pub x: f64,
    pub w: f64,
}

#[derive(Clone, Debug, Default)]
struct Node {
    name: String,
    total: f64,
    self_value: f64,
    color_key: u32,
    tag: i64,
    parent: Option<usize>,
    depth: usize,
    children: Vec<usize>,
}

fn flatten(f: &FlameFrame, parent: Option<usize>, depth: usize, out: &mut Vec<Node>) -> usize {
    let id = out.len();
    out.push(Node {
        name: f.name.clone(),
        total: f.total(),
        self_value: f.self_value.max(0.0),
        color_key: f.color_key,
        tag: f.tag,
        parent,
        depth,
        children: Vec::new(),
    });
    for c in &f.children {
        let cid = flatten(c, Some(id), depth + 1, out);
        out[id].children.push(cid);
    }
    id
}

fn name_hash(name: &str) -> u32 {
    name.bytes()
        .fold(5381u32, |a, b| a.wrapping_mul(33) ^ b as u32)
}

/// The warm flame palette: orange through yellow, by `key`.
fn frame_color(key: u32) -> Color {
    let h = key.wrapping_mul(2654435761);
    let (hue, sat, light) = (
        4.0 + (h % 50) as f64,
        0.62 + ((h >> 8) % 20) as f64 / 100.0,
        0.52 + ((h >> 16) % 14) as f64 / 100.0,
    );
    let (hue, sat, light) = if crate::styles::is_dark() {
        (hue, sat * 0.85, light * 0.72)
    } else {
        (hue, sat, light)
    };
    let c = (1.0 - (2.0 * light - 1.0).abs()) * sat;
    let x = c * (1.0 - ((hue / 60.0) % 2.0 - 1.0).abs());
    let m = light - c / 2.0;
    let (r, g, b) = if hue < 60.0 { (c, x, 0.0) } else { (x, c, 0.0) };
    let ch = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::Rgb(ch(r), ch(g), ch(b))
}

fn sample() -> FlameFrame {
    let leaf = |n: &str, v: f64| FlameFrame::new(n, v);
    FlameFrame::new("main", 4.0).child(
        FlameFrame::new("run", 6.0)
            .child(
                FlameFrame::new("parse", 5.0)
                    .child(leaf("lex", 14.0))
                    .child(leaf("tokens", 8.0)),
            )
            .child(
                FlameFrame::new("layout", 9.0)
                    .child(leaf("measure", 12.0))
                    .child(leaf("place", 6.0)),
            )
            .child(
                FlameFrame::new("paint", 7.0)
                    .child(leaf("fill", 16.0))
                    .child(leaf("text", 13.0)),
            ),
    )
}

/// `FlameGraph`.  Arrow keys walk the frames (Left and Right: siblings,
/// Up and Down: callers and callees), Home selects the root, Enter zooms
/// into the selected frame, Escape and Backspace zoom out.
#[derive(Debug)]
pub struct FlameGraph {
    pub ctl: ControlBase,
    nodes: Vec<Node>,
    pub(crate) icicle: bool,
    pub(crate) row_height: i32,
    pub(crate) search: String,
    pub(crate) value_format: String,
    pub(crate) zoom_on_dbl_click: bool,
    pub(crate) show_hover: bool,
    pub(crate) empty_text: String,
    zoom: Option<usize>,
    selected: Option<usize>,
    hot: Option<usize>,
    pressed: Option<usize>,
    /// A character grid paints a level a cell high: the cell's height in pixels (set by the terminal's skin).
    pub(crate) cell_px: std::cell::Cell<i32>,
    pub on_frame_click: Event<FlameFrameArgs>,
    pub on_frame_dbl_click: Event<FlameFrameArgs>,
    pub on_zoom_change: Event<FlameFrameArgs>,
}

impl Default for FlameGraph {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(480, 160);
        ctl.tab_stop = true;
        FlameGraph {
            ctl,
            nodes: Vec::new(),
            icicle: false,
            row_height: 18,
            search: String::new(),
            value_format: String::new(),
            zoom_on_dbl_click: true,
            show_hover: true,
            empty_text: "No data.".into(),
            zoom: None,
            selected: None,
            hot: None,
            pressed: None,
            cell_px: std::cell::Cell::new(0),
            on_frame_click: Event::new(),
            on_frame_dbl_click: Event::new(),
            on_zoom_change: Event::new(),
        }
    }
}

impl FlameGraph {
    crate::property! {
        /// `Icicle`: the root on top and the callees below (else the root
        /// at the bottom, as a flame).
        icicle, set_icicle: bool => Dirty::PAINT;
        /// `RowHeight`: the height of a level (pixels); levels shrink to
        /// fit, down to 15.
        row_height, set_row_height: i32 => Dirty::PAINT;
        /// `ZoomOnDoubleClick`: a double-click zooms into the frame.
        zoom_on_dbl_click, set_zoom_on_dbl_click: bool => Dirty::PAINT;
        /// `ShowHover`: hovering a frame shows its values in a callout.
        show_hover, set_show_hover: bool => Dirty::PAINT;
    }

    /// Replaces the data; the selection and zoom are reset.
    pub fn set_root(&mut self, root: Option<FlameFrame>) {
        self.nodes.clear();
        if let Some(r) = root {
            flatten(&r, None, 0, &mut self.nodes);
        }
        self.zoom = None;
        self.selected = None;
        self.hot = None;
        self.pressed = None;
        self.ctl.invalidate();
    }
    /// The number of frames.
    pub fn frame_count(&self) -> usize {
        self.nodes.len()
    }
    /// `SearchText`: frames whose names contain it (any case) are
    /// highlighted, the others dimmed.
    pub fn search_text(&self) -> &str {
        &self.search
    }
    pub fn set_search_text(&mut self, s: impl Into<String>) {
        self.search = s.into();
        self.ctl.invalidate();
    }
    /// `ValueFormat`: a `FormatFloat` pattern for the callout (see
    /// [`super::format_value`]).
    pub fn value_format(&self) -> &str {
        &self.value_format
    }
    pub fn set_value_format(&mut self, f: impl Into<String>) {
        self.value_format = f.into();
        self.ctl.invalidate();
    }
    /// `EmptyText`: what shows without data.
    pub fn empty_text(&self) -> &str {
        &self.empty_text
    }
    pub fn set_empty_text(&mut self, s: impl Into<String>) {
        self.empty_text = s.into();
        self.ctl.invalidate();
    }
    /// Whether frame `id` matches the search text.
    pub fn matches(&self, id: usize) -> bool {
        let q = self.search.trim();
        !q.is_empty()
            && self
                .nodes
                .get(id)
                .is_some_and(|n| n.name.to_lowercase().contains(&q.to_lowercase()))
    }
    /// How many frames match the search text.
    pub fn match_count(&self) -> usize {
        (0..self.nodes.len()).filter(|i| self.matches(*i)).count()
    }

    /// The name of frame `id`.
    pub fn frame_name(&self, id: usize) -> Option<&str> {
        self.nodes.get(id).map(|n| n.name.as_str())
    }
    /// The caller's tag of frame `id`.
    pub fn frame_tag(&self, id: usize) -> Option<i64> {
        self.nodes.get(id).map(|n| n.tag)
    }
    /// The total value of frame `id`.
    pub fn frame_total(&self, id: usize) -> Option<f64> {
        self.nodes.get(id).map(|n| n.total)
    }
    /// The share of the whole graph that frame `id` is, in percent.
    pub fn frame_percent(&self, id: usize) -> f64 {
        let all = self.nodes.first().map_or(0.0, |n| n.total);
        if all <= 0.0 {
            0.0
        } else {
            self.nodes.get(id).map_or(0.0, |n| n.total / all * 100.0)
        }
    }
    fn args(&self, id: Option<usize>) -> FlameFrameArgs {
        match id.and_then(|i| self.nodes.get(i).map(|n| (i, n))) {
            Some((i, n)) => FlameFrameArgs {
                id: i as i32,
                name: n.name.clone(),
                total: n.total,
                self_value: n.self_value,
                percent: self.frame_percent(i),
                tag: n.tag,
            },
            None => FlameFrameArgs::default(),
        }
    }

    /// The selected frame.
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    /// Selects a frame from code (no event).
    pub fn set_selected(&mut self, id: Option<usize>) {
        self.selected = id.filter(|i| *i < self.nodes.len());
        self.ctl.invalidate();
    }
    /// The hovered frame.
    pub fn hot(&self) -> Option<usize> {
        self.hot
    }
    /// The frame zoomed into (`None`: the whole).
    pub fn zoomed(&self) -> Option<usize> {
        self.zoom
    }
    /// Zooms into frame `id` (`None`: the whole), firing `OnZoomChange`.
    pub fn zoom_to(&mut self, app: &mut App, id: Option<usize>) {
        let id = id.filter(|i| *i < self.nodes.len() && *i != 0);
        if id == self.zoom {
            return;
        }
        self.zoom = id;
        self.ctl.invalidate();
        let mut a = self.args(id);
        crate::fire!(self.on_zoom_change, app, self, &mut a);
    }
    /// Zooms out one level.
    pub fn zoom_out(&mut self, app: &mut App) {
        if let Some(z) = self.zoom {
            let up = self.nodes[z].parent;
            self.zoom_to(app, up);
        }
    }

    /// The frames to draw: the zoomed frame's callers across the full
    /// width, the frame itself, and its callees scaled to it.  Frames whose
    /// width is under `min_w` (a fraction) are left out with their callees.
    pub fn bars(&self, min_w: f64) -> Vec<FlameBar> {
        let mut out = Vec::new();
        let Some(root) = self.nodes.first().filter(|r| r.total > 0.0) else {
            return out;
        };
        let _ = root;
        let top = self.zoom.unwrap_or(0);
        let mut chain = Vec::new();
        let mut p = self.nodes[top].parent;
        while let Some(i) = p {
            chain.push(i);
            p = self.nodes[i].parent;
        }
        for &i in chain.iter().rev() {
            out.push(FlameBar {
                id: i,
                depth: self.nodes[i].depth,
                x: 0.0,
                w: 1.0,
            });
        }
        fn walk(nodes: &[Node], id: usize, x: f64, w: f64, min_w: f64, out: &mut Vec<FlameBar>) {
            if w < min_w {
                return;
            }
            out.push(FlameBar {
                id,
                depth: nodes[id].depth,
                x,
                w,
            });
            let n = &nodes[id];
            if n.total <= 0.0 {
                return;
            }
            let mut cx = x;
            for &c in &n.children {
                let cw = w * nodes[c].total / n.total;
                walk(nodes, c, cx, cw, min_w, out);
                cx += cw;
            }
        }
        walk(&self.nodes, top, 0.0, 1.0, min_w, &mut out);
        out
    }

    /// The row height in use for `h` pixels and `levels` levels, and the
    /// number of outermost levels left out when they do not fit (the
    /// callees matter more than the start of the stack).
    fn rows(&self, h: i32, levels: usize) -> (i32, usize) {
        let cell = self.cell_px.get();
        let base = if cell > 0 {
            cell
        } else {
            self.row_height.max(4)
        };
        let row = if cell > 0 {
            cell
        } else {
            (h / (levels.max(1) as i32)).clamp(15.min(base), base)
        };
        if self.icicle {
            return (row, 0);
        }
        let fit = (h / row).max(1) as usize;
        (row, levels.saturating_sub(fit))
    }
    fn levels(bars: &[FlameBar]) -> usize {
        bars.iter().map(|b| b.depth).max().map_or(0, |d| d + 1)
    }
    /// A frame's rectangle in a `w` by `h` area.
    fn bar_rect_in(&self, b: &FlameBar, bars: &[FlameBar], w: i32, h: i32) -> Rect {
        let (row, skip) = self.rows(h, Self::levels(bars));
        let d = b.depth as i32 - skip as i32;
        let y = if self.icicle {
            d * row
        } else {
            h - (d + 1) * row
        };
        let x0 = (b.x * w as f64).round() as i32;
        let x1 = (((b.x + b.w) * w as f64).round() as i32 - 1).max(x0 + 1);
        Rect::new(x0, y, x1, y + row - 1)
    }
    /// The rectangle of frame `id` in client coordinates (`None`: not
    /// shown).
    pub fn frame_rect(&self, id: usize) -> Option<Rect> {
        let bars = self.bars(0.0);
        let b = bars.iter().find(|b| b.id == id)?;
        Some(self.bar_rect_in(b, &bars, self.ctl.width(), self.ctl.height()))
    }
    /// The frame at client point (`x`, `y`).
    pub fn frame_at(&self, x: i32, y: i32) -> Option<usize> {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        if w <= 0 {
            return None;
        }
        let bars = self.bars(0.0);
        let (row, skip) = self.rows(h, Self::levels(&bars));
        let level = if self.icicle {
            y / row
        } else {
            (h - 1 - y) / row
        };
        if y < 0 || y >= h || level < 0 {
            return None;
        }
        let depth = level as usize + skip;
        let fx = x as f64 / w as f64;
        bars.iter()
            .find(|b| b.depth == depth && fx >= b.x && fx < b.x + b.w)
            .map(|b| b.id)
    }

    fn set_hot(&mut self, app: &mut App, hot: Option<usize>) {
        if hot == self.hot {
            return;
        }
        self.hot = hot;
        self.ctl.invalidate();
        match hot {
            Some(i) => {
                let t = self.frame_text(i);
                app.set_hint(&t);
            }
            None => app.set_hint(""),
        }
    }
    /// A frame's description: name, total and share, self.
    pub fn frame_text(&self, id: usize) -> String {
        let Some(n) = self.nodes.get(id) else {
            return String::new();
        };
        let f = |v: f64| format_value(v, &self.value_format);
        format!(
            "{}: {} ({:.1}%), self {}",
            n.name,
            f(n.total),
            self.frame_percent(id),
            f(n.self_value)
        )
    }
    fn select(&mut self, app: &mut App, id: usize, fire: bool) {
        self.selected = Some(id);
        self.ctl.invalidate();
        if fire {
            let mut a = self.args(Some(id));
            crate::fire!(self.on_frame_click, app, self, &mut a);
        }
    }
    fn activate(&mut self, app: &mut App, id: usize) {
        let mut a = self.args(Some(id));
        crate::fire!(self.on_frame_dbl_click, app, self, &mut a);
        if self.zoom_on_dbl_click {
            self.zoom_to(app, Some(id));
        }
    }
    /// What a character grid draws: the frames (fraction of the width, level, label, color...), the number of levels
    /// shown and the levels left out above (a flame's lowest levels stay).
    #[cfg(feature = "tui")]
    pub(crate) fn cell_bars(&self, rows: i32) -> Vec<CellBar> {
        let shown;
        let me: &FlameGraph = if let Some(s) = self.view_root() {
            let mut g = FlameGraph::default();
            g.set_root(Some(s));
            shown = g;
            &shown
        } else {
            self
        };
        let bars = me.bars(0.0);
        let levels = Self::levels(&bars);
        let skip = if me.icicle {
            0
        } else {
            levels.saturating_sub(rows.max(1) as usize)
        };
        let searching = !me.search.trim().is_empty();
        bars.iter()
            .filter(|b| b.depth >= skip)
            .map(|b| {
                let n = &me.nodes[b.id];
                let key = if n.color_key != 0 {
                    n.color_key
                } else {
                    name_hash(&n.name)
                };
                CellBar {
                    x: b.x,
                    w: b.w,
                    level: b.depth - skip,
                    name: n.name.clone(),
                    color: frame_color(key),
                    selected: me.selected == Some(b.id),
                    hit: searching && me.matches(b.id),
                    dim: searching && !me.matches(b.id),
                    hot: me.hot == Some(b.id),
                    icicle: me.icicle,
                    text: me.frame_text(b.id),
                }
            })
            .collect()
    }
    fn view_root(&self) -> Option<FlameFrame> {
        if self.nodes.is_empty() && self.ctl.base.is_designing() {
            Some(sample())
        } else {
            None
        }
    }
}

crate::impl_component!(FlameGraph, class = "FlameGraph", control = ctl);
impl Component for FlameGraph {}

impl Control for FlameGraph {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::RETURN
                | VirtualKey::ESCAPE
                | VirtualKey::BACK
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Right {
            self.zoom_out(app);
            return;
        }
        if args.button != MouseButton::Left {
            return;
        }
        let hit = self.frame_at(args.x, args.y);
        self.pressed = hit;
        if let Some(id) = hit {
            self.select(app, id, true);
            if args.shift.contains(ShiftKey::Ctrl) {
                self.zoom_to(app, Some(id));
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hot = self.frame_at(args.x, args.y);
        self.set_hot(app, hot);
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        self.set_hot(app, None);
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if let Some(id) = self.pressed {
            self.activate(app, id);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        if self.nodes.is_empty() {
            return;
        }
        let Some(key) = args.key else { return };
        if !matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::RETURN
                | VirtualKey::ESCAPE
                | VirtualKey::BACK
        ) {
            return;
        }
        args.key = None;
        if matches!(key, VirtualKey::ESCAPE | VirtualKey::BACK) {
            self.zoom_out(app);
            return;
        }
        let Some(cur) = self.selected else {
            self.select(app, self.zoom.unwrap_or(0), true);
            return;
        };
        let n = &self.nodes[cur];
        // Up in a flame, Down in an icicle: towards the callees.
        let callee = if self.icicle {
            VirtualKey::DOWN
        } else {
            VirtualKey::UP
        };
        let to = match key {
            VirtualKey::HOME => Some(0),
            VirtualKey::RETURN => {
                self.activate(app, cur);
                return;
            }
            VirtualKey::LEFT | VirtualKey::RIGHT => n.parent.and_then(|p| {
                let sibs = &self.nodes[p].children;
                let at = sibs.iter().position(|s| *s == cur)?;
                if key == VirtualKey::LEFT {
                    at.checked_sub(1).map(|i| sibs[i])
                } else {
                    sibs.get(at + 1).copied()
                }
            }),
            k if k == callee => n
                .children
                .iter()
                .copied()
                .max_by(|a, b| self.nodes[*a].total.total_cmp(&self.nodes[*b].total)),
            _ => n.parent,
        };
        if let Some(t) = to {
            self.select(app, t, true);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let text = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        let mut shown;
        let me: &FlameGraph = if let Some(s) = self.view_root() {
            shown = FlameGraph::default();
            shown.icicle = self.icicle;
            shown.row_height = self.row_height;
            shown.ctl.set_size(w, h);
            shown.set_root(Some(s));
            &shown
        } else {
            self
        };
        let mut small = info.font.clone();
        if small.size > 1 {
            small.size -= 1;
        }
        let bars = me.bars(1.0 / w.max(1) as f64);
        if bars.is_empty() {
            c.text_out(
                Point::new(8, 6),
                &self.empty_text,
                &small,
                if info.enabled {
                    muted_text_color()
                } else {
                    Color::GRAY_TEXT
                },
            );
            return;
        }
        if c.character_cell().is_some() {
            // One line per frame, indented by depth.
            let mut y = 0;
            for b in &bars {
                c.text_out(
                    Point::new(0, y),
                    &format!("{}{}", "  ".repeat(b.depth), me.frame_text(b.id)),
                    &info.font,
                    text,
                );
                y += c.text_height(&info.font);
            }
            return;
        }
        let hc = crate::visuals::hc();
        let searching = !me.search.trim().is_empty();
        let th = c.text_height(&small);
        let surface = info.color;
        for b in &bars {
            let r = me.bar_rect_in(b, &bars, w, h);
            if r.bottom < 0 || r.top > h {
                continue;
            }
            let n = &me.nodes[b.id];
            let sel = me.selected == Some(b.id);
            let hit = searching && me.matches(b.id);
            let hot = me.hot == Some(b.id) && info.enabled;
            let key = if n.color_key != 0 {
                n.color_key
            } else {
                name_hash(&n.name)
            };
            let (fill, fore) = if hc {
                if sel {
                    (Color::HIGHLIGHT, Color::HIGHLIGHT_TEXT)
                } else {
                    (Color::WINDOW, Color::WINDOW_TEXT)
                }
            } else if sel {
                (Color::HIGHLIGHT, Color::HIGHLIGHT_TEXT)
            } else {
                let mut f = frame_color(key);
                if !info.enabled {
                    f = crate::graphics::blend_colors(f, surface, 0.6);
                } else if searching && !hit {
                    f = crate::graphics::blend_colors(f, surface, 0.7);
                } else if hot {
                    f = crate::graphics::blend_colors(f, Color::WHITE, 0.25);
                }
                (
                    f,
                    if info.enabled {
                        Color::Rgb(0x14, 0x14, 0x14)
                    } else {
                        Color::GRAY_TEXT
                    },
                )
            };
            c.fill_rect(r, fill);
            if hc {
                c.frame_rect(r, Color::WINDOW_TEXT);
            }
            if hit && info.enabled {
                // A frame in the highlight color marks a match.
                c.frame_rect(r, Color::HIGHLIGHT);
                c.frame_rect(r.inflate(-1, -1), Color::HIGHLIGHT);
            } else if hot && hc {
                c.frame_rect(r.inflate(-1, -1), Color::HIGHLIGHT);
            }
            if r.width() > 30 && th <= r.height() {
                let old = c.set_clip(Some(r));
                let s = super::draw::fit_text(c, &n.name, &small, r.width() - 6);
                c.text_rect(
                    Rect::new(r.left + 3, r.top, r.right - 3, r.bottom),
                    &s,
                    &small,
                    if searching && !hit && !sel && !hc {
                        muted_text_color()
                    } else {
                        fore
                    },
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
                c.set_clip(old);
            }
        }
        if crate::visuals::focus_visible(info) {
            crate::visuals::draw_focus_ring(c, Rect::new(0, 0, w, h).inflate(-1, -1), 2);
        }
        if me.show_hover
            && info.enabled
            && let Some(id) = me.hot
            && let Some(b) = bars.iter().find(|b| b.id == id)
        {
            let r = me.bar_rect_in(b, &bars, w, h);
            let s = me.frame_text(id);
            let (tw, th) = (c.text_width(&s, &info.font), c.text_height(&info.font));
            let (bw, bh) = ((tw + 16).min(w - 4), th + 10);
            let x = ((r.left + r.right) / 2 - bw / 2).clamp(2, (w - bw - 2).max(2));
            // Beside the frame away from the root where there is room.
            let first = if self.icicle {
                r.bottom + 6
            } else {
                r.top - bh - 6
            };
            let y = if first >= 0 && first + bh <= h {
                first
            } else if self.icicle {
                r.top - bh - 6
            } else {
                r.bottom + 6
            };
            let bubble = Rect::bounds(x, y.clamp(0, (h - bh).max(0)), bw, bh);
            let (back, fore) = if hc {
                (Color::WINDOW, Color::WINDOW_TEXT)
            } else {
                let back = crate::graphics::themed_color(
                    Color::Rgb(0x24, 0x24, 0x24),
                    Color::WINDOW_TEXT,
                    Color::WINDOW,
                    0.08,
                );
                (
                    back,
                    crate::graphics::themed_color(Color::WHITE, Color::WINDOW, Color::WINDOW, 0.0),
                )
            };
            let p = round_rect_path(
                bubble.left as f64,
                bubble.top as f64,
                bubble.right as f64,
                bubble.bottom as f64,
                5.0,
                5.0,
            );
            c.fill_path(
                &[p],
                if hc { Color::WINDOW_TEXT } else { back },
                FillRule::NonZero,
            );
            if hc {
                let p = round_rect_path(
                    bubble.left as f64 + 1.0,
                    bubble.top as f64 + 1.0,
                    bubble.right as f64 - 1.0,
                    bubble.bottom as f64 - 1.0,
                    4.0,
                    4.0,
                );
                c.fill_path(&[p], back, FillRule::NonZero);
            }
            c.text_rect(
                bubble,
                &s,
                &info.font,
                fore,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

crate::published! {
    impl FlameGraph {
        @base ctl;
        Icicle: Bool (icicle, set_icicle);
        RowHeight: Int (row_height, set_row_height);
        SearchText: Str { get(s) s.search.clone(); set(s, v) s.set_search_text(v); }
        ValueFormat: Str { get(s) s.value_format.clone(); set(s, v) s.set_value_format(v); }
        EmptyText: Str { get(s) s.empty_text.clone(); set(s, v) s.set_empty_text(v); }
        ZoomOnDoubleClick: Bool (zoom_on_dbl_click, set_zoom_on_dbl_click);
        ShowHover: Bool (show_hover, set_show_hover);
        OnFrameClick: Event (on_frame_click);
        OnFrameDblClick: Event (on_frame_dbl_click);
        OnZoomChange: Event (on_zoom_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<FlameGraph>();
    crate::event::register_args_type::<FlameFrameArgs>(
        "ccl::dashboard::flamegraph::FlameFrameArgs",
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree() -> FlameGraph {
        let mut g = FlameGraph::default();
        g.ctl.set_size(400, 90);
        g.set_root(Some(
            FlameFrame::new("main", 10.0)
                .child(FlameFrame::new("a", 20.0).child(FlameFrame::new("a1", 10.0)))
                .child(FlameFrame::with_total(
                    "b",
                    70.0,
                    vec![FlameFrame::new("b1", 30.0)],
                )),
        ));
        g
    }

    #[test]
    fn totals_and_ids() {
        let g = tree();
        assert_eq!(g.frame_count(), 5);
        assert_eq!(g.frame_total(0), Some(110.0));
        assert_eq!((g.frame_name(1), g.frame_total(1)), (Some("a"), Some(30.0)));
        assert_eq!(g.frame_name(4), Some("b1"));
        assert!((g.frame_percent(3) - 70.0 / 110.0 * 100.0).abs() < 1e-9);
    }

    #[test]
    fn bars_are_proportional_and_zoom_rescales() {
        let mut g = tree();
        let bars = g.bars(0.0);
        let a = bars.iter().find(|b| b.id == 1).unwrap();
        let b = bars.iter().find(|b| b.id == 3).unwrap();
        assert!((a.w - 30.0 / 110.0).abs() < 1e-9 && a.x == 0.0);
        assert!((b.x - a.w).abs() < 1e-9);
        // Zoomed into b: main stays full width below, b fills the width.
        g.zoom = Some(3);
        let z = g.bars(0.0);
        assert_eq!(z.iter().map(|b| b.id).collect::<Vec<_>>(), vec![0, 3, 4]);
        assert_eq!((z[1].x, z[1].w), (0.0, 1.0));
        assert!((z[2].w - 30.0 / 70.0).abs() < 1e-9);
        // Narrow frames are dropped.
        g.zoom = None;
        assert!(g.bars(0.3).iter().all(|b| b.w >= 0.3));
    }

    #[test]
    fn hit_testing_flame_and_icicle() {
        let mut g = tree();
        // Flame: the root on the bottom row (rows are 18 high in 90).
        assert_eq!(g.frame_at(200, 85), Some(0));
        assert_eq!(g.frame_at(20, 85 - 18), Some(1));
        assert_eq!(g.frame_at(300, 85 - 18), Some(3));
        assert_eq!(g.frame_at(20, 0), None);
        g.set_icicle(true);
        assert_eq!(g.frame_at(200, 2), Some(0));
        assert_eq!(g.frame_at(20, 20), Some(1));
        let r = g.frame_rect(1).unwrap();
        assert_eq!((r.top, r.bottom), (18, 35));
        assert_eq!(g.frame_at(0, 100), None);
    }

    #[test]
    fn search_matches_any_case() {
        let mut g = tree();
        assert_eq!(g.match_count(), 0);
        g.set_search_text("B");
        assert_eq!(
            (g.matches(3), g.matches(4), g.matches(1)),
            (true, true, false)
        );
        assert_eq!(g.match_count(), 2);
    }

    #[test]
    fn colors_follow_the_key() {
        assert_eq!(frame_color(7), frame_color(7));
        assert_ne!(frame_color(1), frame_color(2));
    }
}
