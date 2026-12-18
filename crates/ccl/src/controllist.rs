//! `ControlList` (VCL 10.4): a virtual list whose rows are drawn from one
//! designed item.  The controls placed on the list form the item
//! template; at run time `OnBeforeDrawItem` fills them for each visible
//! row (`Label1.Caption := Data[Index]`) and the list draws them there.
//! Only the visible rows are asked for, so `ItemCount` can be large.
//!
//! How: at run time the template controls move into a hidden inner panel
//! (so they never show by themselves).  For each visible row the list
//! fires `OnBeforeDrawItem`, lets the template lay itself out, and records
//! the template's painting; the list's paint replays the recordings at
//! the rows.

use crate::app::App;
use crate::comctrls::{down_fill, hot_fill};
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::extctrls::Panel;
use crate::graphics::{Canvas, Image, PenStyle, TextMetrics};
use crate::messages::*;
use crate::ownerdraw::OwnerDrawState;
use crate::types::*;

crate::ccl_enum! {
    /// `ColumnLayout`: one item per row, or a grid of `ItemWidth` items
    /// filled down the columns or along the rows.
    #[derive(Default)]
    pub enum ControlListColumnLayout {
        #[default]
        Single => "cltSingle",
        MultiTopToBottom => "cltMultiTopToBottom",
        MultiLeftToRight => "cltMultiLeftToRight",
    }
}

/// `OnBeforeDrawItem`: item `index` is about to be drawn in `rect` (client
/// coordinates); set the template controls for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ControlListItemArgs {
    pub index: i32,
    pub rect: Rect,
    pub state: OwnerDrawState,
}

/// One recorded drawing call, in item coordinates.
#[derive(Clone)]
enum Op {
    Fill(Rect, Color),
    Frame(Rect, Color),
    Line(Point, Point, Color, PenStyle),
    Text(Point, String, Font, Color),
    Image(Point, Image),
}

/// A canvas that records what the template paints.
struct Recorder<'a> {
    metrics: &'a dyn TextMetrics,
    ops: Vec<Op>,
    origin: Point,
}

impl TextMetrics for Recorder<'_> {
    fn text_extent(&self, text: &str, font: &Font) -> Size {
        self.metrics.text_extent(text, font)
    }
    fn character_cell(&self) -> Option<Size> {
        self.metrics.character_cell()
    }
}

impl Canvas for Recorder<'_> {
    fn fill_rect(&mut self, r: Rect, color: Color) {
        self.ops
            .push(Op::Fill(r.offset(self.origin.x, self.origin.y), color));
    }
    fn frame_rect(&mut self, r: Rect, color: Color) {
        self.ops
            .push(Op::Frame(r.offset(self.origin.x, self.origin.y), color));
    }
    fn line(&mut self, from: Point, to: Point, color: Color, style: PenStyle) {
        let o = self.origin;
        self.ops.push(Op::Line(
            from.offset(o.x, o.y),
            to.offset(o.x, o.y),
            color,
            style,
        ));
    }
    fn text_out(&mut self, pos: Point, text: &str, font: &Font, color: Color) {
        self.ops.push(Op::Text(
            pos.offset(self.origin.x, self.origin.y),
            text.to_string(),
            font.clone(),
            color,
        ));
    }
    fn draw_image(&mut self, pos: Point, img: &Image) {
        self.ops.push(Op::Image(
            pos.offset(self.origin.x, self.origin.y),
            img.clone(),
        ));
    }
    // The row clips; a control's own clipping is not recorded.
    fn set_clip(&mut self, _r: Option<Rect>) -> Option<Rect> {
        None
    }
    fn set_origin(&mut self, origin: Point) -> Point {
        std::mem::replace(&mut self.origin, origin)
    }
    fn origin(&self) -> Point {
        self.origin
    }
}

fn replay(c: &mut dyn Canvas, ops: &[Op]) {
    for op in ops {
        match op {
            Op::Fill(r, col) => c.fill_rect(*r, *col),
            Op::Frame(r, col) => c.frame_rect(*r, *col),
            Op::Line(a, b, col, s) => c.line(*a, *b, *col, *s),
            Op::Text(p, t, f, col) => c.text_out(*p, t, f, *col),
            Op::Image(p, img) => c.draw_image(*p, img),
        }
    }
}

/// Records `id` and its visible children, `id` at `at` (item coordinates).
fn record(app: &App, rec: &mut Recorder, id: ComponentId, at: Point) {
    let Some(c) = app.control(id) else { return };
    let Some(info) = app.paint_info(id) else {
        return;
    };
    let old = rec.set_origin(at);
    c.paint_with_app(app, rec, &info);
    rec.set_origin(old);
    let o = c.client_origin();
    for ch in c.ctl().children() {
        if let Some(k) = app.control(*ch)
            && k.ctl().visible()
        {
            let b = k.ctl().bounds();
            record(
                app,
                rec,
                *ch,
                Point::new(at.x + o.x + b.left, at.y + o.y + b.top),
            );
        }
    }
}

const SCROLL_BAR: i32 = 17;

/// `ControlList`: `ItemCount` rows drawn from the template controls placed
/// on it; `ItemIndex` is selected, `HotItemIndex` under the mouse.
#[derive(Debug)]
pub struct ControlList {
    pub ctl: ControlBase,
    item_count: i32,
    item_height: i32,
    item_width: i32,
    column_layout: ControlListColumnLayout,
    item_index: i32,
    hot_item_index: i32,
    /// Pixels scrolled.
    top: i32,
    /// The hidden panel holding the template at run time.
    host: Option<ComponentId>,
    /// The recorded rows: index and drawing.
    rows: Vec<(i32, Vec<Op>)>,
    pending: bool,
    pub on_before_draw_item: Event<ControlListItemArgs>,
    pub on_item_click: Event<()>,
    pub on_item_dbl_click: Event<()>,
}

impl Default for ControlList {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(250, 300);
        ctl.tab_stop = true;
        ctl.border_style = BorderStyle::Single;
        ControlList {
            ctl,
            item_count: 0,
            item_height: 48,
            item_width: 0,
            column_layout: ControlListColumnLayout::Single,
            item_index: -1,
            hot_item_index: -1,
            top: 0,
            host: None,
            rows: Vec::new(),
            pending: true,
            on_before_draw_item: Event::new(),
            on_item_click: Event::new(),
            on_item_dbl_click: Event::new(),
        }
    }
}

impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Op::Fill(r, _) => write!(f, "Fill({r:?})"),
            Op::Frame(r, _) => write!(f, "Frame({r:?})"),
            Op::Line(a, b, ..) => write!(f, "Line({a:?}, {b:?})"),
            Op::Text(p, t, ..) => write!(f, "Text({p:?}, {t:?})"),
            Op::Image(p, _) => write!(f, "Image({p:?})"),
        }
    }
}

impl ControlList {
    /// `ItemCount`.
    pub fn item_count(&self) -> i32 {
        self.item_count
    }
    /// `ItemCount`: how many rows (drawn on the next idle cycle).
    pub fn set_item_count(&mut self, n: i32) {
        let n = n.max(0);
        if n != self.item_count {
            self.item_count = n;
            if self.item_index >= n {
                self.item_index = n - 1;
            }
            self.top = self.top.min(self.max_top());
            self.invalidate_items();
            self.ctl.mark_dirty(Dirty::LAYOUT);
        }
    }
    crate::property! {
        /// `ColumnLayout`.
        column_layout, set_column_layout: ControlListColumnLayout => Dirty::PAINT;
    }
    /// `ItemHeight`: the height of a row (and of the template).
    pub fn item_height(&self) -> i32 {
        self.item_height
    }
    pub fn set_item_height(&mut self, v: i32) {
        self.item_height = v.max(1);
        self.invalidate_items();
    }
    /// `ItemWidth`: the width of an item in a multi-column layout (0: the
    /// list's width).
    pub fn item_width(&self) -> i32 {
        self.item_width
    }
    pub fn set_item_width(&mut self, v: i32) {
        self.item_width = v.max(0);
        self.invalidate_items();
    }
    /// `ItemIndex`: the selected item; -1 for none.
    pub fn item_index(&self) -> i32 {
        self.item_index
    }
    pub fn set_item_index(&mut self, i: i32) {
        let i = i.clamp(-1, self.item_count - 1);
        if i != self.item_index {
            self.item_index = i;
            self.invalidate_items();
        }
    }
    /// `HotItemIndex`: the item under the mouse; -1 for none.
    pub fn hot_item_index(&self) -> i32 {
        self.hot_item_index
    }
    /// The rows are drawn again on the next idle cycle (the data changed).
    pub fn invalidate_items(&mut self) {
        self.pending = true;
        self.ctl.invalidate();
    }
    /// The width of the area items go in (inside the scroll bar).
    fn view(&self) -> Size {
        let b = i32::from(self.ctl.border_style() == BorderStyle::Single);
        let (w, h) = (self.ctl.width() - 2 * b, self.ctl.height() - 2 * b);
        let full = self.content_extent(w);
        let bar = if full > h { SCROLL_BAR } else { 0 };
        Size::new((w - bar).max(0), h.max(0))
    }
    /// Items per line and the size of an item, for an area `w` wide.
    fn grid(&self, w: i32) -> (i32, Size) {
        match self.column_layout {
            ControlListColumnLayout::Single => (1, Size::new(w.max(1), self.item_height)),
            _ => {
                let iw = if self.item_width > 0 {
                    self.item_width
                } else {
                    w.max(1)
                };
                ((w / iw).max(1), Size::new(iw, self.item_height))
            }
        }
    }
    /// The height of all the items (scrolling is vertical).
    fn content_extent(&self, w: i32) -> i32 {
        let (per, s) = self.grid(w);
        ((self.item_count + per - 1) / per) * s.cy
    }
    fn max_top(&self) -> i32 {
        let v = self.view();
        (self.content_extent(v.cx) - v.cy).max(0)
    }
    /// The rectangle of item `i` (client coordinates, scrolled).
    pub fn item_rect(&self, i: i32) -> Rect {
        let v = self.view();
        let (per, s) = self.grid(v.cx);
        let (row, col) = match self.column_layout {
            ControlListColumnLayout::MultiTopToBottom => {
                let rows = ((self.item_count + per - 1) / per).max(1);
                (i % rows, i / rows)
            }
            _ => (i / per, i % per),
        };
        Rect::bounds(col * s.cx, row * s.cy - self.top, s.cx, s.cy)
    }
    /// The items at least partly in view.
    pub fn visible_items(&self) -> Vec<i32> {
        let v = self.view();
        let (per, s) = self.grid(v.cx);
        if self.item_count == 0 || s.cy <= 0 {
            return Vec::new();
        }
        let rows = (self.item_count + per - 1) / per;
        let (first, last) = (
            self.top / s.cy,
            ((self.top + v.cy - 1) / s.cy).min(rows - 1),
        );
        let mut out: Vec<i32> = (first..=last.max(first))
            .flat_map(|r| (0..per).map(move |c| (r, c)))
            .map(|(r, c)| match self.column_layout {
                ControlListColumnLayout::MultiTopToBottom => c * rows + r,
                _ => r * per + c,
            })
            .filter(|i| *i < self.item_count)
            .collect();
        out.sort_unstable();
        out
    }
    /// `ItemAtPos`: the item at a client point; -1 for none.
    pub fn item_at_pos(&self, x: i32, y: i32) -> i32 {
        let p = Point::new(x, y);
        self.visible_items()
            .into_iter()
            .find(|i| self.item_rect(*i).contains(p))
            .unwrap_or(-1)
    }
    /// Moves the template controls into a hidden panel (run time only).
    fn ensure_host(&mut self, app: &mut App) {
        if self.ctl.base.is_designing() || self.host.is_some_and(|h| app.exists(h)) {
            return;
        }
        let me = self.ctl.base.id();
        let template: Vec<ComponentId> = self.ctl.children().to_vec();
        let mut panel = Panel {
            bevel_outer: BevelKind::None,
            ..Panel::default()
        };
        panel.ctl.set_visible(false);
        let host = app.insert_boxed(Box::new(panel), Some(me));
        app.set_parent(host, Some(me));
        for t in template {
            app.set_parent(t, Some(host));
        }
        self.host = Some(host);
    }
    /// Fires `OnBeforeDrawItem` for each visible item and records the
    /// template drawn for it.
    pub fn render(&mut self, app: &mut App) {
        self.pending = false;
        self.ensure_host(app);
        self.rows.clear();
        let Some(host) = self.host else { return };
        let me = self.ctl.base.id();
        let size = self.grid(self.view().cx).1;
        if let Some(h) = app.control_mut(host) {
            h.ctl_mut().set_bounds(0, 0, size.cx, size.cy);
        }
        let back = app.effective_color(me);
        for i in self.visible_items() {
            let state = OwnerDrawState {
                selected: i == self.item_index,
                hot: i == self.hot_item_index,
                focused: i == self.item_index && self.ctl.focused(),
                ..Default::default()
            };
            if let Some(h) = app.control_mut(host) {
                h.ctl_mut().set_color(if state.selected {
                    down_fill()
                } else if state.hot {
                    hot_fill()
                } else {
                    back
                });
            }
            let mut a = ControlListItemArgs {
                index: i,
                rect: self.item_rect(i),
                state,
            };
            crate::fire!(self.on_before_draw_item, app, self, &mut a);
            crate::layout::align_controls(app, host);
            let mut rec = Recorder {
                metrics: app.metrics(),
                ops: Vec::new(),
                origin: Point::default(),
            };
            record(app, &mut rec, host, Point::default());
            let ops = rec.ops;
            self.rows.push((i, ops));
        }
        self.ctl.invalidate();
    }
    fn scroll_to(&mut self, app: &mut App, top: i32) {
        let top = top.clamp(0, self.max_top());
        if top != self.top {
            self.top = top;
            self.render(app);
        }
    }
    /// Scrolls item `i` into view.
    pub fn make_visible(&mut self, app: &mut App, i: i32) {
        let r = self.item_rect(i);
        let h = self.view().cy;
        if r.top < 0 {
            self.scroll_to(app, self.top + r.top);
        } else if r.bottom > h {
            self.scroll_to(app, self.top + r.bottom - h);
        }
    }
}

crate::impl_component!(ControlList, class = "ControlList", control = ctl);

impl Component for ControlList {
    fn loaded(&mut self, app: &mut App) {
        self.render(app);
    }
    fn wants_idle(&self) -> bool {
        self.pending
    }
    fn idle(&mut self, app: &mut App) {
        self.render(app);
    }
}

impl Control for ControlList {
    fn native_kind(&self) -> NativeKind {
        NativeKind::ScrollBox
    }
    fn client_insets(&self) -> Rect {
        let b = i32::from(self.ctl.border_style() == BorderStyle::Single);
        let bar = self.view().cx < self.ctl.width() - 2 * b;
        Rect::new(b, b, b + if bar { SCROLL_BAR } else { 0 }, b)
    }
    fn scroll_bars(&self) -> (Option<ScrollBarInfo>, Option<ScrollBarInfo>) {
        let v = self.view();
        let full = self.content_extent(v.cx);
        (
            None,
            (full > v.cy).then_some(ScrollBarInfo {
                range: full,
                page: v.cy,
                position: self.top,
            }),
        )
    }
    fn scroll(&mut self, app: &mut App, args: ScrollArgs) {
        if args.horizontal {
            return;
        }
        let page = self.view().cy;
        let top = match args.code {
            ScrollCode::LineUp => self.top - self.item_height,
            ScrollCode::LineDown => self.top + self.item_height,
            ScrollCode::PageUp => self.top - page,
            ScrollCode::PageDown => self.top + page,
            ScrollCode::Track(p) => p,
            ScrollCode::Top => 0,
            ScrollCode::Bottom => i32::MAX / 2,
        };
        self.scroll_to(app, top);
    }
    fn resize(&mut self, app: &mut App) {
        self.top = self.top.min(self.max_top());
        self.render(app);
        if !self.ctl.base.is_loading() {
            crate::fire!(self.ctl.on_resize, app, self, &mut ());
        }
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::HOME
                | VirtualKey::END
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        let i = self.item_at_pos(args.x, args.y);
        if i >= 0 {
            self.set_item_index(i);
            self.render(app);
            crate::fire!(self.on_item_click, app, self, &mut ());
        }
    }
    fn dbl_click(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_dbl_click, app, self, &mut ());
        if self.item_index >= 0 {
            crate::fire!(self.on_item_dbl_click, app, self, &mut ());
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let i = self.item_at_pos(args.x, args.y);
        if i != self.hot_item_index {
            self.hot_item_index = i;
            self.render(app);
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        if self.hot_item_index >= 0 {
            self.hot_item_index = -1;
            self.render(app);
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            self.scroll_to(app, self.top - args.delta.signum() * self.item_height);
            args.handled = true;
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let v = self.view();
        let (per, s) = self.grid(v.cx);
        let page = (v.cy / s.cy.max(1)).max(1) * per;
        let step_down = if self.column_layout == ControlListColumnLayout::MultiTopToBottom {
            1
        } else {
            per
        };
        let cur = self.item_index;
        let i = match key {
            VirtualKey::UP => cur - step_down,
            VirtualKey::DOWN => cur + step_down,
            VirtualKey::LEFT => cur - 1,
            VirtualKey::RIGHT => cur + 1,
            VirtualKey::PRIOR => cur - page,
            VirtualKey::NEXT => cur + page,
            VirtualKey::HOME => 0,
            VirtualKey::END => self.item_count - 1,
            _ => return,
        };
        args.key = None;
        if self.item_count == 0 {
            return;
        }
        let i = i.clamp(0, self.item_count - 1);
        if i != cur {
            self.set_item_index(i);
            self.make_visible(app, i);
            self.render(app);
            crate::fire!(self.on_item_click, app, self, &mut ());
        }
    }
    fn paint_with_app(&self, _app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), info.color);
        let o = self.client_origin();
        let v = self.view();
        let view = Rect::bounds(o.x, o.y, v.cx, v.cy);
        let designing = self.ctl.base.is_designing();
        if designing {
            // The template is the real controls at the top; the other rows
            // are outlined.
            let mut i = 1;
            loop {
                let r = self.item_rect(i).offset(o.x, o.y);
                if r.top >= view.bottom
                    || i > 50
                    || (r.left == 0 && i >= self.item_count.max(1) && self.item_count > 0)
                {
                    break;
                }
                c.frame_rect(r, Color::GRAY);
                i += 1;
            }
            c.frame_rect(self.item_rect(0).offset(o.x, o.y), Color::BLUE);
        } else {
            let old_clip = c.set_clip(Some(view));
            let old_origin = c.origin();
            for (i, ops) in &self.rows {
                let r = self.item_rect(*i).offset(o.x, o.y);
                c.set_clip(Some(r.intersect(&view)));
                c.set_origin(Point::new(old_origin.x + r.left, old_origin.y + r.top));
                replay(c, ops);
                c.set_origin(old_origin);
            }
            c.set_clip(old_clip);
        }
        if self.ctl.border_style() == BorderStyle::Single {
            crate::visuals::ml::frame_or(
                c,
                Rect::new(0, 0, w, h),
                Color::System(SystemColor::BtnShadow),
            );
        }
    }
}

crate::published! {
    impl ControlList {
        @base ctl;
        ItemCount: Int (item_count, set_item_count);
        ItemHeight: Int (item_height, set_item_height);
        ItemWidth: Int (item_width, set_item_width);
        ItemIndex: Int (item_index, set_item_index);
        ColumnLayout: Ident (column_layout, set_column_layout);
        BorderStyle: Ident { get(s) s.ctl.border_style(); set(s, v) s.ctl.set_border_style(v); }
        OnBeforeDrawItem: Event (on_before_draw_item);
        OnItemClick: Event (on_item_click);
        OnItemDblClick: Event (on_item_dbl_click);
    }
}

pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    classes.register::<ControlList>();
    crate::event::register_args_type::<ControlListItemArgs>(
        "ccl::controllist::ControlListItemArgs",
    );
}
