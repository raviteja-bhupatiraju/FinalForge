//! The diagram view: a custom-drawn control that paints a [`Scene`] in UML
//! notation (class boxes with stereotypes and compartments, visibility
//! marks, composition and aggregation diamonds, realization triangles,
//! multiplicities, module packages, call boxes) and lets the user select,
//! drag, pan and zoom.  It only presents and asks: navigation, edits and
//! saving the layout are the IDE's, through its events.

use ccl::app::App;
use ccl::controls::*;
use ccl::event::Event;
use ccl::graphics::{Canvas, PenStyle, fit_text};
use ccl::messages::*;
use ccl::types::*;

use super::diagram::DiagramKind;
use super::links::{self, LinkPaint, RowRef};
use super::scene::{self, CodeRef, EdgeKind, MemberRef, NodeKind, Scene};
use crate::model::TypeKind;

/// What an event is about: a box (and a row of it), where.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiagramHitArgs {
    pub node: Option<usize>,
    pub key: Option<String>,
    pub member: Option<MemberRef>,
    pub at: Option<CodeRef>,
    /// Client coordinates.
    pub pos: Point,
    /// The row hit (compartment, row) and its port.
    pub row: Option<(usize, usize)>,
    pub port: Option<String>,
    /// A line hit (links diagrams): its index and key.
    pub edge: Option<usize>,
    pub edge_key: Option<String>,
}

/// A line dragged from one row to another (links diagrams): the boxes'
/// keys and the rows' ports, as dragged (from where the drag started).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiagramLinkArgs {
    pub from_key: String,
    pub from_port: String,
    pub to_key: String,
    pub to_port: String,
}

/// What happened to a line (links diagrams).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeAction {
    /// Clicked: selected (or the selection cleared: no edge).
    #[default]
    Select,
    /// Double clicked, or Enter.
    Activate,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiagramEdgeArgs {
    pub action: EdgeAction,
    pub edge: Option<usize>,
    pub key: Option<String>,
}

/// Whether a line dragged out of row `from` may end at row `to`.
pub type LinkFilter = fn(&Scene, RowRef, RowRef) -> bool;

/// A key command for the IDE (`hide`, `delete`, `rename`, `insert`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiagramCommandArgs {
    pub command: String,
    pub keys: Vec<String>,
    /// The selected line's key (links diagrams).
    pub edge: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Drag {
    /// The button is down on a box; a move starts past a few pixels.
    Pending {
        start: Point,
    },
    Moving {
        start: Point,
        origins: Vec<(usize, Point)>,
    },
    Pan {
        start: Point,
        scroll: Point,
    },
    Band {
        start: Point,
        cur: Point,
    },
    /// A line out of a row (links diagrams), to the row it would end at.
    Link {
        from: RowRef,
        start: Point,
        cur: Point,
        snap: Option<RowRef>,
        moved: bool,
    },
}

pub struct DiagramView {
    pub ctl: ControlBase,
    scene: Scene,
    zoom: f64,
    /// The diagram point at the top-left of the view (zoomed pixels).
    scroll: Point,
    selected: Vec<usize>,
    hover: Option<(usize, Option<(usize, usize)>)>,
    drag: Option<Drag>,
    last_mouse: Point,
    /// Shown when there is nothing to draw ("Reading the project...").
    pub message: String,
    /// Double click, Ctrl+click or Enter: go to the code.
    pub on_activate: Event<DiagramHitArgs>,
    /// A right click.
    pub on_context: Event<DiagramHitArgs>,
    /// Boxes moved, the selection or the zoom changed (to remember).
    pub on_changed: Event<()>,
    /// Delete, Shift+Delete, F2, Insert.
    pub on_command: Event<DiagramCommandArgs>,
    /// Links diagrams: rows are dragged to rows to link them, lines are
    /// selected, boxes move by their headers.
    pub links: bool,
    /// Which rows a dragged line can end at (links diagrams; any other
    /// row with a port when not set).
    pub link_filter: Option<LinkFilter>,
    selected_edge: Option<usize>,
    hover_edge: Option<usize>,
    /// A row was dragged onto another.
    pub on_link: Event<DiagramLinkArgs>,
    /// A line was selected or activated.
    pub on_edge: Event<DiagramEdgeArgs>,
    /// Links diagrams: whether a row starts a line when dragged (`false`:
    /// a box moves by any part of it, as in the Data Diagram).
    pub row_drag: bool,
    /// Backspace deletes like Delete (the Query Designer).
    pub backspace_deletes: bool,
    /// Same-box and Alt drags of a row fire `on_reorder` / `on_reattach` instead of `on_link`.
    pub row_gestures: bool,
    /// A row dragged onto another row of its own box (`from_port` to `to_port`): move it there.
    pub on_reorder: Event<DiagramLinkArgs>,
    /// Alt+drag of a row onto another box's row: the lines at the first move to the second.
    pub on_reattach: Event<DiagramLinkArgs>,
    zoom_told: Option<std::time::Instant>,
    zoom_pending: bool,
    /// The filter box's text: boxes that do not match are washed out.
    filter: String,
    /// The legend (relations, marks) is drawn over the view.
    legend: bool,
    /// The line under the pointer in a class, module or call diagram.
    tip_edge: Option<usize>,
    /// Outlines of boxes about to be dropped on the diagram (diagram
    /// coordinates, with the name each stands for); see [`Self::set_drop_ghosts`].
    ghosts: Vec<(Rect, String)>,
}

impl std::fmt::Debug for DiagramView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DiagramView({} nodes)", self.scene.nodes.len())
    }
}

impl Default for DiagramView {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(400, 300);
        ctl.tab_stop = true;
        ctl.color = Color::Rgb(250, 251, 253);
        ctl.parent_color = false;
        DiagramView {
            ctl,
            scene: Scene::default(),
            zoom: 1.0,
            scroll: Point::new(-24, -24),
            selected: Vec::new(),
            hover: None,
            drag: None,
            last_mouse: Point::new(0, 0),
            message: String::new(),
            on_activate: Event::new(),
            on_context: Event::new(),
            on_changed: Event::new(),
            on_command: Event::new(),
            links: false,
            link_filter: None,
            selected_edge: None,
            hover_edge: None,
            on_link: Event::new(),
            on_edge: Event::new(),
            row_drag: true,
            backspace_deletes: false,
            row_gestures: false,
            on_reorder: Event::new(),
            on_reattach: Event::new(),
            zoom_told: None,
            zoom_pending: false,
            filter: String::new(),
            legend: false,
            tip_edge: None,
            ghosts: Vec::new(),
        }
    }
}

pub const MIN_ZOOM: f64 = 0.2;
/// Below this zoom the box under the pointer is named in a tooltip.
const TIP_ZOOM: f64 = 0.5;
pub const MAX_ZOOM: f64 = 3.0;

/// The colors of the drawing.
pub mod colors {
    use ccl::types::Color;
    pub const BACK: Color = Color::Rgb(250, 251, 253);
    pub const GRID: Color = Color::Rgb(240, 242, 246);
    pub const BORDER: Color = Color::Rgb(112, 122, 142);
    pub const TEXT: Color = Color::Rgb(28, 32, 40);
    pub const DIM: Color = Color::Rgb(120, 126, 138);
    pub const EDGE: Color = Color::Rgb(96, 106, 124);
    pub const ALERT: Color = Color::Rgb(206, 48, 48);
    pub const ACCENT: Color = Color::Rgb(0, 112, 210);
    pub const SHADOW: Color = Color::Rgb(226, 229, 235);
    pub const GROUP: Color = Color::Rgb(182, 190, 204);
    pub const GROUP_FILL: Color = Color::Rgb(244, 246, 250);
    pub const HOVER: Color = Color::Rgb(232, 242, 254);
    pub const PUBLIC: Color = Color::Rgb(22, 140, 72);
    pub const PACKAGE: Color = Color::Rgb(40, 100, 200);
    pub const PRIVATE: Color = Color::Rgb(196, 60, 52);
    pub const PROTECTED: Color = Color::Rgb(190, 120, 10);
}

/// The header color of a box.
pub fn header_color(kind: NodeKind, focus: bool) -> Color {
    match kind {
        NodeKind::Type(TypeKind::Struct) => ccl::styles::adapt(Color::Rgb(224, 235, 251)),
        NodeKind::Type(TypeKind::Enum) => ccl::styles::adapt(Color::Rgb(223, 243, 230)),
        NodeKind::Type(TypeKind::Trait) => ccl::styles::adapt(Color::Rgb(237, 229, 251)),
        NodeKind::Type(TypeKind::Union) => ccl::styles::adapt(Color::Rgb(251, 239, 220)),
        NodeKind::Type(TypeKind::Alias) => ccl::styles::adapt(Color::Rgb(236, 237, 240)),
        NodeKind::Module => ccl::styles::adapt(Color::Rgb(251, 243, 222)),
        NodeKind::Crate => ccl::styles::adapt(Color::Rgb(246, 230, 205)),
        NodeKind::Function if focus => ccl::styles::adapt(Color::Rgb(255, 232, 170)),
        NodeKind::Function => ccl::styles::adapt(Color::Rgb(255, 248, 222)),
        NodeKind::Data | NodeKind::Source | NodeKind::Component => links::header_color(kind),
        NodeKind::Table | NodeKind::View | NodeKind::Query => {
            super::erd_paint::header_color(kind, false)
        }
    }
}

pub fn mark_color(mark: char) -> Color {
    match mark {
        '+' => ccl::styles::adapt(colors::PUBLIC),
        '~' => ccl::styles::adapt(colors::PACKAGE),
        '#' => ccl::styles::adapt(colors::PROTECTED),
        _ => ccl::styles::adapt(colors::PRIVATE),
    }
}

/// Draws `scene` on `c` at zoom `z`, with the diagram point `scroll` at the
/// canvas's top-left; `selected` and `hover` as the view shows them.  The
/// PNG export uses it too.
pub fn paint_scene(
    c: &mut dyn Canvas,
    s: &Scene,
    z: f64,
    scroll: Point,
    selected: &[usize],
    hover: Option<(usize, Option<(usize, usize)>)>,
    view: Rect,
) {
    paint_scene_ex(
        c,
        s,
        z,
        scroll,
        selected,
        hover,
        view,
        &LinkPaint::default(),
    );
}

/// [`paint_scene`] with a links diagram's selected line, hovered line and
/// a line being dragged.
#[allow(clippy::too_many_arguments)]
pub fn paint_scene_ex(
    c: &mut dyn Canvas,
    s: &Scene,
    z: f64,
    scroll: Point,
    selected: &[usize],
    hover: Option<(usize, Option<(usize, usize)>)>,
    view: Rect,
    extra: &LinkPaint,
) {
    if s.kind == DiagramKind::Bindings {
        links::paint(c, s, z, scroll, selected, hover, view, extra);
        return;
    }
    if s.kind == DiagramKind::Erd {
        super::erd_paint::paint(c, s, z, scroll, selected, hover, view, extra);
        return;
    }
    let tp = |p: Point| {
        Point::new(
            (p.x as f64 * z).round() as i32 - scroll.x,
            (p.y as f64 * z).round() as i32 - scroll.y,
        )
    };
    let tr = |r: Rect| {
        let a = tp(Point::new(r.left, r.top));
        let b = tp(Point::new(r.right, r.bottom));
        Rect::new(a.x, a.y, b.x, b.y)
    };
    let zi = |v: i32| ((v as f64) * z).round() as i32;
    let fsize = ((scene::FONT_SIZE as f64) * z).round().max(4.0) as i32;
    let f = scene::font(fsize);
    let fb = scene::bold(fsize);
    let fs = scene::small(fsize);
    let visible = |r: Rect| !r.intersect(&view.inflate(40, 40)).is_empty();
    // Module frames: a package with its name on a tab.
    for (title, members) in &s.groups {
        let r = tr(s.group_rect(members));
        if !visible(r) {
            continue;
        }
        let tab_w = c.text_width(title, &fb) + zi(16);
        let tab_h = zi(super::layout::GROUP_TITLE);
        c.fill_rect(
            Rect::new(r.left, r.top + tab_h, r.right, r.bottom),
            ccl::styles::adapt(colors::GROUP_FILL),
        );
        c.fill_rect(
            Rect::new(r.left, r.top, r.left + tab_w, r.top + tab_h + 1),
            ccl::styles::adapt(Color::Rgb(232, 236, 243)),
        );
        c.frame_rect(
            Rect::new(r.left, r.top, r.left + tab_w, r.top + tab_h + 1),
            ccl::styles::adapt(colors::GROUP),
        );
        c.frame_rect(
            Rect::new(r.left, r.top + tab_h, r.right, r.bottom),
            ccl::styles::adapt(colors::GROUP),
        );
        c.text_rect(
            Rect::new(r.left + zi(8), r.top, r.left + tab_w, r.top + tab_h),
            title,
            &fb,
            ccl::styles::adapt(colors::DIM),
            Alignment::LeftJustify,
            TextLayout::Center,
        );
    }
    // Edges under the boxes.  Labels that would land on another label move
    // down until they are clear of it.
    let placed: std::cell::RefCell<Vec<Rect>> = std::cell::RefCell::new(Vec::new());
    let clear = |p: Point, w: i32, h: i32| -> Point {
        let mut p = p;
        let mut placed = placed.borrow_mut();
        for _ in 0..8 {
            let r = Rect::new(p.x - 1, p.y, p.x + w + 1, p.y + h);
            if placed.iter().any(|q| !r.intersect(q).is_empty()) {
                p.y += h;
            } else {
                break;
            }
        }
        placed.push(Rect::new(p.x, p.y, p.x + w, p.y + h));
        p
    };
    let routes = s.routes();
    let near = |i: usize| selected.contains(&i) || hover.is_some_and(|h| h.0 == i);
    // Boxes and lines outside the selection's neighborhood (or the filter's
    // matches) are washed out.
    let is_faded = |i: usize| extra.faded.is_some_and(|f| f.get(i) == Some(&true));
    let wash = |col: Color| links::blend(col, ccl::styles::adapt(colors::BACK), 0.72);
    for (ei, (e, route)) in s.edges.iter().zip(routes.iter()).enumerate() {
        let hovered_edge = s.kind != DiagramKind::Bindings && extra.hover_edge == Some(ei);
        let edge_faded = is_faded(e.from) || is_faded(e.to);
        let pts: Vec<Point> = route.iter().map(|p| tp(*p)).collect();
        if pts.len() < 2 {
            continue;
        }
        let color = if e.alert {
            ccl::styles::adapt(colors::ALERT)
        } else if near(e.from) || near(e.to) || hovered_edge {
            ccl::styles::adapt(colors::ACCENT)
        } else {
            ccl::styles::adapt(colors::EDGE)
        };
        let color = if edge_faded { wash(color) } else { color };
        let style = if e.kind.dashed() {
            PenStyle::Dash
        } else {
            PenStyle::Solid
        };
        // The line stops where the arrowhead starts.
        let n = pts.len();
        let head_len = match e.kind {
            EdgeKind::Realization | EdgeKind::Generalization => zi(12),
            _ => 0,
        };
        let mut line = pts.clone();
        shorten_end(&mut line, head_len);
        let tail_len = match e.kind {
            EdgeKind::Composition | EdgeKind::Aggregation => zi(16),
            _ => 0,
        };
        shorten_start(&mut line, tail_len);
        c.polyline(&line, color, style);
        if near(e.from) || near(e.to) || e.alert || hovered_edge {
            // Two pixels wide, to stand out.
            let shifted: Vec<Point> = line.iter().map(|p| Point::new(p.x + 1, p.y)).collect();
            c.polyline(&shifted, color, style);
        }
        let (end, before) = (pts[n - 1], pts[n - 2]);
        let (start, after) = (pts[0], pts[1]);
        match e.kind {
            EdgeKind::Realization | EdgeKind::Generalization => {
                triangle(c, before, end, zi(12), zi(11), color)
            }
            EdgeKind::Composition => {
                diamond(c, after, start, zi(16), zi(9), color, true);
                open_arrow(c, before, end, zi(9), zi(8), color);
            }
            EdgeKind::Aggregation => {
                diamond(c, after, start, zi(16), zi(9), color, false);
                open_arrow(c, before, end, zi(9), zi(8), color);
            }
            EdgeKind::Association
            | EdgeKind::Dependency
            | EdgeKind::Uses
            | EdgeKind::Calls
            | EdgeKind::OneWay
            | EdgeKind::ListLink
            | EdgeKind::TemplateLink
            | EdgeKind::ForeignKey
            | EdgeKind::Reads => open_arrow(c, before, end, zi(10), zi(9), color),
            EdgeKind::TwoWay => {
                open_arrow(c, before, end, zi(10), zi(9), color);
                open_arrow(c, after, start, zi(10), zi(9), color);
            }
            EdgeKind::ToSource => open_arrow(c, after, start, zi(10), zi(9), color),
        }
        if e.from == e.to {
            // A loop: its text sits beside it, at the right, not on its line.
            let mut text = e.label.clone().unwrap_or_default();
            if let Some(m) = e.multiplicity.as_ref().filter(|m| m.as_str() != "1") {
                text = if text.is_empty() {
                    format!("[{m}]")
                } else {
                    format!("{text} [{m}]")
                };
            }
            if !text.is_empty() {
                let right = pts.iter().map(|p| p.x).max().unwrap_or(end.x);
                let (top, bottom) = (
                    pts.iter().map(|p| p.y).min().unwrap_or(end.y),
                    pts.iter().map(|p| p.y).max().unwrap_or(end.y),
                );
                let h = c.text_height(&fs);
                let at = clear(
                    Point::new(right + zi(5), (top + bottom) / 2 - h / 2),
                    c.text_width(&text, &fs),
                    h,
                );
                c.text_out(
                    at,
                    &text,
                    &fs,
                    if edge_faded {
                        wash(ccl::styles::adapt(colors::TEXT))
                    } else {
                        ccl::styles::adapt(colors::TEXT)
                    },
                );
            }
            continue;
        }
        // Role and multiplicity at the far end, on either side of the line.
        let (dx, dy) = ((end.x - before.x).signum(), (end.y - before.y).signum());
        let back = Point::new(end.x - dx * zi(6), end.y - dy * zi(6));
        // UML leaves out a multiplicity of exactly one.
        if let Some(m) = e.multiplicity.as_ref().filter(|m| m.as_str() != "1") {
            let w = c.text_width(m, &fs);
            let h = c.text_height(&fs);
            let p = if dy != 0 {
                Point::new(
                    back.x - w - zi(5),
                    if dy > 0 {
                        back.y - h - zi(4)
                    } else {
                        back.y + zi(4)
                    },
                )
            } else {
                Point::new(
                    if dx > 0 {
                        back.x - w - zi(6)
                    } else {
                        back.x + zi(6)
                    },
                    back.y + zi(3),
                )
            };
            let p = clear(p, w, h);
            c.text_out(
                p,
                m,
                &fs,
                if edge_faded {
                    wash(ccl::styles::adapt(colors::DIM))
                } else {
                    ccl::styles::adapt(colors::DIM)
                },
            );
        }
        if let Some(l) = &e.label {
            let w = c.text_width(l, &fs);
            let h = c.text_height(&fs);
            let p = if dy != 0 {
                Point::new(
                    back.x + zi(5),
                    if dy > 0 {
                        back.y - h - zi(4)
                    } else {
                        back.y + zi(4)
                    },
                )
            } else {
                Point::new(
                    if dx > 0 {
                        back.x - w - zi(6)
                    } else {
                        back.x + zi(6)
                    },
                    back.y - h - zi(3),
                )
            };
            let p = clear(p, w, h);
            c.text_out(
                p,
                l,
                &fs,
                if edge_faded {
                    wash(ccl::styles::adapt(colors::TEXT))
                } else {
                    ccl::styles::adapt(colors::TEXT)
                },
            );
        }
    }
    // The boxes.
    for (i, n) in s.nodes.iter().enumerate() {
        let r = tr(n.rect());
        if !visible(r) {
            continue;
        }
        let faded = is_faded(i);
        // Every color of a faded box goes through here.
        let fx = |col: Color| if faded { wash(col) } else { col };
        let sel = selected.contains(&i);
        let package = matches!(n.kind, NodeKind::Module | NodeKind::Crate);
        let tab = if package { zi(scene::PACKAGE_TAB) } else { 0 };
        let body = Rect::new(r.left, r.top + tab, r.right, r.bottom);
        c.fill_rect(
            body.offset(zi(3).max(1), zi(3).max(1)),
            fx(ccl::styles::adapt(colors::SHADOW)),
        );
        if package {
            // The package's tab.
            let tw = (r.width() / 3).max(zi(30));
            c.fill_rect(
                Rect::new(r.left, r.top, r.left + tw, r.top + tab + 1),
                fx(header_color(n.kind, n.focus)),
            );
            c.frame_rect(
                Rect::new(r.left, r.top, r.left + tw, r.top + tab + 1),
                fx(ccl::styles::adapt(colors::BORDER)),
            );
        }
        c.fill_rect(body, fx(ccl::styles::adapt(Color::Rgb(255, 255, 255))));
        let header = Rect::new(body.left, body.top, body.right, r.top + zi(n.header_h));
        c.fill_rect(header, fx(header_color(n.kind, n.focus)));
        let border = if n.alert {
            fx(ccl::styles::adapt(colors::ALERT))
        } else if sel {
            fx(ccl::styles::adapt(colors::ACCENT))
        } else {
            fx(ccl::styles::adapt(colors::BORDER))
        };
        // Header text: stereotype, title, tags, centered.
        let mut y = body.top + zi(scene::CPAD + 2);
        let centred = |c: &mut dyn Canvas, text: &str, font: &Font, color: Color, y: i32| {
            let text = fit_text(c, text, r.width() - zi(12), font);
            let w = c.text_width(&text, font);
            c.text_out(
                Point::new(r.left + (r.width() - w) / 2, y),
                &text,
                font,
                color,
            );
        };
        if let Some(st) = &n.stereotype {
            centred(
                c,
                &format!("\u{00AB}{st}\u{00BB}"),
                &fs,
                fx(ccl::styles::adapt(colors::DIM)),
                y,
            );
            y += c.text_height(&fs) + zi(2);
        }
        let title_font = if n.kind == NodeKind::Type(TypeKind::Trait) {
            fb.clone().with_style(FontStyle::Italic)
        } else {
            fb.clone()
        };
        centred(
            c,
            &n.title,
            &title_font,
            fx(ccl::styles::adapt(colors::TEXT)),
            y,
        );
        y += c.text_height(&fb) + zi(2);
        if let Some(t) = &n.tags {
            centred(c, t, &fs, fx(ccl::styles::adapt(colors::DIM)), y);
        }
        // Compartments.
        let mark_w = zi(scene::MARK_W);
        for (ci, (top, h)) in n.compartment_boxes().into_iter().enumerate() {
            let cy = r.top + zi(top);
            c.line(
                Point::new(body.left, cy),
                Point::new(body.right, cy),
                fx(ccl::styles::adapt(colors::BORDER)),
                PenStyle::Solid,
            );
            for (ri, row) in n.compartments[ci].iter().enumerate() {
                let ry = cy + zi(scene::CPAD + ri as i32 * n.row_h);
                let rh = zi(n.row_h);
                if hover == Some((i, Some((ci, ri)))) && row.member.is_some() {
                    c.fill_rect(
                        Rect::new(body.left + 1, ry, body.right - 1, ry + rh),
                        fx(ccl::styles::adapt(colors::HOVER)),
                    );
                }
                let mut x = body.left + zi(scene::PAD);
                if let Some(mk) = row.mark {
                    let s = mk.to_string();
                    c.text_rect(
                        Rect::new(x, ry, x + mark_w, ry + rh),
                        &s,
                        &fb,
                        fx(mark_color(mk)),
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    x += mark_w;
                }
                let mut font = f.clone();
                if row.italic {
                    font = font.with_style(FontStyle::Italic);
                }
                if row.underline {
                    font = font.with_style(FontStyle::Underline);
                }
                let text = fit_text(c, &row.text, body.right - x - zi(6), &font);
                let text = if text.len() < row.text.len() && text.len() > 1 {
                    format!(
                        "{}\u{2026}",
                        &text[..text.char_indices().last().map_or(0, |(k, _)| k)]
                    )
                } else {
                    text
                };
                c.text_rect(
                    Rect::new(x, ry, body.right - zi(4), ry + rh),
                    &text,
                    &font,
                    if row.dim {
                        fx(ccl::styles::adapt(colors::DIM))
                    } else {
                        fx(ccl::styles::adapt(colors::TEXT))
                    },
                    Alignment::LeftJustify,
                    TextLayout::Center,
                );
            }
            let _ = h;
        }
        c.frame_rect(body, border);
        if sel {
            c.frame_rect(body.inflate(1, 1), border);
            c.frame_rect(
                body.inflate(-1, -1),
                fx(ccl::styles::adapt(Color::Rgb(160, 200, 240))),
            );
        } else if n.alert {
            c.frame_rect(body.inflate(-1, -1), border);
        } else if hover.is_some_and(|h| h.0 == i) {
            c.frame_rect(
                body.inflate(1, 1),
                fx(ccl::styles::adapt(Color::Rgb(150, 186, 230))),
            );
        }
        // Generic parameters: UML's dashed box over the top-right corner.
        if let Some(t) = &n.template {
            let w = c.text_width(t, &fs) + zi(10);
            let h = c.text_height(&fs) + zi(4);
            // It overhangs the top edge by a few pixels only, so it never
            // reaches the box above (or a group's title) however close.
            let tr_ = Rect::new(
                body.right - w + zi(6),
                body.top - zi(5),
                body.right + zi(6),
                body.top - zi(5) + h,
            );
            c.fill_rect(tr_, fx(ccl::styles::adapt(Color::Rgb(255, 255, 255))));
            let pts = [
                Point::new(tr_.left, tr_.top),
                Point::new(tr_.right - 1, tr_.top),
                Point::new(tr_.right - 1, tr_.bottom - 1),
                Point::new(tr_.left, tr_.bottom - 1),
                Point::new(tr_.left, tr_.top),
            ];
            c.polyline(&pts, fx(ccl::styles::adapt(colors::BORDER)), PenStyle::Dash);
            c.text_rect(
                tr_,
                t,
                &fs,
                fx(ccl::styles::adapt(colors::TEXT)),
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

/// The legend: every relation with a small drawing of it, the marks and the
/// type styles, over the top right of a class diagram.
pub fn paint_legend(c: &mut dyn Canvas, font: &Font, w: i32, h: i32, kind: DiagramKind) {
    if kind == DiagramKind::Modules {
        paint_module_legend(c, font, w, h);
        return;
    }
    use super::insight::{LEGEND_MARKS, LEGEND_RELATIONS, LEGEND_STEREOTYPES, LEGEND_STYLES};
    let bold = font.clone().with_style(FontStyle::Bold);
    let lh = c.text_height(font) + 7;
    let rows = LEGEND_RELATIONS.len() as i32;
    let pad = 12;
    let sample_w = 64;
    let mut text_w = 0;
    for k in LEGEND_RELATIONS {
        text_w = text_w.max(c.text_width(k.name(), &bold) + 10 + c.text_width(k.meaning(), font));
    }
    text_w = text_w.max(c.text_width(LEGEND_STEREOTYPES, font));
    let box_w = (pad * 2 + sample_w + 10 + text_w).min(w - 16).max(200);
    let box_h = pad * 2 + lh * (rows + 5) + 6;
    let x0 = (w - box_w - 10).max(8);
    let y0 = 10.min((h - box_h).max(0));
    let r = Rect::new(x0, y0, x0 + box_w, (y0 + box_h).min(h - 4));
    c.fill_rect(r, ccl::styles::adapt(Color::Rgb(255, 255, 255)));
    c.frame_rect(r, ccl::styles::adapt(colors::BORDER));
    let ink = ccl::styles::adapt(colors::TEXT);
    let line_color = ccl::styles::adapt(colors::EDGE);
    let mut y = y0 + pad;
    c.text_out(Point::new(x0 + pad, y), "Legend (Esc closes)", &bold, ink);
    y += lh;
    for k in LEGEND_RELATIONS {
        let (a, b) = (
            Point::new(x0 + pad, y + lh / 2),
            Point::new(x0 + pad + sample_w, y + lh / 2),
        );
        let mut line = vec![a, b];
        shorten_end(
            &mut line,
            match k {
                EdgeKind::Realization | EdgeKind::Generalization => 12,
                _ => 0,
            },
        );
        shorten_start(
            &mut line,
            match k {
                EdgeKind::Composition | EdgeKind::Aggregation => 16,
                _ => 0,
            },
        );
        c.polyline(
            &line,
            line_color,
            if k.dashed() {
                PenStyle::Dash
            } else {
                PenStyle::Solid
            },
        );
        match k {
            EdgeKind::Realization | EdgeKind::Generalization => {
                triangle(c, a, b, 12, 11, line_color)
            }
            EdgeKind::Composition => {
                diamond(c, b, a, 16, 9, line_color, true);
                open_arrow(c, a, b, 9, 8, line_color);
            }
            EdgeKind::Aggregation => {
                diamond(c, b, a, 16, 9, line_color, false);
                open_arrow(c, a, b, 9, 8, line_color);
            }
            _ => open_arrow(c, a, b, 10, 9, line_color),
        }
        let tx = x0 + pad + sample_w + 10;
        c.text_out(Point::new(tx, y + 3), k.name(), &bold, ink);
        let nw = c.text_width(k.name(), &bold) + 8;
        c.text_out(
            Point::new(tx + nw, y + 3),
            k.meaning(),
            font,
            ccl::styles::adapt(colors::DIM),
        );
        y += lh;
    }
    y += 4;
    let mut x = x0 + pad;
    c.text_out(Point::new(x, y), "Members:", &bold, ink);
    x += c.text_width("Members:", &bold) + 8;
    for (m, what) in LEGEND_MARKS {
        let ch = m.chars().next().unwrap_or('+');
        c.text_out(Point::new(x, y), m, &bold, mark_color(ch));
        x += c.text_width(m, &bold) + 3;
        c.text_out(Point::new(x, y), what, font, ink);
        x += c.text_width(what, font) + 14;
    }
    y += lh;
    for (style, what) in LEGEND_STYLES {
        let f = match *style {
            "italic" => font.clone().with_style(FontStyle::Italic),
            _ => font.clone().with_style(FontStyle::Underline),
        };
        c.text_out(Point::new(x0 + pad, y), style, &f, ink);
        c.text_out(
            Point::new(x0 + pad + c.text_width("underline", font) + 12, y),
            what,
            font,
            ink,
        );
        y += lh;
    }
    c.text_out(
        Point::new(x0 + pad, y),
        LEGEND_STEREOTYPES,
        font,
        ccl::styles::adapt(colors::DIM),
    );
}

/// Words wrapped to `width` pixels.
fn wrap_text(c: &mut dyn Canvas, font: &Font, text: &str, width: i32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let next = if cur.is_empty() {
            word.to_string()
        } else {
            format!("{cur} {word}")
        };
        if !cur.is_empty() && c.text_width(&next, font) > width {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = next;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// The legend of a module diagram: the arrow, the red mark and the folder.
fn paint_module_legend(c: &mut dyn Canvas, font: &Font, w: i32, h: i32) {
    use super::insight::LEGEND_MODULE_NOTES;
    let bold = font.clone().with_style(FontStyle::Bold);
    let lh = c.text_height(font) + 3;
    let pad = 12;
    let sample_w = 64;
    let box_w = (w - 20).clamp(240, 560);
    let text_w = box_w - pad * 2 - sample_w - 10;
    let mut blocks: Vec<(usize, Vec<String>)> = Vec::new();
    let mut total = 0;
    for (i, (_, what)) in LEGEND_MODULE_NOTES.iter().enumerate() {
        let lines = wrap_text(c, font, what, text_w);
        total += (lines.len() as i32 * lh).max(lh + 4) + 6;
        blocks.push((i, lines));
    }
    let box_h = pad * 2 + lh + 4 + total;
    let x0 = (w - box_w - 10).max(8);
    let y0 = 10.min((h - box_h).max(0));
    let r = Rect::new(x0, y0, x0 + box_w, (y0 + box_h).min(h - 4));
    c.fill_rect(r, ccl::styles::adapt(Color::Rgb(255, 255, 255)));
    c.frame_rect(r, ccl::styles::adapt(colors::BORDER));
    let ink = ccl::styles::adapt(colors::TEXT);
    let mut y = y0 + pad;
    c.text_out(Point::new(x0 + pad, y), "Legend (Esc closes)", &bold, ink);
    y += lh + 4;
    for (i, lines) in blocks {
        let (name, _) = LEGEND_MODULE_NOTES[i];
        let sx = x0 + pad;
        let mid = y + lh / 2;
        match name {
            "uses" => {
                let (a, b) = (Point::new(sx, mid), Point::new(sx + sample_w, mid));
                c.polyline(&[a, b], ccl::styles::adapt(colors::EDGE), PenStyle::Solid);
                open_arrow(c, a, b, 10, 9, ccl::styles::adapt(colors::EDGE));
            }
            "red" => {
                let (a, b) = (Point::new(sx, mid), Point::new(sx + sample_w, mid));
                let red = ccl::styles::adapt(colors::ALERT);
                c.polyline(&[a, b], red, PenStyle::Solid);
                open_arrow(c, a, b, 10, 9, red);
            }
            _ => {
                let bx = Rect::new(sx, y, sx + 40, y + lh + 2);
                c.fill_rect(bx, ccl::styles::adapt(colors::GROUP_FILL));
                c.frame_rect(bx, ccl::styles::adapt(colors::BORDER));
                c.text_rect(
                    bx,
                    "folder",
                    font,
                    ink,
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
        }
        let tx = x0 + pad + sample_w + 10;
        for (k, l) in lines.iter().enumerate() {
            c.text_out(
                Point::new(tx, y + k as i32 * lh),
                l,
                font,
                if k == 0 {
                    ink
                } else {
                    ccl::styles::adapt(colors::DIM)
                },
            );
        }
        y += (lines.len() as i32 * lh).max(lh + 4) + 6;
    }
}

fn shorten_end(pts: &mut [Point], by: i32) {
    let n = pts.len();
    if by <= 0 || n < 2 {
        return;
    }
    let (a, b) = (pts[n - 2], pts[n - 1]);
    let (dx, dy) = ((b.x - a.x).signum(), (b.y - a.y).signum());
    if dx != 0 && dy != 0 {
        let len = (((b.x - a.x).pow(2) + (b.y - a.y).pow(2)) as f64)
            .sqrt()
            .max(1.0);
        pts[n - 1] = Point::new(
            b.x - ((b.x - a.x) as f64 * by as f64 / len) as i32,
            b.y - ((b.y - a.y) as f64 * by as f64 / len) as i32,
        );
    } else {
        pts[n - 1] = Point::new(b.x - dx * by, b.y - dy * by);
    }
}

fn shorten_start(pts: &mut [Point], by: i32) {
    if by <= 0 || pts.len() < 2 {
        return;
    }
    pts.reverse();
    shorten_end(pts, by);
    pts.reverse();
}

/// Unit vector from `a` to `b`, and its normal.
fn dir(a: Point, b: Point) -> ((f64, f64), (f64, f64)) {
    let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
    let len = (dx * dx + dy * dy).sqrt().max(1.0);
    ((dx / len, dy / len), (-dy / len, dx / len))
}

fn pt(x: f64, y: f64) -> Point {
    Point::new(x.round() as i32, y.round() as i32)
}

/// A hollow triangle at `tip`, pointing along `from`->`tip`.
fn triangle(c: &mut dyn Canvas, from: Point, tip: Point, len: i32, width: i32, color: Color) {
    let ((ux, uy), (nx, ny)) = dir(from, tip);
    let (bx, by) = (
        tip.x as f64 - ux * len as f64,
        tip.y as f64 - uy * len as f64,
    );
    let w = width as f64 / 2.0;
    let p = [
        tip,
        pt(bx + nx * w, by + ny * w),
        pt(bx - nx * w, by - ny * w),
    ];
    c.fill_polygon(&p, ccl::styles::adapt(Color::Rgb(255, 255, 255)));
    c.polyline(&[p[0], p[1], p[2], p[0]], color, PenStyle::Solid);
}

/// A diamond at `tip` (the owner's side).
fn diamond(
    c: &mut dyn Canvas,
    from: Point,
    tip: Point,
    len: i32,
    width: i32,
    color: Color,
    filled: bool,
) {
    let ((ux, uy), (nx, ny)) = dir(from, tip);
    let (mx, my) = (
        tip.x as f64 - ux * len as f64 / 2.0,
        tip.y as f64 - uy * len as f64 / 2.0,
    );
    let back = pt(
        tip.x as f64 - ux * len as f64,
        tip.y as f64 - uy * len as f64,
    );
    let w = width as f64 / 2.0;
    let p = [
        tip,
        pt(mx + nx * w, my + ny * w),
        back,
        pt(mx - nx * w, my - ny * w),
    ];
    c.fill_polygon(
        &p,
        if filled {
            color
        } else {
            ccl::styles::adapt(Color::Rgb(255, 255, 255))
        },
    );
    c.polyline(&[p[0], p[1], p[2], p[3], p[0]], color, PenStyle::Solid);
}

/// An open arrowhead (two strokes) at `tip`.
fn open_arrow(c: &mut dyn Canvas, from: Point, tip: Point, len: i32, width: i32, color: Color) {
    let ((ux, uy), (nx, ny)) = dir(from, tip);
    let (bx, by) = (
        tip.x as f64 - ux * len as f64,
        tip.y as f64 - uy * len as f64,
    );
    let w = width as f64 / 2.0;
    for s in [1.0, -1.0] {
        let p = pt(bx + nx * w * s, by + ny * w * s);
        c.line(p, tip, color, PenStyle::Solid);
        c.line(
            Point::new(p.x + ny.abs().round() as i32, p.y + nx.abs().round() as i32),
            Point::new(
                tip.x + ny.abs().round() as i32,
                tip.y + nx.abs().round() as i32,
            ),
            color,
            PenStyle::Solid,
        );
    }
}

impl DiagramView {
    /// Whether the view shows only part of a class, module or call diagram.
    pub fn shows_part(&self) -> bool {
        if self.scene.nodes.is_empty()
            || !matches!(
                self.scene.kind,
                DiagramKind::Class | DiagramKind::Modules | DiagramKind::Calls
            )
        {
            return false;
        }
        let b = self.scene.bounds();
        let z = self.zoom;
        let (w, h) = (self.ctl.width(), self.ctl.height());
        (b.left as f64 * z) < self.scroll.x as f64 - 4.0
            || (b.top as f64 * z) < self.scroll.y as f64 - 4.0
            || (b.right as f64 * z) > (self.scroll.x + w) as f64 + 4.0
            || (b.bottom as f64 * z) > (self.scroll.y + h) as f64 + 4.0
    }

    /// The overview's place (client pixels), its scale and the diagram
    /// rectangle it shows; only when part of the diagram is out of view.
    fn minimap(&self) -> Option<(Rect, f64, Rect)> {
        if !self.shows_part() {
            return None;
        }
        let b = self.scene.bounds();
        let (w, h) = (self.ctl.width(), self.ctl.height());
        // A quarter of the window at most, so a small one is not covered.
        let (mw, mh) = (
            (w as f64 / 4.0).clamp(80.0, 150.0),
            (h as f64 / 4.0).clamp(54.0, 100.0),
        );
        let sc = (mw / b.width().max(1) as f64).min(mh / b.height().max(1) as f64);
        let (rw, rh) = (
            (b.width() as f64 * sc).ceil() as i32 + 2,
            (b.height() as f64 * sc).ceil() as i32 + 2,
        );
        if w < rw + 60 || h < rh + 60 {
            return None;
        }
        Some((Rect::new(w - rw - 10, h - rh - 28, w - 10, h - 28), sc, b))
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }

    /// Shows `scene`, keeping the selection by key.
    pub fn set_scene(&mut self, scene: Scene, selection: &[String]) {
        // A gesture in flight survives the rebuild (the press that selects a
        // box makes the page refresh the scene before the first move): boxes
        // are remembered by key, since their indices may change.
        let drag = match self.drag.take() {
            Some(Drag::Moving { start, origins }) => {
                let origins: Vec<(usize, Point)> = origins
                    .into_iter()
                    .filter_map(|(i, o)| {
                        scene
                            .index_of(&self.scene.nodes.get(i)?.key)
                            .map(|n| (n, o))
                    })
                    .collect();
                Some(Drag::Moving { start, origins })
            }
            d @ (Some(Drag::Pending { .. }) | Some(Drag::Pan { .. }) | Some(Drag::Band { .. })) => {
                d
            }
            _ => None,
        };
        self.selected = selection.iter().filter_map(|k| scene.index_of(k)).collect();
        let edge = self.selected_edge_key();
        self.selected_edge = edge.and_then(|k| {
            scene
                .edges
                .iter()
                .position(|e| e.key.as_deref() == Some(k.as_str()))
        });
        self.hover_edge = None;
        self.scene = scene;
        self.hover = None;
        self.drag = drag;
        self.ctl.invalidate();
    }

    /// Boxes to wash out: the ones that do not match the filter, else (with
    /// a selection) the ones more than one relation from it.  `None`: all
    /// are drawn in full (links diagrams never wash out here).
    pub fn faded(&self) -> Option<Vec<bool>> {
        if self.links
            || matches!(self.scene.kind, DiagramKind::Bindings | DiagramKind::Erd)
            || self.scene.nodes.is_empty()
        {
            return None;
        }
        if !self.filter.trim().is_empty() {
            let mut v = vec![true; self.scene.nodes.len()];
            for i in self.scene.matching(&self.filter) {
                v[i] = false;
            }
            return Some(v);
        }
        if self.selected.is_empty() {
            return None;
        }
        let near = self.scene.neighborhood(&self.selected);
        near.iter()
            .any(|b| !b)
            .then(|| near.iter().map(|b| !b).collect())
    }

    /// Sets the filter text; returns how many boxes match.
    pub fn set_filter(&mut self, q: &str) -> usize {
        self.filter = q.to_string();
        self.ctl.invalidate();
        self.scene.matching(q).len()
    }

    pub fn filter(&self) -> &str {
        &self.filter
    }

    /// Selects the first box matching the filter and scrolls to it.
    pub fn select_first_match(&mut self) -> bool {
        let Some(&i) = self.scene.matching(&self.filter).first() else {
            return false;
        };
        let key = self.scene.nodes[i].key.clone();
        self.select_keys(std::slice::from_ref(&key));
        self.reveal(&key);
        true
    }

    pub fn set_legend(&mut self, on: bool) {
        self.legend = on;
        self.tip_edge = None;
        self.ctl.invalidate();
    }

    pub fn legend(&self) -> bool {
        self.legend
    }

    /// The diagram point at the view's top-left, in zoomed pixels.
    pub fn scroll_point(&self) -> Point {
        self.scroll
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    /// Zooms to `z`, keeping the diagram point under `at` (client) there.
    pub fn set_zoom(&mut self, z: f64, at: Option<Point>) {
        let z = z.clamp(MIN_ZOOM, MAX_ZOOM);
        let at = at.unwrap_or(Point::new(self.ctl.width() / 2, self.ctl.height() / 2));
        let (dx, dy) = (
            (at.x + self.scroll.x) as f64 / self.zoom,
            (at.y + self.scroll.y) as f64 / self.zoom,
        );
        self.zoom = z;
        self.scroll = Point::new(
            (dx * z).round() as i32 - at.x,
            (dy * z).round() as i32 - at.y,
        );
        self.ctl.invalidate();
    }

    /// Fits the whole diagram in the view (no larger than 100 %).
    pub fn fit(&mut self) {
        self.fit_within(MIN_ZOOM);
    }

    /// Fits as much as shows at `min_zoom` or more: a large diagram opens
    /// readable at its top.
    pub fn fit_within(&mut self, min_zoom: f64) {
        let b = self.scene.bounds();
        if b.is_empty() {
            self.scroll = Point::new(-24, -24);
            return;
        }
        let (vw, vh) = (self.ctl.width(), self.ctl.height());
        let (w, h) = ((vw - 32).max(50) as f64, (vh - 32).max(50) as f64);
        let z = (w / b.width() as f64)
            .min(h / b.height() as f64)
            .clamp(min_zoom.max(MIN_ZOOM), 1.0);
        self.zoom = z;
        let bw = (b.width() as f64 * z) as i32;
        let bh = (b.height() as f64 * z) as i32;
        let dx = if bw < vw { (vw - bw) / 2 } else { 16 };
        let dy = if bh < vh { ((vh - bh) / 2).min(24) } else { 16 };
        self.scroll = Point::new(
            (b.left as f64 * z) as i32 - dx,
            (b.top as f64 * z) as i32 - dy,
        );
        self.ctl.invalidate();
    }

    /// Scrolls so that box `key` shows (centered when it was out of view).
    pub fn reveal(&mut self, key: &str) {
        let Some(i) = self.scene.index_of(key) else {
            return;
        };
        let r = self.scene.nodes[i].rect();
        let z = self.zoom;
        let (l, t, rr, b) = (
            (r.left as f64 * z) as i32 - self.scroll.x,
            (r.top as f64 * z) as i32 - self.scroll.y,
            (r.right as f64 * z) as i32 - self.scroll.x,
            (r.bottom as f64 * z) as i32 - self.scroll.y,
        );
        if l < 0 || t < 0 || rr > self.ctl.width() || b > self.ctl.height() {
            self.scroll = Point::new(
                ((r.left + r.right) as f64 / 2.0 * z) as i32 - self.ctl.width() / 2,
                ((r.top + r.bottom) as f64 / 2.0 * z) as i32 - self.ctl.height() / 2,
            );
        }
        self.ctl.invalidate();
    }

    /// The selected line's key (links diagrams).
    pub fn selected_edge_key(&self) -> Option<String> {
        self.selected_edge
            .and_then(|k| self.scene.edges.get(k))
            .and_then(|e| e.key.clone())
    }

    pub fn selected_edge(&self) -> Option<usize> {
        self.selected_edge
    }

    /// Selects the line with key `key` (`None`: no line).
    pub fn select_edge_key(&mut self, key: Option<&str>) {
        self.selected_edge = key.and_then(|k| {
            self.scene
                .edges
                .iter()
                .position(|e| e.key.as_deref() == Some(k))
        });
        self.ctl.invalidate();
    }

    /// A row's place in client coordinates (its middle, `dx` from the
    /// box's left edge): for driving the view from tests.
    pub fn row_point(&self, node: &str, port: &str, dx: i32) -> Option<Point> {
        let i = self.scene.index_of(node)?;
        let n = &self.scene.nodes[i];
        let (c, r) = n.port_row(port)?;
        let p = Point::new(n.pos.x + dx, n.row_y(c, r));
        Some(self.to_client(p))
    }

    /// A diagram point in client coordinates.
    pub fn to_client(&self, p: Point) -> Point {
        Point::new(
            (p.x as f64 * self.zoom).round() as i32 - self.scroll.x,
            (p.y as f64 * self.zoom).round() as i32 - self.scroll.y,
        )
    }

    /// How many boxes are selected.
    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn selected_keys(&self) -> Vec<String> {
        self.selected
            .iter()
            .filter_map(|&i| self.scene.nodes.get(i))
            .map(|n| n.key.clone())
            .collect()
    }

    pub fn select_keys(&mut self, keys: &[String]) {
        self.selected = keys.iter().filter_map(|k| self.scene.index_of(k)).collect();
        self.ctl.invalidate();
    }

    /// Where each box is now (to remember), by key.
    pub fn positions(&self) -> Vec<(String, Point)> {
        self.scene
            .nodes
            .iter()
            .map(|n| (n.key.clone(), n.pos))
            .collect()
    }

    /// A client point in diagram coordinates.
    pub fn to_diagram(&self, p: Point) -> Point {
        Point::new(
            ((p.x + self.scroll.x) as f64 / self.zoom).round() as i32,
            ((p.y + self.scroll.y) as f64 / self.zoom).round() as i32,
        )
    }

    /// What is at client point `p`.
    pub fn hit(&self, p: Point) -> DiagramHitArgs {
        let d = self.to_diagram(p);
        let Some(i) = self.scene.node_at(d) else {
            let edge = if self.links {
                self.scene.link_at(d, (5.0 / self.zoom).max(3.0))
            } else {
                None
            };
            let edge_key = edge.and_then(|k| self.scene.edges[k].key.clone());
            return DiagramHitArgs {
                pos: p,
                edge,
                edge_key,
                ..Default::default()
            };
        };
        let n = &self.scene.nodes[i];
        let row = n.row_at(d);
        let member = row.and_then(|(c, r)| n.compartments[c][r].member.clone());
        let port = row.and_then(|(c, r)| n.compartments[c][r].port.clone());
        DiagramHitArgs {
            node: Some(i),
            key: Some(n.key.clone()),
            at: member
                .as_ref()
                .map(|m| m.at.clone())
                .or_else(|| n.at.clone()),
            member,
            pos: p,
            row,
            port,
            edge: None,
            edge_key: None,
        }
    }

    /// The row with a port at client point `p`.
    fn port_at(&self, p: Point) -> Option<RowRef> {
        let d = self.to_diagram(p);
        let i = self.scene.node_at(d)?;
        let (c, r) = self.scene.nodes[i].row_at(d)?;
        self.scene.nodes[i].compartments[c][r]
            .port
            .is_some()
            .then_some((i, c, r))
    }

    /// Whether a line out of `from` may end at `to`.
    fn can_link(&self, from: RowRef, to: RowRef) -> bool {
        let has_port = self
            .scene
            .nodes
            .get(to.0)
            .and_then(|n| n.compartments.get(to.1))
            .and_then(|c| c.get(to.2))
            .is_some_and(|r| r.port.is_some());
        from != to && has_port && self.link_filter.is_none_or(|f| f(&self.scene, from, to))
    }

    /// Shows (or, empty, removes) the outlines of boxes being dragged in
    /// from elsewhere; they stay until replaced.
    pub fn set_drop_ghosts(&mut self, ghosts: Vec<(Rect, String)>) {
        if self.ghosts != ghosts {
            self.ghosts = ghosts;
            self.ctl.invalidate();
        }
    }

    /// The ghosts now shown.
    pub fn drop_ghosts(&self) -> &[(Rect, String)] {
        &self.ghosts
    }

    /// A press on a header's 3-state pill (Bindings diagrams): the
    /// `state:N` command for the box; `true` when the press was on one.
    fn pill_press(&mut self, app: &mut App, p: Point) -> bool {
        if self.scene.kind != DiagramKind::Bindings {
            return false;
        }
        let Some((i, k)) = links::pill_at(&self.scene, self.to_diagram(p)) else {
            return false;
        };
        let key = self.scene.nodes[i].key.clone();
        let mut a = DiagramCommandArgs {
            command: format!("state:{k}"),
            keys: vec![key],
            edge: None,
        };
        ccl::fire!(self.on_command, app, self, &mut a);
        true
    }

    /// Paints the drop ghosts: dashed accent outlines with the name inside.
    fn paint_ghosts(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        for (r, name) in &self.ghosts {
            let (a, b) = (
                self.to_client(Point::new(r.left, r.top)),
                self.to_client(Point::new(r.right, r.bottom)),
            );
            let rect = Rect::new(a.x, a.y, b.x, b.y);
            let accent = ccl::styles::adapt(colors::ACCENT);
            c.fill_rect(
                rect,
                links::blend(accent, ccl::styles::adapt(colors::BACK), 0.88),
            );
            c.frame_rect(rect, accent);
            c.frame_rect(
                Rect::new(rect.left + 1, rect.top + 1, rect.right - 1, rect.bottom - 1),
                accent,
            );
            c.text_rect(
                rect,
                name,
                &info.font,
                accent,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }

    fn edge_event(&mut self, app: &mut App, action: EdgeAction) {
        let mut a = DiagramEdgeArgs {
            action,
            edge: self.selected_edge,
            key: self.selected_edge_key(),
        };
        ccl::fire!(self.on_edge, app, self, &mut a);
    }

    fn changed(&mut self, app: &mut App) {
        ccl::fire!(self.on_changed, app, self, &mut ());
    }

    fn command(&mut self, app: &mut App, cmd: &str) {
        let mut a = DiagramCommandArgs {
            command: cmd.to_string(),
            keys: self.selected_keys(),
            edge: self.selected_edge_key(),
        };
        ccl::fire!(self.on_command, app, self, &mut a);
    }
}

ccl::impl_component!(DiagramView, class = "DiagramView", control = ctl);

impl ccl::component::Component for DiagramView {}

impl Control for DiagramView {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        (self.backspace_deletes && key == VirtualKey::BACK)
            || matches!(
                key,
                VirtualKey::UP
                    | VirtualKey::DOWN
                    | VirtualKey::LEFT
                    | VirtualKey::RIGHT
                    | VirtualKey::HOME
                    | VirtualKey(0x46)
                    | VirtualKey(0x4C)
                    | VirtualKey::RETURN
                    | VirtualKey::DELETE
                    | VirtualKey::INSERT
                    | VirtualKey::ESCAPE
                    | VirtualKey(0x71)
                    | VirtualKey(0xBB)
                    | VirtualKey(0xBD)
                    | VirtualKey(0x6B)
                    | VirtualKey(0x6D)
            )
    }

    fn hint_follows_pointer(&self) -> bool {
        self.scene.kind == DiagramKind::Bindings
    }

    fn hint_show(&mut self, _app: &mut App, args: &mut ccl::appevents::ShowHintArgs) {
        // Bindings diagrams: the hint is the tip of the header pill under the pointer.
        if self.scene.kind != DiagramKind::Bindings {
            return;
        }
        match links::pill_at(&self.scene, self.to_diagram(self.last_mouse)) {
            Some((i, k)) => {
                args.hint_str =
                    links::pill_tip(k, links::box_state_of(&self.scene.nodes[i]).unwrap_or(1))
            }
            None => args.can_show = false,
        }
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        self.tip_edge = None;
        app.set_focus(self.ctl.base.id());
        let p = Point::new(args.x, args.y);
        self.last_mouse = p;
        // A click in the overview centers the view there.
        if args.button == MouseButton::Left
            && let Some((r, sc, b)) = self.minimap()
            && r.contains(p)
        {
            let (x, y) = (
                b.left as f64 + (p.x - r.left - 1) as f64 / sc,
                b.top as f64 + (p.y - r.top - 1) as f64 / sc,
            );
            self.scroll = Point::new(
                (x * self.zoom) as i32 - self.ctl.width() / 2,
                (y * self.zoom) as i32 - self.ctl.height() / 2,
            );
            self.ctl.invalidate();
            return;
        }
        let h = self.hit(p);
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let shift = args.shift.contains(ShiftKey::Shift);
        if self.links {
            // A badge at the border (a line leaves the view): scroll there.
            if self.scene.kind == DiagramKind::Bindings
                && args.button == MouseButton::Left
                && let Some(i) = links::marker_at(
                    &self.scene,
                    self.zoom,
                    self.scroll,
                    Rect::new(0, 0, self.ctl.width(), self.ctl.height()),
                    p,
                )
            {
                let key = self.scene.nodes[i].key.clone();
                self.reveal(&key);
                ccl::fire!(self.on_changed, app, self, &mut ());
                return;
            }
            if args.button == MouseButton::Left && !ctrl && !shift && self.pill_press(app, p) {
                return;
            }
            // A line hit selects it (a right click too, for its menu).
            if h.node.is_none() && matches!(args.button, MouseButton::Left | MouseButton::Right) {
                if h.edge.is_some() || self.selected_edge.is_some() {
                    self.selected_edge = h.edge;
                    if h.edge.is_some() {
                        self.selected.clear();
                    }
                    self.ctl.invalidate();
                    self.edge_event(app, EdgeAction::Select);
                }
                if h.edge.is_some() {
                    return;
                }
            }
            // A row with a port starts a line.
            if self.row_drag
                && args.button == MouseButton::Left
                && !ctrl
                && !shift
                && let Some(from) = self.port_at(p)
            {
                self.drag = Some(Drag::Link {
                    from,
                    start: p,
                    cur: p,
                    snap: None,
                    moved: false,
                });
                self.ctl.invalidate();
                return;
            }
            if h.node.is_some() && self.selected_edge.take().is_some() {
                self.edge_event(app, EdgeAction::Select);
            }
        }
        match (args.button, h.node) {
            (MouseButton::Left, Some(i)) => {
                if ctrl {
                    // Ctrl+click: to the code.
                    self.selected = vec![i];
                    self.ctl.invalidate();
                    let mut a = h;
                    ccl::fire!(self.on_activate, app, self, &mut a);
                    return;
                }
                if shift {
                    if let Some(k) = self.selected.iter().position(|&s| s == i) {
                        self.selected.remove(k);
                    } else {
                        self.selected.push(i);
                    }
                } else if !self.selected.contains(&i) {
                    self.selected = vec![i];
                }
                // The clicked box draws on top.
                self.drag = Some(Drag::Pending { start: p });
                self.ctl.invalidate();
                self.changed(app);
            }
            (MouseButton::Left, None) => {
                if shift {
                    self.drag = Some(Drag::Band { start: p, cur: p });
                } else {
                    if !self.selected.is_empty() {
                        self.selected.clear();
                        self.changed(app);
                    }
                    self.drag = Some(Drag::Pan {
                        start: p,
                        scroll: self.scroll,
                    });
                }
                self.ctl.invalidate();
            }
            (MouseButton::Right, Some(i)) => {
                if !self.selected.contains(&i) {
                    self.selected = vec![i];
                    self.ctl.invalidate();
                    self.changed(app);
                }
            }
            (MouseButton::Middle, _) => {
                self.drag = Some(Drag::Pan {
                    start: p,
                    scroll: self.scroll,
                })
            }
            _ => {}
        }
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let p = Point::new(args.x, args.y);
        self.last_mouse = p;
        match self.drag.clone() {
            Some(Drag::Pending { start }) => {
                if (p.x - start.x).abs() + (p.y - start.y).abs() > 4 {
                    let origins = self
                        .selected
                        .iter()
                        .map(|&i| (i, self.scene.nodes[i].pos))
                        .collect();
                    self.drag = Some(Drag::Moving { start, origins });
                }
            }
            Some(Drag::Moving { start, origins }) => {
                let (dx, dy) = (
                    ((p.x - start.x) as f64 / self.zoom).round() as i32,
                    ((p.y - start.y) as f64 / self.zoom).round() as i32,
                );
                let mut any = false;
                for (i, o) in origins {
                    // On an 8 pixel grid, so boxes line up.
                    let np = Point::new(
                        ((o.x + dx) as f64 / 8.0).round() as i32 * 8,
                        ((o.y + dy) as f64 / 8.0).round() as i32 * 8,
                    );
                    if self.scene.nodes[i].pos != np {
                        self.scene.nodes[i].pos = np;
                        any = true;
                    }
                }
                if any {
                    self.ctl.invalidate();
                }
            }
            Some(Drag::Pan { start, scroll }) => {
                let ns = Point::new(scroll.x - (p.x - start.x), scroll.y - (p.y - start.y));
                if ns != self.scroll {
                    self.scroll = ns;
                    self.ctl.invalidate();
                }
            }
            Some(Drag::Band { start, .. }) => {
                self.drag = Some(Drag::Band { start, cur: p });
                self.ctl.invalidate();
            }
            Some(Drag::Link {
                from,
                start,
                snap,
                moved,
                ..
            }) => {
                let moved = moved || (p.x - start.x).abs() + (p.y - start.y).abs() > 4;
                // Snaps to the row under the pointer when it can take it.
                let target = self.port_at(p).filter(|t| self.can_link(from, *t));
                let d = self.to_diagram(p);
                self.hover = self
                    .scene
                    .node_at(d)
                    .map(|i| (i, self.scene.nodes[i].row_at(d)));
                if target != snap || moved {
                    self.drag = Some(Drag::Link {
                        from,
                        start,
                        cur: p,
                        snap: target,
                        moved,
                    });
                    self.ctl.invalidate();
                }
            }
            None => {
                if self.zoom_pending
                    && self
                        .zoom_told
                        .is_none_or(|t| t.elapsed() > std::time::Duration::from_millis(350))
                {
                    self.zoom_pending = false;
                    self.changed(app);
                }
                let mut h = self.hit(p);
                let d = self.to_diagram(p);
                if !self.links && h.node.is_none() && self.scene.kind != DiagramKind::Bindings {
                    h.edge = self.scene.edge_near(d, (5.0 / self.zoom).max(3.0));
                }
                self.tip_edge = if self.links { None } else { h.edge };
                let hover = h.node.map(|i| (i, self.scene.nodes[i].row_at(d)));
                if hover != self.hover
                    || h.edge != self.hover_edge
                    || (self.zoom < TIP_ZOOM && hover.is_some())
                {
                    self.hover = hover;
                    self.hover_edge = h.edge;
                    self.ctl.invalidate();
                }
            }
        }
    }

    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        let p = Point::new(args.x, args.y);
        match self.drag.take() {
            Some(Drag::Link {
                from, snap, moved, ..
            }) => {
                if let Some(to) = snap.filter(|_| moved) {
                    let port = |r: RowRef| {
                        self.scene.nodes[r.0].compartments[r.1][r.2]
                            .port
                            .clone()
                            .unwrap_or_default()
                    };
                    let mut a = DiagramLinkArgs {
                        from_key: self.scene.nodes[from.0].key.clone(),
                        from_port: port(from),
                        to_key: self.scene.nodes[to.0].key.clone(),
                        to_port: port(to),
                    };
                    if self.row_gestures && to.0 == from.0 {
                        ccl::fire!(self.on_reorder, app, self, &mut a);
                    } else if self.row_gestures && args.shift.contains(ShiftKey::Alt) {
                        ccl::fire!(self.on_reattach, app, self, &mut a);
                    } else {
                        ccl::fire!(self.on_link, app, self, &mut a);
                    }
                } else if !moved && self.selected != vec![from.0] {
                    // A click on a row: its box is selected.
                    self.selected = vec![from.0];
                    self.changed(app);
                }
            }
            Some(Drag::Pending { .. }) if self.links && self.row_drag => {
                // A click on a row without a port (the "more" row) acts.
                let mut h = self.hit(p);
                if h.row.is_some() && h.port.is_none() {
                    ccl::fire!(self.on_activate, app, self, &mut h);
                }
            }
            Some(Drag::Moving { .. }) => self.changed(app),
            Some(Drag::Band { start, cur }) => {
                let (a, b) = (self.to_diagram(start), self.to_diagram(cur));
                let r = Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y));
                for (i, n) in self.scene.nodes.iter().enumerate() {
                    if !n.rect().intersect(&r).is_empty() && !self.selected.contains(&i) {
                        self.selected.push(i);
                    }
                }
                self.changed(app);
            }
            _ => {}
        }
        self.ctl.invalidate();
        if args.button == MouseButton::Right {
            let mut a = self.hit(p);
            ccl::fire!(self.on_context, app, self, &mut a);
        }
    }

    fn mouse_leave(&mut self, app: &mut App) {
        if std::mem::take(&mut self.zoom_pending) {
            self.changed(app);
        }
        if self.hover.take().is_some() {
            self.ctl.invalidate();
        }
    }

    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if args.handled {
            return;
        }
        args.handled = true;
        if args.shift.contains(ShiftKey::Ctrl) {
            let f = if args.delta > 0 { 1.15 } else { 1.0 / 1.15 };
            let at = self.last_mouse;
            self.set_zoom(self.zoom * f, Some(at));
            // The IDE saves the zoom (a file write): once per burst of
            // notches, the rest when the pointer next moves or leaves.
            if self
                .zoom_told
                .is_none_or(|t| t.elapsed() > std::time::Duration::from_millis(350))
            {
                self.zoom_told = Some(std::time::Instant::now());
                self.zoom_pending = false;
                self.changed(app);
            } else {
                self.zoom_pending = true;
            }
            return;
        }
        let step = 60 * args.delta.signum();
        if args.shift.contains(ShiftKey::Shift) {
            self.scroll.x -= step;
        } else {
            self.scroll.y -= step;
        }
        self.ctl.invalidate();
    }

    fn dbl_click(&mut self, app: &mut App) {
        ccl::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        self.drag = None;
        let mut a = self.hit(self.last_mouse);
        if a.node.is_some() {
            ccl::fire!(self.on_activate, app, self, &mut a);
        } else if self.links && a.edge.is_some() {
            self.selected_edge = a.edge;
            self.edge_event(app, EdgeAction::Activate);
        }
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let shift = args.shift.contains(ShiftKey::Shift);
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        match key {
            VirtualKey::DELETE | VirtualKey::BACK
                if self.selected_edge.is_some()
                    && (key == VirtualKey::DELETE || self.backspace_deletes) =>
            {
                self.command(app, "delete-edge")
            }
            VirtualKey::BACK if self.backspace_deletes => self.command(app, "delete"),
            VirtualKey::DELETE => self.command(app, if shift { "delete" } else { "hide" }),
            VirtualKey(0x71) => self.command(app, "rename"),
            VirtualKey::INSERT => self.command(app, "insert"),
            VirtualKey::RETURN if self.selected_edge.is_some() => {
                self.edge_event(app, EdgeAction::Activate)
            }
            VirtualKey::RETURN => {
                if let Some(&i) = self.selected.first() {
                    let n = &self.scene.nodes[i];
                    let mut a = DiagramHitArgs {
                        node: Some(i),
                        key: Some(n.key.clone()),
                        at: n.at.clone(),
                        ..Default::default()
                    };
                    ccl::fire!(self.on_activate, app, self, &mut a);
                }
            }
            VirtualKey::ESCAPE if self.legend => {
                self.legend = false;
                self.ctl.invalidate();
            }
            VirtualKey::ESCAPE => {
                if matches!(self.drag, Some(Drag::Link { .. })) {
                    self.drag = None;
                }
                if self.selected_edge.take().is_some() {
                    self.edge_event(app, EdgeAction::Select);
                }
                self.selected.clear();
                self.ctl.invalidate();
                self.changed(app);
            }
            VirtualKey::HOME => {
                self.fit();
                self.changed(app);
            }
            // L: the legend (class, module and call diagrams).
            VirtualKey(0x4C)
                if !ctrl && !shift && !args.shift.contains(ShiftKey::Alt) && !self.links =>
            {
                let on = !self.legend;
                self.set_legend(on);
            }
            // F: fit everything (the hint at the bottom says so).
            VirtualKey(0x46) if !ctrl && !shift && !args.shift.contains(ShiftKey::Alt) => {
                self.fit();
                self.changed(app);
            }
            VirtualKey(0xBB) | VirtualKey(0x6B) => {
                self.set_zoom(self.zoom * 1.2, None);
                self.changed(app);
            }
            VirtualKey(0xBD) | VirtualKey(0x6D) => {
                self.set_zoom(self.zoom / 1.2, None);
                self.changed(app);
            }
            VirtualKey::UP | VirtualKey::DOWN | VirtualKey::LEFT | VirtualKey::RIGHT
                if !self.links && !args.shift.contains(ShiftKey::Alt) =>
            {
                // Class, module and call diagrams: the arrows walk from box
                // to box (Alt+arrow moves the box).
                let (dx, dy) = match key {
                    VirtualKey::UP => (0, -1),
                    VirtualKey::DOWN => (0, 1),
                    VirtualKey::LEFT => (-1, 0),
                    _ => (1, 0),
                };
                let next = match self.selected.first() {
                    Some(&i) => self.scene.neighbor_in_direction(i, dx, dy),
                    None => self.scene.first_box(),
                };
                if let Some(i) = next {
                    let key = self.scene.nodes[i].key.clone();
                    self.select_keys(std::slice::from_ref(&key));
                    self.reveal(&key);
                    self.changed(app);
                }
                self.ctl.invalidate();
            }
            VirtualKey::UP | VirtualKey::DOWN | VirtualKey::LEFT | VirtualKey::RIGHT => {
                let step = if ctrl { 1 } else { 8 };
                let (dx, dy) = match key {
                    VirtualKey::UP => (0, -step),
                    VirtualKey::DOWN => (0, step),
                    VirtualKey::LEFT => (-step, 0),
                    _ => (step, 0),
                };
                if self.selected.is_empty() {
                    self.scroll = Point::new(self.scroll.x + dx * 4, self.scroll.y + dy * 4);
                } else {
                    for &i in &self.selected {
                        let p = self.scene.nodes[i].pos;
                        self.scene.nodes[i].pos = Point::new(p.x + dx, p.y + dy);
                    }
                    self.changed(app);
                }
                self.ctl.invalidate();
            }
            _ => return,
        }
        args.key = None;
    }

    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), ccl::styles::adapt(colors::BACK));
        // A light grid, 24 diagram pixels apart.
        let step = (24.0 * self.zoom).round() as i32;
        if self.links && step >= 8 {
            // A quiet grid of one-device-pixel lines.
            // One-pixel rectangles: no anti-aliased path per grid line.
            let color = ccl::styles::adapt(Color::Rgb(238, 241, 246));
            let ox = (-self.scroll.x).rem_euclid(step);
            let oy = (-self.scroll.y).rem_euclid(step);
            let mut x = ox;
            while x < w {
                c.fill_rect(Rect::new(x, 0, x + 1, h), color);
                x += step;
            }
            let mut y = oy;
            while y < h {
                c.fill_rect(Rect::new(0, y, w, y + 1), color);
                y += step;
            }
        } else if step >= 8 {
            let ox = (-self.scroll.x).rem_euclid(step);
            let oy = (-self.scroll.y).rem_euclid(step);
            let mut x = ox;
            while x < w {
                c.line(
                    Point::new(x, 0),
                    Point::new(x, h),
                    ccl::styles::adapt(colors::GRID),
                    PenStyle::Solid,
                );
                x += step;
            }
            let mut y = oy;
            while y < h {
                c.line(
                    Point::new(0, y),
                    Point::new(w, y),
                    ccl::styles::adapt(colors::GRID),
                    PenStyle::Solid,
                );
                y += step;
            }
        }
        if self.scene.nodes.is_empty() {
            let msg = if self.message.is_empty() {
                "Nothing to show."
            } else {
                self.message.as_str()
            };
            // One line each, centered as a block.
            let lines: Vec<&str> = msg.lines().collect();
            let lh = c.text_height(&info.font) + 4;
            let top = (h - lh * lines.len() as i32) / 2;
            for (k, l) in lines.iter().enumerate() {
                let y = top + lh * k as i32;
                c.text_rect(
                    Rect::new(8, y, w - 8, y + lh),
                    l,
                    &info.font,
                    ccl::styles::adapt(if k == 0 { colors::TEXT } else { colors::DIM }),
                    Alignment::Center,
                    TextLayout::Center,
                );
            }
            return;
        }
        let valid = |to: RowRef| match &self.drag {
            Some(Drag::Link { from, .. }) => self.can_link(*from, to),
            _ => true,
        };
        let faded = self.faded();
        let extra = LinkPaint {
            selected_edge: self.selected_edge,
            hover_edge: self.hover_edge,
            drag: match &self.drag {
                Some(Drag::Link {
                    from,
                    cur,
                    snap,
                    moved: true,
                    ..
                }) => Some((*from, self.to_diagram(*cur), *snap)),
                _ => None,
            },
            valid: matches!(self.drag, Some(Drag::Link { moved: true, .. }))
                .then_some(&valid as &dyn Fn(RowRef) -> bool),
            dim: self.links,
            faded: faded.as_deref(),
        };
        paint_scene_ex(
            c,
            &self.scene,
            self.zoom,
            self.scroll,
            &self.selected,
            self.hover,
            Rect::new(0, 0, w, h),
            &extra,
        );
        self.paint_ghosts(c, info);
        if let Some(Drag::Band { start, cur }) = &self.drag {
            let r = Rect::new(
                start.x.min(cur.x),
                start.y.min(cur.y),
                start.x.max(cur.x),
                start.y.max(cur.y),
            );
            c.frame_rect(r, ccl::styles::adapt(colors::ACCENT));
        }
        // A line under the pointer says what it relates; zoomed far out the
        // box under the pointer says its name.
        let tip: Option<String> = if self.drag.is_some() {
            None
        } else if let Some(e) = self.tip_edge.filter(|&e| e < self.scene.edges.len()) {
            Some(self.scene.edge_tip(e))
        } else if self.zoom < TIP_ZOOM {
            self.hover
                .and_then(|(i, _)| self.scene.nodes.get(i))
                .map(|n| n.title.clone())
        } else {
            None
        };
        if let Some(tip) = tip {
            let m = self.last_mouse;
            let lines: Vec<&str> = tip.lines().collect();
            let tw = lines
                .iter()
                .map(|l| c.text_width(l, &info.font))
                .max()
                .unwrap_or(0)
                + 12;
            let lh = c.text_height(&info.font);
            let th = lh * lines.len() as i32 + 6;
            let x = (m.x + 14).min(w - tw - 2).max(2);
            let y = if m.y + 22 + th > h {
                (m.y - th - 6).max(2)
            } else {
                m.y + 20
            };
            let r = Rect::new(x, y, x + tw, y + th);
            c.fill_rect(r, ccl::styles::adapt(Color::Rgb(255, 255, 225)));
            c.frame_rect(r, ccl::styles::adapt(Color::Rgb(90, 90, 90)));
            for (k, l) in lines.iter().enumerate() {
                c.text_out(
                    Point::new(x + 6, y + 3 + k as i32 * lh),
                    l,
                    &info.font,
                    ccl::styles::adapt(Color::Rgb(20, 20, 20)),
                );
            }
        }
        if self.legend {
            paint_legend(c, &info.font, w, h, self.scene.kind);
        }
        if self.shows_part() {
            // Part of the diagram is out of view: say so, and show where.
            let msg = "Showing part of the diagram: press F to fit it all, or click the overview";
            let tw = c.text_width(msg, &info.font) + 16;
            let th = c.text_height(&info.font) + 8;
            if tw < w - 20 {
                let r = Rect::new(10, h - th - 8, 10 + tw, h - 8);
                c.fill_rect(r, ccl::styles::adapt(Color::Rgb(255, 248, 214)));
                c.frame_rect(r, ccl::styles::adapt(Color::Rgb(196, 170, 70)));
                c.text_out(
                    Point::new(r.left + 8, r.top + 4),
                    msg,
                    &info.font,
                    ccl::styles::adapt(Color::Rgb(70, 56, 0)),
                );
            }
            if let Some((r, sc, b)) = self.minimap() {
                c.fill_rect(r, ccl::styles::adapt(Color::Rgb(255, 255, 255)));
                c.frame_rect(r, ccl::styles::adapt(colors::BORDER));
                let map = |x: f64, y: f64| {
                    Point::new(
                        r.left + 1 + ((x - b.left as f64) * sc).round() as i32,
                        r.top + 1 + ((y - b.top as f64) * sc).round() as i32,
                    )
                };
                for n in &self.scene.nodes {
                    let q = n.rect();
                    let (a, d) = (
                        map(q.left as f64, q.top as f64),
                        map(q.right as f64, q.bottom as f64),
                    );
                    c.fill_rect(
                        Rect::new(a.x, a.y, (d.x).max(a.x + 2), (d.y).max(a.y + 2)),
                        ccl::styles::adapt(if n.alert { colors::ALERT } else { colors::EDGE }),
                    );
                }
                let z = self.zoom;
                let (a, d) = (
                    map(self.scroll.x as f64 / z, self.scroll.y as f64 / z),
                    map(
                        (self.scroll.x + w) as f64 / z,
                        (self.scroll.y + h) as f64 / z,
                    ),
                );
                let v = Rect::new(
                    a.x.max(r.left),
                    a.y.max(r.top),
                    d.x.min(r.right - 1),
                    d.y.min(r.bottom - 1),
                );
                c.frame_rect(v, ccl::styles::adapt(colors::ACCENT));
            }
        }
        // The zoom, at the bottom right.
        let z = format!("{:.0}%", self.zoom * 100.0);
        let tw = c.text_width(&z, &info.font);
        c.text_out(
            Point::new(w - tw - 10, h - c.text_height(&info.font) - 6),
            &z,
            &info.font,
            ccl::styles::adapt(colors::DIM),
        );
    }
}

ccl::published! { impl DiagramView { @base ctl; } }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::designer::uml::diagram::{DiagramDoc, DiagramKind};
    use crate::model::Model;
    use crate::model::rust::parse_text;
    use ccl::graphics::RecordingCanvas;

    fn scene() -> Scene {
        let f = parse_text(
            "app",
            "pub trait T { fn f(&self); }\npub struct A { pub b: Vec<B> }\npub struct B;\nimpl T for A { fn f(&self) {} }\n",
        );
        let m = Model::resolve(&[&f]);
        let mut d = DiagramDoc::new(DiagramKind::Class, "app");
        for k in ["app::T", "app::A", "app::B"] {
            d.add(k);
        }
        super::scene::class_scene(
            &m,
            &d,
            &ccl::graphics::MonospaceMetrics {
                cell: Size::new(7, 15),
            },
        )
    }

    #[test]
    fn the_view_paints_boxes_and_drags_them() {
        let mut app = App::headless();
        let host = app.create_form::<ccl::forms::Form>();
        let v = app.create_control::<DiagramView>(Some(host.id()), host.id());
        let moved = std::rc::Rc::new(std::cell::Cell::new(0));
        app.with_taken_as::<DiagramView, _>(v, |_, v| {
            v.ctl.set_bounds(0, 0, 800, 600);
            v.set_scene(scene(), &[]);
        });
        {
            let moved = moved.clone();
            app.get_mut::<DiagramView>(v)
                .unwrap()
                .on_changed
                .set(move |_, _, _| moved.set(moved.get() + 1));
        }
        let mut c = RecordingCanvas::new();
        app.get::<DiagramView>(v).unwrap().paint(
            &mut c,
            &PaintInfo {
                color: Color::Rgb(255, 255, 255),
                font: Font::default(),
                enabled: true,
                focused: false,
                client: Rect::new(0, 0, 800, 600),
            },
        );
        let text: Vec<&String> = c.ops.iter().filter(|o| o.starts_with("text")).collect();
        assert!(
            text.iter().any(|t| t.contains("\u{00AB}trait\u{00BB}")),
            "{text:?}"
        );
        assert!(text.iter().any(|t| t.contains("\"b: Vec<B>\"")), "{text:?}");
        // Drag A by (40, 16): it lands on the grid, and the change is told.
        let a0 = app.get::<DiagramView>(v).unwrap().scene().nodes[1].pos;
        let start = app
            .get::<DiagramView>(v)
            .map(|v| {
                let r = v.scene().nodes[1].rect();
                Point::new(
                    (r.left as f64 * v.zoom) as i32 - v.scroll.x + 10,
                    (r.top as f64 * v.zoom) as i32 - v.scroll.y + 5,
                )
            })
            .unwrap();
        app.with_taken_as::<DiagramView, _>(v, |app, v| {
            v.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: start.x,
                    y: start.y,
                },
            );
            v.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: start.x + 20,
                    y: start.y + 8,
                },
            );
            v.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: start.x + 40,
                    y: start.y + 16,
                },
            );
            v.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: start.x + 40,
                    y: start.y + 16,
                },
            );
        });
        let a1 = app.get::<DiagramView>(v).unwrap().scene().nodes[1].pos;
        assert_eq!((a1.x % 8, a1.y % 8), (0, 0));
        assert!(
            (a1.x - a0.x - 40).abs() <= 4 && (a1.y - a0.y - 16).abs() <= 4,
            "{a0:?} -> {a1:?}"
        );
        assert!(moved.get() >= 2, "selection and move are told");
        assert_eq!(
            app.get::<DiagramView>(v).unwrap().selected_keys(),
            ["app::A"]
        );
        // Zoom keeps the point under the mouse.
        app.with_taken_as::<DiagramView, _>(v, |_, v| {
            let before = v.to_diagram(Point::new(100, 100));
            v.set_zoom(2.0, Some(Point::new(100, 100)));
            assert_eq!(v.to_diagram(Point::new(100, 100)), before);
        });
    }
}
