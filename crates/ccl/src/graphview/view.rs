//! `GraphView`: the control.  Holds the nodes and edges, the view (zoom and
//! pan), the selection and the drags; drawing, routing and layout are in
//! [`scene`](super::scene), [`route`](super::route) and
//! [`layout`](super::layout).

use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use crate::app::App;
use crate::collection::Collection;
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, TextMetrics};
use crate::messages::*;
use crate::types::*;

use super::layout::{self, GraphDirection, GraphLayoutKind, LayoutOptions};
use super::model::*;
use super::scene::{self, Dims, PaintOpts, Palette, Scene};

crate::ccl_enum! {
    /// `GraphWheel`: what the mouse wheel does.
    #[derive(Default)]
    pub enum GraphWheel {
        /// Zooms round the pointer (Ctrl is not needed).
        #[default]
        Zoom => "gwZoom",
        /// Scrolls; Shift scrolls sideways and Ctrl zooms.
        Scroll => "gwScroll",
    }
}

/// What is under a point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GraphHit {
    /// A node and, when the point is on one, its row.
    Node {
        index: usize,
        row: Option<usize>,
    },
    Edge(usize),
}

/// `OnSelect`: the selection changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphSelectArgs {
    /// The first selected node (-1: none).
    pub index: i32,
    /// The selected edge (-1: none).
    pub edge: i32,
    /// How many nodes are selected.
    pub count: i32,
}

/// `OnNodeClick`, `OnNodeDblClick`: the node (and row, -1: none).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphNodeArgs {
    pub index: i32,
    pub row: i32,
}

/// `OnEdgeClick`: the edge.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphEdgeArgs {
    pub index: i32,
}

/// `OnNodeMove`: node `index` is about to go from `old_x`, `old_y` to `x`,
/// `y` (a drag or an arrow key); change `x` and `y` or clear `allow`.
#[derive(Clone, Debug, PartialEq)]
pub struct GraphNodeMoveArgs {
    pub index: i32,
    pub x: i32,
    pub y: i32,
    pub old_x: i32,
    pub old_y: i32,
    pub allow: bool,
}

/// A drag under way.
#[derive(Clone, Debug, PartialEq)]
enum Drag {
    /// Moving the selected nodes; `anchor` is the one grabbed.
    Nodes {
        anchor: usize,
        x0: i32,
        y0: i32,
        dx: i32,
        dy: i32,
        moved: bool,
    },
    Pan {
        x0: i32,
        y0: i32,
        pan: (f64, f64),
        moved: bool,
    },
    /// Dragging a rubber band; `add` keeps the selection.
    Marquee {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        add: bool,
    },
    /// Recentering from the minimap.
    Mini,
}

#[derive(Debug)]
struct Cache {
    key: u64,
    scene: Rc<Scene>,
}

type Sample = (Vec<GraphNode>, Vec<GraphEdge>);

/// `GraphView`.
#[derive(Debug)]
pub struct GraphView {
    pub ctl: ControlBase,
    nodes: Collection<GraphNode>,
    edges: Collection<GraphEdge>,
    pub(crate) zoom: f64,
    pub(crate) pan: (f64, f64),
    pub(crate) min_zoom: f64,
    pub(crate) max_zoom: f64,
    pub(crate) routing: GraphRouting,
    pub(crate) layout_kind: GraphLayoutKind,
    pub(crate) layout_direction: GraphDirection,
    pub(crate) node_gap: i32,
    pub(crate) layer_gap: i32,
    pub(crate) snap_to_grid: i32,
    pub(crate) show_grid: bool,
    pub(crate) show_minimap: bool,
    pub(crate) read_only: bool,
    pub(crate) multi_select: bool,
    pub(crate) wheel: GraphWheel,
    selected: Vec<usize>,
    selected_edge: Option<usize>,
    hot: Option<GraphHit>,
    pointer: Point,
    drag: Option<Drag>,
    /// Where the mouse last went down (a double click has no position).
    down_at: Point,
    cache: RefCell<Option<Cache>>,
    /// The font of the last paint: a control being handled cannot ask the
    /// app for its font.
    last_font: RefCell<Option<Font>>,
    sample: OnceCell<Sample>,
    pub on_select: Event<GraphSelectArgs>,
    pub on_node_move: Event<GraphNodeMoveArgs>,
    pub on_node_click: Event<GraphNodeArgs>,
    pub on_node_dbl_click: Event<GraphNodeArgs>,
    pub on_edge_click: Event<GraphEdgeArgs>,
    pub on_view_change: Event<()>,
}

impl Default for GraphView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(480, 320);
        ctl.tab_stop = true;
        GraphView {
            ctl,
            nodes: Collection::new(),
            edges: Collection::new(),
            zoom: 1.0,
            pan: (0.0, 0.0),
            min_zoom: 0.1,
            max_zoom: 4.0,
            routing: GraphRouting::Orthogonal,
            layout_kind: GraphLayoutKind::Layered,
            layout_direction: GraphDirection::TopDown,
            node_gap: 32,
            layer_gap: 56,
            snap_to_grid: 0,
            show_grid: false,
            show_minimap: false,
            read_only: false,
            multi_select: true,
            wheel: GraphWheel::Zoom,
            selected: Vec::new(),
            selected_edge: None,
            hot: None,
            pointer: Point::new(0, 0),
            drag: None,
            down_at: Point::new(0, 0),
            cache: RefCell::new(None),
            last_font: RefCell::new(None),
            sample: OnceCell::new(),
            on_select: Event::new(),
            on_node_move: Event::new(),
            on_node_click: Event::new(),
            on_node_dbl_click: Event::new(),
            on_edge_click: Event::new(),
            on_view_change: Event::new(),
        }
    }
}

/// The minimap's size and the margin round it.
const MINI_W: i32 = 160;
const MINI_H: i32 = 110;
const MINI_GAP: i32 = 8;
/// A drag shorter than this is a click.
const SLOP: i32 = 3;
/// How far from an edge's line a click still hits it (screen pixels).
const EDGE_REACH: f64 = 4.0;
/// Room left round a graph that is fitted (screen pixels).
const FIT_MARGIN: i32 = 12;

/// The designer's sample.
fn sample() -> Sample {
    let a = GraphNode::new("a", "Order")
        .with_row(GraphRow::new("id").with_detail("int").with_port("id"))
        .with_row(
            GraphRow::new("customer_id")
                .with_detail("int")
                .with_port("cust"),
        );
    let b = GraphNode::new("b", "Customer")
        .with_row(GraphRow::new("id").with_detail("int").with_port("id"))
        .with_row(GraphRow::new("name").with_detail("text"));
    let c = GraphNode::new("c", "Item").with_row(GraphRow::new("order_id").with_detail("int"));
    let mut nodes = vec![a, b, c];
    for n in &mut nodes {
        n.header_color = Color::Rgb(70, 110, 170);
    }
    let mut e1 = GraphEdge::new("a", "b", GraphEdgeKind::ForeignKey);
    e1.from_port = "cust".into();
    e1.to_port = "id".into();
    let e2 = GraphEdge::new("c", "a", GraphEdgeKind::Association).with_label("belongs to");
    let mut s = (nodes, vec![e1, e2]);
    let opts = LayoutOptions {
        kind: GraphLayoutKind::Grid,
        columns: 2,
        ..Default::default()
    };
    let sizes: Vec<Size> = s.0.iter().map(|_| Size::new(130, 80)).collect();
    for (n, p) in s.0.iter_mut().zip(layout::layout(&sizes, &[], &opts)) {
        n.x = p.x;
        n.y = p.y;
        n.width = 130;
        n.height = 80;
    }
    s
}

impl GraphView {
    crate::property! {
        /// `Routing`: how edges are drawn between the boxes.
        routing, set_routing: GraphRouting => Dirty::PAINT;
        /// `LayoutKind`: the algorithm of [`GraphView::auto_layout`].
        layout_kind, set_layout_kind: GraphLayoutKind;
        /// `LayoutDirection`: the way layered and tree layouts run.
        layout_direction, set_layout_direction: GraphDirection;
        /// `NodeGap`: space between neighbors in a layout.
        node_gap, set_node_gap: i32;
        /// `LayerGap`: space between layers in a layout.
        layer_gap, set_layer_gap: i32;
        /// `SnapToGrid`: dragged boxes land on multiples of this (0: free).
        snap_to_grid, set_snap_to_grid: i32 => Dirty::PAINT;
        /// `ShowGrid`: dots every `SnapToGrid` units (16 when it is 0).
        show_grid, set_show_grid: bool => Dirty::PAINT;
        /// `ShowMinimap`: a small overview in the corner.
        show_minimap, set_show_minimap: bool => Dirty::PAINT;
        /// `ReadOnly`: boxes cannot be dragged.
        read_only, set_read_only: bool;
        /// `MultiSelect`: Ctrl and Shift click and the rubber band select several.
        multi_select, set_multi_select: bool;
        /// `WheelAction`.
        wheel, set_wheel: GraphWheel;
    }

    // ---- the data ----

    pub fn nodes(&self) -> &Collection<GraphNode> {
        &self.nodes
    }
    pub fn nodes_mut(&mut self) -> &mut Collection<GraphNode> {
        self.ctl.invalidate();
        &mut self.nodes
    }
    pub fn edges(&self) -> &Collection<GraphEdge> {
        &self.edges
    }
    pub fn edges_mut(&mut self) -> &mut Collection<GraphEdge> {
        self.ctl.invalidate();
        &mut self.edges
    }
    /// Adds a node; its index.
    pub fn add_node(&mut self, node: GraphNode) -> usize {
        self.nodes_mut().push(node)
    }
    /// Adds an edge; its index.
    pub fn add_edge(&mut self, edge: GraphEdge) -> usize {
        self.edges_mut().push(edge)
    }
    /// Removes every node and edge and the selection.
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.edges.clear();
        self.selected.clear();
        self.selected_edge = None;
        self.hot = None;
        self.ctl.invalidate();
    }
    /// The index of the node whose `Id` is `id`.
    pub fn node_index(&self, id: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }
    fn font_for(&self, app: &App) -> Font {
        self.last_font
            .borrow()
            .clone()
            .unwrap_or_else(|| app.effective_font(self.ctl.base.id()))
    }
    fn shows_sample(&self) -> bool {
        self.nodes.is_empty() && self.ctl.base.is_designing()
    }
    /// The data drawn: the nodes and edges, or the designer's sample.
    fn data(&self) -> (Vec<&GraphNode>, Vec<&GraphEdge>) {
        if self.shows_sample() {
            let s = self.sample.get_or_init(sample);
            return (s.0.iter().collect(), s.1.iter().collect());
        }
        (self.nodes.iter().collect(), self.edges.iter().collect())
    }

    // ---- the scene ----

    /// What identifies the scene: the data that decides geometry, the
    /// measures, the routing and the drag in progress.
    fn scene_key(&self, nodes: &[&GraphNode], edges: &[&GraphEdge], th: i32) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for n in nodes {
            (
                &n.id,
                &n.title,
                &n.subtitle,
                n.x,
                n.y,
                n.width,
                n.height,
                n.visible,
                &n.badge,
                &n.group,
                n.header_color == Color::DEFAULT,
            )
                .hash(&mut h);
            for r in &n.rows {
                (&r.text, &r.detail, &r.port, r.separator).hash(&mut h);
            }
        }
        for e in edges {
            (&e.from, &e.to, &e.from_port, &e.to_port).hash(&mut h);
        }
        (th, self.routing as u8, &self.drag_delta()).hash(&mut h);
        h.finish()
    }
    fn drag_delta(&self) -> Option<(i32, i32)> {
        match self.drag {
            Some(Drag::Nodes {
                dx,
                dy,
                moved: true,
                ..
            }) => Some((dx, dy)),
            _ => None,
        }
    }
    fn scene_for(
        &self,
        nodes: &[&GraphNode],
        edges: &[&GraphEdge],
        m: &dyn TextMetrics,
        font: &Font,
    ) -> Rc<Scene> {
        let key = self.scene_key(nodes, edges, m.text_height(font));
        if let Some(c) = self.cache.borrow().as_ref()
            && c.key == key
        {
            return c.scene.clone();
        }
        let delta = self.drag_delta();
        let moving = |i: usize| match delta {
            Some((dx, dy))
                if !self.shows_sample() && self.selected.contains(&i) && nodes[i].movable =>
            {
                (dx, dy)
            }
            _ => (0, 0),
        };
        let scene = Rc::new(scene::build(nodes, edges, m, font, self.routing, &moving));
        *self.cache.borrow_mut() = Some(Cache {
            key,
            scene: scene.clone(),
        });
        scene
    }
    /// The places of everything, in graph coordinates.
    pub fn scene(&self, app: &App) -> Rc<Scene> {
        let (nodes, edges) = self.data();
        let font = self.font_for(app);
        self.scene_for(&nodes, &edges, app.metrics(), &font)
    }
    /// The rectangle of node `i` in graph coordinates (`None`: hidden).
    pub fn node_rect(&self, app: &App, i: usize) -> Option<Rect> {
        self.scene(app).rects.get(i).copied().flatten()
    }
    /// The rectangle of node `i` in client coordinates.
    pub fn node_screen_rect(&self, app: &App, i: usize) -> Option<Rect> {
        let r = self.node_rect(app, i)?;
        let (x0, y0) = self.to_screen(r.left as f64, r.top as f64);
        let (x1, y1) = self.to_screen(r.right as f64, r.bottom as f64);
        Some(Rect::new(
            x0.round() as i32,
            y0.round() as i32,
            x1.round() as i32,
            y1.round() as i32,
        ))
    }
    /// The route of edge `i` in graph coordinates.
    pub fn edge_route(&self, app: &App, i: usize) -> Option<Vec<(f64, f64)>> {
        self.scene(app)
            .routes
            .get(i)
            .cloned()
            .flatten()
            .map(|r| r.pts)
    }

    // ---- the view ----

    pub fn zoom(&self) -> f64 {
        self.zoom
    }
    /// Sets the zoom (within `MinZoom`..`MaxZoom`), keeping the middle of the
    /// view where it is.
    pub fn set_zoom(&mut self, z: f64) {
        let c = (
            self.ctl.width() as f64 / 2.0,
            self.ctl.height() as f64 / 2.0,
        );
        self.zoom_at(z / self.zoom, c);
    }
    pub fn min_zoom(&self) -> f64 {
        self.min_zoom
    }
    pub fn set_min_zoom(&mut self, v: f64) {
        self.min_zoom = v.clamp(0.01, 1.0);
        self.zoom_at(1.0, (0.0, 0.0));
    }
    pub fn max_zoom(&self) -> f64 {
        self.max_zoom
    }
    pub fn set_max_zoom(&mut self, v: f64) {
        self.max_zoom = v.clamp(1.0, 16.0);
        self.zoom_at(1.0, (0.0, 0.0));
    }
    /// Multiplies the zoom by `factor` round client point `at`.
    pub fn zoom_at(&mut self, factor: f64, at: (f64, f64)) {
        let z = (self.zoom * factor).clamp(self.min_zoom, self.max_zoom.max(self.min_zoom));
        let k = z / self.zoom;
        if (k - 1.0).abs() < 1e-12 {
            return;
        }
        self.pan = (
            at.0 - (at.0 - self.pan.0) * k,
            at.1 - (at.1 - self.pan.1) * k,
        );
        self.zoom = z;
        self.ctl.invalidate();
    }
    /// The graph point shown at the top-left of the control, in pixels of
    /// the view (`screen = graph * zoom + pan`).
    pub fn pan(&self) -> (f64, f64) {
        self.pan
    }
    pub fn set_pan(&mut self, x: f64, y: f64) {
        self.pan = (x, y);
        self.ctl.invalidate();
    }
    /// Client point to graph point.
    pub fn to_graph(&self, x: f64, y: f64) -> (f64, f64) {
        ((x - self.pan.0) / self.zoom, (y - self.pan.1) / self.zoom)
    }
    /// Graph point to client point.
    pub fn to_screen(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.zoom + self.pan.0, y * self.zoom + self.pan.1)
    }
    /// Zooms and pans so that the whole graph shows in `w` x `h`, centered,
    /// never larger than `max_zoom` (1 shows boxes at their size).
    pub fn fit_in(&mut self, scene: &Scene, w: i32, h: i32, max_zoom: f64) {
        let Some(b) = scene.bounds() else { return };
        let (gw, gh) = (b.width().max(1) as f64, b.height().max(1) as f64);
        let (aw, ah) = (
            (w - 2 * FIT_MARGIN).max(40) as f64,
            (h - 2 * FIT_MARGIN).max(40) as f64,
        );
        let z = (aw / gw)
            .min(ah / gh)
            .min(max_zoom)
            .clamp(self.min_zoom, self.max_zoom.max(self.min_zoom));
        self.zoom = z;
        self.pan = (
            (w as f64 - gw * z) / 2.0 - b.left as f64 * z,
            (h as f64 - gh * z) / 2.0 - b.top as f64 * z,
        );
        self.ctl.invalidate();
    }
    /// `FitToWindow`: the whole graph in the control.
    pub fn fit(&mut self, app: &App) {
        let s = self.scene(app);
        let (w, h) = (self.ctl.width(), self.ctl.height());
        self.fit_in(&s, w, h, 1.0);
        self.ctl.invalidate();
    }
    /// Pans (does not zoom) so that node `i` is inside the control.
    pub fn reveal(&mut self, app: &App, i: usize) {
        let Some(r) = self.node_screen_rect(app, i) else {
            return;
        };
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let (mut dx, mut dy) = (0, 0);
        if r.left < 8 {
            dx = 8 - r.left;
        } else if r.right > w - 8 {
            dx = w - 8 - r.right;
        }
        if r.top < 8 {
            dy = 8 - r.top;
        } else if r.bottom > h - 8 {
            dy = h - 8 - r.bottom;
        }
        if dx != 0 || dy != 0 {
            self.pan = (self.pan.0 + dx as f64, self.pan.1 + dy as f64);
            self.ctl.invalidate();
        }
    }
    fn view_changed(&mut self, app: &mut App) {
        self.ctl.invalidate();
        crate::fire!(self.on_view_change, app, self, &mut ());
    }

    // ---- selection ----

    /// The selected nodes, in the order they were selected.
    pub fn selected(&self) -> &[usize] {
        &self.selected
    }
    pub fn selected_edge(&self) -> Option<usize> {
        self.selected_edge
    }
    /// The first selected node.
    pub fn selected_node(&self) -> Option<usize> {
        self.selected.first().copied()
    }
    pub fn is_selected(&self, i: usize) -> bool {
        self.selected.contains(&i)
    }
    /// Selects nodes from code (no event).
    pub fn set_selected(&mut self, nodes: &[usize]) {
        let n = self.nodes.len();
        self.selected = nodes
            .iter()
            .copied()
            .filter(|i| *i < n)
            .fold(Vec::new(), |mut v, i| {
                if !v.contains(&i) {
                    v.push(i);
                }
                v
            });
        self.selected_edge = None;
        self.ctl.invalidate();
    }
    pub fn set_selected_edge(&mut self, edge: Option<usize>) {
        self.selected_edge = edge.filter(|e| *e < self.edges.len());
        self.selected.clear();
        self.ctl.invalidate();
    }
    /// Selects as a click does: `OnSelect` when it changed.
    pub fn select(&mut self, app: &mut App, nodes: Vec<usize>, edge: Option<usize>) {
        let count = if self.shows_sample() {
            0
        } else {
            self.nodes.len()
        };
        let nodes: Vec<usize> =
            nodes
                .into_iter()
                .filter(|i| *i < count)
                .fold(Vec::new(), |mut v, i| {
                    if !v.contains(&i) {
                        v.push(i);
                    }
                    v
                });
        let edge = edge.filter(|e| *e < self.edges.len());
        if nodes == self.selected && edge == self.selected_edge {
            return;
        }
        self.selected = nodes;
        self.selected_edge = edge;
        self.ctl.invalidate();
        let mut a = GraphSelectArgs {
            index: self.selected.first().map_or(-1, |i| *i as i32),
            edge: edge.map_or(-1, |e| e as i32),
            count: self.selected.len() as i32,
        };
        crate::fire!(self.on_select, app, self, &mut a);
    }
    pub fn select_all(&mut self, app: &mut App) {
        let all: Vec<usize> = (0..self.nodes.len())
            .filter(|i| self.nodes.get(*i).is_some_and(|n| n.visible))
            .collect();
        self.select(app, all, None);
    }

    // ---- hit testing ----

    /// What is at client point `x`, `y`: a node (and row) before an edge.
    pub fn hit_test(&self, app: &App, x: i32, y: i32) -> Option<GraphHit> {
        if self.shows_sample() {
            return None;
        }
        let (nodes, edges) = self.data();
        let font = self.font_for(app);
        let scene = self.scene_for(&nodes, &edges, app.metrics(), &font);
        self.hit_in(&scene, &nodes, app.metrics(), &font, x, y)
    }
    fn hit_in(
        &self,
        scene: &Scene,
        nodes: &[&GraphNode],
        m: &dyn TextMetrics,
        font: &Font,
        x: i32,
        y: i32,
    ) -> Option<GraphHit> {
        let (gx, gy) = self.to_graph(x as f64, y as f64);
        if let Some(i) = scene::node_at(scene, gx, gy) {
            let dims = Dims::new(m, font);
            return Some(GraphHit::Node {
                index: i,
                row: scene::row_at(scene, nodes, &dims, i, gy),
            });
        }
        scene::edge_at(scene, gx, gy, EDGE_REACH / self.zoom).map(GraphHit::Edge)
    }
    /// The node at client point `x`, `y`.
    pub fn node_at(&self, app: &App, x: i32, y: i32) -> Option<usize> {
        match self.hit_test(app, x, y) {
            Some(GraphHit::Node { index, .. }) => Some(index),
            _ => None,
        }
    }

    // ---- the minimap ----

    fn mini_rect(&self) -> Option<Rect> {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        if !self.show_minimap || w < 2 * (MINI_W + MINI_GAP) || h < 2 * (MINI_H + MINI_GAP) {
            return None;
        }
        Some(Rect::bounds(
            w - MINI_W - MINI_GAP,
            h - MINI_H - MINI_GAP,
            MINI_W,
            MINI_H,
        ))
    }
    /// The minimap's map: the graph and the visible part, scaled into its
    /// rectangle.  Returns (graph x of its left, graph y of its top, scale).
    fn mini_map(&self, scene: &Scene, r: Rect) -> (f64, f64, f64) {
        let (w, h) = (self.ctl.width() as f64, self.ctl.height() as f64);
        let (vx0, vy0) = self.to_graph(0.0, 0.0);
        let (vx1, vy1) = self.to_graph(w, h);
        let (mut l, mut t, mut rr, mut b) = (vx0, vy0, vx1, vy1);
        if let Some(g) = scene.bounds() {
            l = l.min(g.left as f64);
            t = t.min(g.top as f64);
            rr = rr.max(g.right as f64);
            b = b.max(g.bottom as f64);
        }
        let (cw, ch) = ((rr - l).max(1.0), (b - t).max(1.0));
        let k = ((r.width() - 8) as f64 / cw).min((r.height() - 8) as f64 / ch);
        // Centered in the rectangle.
        let ox = l - ((r.width() as f64 - cw * k) / 2.0) / k;
        let oy = t - ((r.height() as f64 - ch * k) / 2.0) / k;
        (ox, oy, k)
    }
    /// Centers the view on the minimap point `x`, `y` (client).
    fn mini_goto(&mut self, scene: &Scene, r: Rect, x: i32, y: i32) {
        let (ox, oy, k) = self.mini_map(scene, r);
        let (gx, gy) = (ox + (x - r.left) as f64 / k, oy + (y - r.top) as f64 / k);
        let (w, h) = (self.ctl.width() as f64, self.ctl.height() as f64);
        self.pan = (w / 2.0 - gx * self.zoom, h / 2.0 - gy * self.zoom);
        self.ctl.invalidate();
    }

    // ---- moving ----

    fn snap(&self, v: i32) -> i32 {
        let s = self.snap_to_grid;
        if s > 1 {
            ((v as f64 / s as f64).round() as i32) * s
        } else {
            v
        }
    }
    /// Moves the nodes `moves` (index, new x, new y) as a drag does: each
    /// asks `OnNodeMove`, which can change or refuse it.  Whether any moved.
    pub fn move_nodes(&mut self, app: &mut App, moves: &[(usize, i32, i32)]) -> bool {
        let mut any = false;
        for &(i, x, y) in moves {
            let Some(n) = self.nodes.get(i) else { continue };
            if (n.x, n.y) == (x, y) {
                continue;
            }
            let mut a = GraphNodeMoveArgs {
                index: i as i32,
                x,
                y,
                old_x: n.x,
                old_y: n.y,
                allow: true,
            };
            crate::fire!(self.on_node_move, app, self, &mut a);
            if a.allow
                && let Some(n) = self.nodes.get_mut(i)
            {
                n.x = a.x;
                n.y = a.y;
                any = true;
            }
        }
        self.ctl.invalidate();
        any
    }

    // ---- layout ----

    /// The options the published properties make.
    pub fn layout_options(&self) -> LayoutOptions {
        LayoutOptions {
            kind: self.layout_kind,
            direction: self.layout_direction,
            node_gap: self.node_gap,
            layer_gap: self.layer_gap,
            ..Default::default()
        }
    }
    /// Places every visible node by `o`: edges between visible nodes
    /// guide the layered, tree and force layouts, and nodes of a group stay
    /// together.  Hidden nodes keep their places.
    pub fn layout_with(&mut self, m: &dyn TextMetrics, font: &Font, o: &LayoutOptions) {
        let dims = Dims::new(m, font);
        let visible: Vec<usize> = (0..self.nodes.len())
            .filter(|i| self.nodes.get(*i).is_some_and(|n| n.visible))
            .collect();
        let mut ids: HashMap<&str, usize> = HashMap::new();
        for (k, i) in visible.iter().enumerate() {
            if let Some(n) = self.nodes.get(*i) {
                ids.entry(n.id.as_str()).or_insert(k);
            }
        }
        let sizes: Vec<Size> = visible
            .iter()
            .filter_map(|i| self.nodes.get(*i))
            .map(|n| dims.size(n, m, font))
            .collect();
        let edges: Vec<(usize, usize)> = self
            .edges
            .iter()
            .filter_map(|e| Some((*ids.get(e.from.as_str())?, *ids.get(e.to.as_str())?)))
            .collect();
        let mut group_ids: Vec<&str> = Vec::new();
        let groups: Vec<Option<usize>> = visible
            .iter()
            .filter_map(|i| self.nodes.get(*i))
            .map(|n| {
                if n.group.is_empty() {
                    return None;
                }
                Some(
                    group_ids
                        .iter()
                        .position(|g| *g == n.group)
                        .unwrap_or_else(|| {
                            group_ids.push(n.group.as_str());
                            group_ids.len() - 1
                        }),
                )
            })
            .collect();
        let mut roomy = *o;
        if let Some(cell) = m.character_cell().filter(|_| m.whole_cells()) {
            roomy.node_gap = roomy.node_gap.max(4 * cell.cx);
            roomy.layer_gap = roomy.layer_gap.max(3 * cell.cy);
        }
        let pos = layout::layout_grouped(&sizes, &edges, &groups, &roomy);
        for (k, i) in visible.iter().enumerate() {
            if let (Some(n), Some(p)) = (self.nodes.get_mut(*i), pos.get(k)) {
                n.x = p.x;
                n.y = p.y;
            }
        }
        self.ctl.invalidate();
    }
    /// [`GraphView::layout_with`] by the published layout properties, and the
    /// whole graph in view afterwards when `fit` is set.
    pub fn auto_layout(&mut self, app: &App, fit: bool) {
        let font = self.font_for(app);
        let o = self.layout_options();
        self.layout_with(app.metrics(), &font, &o);
        if fit {
            self.fit(app);
        }
    }

    // ---- files ----

    /// The graph as an SVG document.
    pub fn to_svg(&self, app: &App) -> String {
        let (nodes, edges) = self.data();
        let font = self.font_for(app);
        let scene = self.scene_for(&nodes, &edges, app.metrics(), &font);
        super::export::to_svg(
            &super::export::ExportSource {
                nodes: &nodes,
                edges: &edges,
                scene: &scene,
                font: &font,
                palette: Palette::light(),
            },
            app.metrics(),
        )
    }
    /// The graph as PNG bytes at `scale` times its size.
    pub fn to_png(&self, app: &App, scale: f64) -> Result<Vec<u8>, String> {
        let (nodes, edges) = self.data();
        let font = self.font_for(app);
        super::export::to_png(&nodes, &edges, &font, self.routing, Palette::light(), scale)
    }
    /// Writes the graph to `path`: SVG for `.svg`, else PNG.
    pub fn save_to_file(&self, app: &App, path: impl AsRef<std::path::Path>) -> Result<(), String> {
        let path = path.as_ref();
        let bytes = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
        {
            self.to_svg(app).into_bytes()
        } else {
            self.to_png(app, 2.0)?
        };
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
    }

    // ---- input helpers ----

    fn set_hot(&mut self, app: &mut App, hot: Option<GraphHit>) {
        if hot == self.hot {
            return;
        }
        self.hot = hot;
        self.ctl.invalidate();
        let cursor = match hot {
            Some(GraphHit::Node { index, .. })
                if !self.read_only && self.nodes.get(index).is_some_and(|n| n.movable) =>
            {
                Cursor::SizeAll
            }
            Some(_) => Cursor::HandPoint,
            None => Cursor::Default,
        };
        if self.ctl.cursor() != cursor {
            self.ctl.set_cursor(cursor);
        }
        let _ = app;
    }
    fn fire_node(&mut self, app: &mut App, dbl: bool, index: usize, row: Option<usize>) {
        let mut a = GraphNodeArgs {
            index: index as i32,
            row: row.map_or(-1, |r| r as i32),
        };
        if dbl {
            crate::fire!(self.on_node_dbl_click, app, self, &mut a);
        } else {
            crate::fire!(self.on_node_click, app, self, &mut a);
        }
    }
    /// The node nearest to `from` in a direction (`dx`, `dy` a unit step).
    fn neighbor(&self, scene: &Scene, from: usize, dx: i32, dy: i32) -> Option<usize> {
        let c = |r: Rect| {
            (
                (r.left + r.right) as f64 / 2.0,
                (r.top + r.bottom) as f64 / 2.0,
            )
        };
        let (fx, fy) = c(scene.rects.get(from).copied().flatten()?);
        scene
            .rects
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != from)
            .filter_map(|(i, r)| r.map(|r| (i, c(r))))
            .filter_map(|(i, (x, y))| {
                let (ax, ay) = (
                    (x - fx) * dx as f64 + (y - fy) * dy as f64,
                    (x - fx) * dy as f64 - (y - fy) * dx as f64,
                );
                // In the forward cone of about 63 degrees each side.
                (ax > 0.0 && ay.abs() <= ax * 2.0).then_some((i, ax + ay.abs() * 0.5))
            })
            .min_by(|a, b| {
                a.1.partial_cmp(&b.1)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then(a.0.cmp(&b.0))
            })
            .map(|(i, _)| i)
    }
}

crate::impl_component!(GraphView, class = "GraphView", control = ctl);
impl Component for GraphView {}

impl Control for GraphView {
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
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        self.down_at = Point::new(args.x, args.y);
        let shows_sample = self.shows_sample();
        if args.button == MouseButton::Middle {
            self.drag = Some(Drag::Pan {
                x0: args.x,
                y0: args.y,
                pan: self.pan,
                moved: false,
            });
            return;
        }
        if args.button != MouseButton::Left || shows_sample {
            return;
        }
        let scene = self.scene(app);
        if let Some(r) = self.mini_rect()
            && r.contains(Point::new(args.x, args.y))
        {
            self.drag = Some(Drag::Mini);
            self.mini_goto(&scene, r, args.x, args.y);
            return;
        }
        let multi = self.multi_select
            && (args.shift.contains(ShiftKey::Ctrl) || args.shift.contains(ShiftKey::Shift));
        let hit = {
            let (nodes, _) = self.data();
            let font = self.font_for(app);
            self.hit_in(&scene, &nodes, app.metrics(), &font, args.x, args.y)
        };
        match hit {
            Some(GraphHit::Node { index, .. }) => {
                let mut sel = self.selected.clone();
                if multi {
                    if let Some(p) = sel.iter().position(|s| *s == index) {
                        sel.remove(p);
                    } else {
                        sel.push(index);
                    }
                } else if !sel.contains(&index) {
                    sel = vec![index];
                }
                let keep_drag = sel.contains(&index);
                self.select(app, sel, None);
                if keep_drag && !self.read_only && self.nodes.get(index).is_some_and(|n| n.movable)
                {
                    self.drag = Some(Drag::Nodes {
                        anchor: index,
                        x0: args.x,
                        y0: args.y,
                        dx: 0,
                        dy: 0,
                        moved: false,
                    });
                }
            }
            Some(GraphHit::Edge(e)) => {
                self.select(app, Vec::new(), Some(e));
                let mut a = GraphEdgeArgs { index: e as i32 };
                crate::fire!(self.on_edge_click, app, self, &mut a);
            }
            None => {
                if args.shift.contains(ShiftKey::Shift) && self.multi_select {
                    self.drag = Some(Drag::Marquee {
                        x0: args.x,
                        y0: args.y,
                        x1: args.x,
                        y1: args.y,
                        add: args.shift.contains(ShiftKey::Ctrl),
                    });
                } else {
                    if !multi {
                        self.select(app, Vec::new(), None);
                    }
                    self.drag = Some(Drag::Pan {
                        x0: args.x,
                        y0: args.y,
                        pan: self.pan,
                        moved: false,
                    });
                }
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        self.pointer = Point::new(args.x, args.y);
        match self.drag.clone() {
            Some(Drag::Nodes {
                anchor,
                x0,
                y0,
                moved,
                ..
            }) => {
                let moved = moved || (args.x - x0).abs() >= SLOP || (args.y - y0).abs() >= SLOP;
                let (mut dx, mut dy) = (
                    ((args.x - x0) as f64 / self.zoom).round() as i32,
                    ((args.y - y0) as f64 / self.zoom).round() as i32,
                );
                if let Some(n) = self.nodes.get(anchor) {
                    dx = self.snap(n.x + dx) - n.x;
                    dy = self.snap(n.y + dy) - n.y;
                }
                self.drag = Some(Drag::Nodes {
                    anchor,
                    x0,
                    y0,
                    dx,
                    dy,
                    moved,
                });
                self.ctl.invalidate();
            }
            Some(Drag::Pan { x0, y0, pan, moved }) => {
                let moved = moved || (args.x - x0).abs() >= SLOP || (args.y - y0).abs() >= SLOP;
                if moved {
                    self.pan = (pan.0 + (args.x - x0) as f64, pan.1 + (args.y - y0) as f64);
                    self.ctl.invalidate();
                }
                self.drag = Some(Drag::Pan { x0, y0, pan, moved });
            }
            Some(Drag::Marquee { x0, y0, add, .. }) => {
                self.drag = Some(Drag::Marquee {
                    x0,
                    y0,
                    x1: args.x,
                    y1: args.y,
                    add,
                });
                self.ctl.invalidate();
            }
            Some(Drag::Mini) => {
                if let Some(r) = self.mini_rect() {
                    let scene = self.scene(app);
                    self.mini_goto(&scene, r, args.x, args.y);
                }
            }
            None => {
                let hot = if self.shows_sample() {
                    None
                } else {
                    let (nodes, _) = self.data();
                    let scene = self.scene(app);
                    let font = self.font_for(app);
                    let over_mini = self
                        .mini_rect()
                        .is_some_and(|r| r.contains(Point::new(args.x, args.y)));
                    if over_mini {
                        None
                    } else {
                        self.hit_in(&scene, &nodes, app.metrics(), &font, args.x, args.y)
                    }
                };
                let tip_moves = hot.is_some() && self.hint_of(hot).is_some();
                self.set_hot(app, hot);
                if tip_moves {
                    self.ctl.invalidate();
                }
            }
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        match self.drag.take() {
            Some(Drag::Nodes {
                anchor,
                dx,
                dy,
                moved,
                ..
            }) => {
                if moved {
                    let moves: Vec<(usize, i32, i32)> = self
                        .selected
                        .iter()
                        .filter_map(|i| {
                            self.nodes
                                .get(*i)
                                .filter(|n| n.movable)
                                .map(|n| (*i, n.x + dx, n.y + dy))
                        })
                        .collect();
                    self.move_nodes(app, &moves);
                } else {
                    let row = {
                        let (nodes, _) = self.data();
                        let scene = self.scene(app);
                        let font = self.font_for(app);
                        match self.hit_in(&scene, &nodes, app.metrics(), &font, args.x, args.y) {
                            Some(GraphHit::Node { row, .. }) => row,
                            _ => None,
                        }
                    };
                    self.fire_node(app, false, anchor, row);
                }
                self.ctl.invalidate();
            }
            Some(Drag::Pan { moved, .. }) => {
                if moved {
                    self.view_changed(app);
                }
            }
            Some(Drag::Marquee {
                x0,
                y0,
                x1,
                y1,
                add,
            }) => {
                let (ax, ay) = self.to_graph(x0.min(x1) as f64, y0.min(y1) as f64);
                let (bx, by) = self.to_graph(x0.max(x1) as f64, y0.max(y1) as f64);
                let scene = self.scene(app);
                let mut sel: Vec<usize> = if add {
                    self.selected.clone()
                } else {
                    Vec::new()
                };
                for (i, r) in scene.rects.iter().enumerate() {
                    if let Some(r) = r
                        && (r.left as f64) < bx
                        && (r.right as f64) > ax
                        && (r.top as f64) < by
                        && (r.bottom as f64) > ay
                        && !sel.contains(&i)
                    {
                        sel.push(i);
                    }
                }
                self.select(app, sel, None);
                self.ctl.invalidate();
            }
            Some(Drag::Mini) => self.view_changed(app),
            None => {}
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.drag.is_none() {
            self.set_hot(app, None);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        args.handled = true;
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let zooms = match self.wheel {
            GraphWheel::Zoom => true,
            GraphWheel::Scroll => ctrl,
        };
        if zooms {
            let f = if args.delta > 0 { 1.15 } else { 1.0 / 1.15 };
            self.zoom_at(f, (args.pos.x as f64, args.pos.y as f64));
        } else if args.shift.contains(ShiftKey::Shift) {
            self.pan.0 += args.delta.signum() as f64 * 60.0;
        } else {
            self.pan.1 += args.delta.signum() as f64 * 60.0;
        }
        self.view_changed(app);
    }
    fn mouse_wheel_horz(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            args.handled = true;
            self.pan.0 -= args.delta.signum() as f64 * 60.0;
            self.view_changed(app);
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if self.shows_sample() {
            return;
        }
        let (x, y) = (self.down_at.x, self.down_at.y);
        if let Some(GraphHit::Node { index, row }) = self.hit_test(app, x, y) {
            self.fire_node(app, true, index, row);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let shift = args.shift.contains(ShiftKey::Shift);
        let center = (
            self.ctl.width() as f64 / 2.0,
            self.ctl.height() as f64 / 2.0,
        );
        match key {
            VirtualKey::OEM_PLUS | VirtualKey(0x6B) => {
                args.key = None;
                self.zoom_at(1.25, center);
                self.view_changed(app);
            }
            VirtualKey::OEM_MINUS | VirtualKey(0x6D) => {
                args.key = None;
                self.zoom_at(0.8, center);
                self.view_changed(app);
            }
            VirtualKey::HOME | VirtualKey(0x30) => {
                args.key = None;
                self.fit(app);
                self.view_changed(app);
            }
            VirtualKey::ESCAPE => {
                if self.drag.take().is_some() {
                    args.key = None;
                    self.ctl.invalidate();
                } else if !self.selected.is_empty() || self.selected_edge.is_some() {
                    args.key = None;
                    self.select(app, Vec::new(), None);
                }
            }
            VirtualKey(0x41) if ctrl && self.multi_select => {
                args.key = None;
                self.select_all(app);
            }
            VirtualKey::RETURN | VirtualKey::SPACE => {
                if let Some(i) = self.selected.first().copied() {
                    args.key = None;
                    self.fire_node(app, true, i, None);
                }
            }
            VirtualKey::LEFT | VirtualKey::RIGHT | VirtualKey::UP | VirtualKey::DOWN => {
                args.key = None;
                let (dx, dy) = match key {
                    VirtualKey::LEFT => (-1, 0),
                    VirtualKey::RIGHT => (1, 0),
                    VirtualKey::UP => (0, -1),
                    _ => (0, 1),
                };
                if ctrl && !self.selected.is_empty() {
                    // Move the selection one grid step (8 units without a grid).
                    if self.read_only {
                        return;
                    }
                    let step = if self.snap_to_grid > 1 {
                        self.snap_to_grid
                    } else {
                        8
                    };
                    let moves: Vec<(usize, i32, i32)> = self
                        .selected
                        .iter()
                        .filter_map(|i| {
                            self.nodes
                                .get(*i)
                                .filter(|n| n.movable)
                                .map(|n| (*i, n.x + dx * step, n.y + dy * step))
                        })
                        .collect();
                    self.move_nodes(app, &moves);
                    return;
                }
                let scene = self.scene(app);
                match self.selected.first().copied() {
                    Some(from) => {
                        if let Some(to) = self.neighbor(&scene, from, dx, dy) {
                            let mut sel = if shift && self.multi_select {
                                self.selected.clone()
                            } else {
                                Vec::new()
                            };
                            sel.retain(|s| *s != to);
                            sel.insert(0, to);
                            self.select(app, sel, None);
                            self.reveal(app, to);
                        }
                    }
                    None => {
                        self.pan = (self.pan.0 - dx as f64 * 40.0, self.pan.1 - dy as f64 * 40.0);
                        self.view_changed(app);
                    }
                }
            }
            _ => {}
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        *self.last_font.borrow_mut() = Some(info.font.clone());
        let (nodes, edges) = self.data();
        if c.character_cell().is_some() && !c.raster_cells() {
            c.fill_rect(info.client, info.color);
            let text = if info.enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            };
            let mut y = 0;
            for (i, n) in nodes.iter().enumerate() {
                let mark = if self.selected.contains(&i) { ">" } else { " " };
                c.text_out(
                    Point::new(0, y),
                    &format!("{mark}[{}]", n.label()),
                    &info.font,
                    text,
                );
                y += c.text_height(&info.font);
                for e in edges.iter().filter(|e| e.from == n.id) {
                    c.text_out(Point::new(2, y), &format!("-> {}", e.to), &info.font, text);
                    y += c.text_height(&info.font);
                }
            }
            return;
        }
        let scene = self.scene_for(&nodes, &edges, c, &info.font);
        let dims = Dims::new(c, &info.font);
        let sample_on = self.shows_sample();
        let (hot_node, hot_edge) = match self.hot {
            Some(GraphHit::Node { index, .. }) if info.enabled => (Some(index), None),
            Some(GraphHit::Edge(e)) if info.enabled => (None, Some(e)),
            _ => (None, None),
        };
        let pal = Palette::themed();
        let o = PaintOpts {
            zoom: self.zoom,
            pan: self.pan,
            palette: pal,
            selected: if sample_on { &[] } else { &self.selected },
            selected_edge: self.selected_edge,
            hot_node,
            hot_edge,
            area: info.client,
            background: true,
            grid: if self.show_grid {
                if self.snap_to_grid > 1 {
                    self.snap_to_grid
                } else {
                    16
                }
            } else {
                0
            },
        };
        scene::paint(c, &nodes, &edges, &scene, &dims, &info.font, &o);
        // The rubber band.
        if let Some(Drag::Marquee { x0, y0, x1, y1, .. }) = self.drag {
            let r = Rect::new(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
            c.fill_rect(r, crate::graphics::blend_colors(pal.back, pal.accent, 0.12));
            c.frame_rect(r, pal.accent);
        }
        if nodes.is_empty() {
            c.text_out(Point::new(12, 12), "Nothing to show.", &info.font, pal.dim);
        }
        if let Some(r) = self.mini_rect() {
            self.paint_mini(c, &scene, r, &pal);
        }
        self.paint_tip(c, info, &pal);
        if self.selected.is_empty()
            && self.selected_edge.is_none()
            && crate::visuals::focus_visible(info)
        {
            crate::visuals::draw_focus_ring(c, info.client, 0);
        }
    }
}

impl GraphView {
    /// The text floating beside the pointer over `hit`.
    fn hint_of(&self, hit: Option<GraphHit>) -> Option<&str> {
        let h = match hit? {
            GraphHit::Node { index, .. } => self.nodes.get(index).map(|n| n.hint.as_str())?,
            GraphHit::Edge(e) => self.edges.get(e).map(|e| e.hint.as_str())?,
        };
        (!h.is_empty()).then_some(h)
    }
    fn paint_tip(&self, c: &mut dyn Canvas, info: &PaintInfo, pal: &Palette) {
        if self.drag.is_some() {
            return;
        }
        let Some(text) = self.hint_of(self.hot) else {
            return;
        };
        let lines: Vec<&str> = text.lines().collect();
        let th = c.text_height(&info.font) + 2;
        let w = lines
            .iter()
            .map(|l| c.text_width(l, &info.font))
            .max()
            .unwrap_or(0)
            + 12;
        let h = lines.len() as i32 * th + 8;
        let area = info.client;
        let (px, py) = (self.pointer.x, self.pointer.y);
        let x = (px + 14).min(area.right - w - 2).max(area.left + 2);
        let y = if py + 20 + h > area.bottom {
            (py - h - 6).max(area.top + 2)
        } else {
            py + 20
        };
        let r = Rect::new(x, y, x + w, y + h);
        c.fill_rect(
            r,
            crate::graphics::themed_color(
                Color::Rgb(255, 255, 225),
                Color::WINDOW,
                Color::WINDOW_TEXT,
                0.12,
            ),
        );
        c.frame_rect(r, pal.border);
        for (k, l) in lines.iter().enumerate() {
            c.text_out(
                Point::new(x + 6, y + 4 + k as i32 * th),
                l,
                &info.font,
                pal.text,
            );
        }
    }
    fn paint_mini(&self, c: &mut dyn Canvas, scene: &Scene, r: Rect, pal: &Palette) {
        c.fill_rect(r, pal.card);
        c.frame_rect(r, pal.border);
        let (ox, oy, k) = self.mini_map(scene, r);
        let to = |x: f64, y: f64| {
            (
                r.left + ((x - ox) * k).round() as i32,
                r.top + ((y - oy) * k).round() as i32,
            )
        };
        let state = crate::graphics::save_state(c);
        crate::graphics::intersect_clip_rect(c, r.inflate(-1, -1));
        let (nodes, _) = self.data();
        for (i, g) in scene.rects.iter().enumerate() {
            let Some(g) = g else { continue };
            let (a, b) = (
                to(g.left as f64, g.top as f64),
                to(g.right as f64, g.bottom as f64),
            );
            let fill = nodes
                .get(i)
                .filter(|n| n.fill != Color::DEFAULT)
                .map_or(pal.border, |n| n.fill);
            let fill = if self.selected.contains(&i) {
                pal.accent
            } else {
                fill
            };
            c.fill_rect(
                Rect::new(a.0, a.1, b.0.max(a.0 + 2), b.1.max(a.1 + 2)),
                fill,
            );
        }
        let (vx0, vy0) = self.to_graph(0.0, 0.0);
        let (vx1, vy1) = self.to_graph(self.ctl.width() as f64, self.ctl.height() as f64);
        let (a, b) = (to(vx0, vy0), to(vx1, vy1));
        c.frame_rect(Rect::new(a.0, a.1, b.0, b.1), pal.accent);
        crate::graphics::restore_state(c, state);
    }
}

crate::published! {
    impl GraphView {
        @base ctl;
        Nodes: Collection (nodes);
        Edges: Collection (edges);
        Zoom: Float { get(s) s.zoom; set(s, v) { let v: f64 = v; s.set_zoom(v); }; }
        MinZoom: Float { get(s) s.min_zoom; set(s, v) { let v: f64 = v; s.set_min_zoom(v); }; }
        MaxZoom: Float { get(s) s.max_zoom; set(s, v) { let v: f64 = v; s.set_max_zoom(v); }; }
        Routing: Ident (routing, set_routing);
        LayoutKind: Ident (layout_kind, set_layout_kind);
        LayoutDirection: Ident (layout_direction, set_layout_direction);
        NodeGap: Int (node_gap, set_node_gap);
        LayerGap: Int (layer_gap, set_layer_gap);
        SnapToGrid: Int (snap_to_grid, set_snap_to_grid);
        ShowGrid: Bool (show_grid, set_show_grid);
        ShowMinimap: Bool (show_minimap, set_show_minimap);
        ReadOnly: Bool (read_only, set_read_only);
        MultiSelect: Bool (multi_select, set_multi_select);
        WheelAction: Ident (wheel, set_wheel);
        #[nostore] ItemIndex: Int { get(s) s.selected.first().map_or(-1, |i| *i as i64); set(s, v) { let v: i64 = v; match usize::try_from(v) { Ok(i) => s.set_selected(&[i]), Err(_) => s.set_selected(&[]) } }; }
        OnSelect: Event (on_select);
        OnNodeMove: Event (on_node_move);
        OnNodeClick: Event (on_node_click);
        OnNodeDblClick: Event (on_node_dbl_click);
        OnEdgeClick: Event (on_edge_click);
        OnViewChange: Event (on_view_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<GraphView>();
    crate::event::register_args_type::<GraphSelectArgs>("ccl::graphview::GraphSelectArgs");
    crate::event::register_args_type::<GraphNodeArgs>("ccl::graphview::GraphNodeArgs");
    crate::event::register_args_type::<GraphEdgeArgs>("ccl::graphview::GraphEdgeArgs");
    crate::event::register_args_type::<GraphNodeMoveArgs>("ccl::graphview::GraphNodeMoveArgs");
    #[cfg(feature = "accessibility")]
    register_accessibility();
}

#[cfg(feature = "accessibility")]
fn register_accessibility() {
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
        set_class_accessible_items,
    };
    use crate::access::{AccessibleRole as R, set_class_accessible_info};
    set_class_accessible_info::<GraphView>(|g, _app, info| {
        info.role = R::List;
        if info.description.is_empty() && !g.nodes.is_empty() {
            info.description = format!("{} nodes, {} edges", g.nodes.len(), g.edges.len());
        }
        if let Some(i) = g.selected.first().and_then(|i| g.nodes.get(*i)) {
            info.value = Some(i.label().to_string());
        }
        info.states.read_only = g.read_only;
    });
    set_class_accessible_items::<GraphView>(|g, app, out| {
        let scene = g.scene(app);
        for (i, n) in g.nodes.iter().enumerate().take(500) {
            let Some(r) = scene.rects.get(i).copied().flatten() else {
                continue;
            };
            let (x0, y0) = g.to_screen(r.left as f64, r.top as f64);
            let (x1, y1) = g.to_screen(r.right as f64, r.bottom as f64);
            let bounds = Rect::new(
                x0.round() as i32,
                y0.round() as i32,
                x1.round() as i32,
                y1.round() as i32,
            );
            let mut it = AccessibleItem::new(i as u32, R::ListItem, n.label().to_string())
                .with_bounds(bounds)
                .with_actions(AccessActions::CLICK | AccessActions::SCROLL_INTO_VIEW)
                .selected(g.selected.contains(&i));
            it.description = if n.hint.is_empty() {
                n.rows
                    .iter()
                    .map(|r| r.text.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            } else {
                n.hint.clone()
            };
            it.states.focused = g.selected.first() == Some(&i);
            out.push(it);
        }
    });
    set_class_accessible_action::<GraphView>(|g, app, item, a| {
        let i = item? as usize;
        match a {
            AccessAction::Click => {
                g.select(app, vec![i], None);
                Some(true)
            }
            AccessAction::ScrollIntoView => {
                g.reveal(app, i);
                Some(true)
            }
            _ => Some(false),
        }
    });
}
