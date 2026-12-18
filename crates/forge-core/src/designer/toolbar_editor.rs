//! The Toolbar Editor: a tool bar's buttons drawn as the bar shows them
//! (pictures, captions, check and drop-down buttons, separators), dragged
//! to reorder; buttons to add buttons, separators and check buttons, to
//! delete and move them, and to add the standard New / Open / Save / Cut /
//! Copy / Paste / Undo buttons with their pictures; the selected button in
//! an object inspector grid and selected on the form.  Every change goes
//! through the designer, so it can be undone (Ctrl+Z, Ctrl+Y in the
//! editor too).  Design-time only.

use ccl::app::App;
use ccl::comctrls::{ToolBar, ToolButton, ToolButtonStyle};
use ccl::component::{Component, ComponentId, ComponentStateFlag};
use ccl::controls::*;
use ccl::event::Event;
use ccl::extctrls::{PaintBox, Panel, Splitter};
use ccl::forms::Form;
use ccl::graphics::{Canvas, Image, PenStyle, fit_text};
use ccl::imglist::ImageList;
use ccl::messages::*;
use ccl::stdctrls::{Button, CheckBox, ListBox};
use ccl::types::*;
use std::rc::Rc;

use super::DesignSurface;
use super::menu_tree::{Change, ChangeJob, ShowItem};
use super::propgrid::{PropPathArgs, PropertyGrid};

/// One button of the strip.
#[derive(Clone, Debug, PartialEq)]
pub struct StripButton {
    pub id: ComponentId,
    pub name: String,
    pub caption: String,
    /// `None` for a control that is not a tool button.
    pub style: Option<ToolButtonStyle>,
    pub picture: Option<Image>,
    pub down: bool,
    /// Where it is drawn, in strip coordinates (before scrolling).
    pub rect: Rect,
}

impl StripButton {
    fn is_separator(&self) -> bool {
        matches!(
            self.style,
            Some(ToolButtonStyle::Separator | ToolButtonStyle::Divider)
        )
    }
}

/// `OnSelect`, `OnDelete` (`button`, at `index`) and `OnAdd` (a new button
/// at `index`).
#[derive(Clone, Debug, PartialEq)]
pub struct StripArgs {
    pub button: Option<ComponentId>,
    pub index: usize,
}

/// `OnMove`: put `button` at `index` (counted after it left its place).
#[derive(Clone, Debug, PartialEq)]
pub struct StripMoveArgs {
    pub button: ComponentId,
    pub index: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Pending { from: usize, start: Point },
    Moving { from: usize, to: usize },
}

/// Space around the buttons.
const PAD: i32 = 10;

/// The editor's picture of a tool bar.
pub struct ToolStrip {
    pub(crate) ctl: ControlBase,
    buttons: Vec<StripButton>,
    selected: Option<usize>,
    hover: Option<usize>,
    drag: Option<Drag>,
    scroll: i32,
    pub on_select: Event<StripArgs>,
    pub on_move: Event<StripMoveArgs>,
    pub on_add: Event<StripArgs>,
    pub on_delete: Event<StripArgs>,
}

impl std::fmt::Debug for ToolStrip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ToolStrip({} buttons)", self.buttons.len())
    }
}

impl Default for ToolStrip {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(400, 52);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ctl.parent_color = false;
        ToolStrip {
            ctl,
            buttons: Vec::new(),
            selected: None,
            hover: None,
            drag: None,
            scroll: 0,
            on_select: Event::new(),
            on_move: Event::new(),
            on_add: Event::new(),
            on_delete: Event::new(),
        }
    }
}

/// How much bigger the strip draws pictures of `side` pixels: small
/// glyphs twice their size (pixel for pixel, so they stay crisp).
pub fn picture_zoom(side: i32) -> i32 {
    if side <= 16 { 2 } else { 1 }
}

/// The buttons of tool bar `bar`, laid out left to right as the editor
/// draws them: bigger than on the bar (pictures zoomed by
/// [`picture_zoom`]), and a button without a picture wide enough for its
/// caption.
pub fn strip_buttons(app: &App, bar: ComponentId) -> Vec<StripButton> {
    let Some(tb) = app.get::<ToolBar>(bar) else {
        return Vec::new();
    };
    let m = app.metrics();
    let font = app.effective_font(bar);
    let il = tb.images.and_then(|i| app.get::<ImageList>(i));
    let text_h = m.text_height(&font);
    let zoom = il.map_or(1, |l| picture_zoom(l.width.max(l.height)));
    let (pw, ph) = il.map_or((0, 0), |l| (l.width * zoom, l.height * zoom));
    let (bw, mut bh) = (
        (tb.button_width.max(23) + 8).max(pw + 14),
        (tb.button_height.max(22) + 8).max(ph + 12),
    );
    if tb.show_captions() && !tb.list() {
        bh += text_h;
    }
    let mut x = PAD;
    let mut out = Vec::new();
    for &id in app
        .control(bar)
        .map(|c| c.ctl().children())
        .unwrap_or_default()
    {
        let Some(c) = app.get_dyn(id) else { continue };
        let name = c.name().to_string();
        let b = app.get::<ToolButton>(id);
        let caption = b.map(|b| b.caption().to_string()).unwrap_or_default();
        let picture = b
            .filter(|b| b.image_index >= 0)
            .and_then(|b| il.and_then(|l| l.get(b.image_index)))
            .map(|p| {
                if zoom == 1 {
                    p.clone()
                } else {
                    p.scaled(p.width * zoom, p.height * zoom)
                }
            });
        let style = b.map(|b| b.style());
        let w = match style {
            Some(ToolButtonStyle::Separator | ToolButtonStyle::Divider) => 14,
            None => app
                .control(id)
                .map_or(bw, |c| c.ctl().width())
                .clamp(bw, 160),
            Some(s) => {
                let shown = if caption.is_empty() { &name } else { &caption };
                let tw = m.text_width(shown, &font);
                let mut w = match (&picture, tb.show_captions() && !caption.is_empty()) {
                    (None, _) => bw.max(tw + 16),
                    (Some(_), true) if tb.list() => bw + tw + 8,
                    (Some(_), true) => bw.max(tw + 12),
                    (Some(_), false) => bw,
                };
                if s == ToolButtonStyle::DropDown {
                    w += 14;
                }
                w
            }
        };
        out.push(StripButton {
            id,
            name,
            caption,
            style,
            picture,
            down: b.is_some_and(ToolButton::down),
            rect: Rect::bounds(x, PAD, w, bh),
        });
        x += w + 2;
    }
    out
}

/// Where button `from` lands when dropped at `x` (strip coordinates): its
/// index among the others.
pub fn drop_index(buttons: &[StripButton], from: usize, x: i32) -> usize {
    buttons
        .iter()
        .enumerate()
        .filter(|(i, b)| *i != from && (b.rect.left + b.rect.right) / 2 < x)
        .count()
}

impl ToolStrip {
    pub fn buttons(&self) -> &[StripButton] {
        &self.buttons
    }

    /// Shows the buttons of `bar`, selecting `select` (or keeping the
    /// selected place).
    pub fn refresh(&mut self, app: &App, bar: ComponentId, select: Option<ComponentId>) {
        let keep = self.selected;
        self.buttons = strip_buttons(app, bar);
        let n = self.buttons.len();
        self.selected = select
            .and_then(|s| self.buttons.iter().position(|b| b.id == s))
            .or_else(|| keep.map(|k| k.min(n.saturating_sub(1))))
            .filter(|_| n > 0)
            .or((n > 0).then_some(0));
        self.drag = None;
        self.scroll_to_selected();
        self.ctl.invalidate();
    }

    /// The height that shows the buttons.
    pub fn needed_height(&self) -> i32 {
        self.buttons
            .first()
            .map_or(52, |b| b.rect.height() + 2 * PAD)
    }

    pub fn selected_button(&self) -> Option<ComponentId> {
        self.selected
            .and_then(|i| self.buttons.get(i))
            .map(|b| b.id)
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }

    fn scroll_to_selected(&mut self) {
        let Some(b) = self.selected.and_then(|i| self.buttons.get(i)) else {
            self.scroll = 0;
            return;
        };
        let w = self.ctl.width();
        if b.rect.left - PAD < self.scroll {
            self.scroll = (b.rect.left - PAD).max(0);
        } else if b.rect.right + PAD > self.scroll + w {
            self.scroll = b.rect.right + PAD - w;
        }
    }

    fn button_at(&self, x: i32, y: i32) -> Option<usize> {
        let p = Point::new(x + self.scroll, y);
        self.buttons
            .iter()
            .position(|b| b.rect.inflate(1, PAD).contains(p))
    }

    fn select(&mut self, app: &mut App, i: usize) {
        if self.buttons.is_empty() {
            return;
        }
        let i = i.min(self.buttons.len() - 1);
        if self.selected == Some(i) {
            return;
        }
        self.selected = Some(i);
        self.scroll_to_selected();
        self.ctl.invalidate();
        let mut a = StripArgs {
            button: Some(self.buttons[i].id),
            index: i,
        };
        ccl::fire!(self.on_select, app, self, &mut a);
    }

    fn fire_move(&mut self, app: &mut App, from: usize, index: usize) {
        if index == from || from >= self.buttons.len() {
            return;
        }
        let mut a = StripMoveArgs {
            button: self.buttons[from].id,
            index,
        };
        ccl::fire!(self.on_move, app, self, &mut a);
    }
}

ccl::impl_component!(ToolStrip, class = "ToolStrip", control = ctl);

impl Component for ToolStrip {}

impl Control for ToolStrip {
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::LEFT
                | VirtualKey::RIGHT
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::DELETE
                | VirtualKey::INSERT
        )
    }

    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        app.set_focus(self.ctl.base.id());
        let Some(i) = self.button_at(args.x, args.y) else {
            return;
        };
        self.select(app, i);
        if args.button == MouseButton::Left {
            self.drag = Some(Drag::Pending {
                from: i,
                start: Point::new(args.x, args.y),
            });
        }
    }

    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let hover = self.button_at(args.x, args.y);
        if hover != self.hover {
            self.hover = hover;
            self.ctl.invalidate();
        }
        let from = match self.drag {
            Some(Drag::Pending { from, start }) if (args.x - start.x).abs() > 4 => from,
            Some(Drag::Moving { from, .. }) => from,
            _ => return,
        };
        let to = drop_index(&self.buttons, from, args.x + self.scroll);
        self.drag = Some(Drag::Moving { from, to });
        self.ctl.invalidate();
    }

    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_up, app, self, args);
        if let Some(Drag::Moving { from, to }) = self.drag.take() {
            self.fire_move(app, from, to);
        }
        self.drag = None;
        self.ctl.invalidate();
    }

    fn mouse_leave(&mut self, _app: &mut App) {
        self.hover = None;
        self.ctl.invalidate();
    }

    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        ccl::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let max =
                (self.buttons.last().map_or(0, |b| b.rect.right) + PAD - self.ctl.width()).max(0);
            self.scroll = (self.scroll - args.delta.signum() * 40).clamp(0, max);
            self.ctl.invalidate();
            args.handled = true;
        }
    }

    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let ctrl = args.shift.contains(ShiftKey::Ctrl);
        let cur = self.selected.unwrap_or(0);
        let last = self.buttons.len().saturating_sub(1);
        match key {
            VirtualKey::LEFT if ctrl && cur > 0 => self.fire_move(app, cur, cur - 1),
            VirtualKey::RIGHT if ctrl => self.fire_move(app, cur, (cur + 1).min(last)),
            VirtualKey::LEFT => self.select(app, cur.saturating_sub(1)),
            VirtualKey::RIGHT => self.select(app, (cur + 1).min(last)),
            VirtualKey::HOME => self.select(app, 0),
            VirtualKey::END => self.select(app, last),
            VirtualKey::INSERT => {
                let mut a = StripArgs {
                    button: None,
                    index: self.selected.map_or(0, |i| i + 1),
                };
                ccl::fire!(self.on_add, app, self, &mut a);
            }
            VirtualKey::DELETE => {
                if let Some(b) = self.selected.and_then(|i| self.buttons.get(i)) {
                    let mut a = StripArgs {
                        button: Some(b.id),
                        index: cur,
                    };
                    ccl::fire!(self.on_delete, app, self, &mut a);
                }
            }
            _ => return,
        }
        args.key = None;
    }

    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let font = &info.font;
        c.fill_rect(Rect::new(0, 0, w, h), Color::BTN_FACE);
        let accent = ccl::styles::adapt(Color::Rgb(0, 120, 215));
        if self.buttons.is_empty() {
            c.text_rect(
                Rect::new(PAD, 0, w, h),
                "No buttons yet: New Button, or Standard Buttons for New, Open, Save...",
                font,
                Color::GRAY_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        let moving = match self.drag {
            Some(Drag::Moving { from, to }) => Some((from, to)),
            _ => None,
        };
        for (i, b) in self.buttons.iter().enumerate() {
            let r = b.rect.offset(-self.scroll, 0);
            if r.right < 0 || r.left > w {
                continue;
            }
            let selected = self.selected == Some(i);
            let dim = moving.is_some_and(|(f, _)| f == i);
            if selected {
                c.fill_rect(
                    r,
                    if self.ctl.focused() {
                        ccl::styles::adapt(Color::Rgb(204, 228, 247))
                    } else {
                        ccl::styles::adapt(Color::Rgb(225, 225, 225))
                    },
                );
                c.frame_rect(r, accent);
            } else if b.down {
                c.fill_rect(r, ccl::styles::adapt(Color::Rgb(204, 228, 247)));
                c.frame_rect(r, ccl::styles::adapt(Color::Rgb(153, 209, 255)));
            } else if self.hover == Some(i) && moving.is_none() {
                c.fill_rect(r, ccl::styles::adapt(Color::Rgb(229, 241, 251)));
                c.frame_rect(r, ccl::styles::adapt(Color::Rgb(153, 209, 255)));
            }
            let fg = if dim {
                Color::GRAY_TEXT
            } else {
                Color::BTN_TEXT
            };
            match b.style {
                Some(ToolButtonStyle::Separator) => {
                    let x = r.left + r.width() / 2;
                    c.line(
                        Point::new(x, r.top + 5),
                        Point::new(x, r.bottom - 5),
                        ccl::styles::adapt(Color::Rgb(170, 170, 170)),
                        PenStyle::Dot,
                    );
                }
                Some(ToolButtonStyle::Divider) => {
                    let x = r.left + r.width() / 2;
                    c.line(
                        Point::new(x, r.top + 5),
                        Point::new(x, r.bottom - 5),
                        ccl::styles::adapt(Color::Rgb(150, 150, 150)),
                        PenStyle::Solid,
                    );
                }
                None => {
                    // Another control on the bar: its name in a frame.
                    let inner = r.inflate(-3, -5);
                    c.frame_rect(inner, ccl::styles::adapt(Color::Rgb(160, 160, 160)));
                    let t = fit_text(c, &b.name, inner.width() - 6, font);
                    c.text_rect(inner, &t, font, fg, Alignment::Center, TextLayout::Center);
                }
                Some(style) => {
                    let content = if style == ToolButtonStyle::DropDown {
                        Rect::new(r.left, r.top, r.right - 14, r.bottom)
                    } else {
                        r
                    };
                    let shown = if b.caption.is_empty() {
                        &b.name
                    } else {
                        &b.caption
                    };
                    match &b.picture {
                        Some(img) => {
                            let img = if dim { img.grayed() } else { img.clone() };
                            let th = c.text_height(font);
                            let below =
                                !b.caption.is_empty() && content.height() > img.height + th + 6;
                            let right =
                                !below && !b.caption.is_empty() && content.width() > img.width + 20;
                            let (ix, iy) = if right {
                                (
                                    content.left + 6,
                                    content.top + (content.height() - img.height) / 2,
                                )
                            } else if below {
                                (
                                    content.left + (content.width() - img.width) / 2,
                                    content.top + 4,
                                )
                            } else {
                                (
                                    content.left + (content.width() - img.width) / 2,
                                    content.top + (content.height() - img.height) / 2,
                                )
                            };
                            c.draw_image(Point::new(ix, iy), &img);
                            if right {
                                c.text_rect(
                                    Rect::new(
                                        ix + img.width + 4,
                                        content.top,
                                        content.right,
                                        content.bottom,
                                    ),
                                    shown,
                                    font,
                                    fg,
                                    Alignment::LeftJustify,
                                    TextLayout::Center,
                                );
                            } else if below {
                                c.text_rect(
                                    Rect::new(
                                        content.left,
                                        iy + img.height,
                                        content.right,
                                        content.bottom - 2,
                                    ),
                                    shown,
                                    font,
                                    fg,
                                    Alignment::Center,
                                    TextLayout::Center,
                                );
                            }
                        }
                        None => {
                            let t = fit_text(
                                c,
                                &ccl::menus::strip_accel(shown),
                                content.width() - 6,
                                font,
                            );
                            c.text_rect(
                                content,
                                &t,
                                font,
                                if b.caption.is_empty() {
                                    Color::GRAY_TEXT
                                } else {
                                    fg
                                },
                                Alignment::Center,
                                TextLayout::Center,
                            );
                        }
                    }
                    if style == ToolButtonStyle::DropDown {
                        let (ax, ay) = (r.right - 8, r.top + r.height() / 2 - 1);
                        c.line(
                            Point::new(r.right - 14, r.top + 5),
                            Point::new(r.right - 14, r.bottom - 5),
                            ccl::styles::adapt(Color::Rgb(200, 200, 200)),
                            PenStyle::Solid,
                        );
                        for k in 0..3 {
                            c.line(
                                Point::new(ax - 2 + k, ay + k),
                                Point::new(ax + 3 - k, ay + k),
                                fg,
                                PenStyle::Solid,
                            );
                        }
                    }
                }
            }
        }
        // Where the dragged button would land.
        if let Some((from, to)) = moving
            && to != from
            && let Some(t) = self.buttons.get(to)
        {
            let x = if to < from {
                t.rect.left - 2
            } else {
                t.rect.right + 1
            } - self.scroll;
            c.fill_rect(Rect::new(x - 1, PAD - 4, x + 1, h - PAD + 4), accent);
            c.fill_rect(Rect::new(x - 3, PAD - 4, x + 3, PAD - 2), accent);
            c.fill_rect(Rect::new(x - 3, h - PAD + 2, x + 3, h - PAD + 4), accent);
        }
        c.line(
            Point::new(0, h - 1),
            Point::new(w, h - 1),
            ccl::styles::adapt(Color::Rgb(200, 200, 200)),
            PenStyle::Solid,
        );
    }
}

ccl::published! { impl ToolStrip { @base ctl; } }

/// The standard buttons: (caption, glyph), in groups.
pub const STANDARD_BUTTONS: &[&[(&str, &str)]] = &[
    &[("New", "new"), ("Open", "open"), ("Save", "save")],
    &[("Cut", "cut"), ("Copy", "copy"), ("Paste", "paste")],
    &[("Undo", "undo")],
];

impl DesignSurface {
    /// The tool bar `id` is (or is on).
    pub fn tool_bar_of(app: &App, id: ComponentId) -> Option<ComponentId> {
        Self::ancestor_of::<ToolBar>(app, id)
    }

    /// Makes a tool button of `style` (not yet on a bar).
    fn new_tool_button(
        &mut self,
        app: &mut App,
        name: String,
        style: ToolButtonStyle,
        caption: &str,
        image: i32,
    ) -> ComponentId {
        let mut b = ToolButton::default();
        b.ctl.base.name = name;
        b.style = style;
        b.image_index = image;
        if !matches!(style, ToolButtonStyle::Separator | ToolButtonStyle::Divider) {
            b.ctl.set_caption(caption);
        }
        b.ctl.base.state.include(ComponentStateFlag::Designing);
        app.insert_boxed(Box::new(b), Some(self.root()))
    }

    /// Puts `id` on `bar` at `index` among its children.
    fn place_on_bar(app: &mut App, bar: ComponentId, id: ComponentId, index: usize) {
        if app.control(id).and_then(|c| c.ctl().parent()) != Some(bar) {
            app.set_parent(id, Some(bar));
        }
        let mut kids: Vec<ComponentId> = app
            .control(bar)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        kids.retain(|k| *k != id);
        kids.insert(index.min(kids.len()), id);
        Self::set_children(app, bar, kids);
        ToolBar::arrange_of(app, bar);
    }

    /// A new tool button of `style` on `bar` at `index` (its picture the
    /// next unused one of the bar's image list), as one undo step.
    pub fn insert_tool_button(
        &mut self,
        app: &mut App,
        bar: ComponentId,
        index: usize,
        style: ToolButtonStyle,
    ) -> ComponentId {
        self.checkpoint(app);
        let name = self.unique_name(app, "ToolButton");
        let separator = matches!(style, ToolButtonStyle::Separator | ToolButtonStyle::Divider);
        let count = app
            .get::<ToolBar>(bar)
            .and_then(|t| t.images)
            .and_then(|i| app.get::<ImageList>(i))
            .map_or(0, |l| l.count() as i32);
        let kids = app
            .control(bar)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        let next = kids
            .iter()
            .filter_map(|k| app.get::<ToolButton>(*k))
            .map(|b| b.image_index)
            .max()
            .unwrap_or(-1)
            + 1;
        let image = if !separator && next < count { next } else { -1 };
        let caption = name.clone();
        let id = self.new_tool_button(app, name, style, &caption, image);
        Self::place_on_bar(app, bar, id, index);
        self.designer.selection = vec![id];
        self.after_change(app);
        id
    }

    /// Moves `button` to `index` among the children of its bar, as one
    /// undo step.
    pub fn move_tool_button(&mut self, app: &mut App, button: ComponentId, index: usize) {
        let Some(bar) = app.control(button).and_then(|c| c.ctl().parent()) else {
            return;
        };
        let kids = app
            .control(bar)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        let n = kids.len().saturating_sub(1);
        if kids.iter().position(|k| *k == button) == Some(index.min(n)) {
            return;
        }
        self.checkpoint(app);
        Self::place_on_bar(app, bar, button, index);
        self.after_change(app);
    }

    /// The standard buttons `captions` (of [`STANDARD_BUTTONS`]) on `bar`
    /// at `index`, separated by group, with their pictures added to the
    /// bar's image list (made when the bar has none), as one undo step.
    pub fn add_standard_buttons(
        &mut self,
        app: &mut App,
        bar: ComponentId,
        index: usize,
        captions: &[&str],
    ) -> Vec<ComponentId> {
        let groups: Vec<Vec<(&str, &str)>> = STANDARD_BUTTONS
            .iter()
            .map(|g| {
                g.iter()
                    .copied()
                    .filter(|(c, _)| captions.contains(c))
                    .collect::<Vec<_>>()
            })
            .filter(|g| !g.is_empty())
            .collect();
        if groups.is_empty() || app.get::<ToolBar>(bar).is_none() {
            return Vec::new();
        }
        let root = self.root();
        self.checkpoint(app);
        let il = match app
            .get::<ToolBar>(bar)
            .and_then(|t| t.images)
            .filter(|i| app.get::<ImageList>(*i).is_some())
        {
            Some(il) => il,
            None => {
                let mut l = ImageList::default();
                let name = self.unique_name(app, "ImageList");
                ccl::component::ComponentAccess::base_mut(&mut l).name = name;
                ccl::component::ComponentAccess::base_mut(&mut l)
                    .state
                    .include(ComponentStateFlag::Designing);
                let il = app.insert_boxed(Box::new(l), Some(root));
                super::place_non_visual(app, root);
                if let Some(t) = app.get_mut::<ToolBar>(bar) {
                    t.set_images(Some(il));
                }
                il
            }
        };
        let kids = app
            .control(bar)
            .map(|c| c.ctl().children().to_vec())
            .unwrap_or_default();
        let mut at = index.min(kids.len());
        let is_sep = |app: &App, id: ComponentId| {
            app.get::<ToolButton>(id).is_some_and(|b| {
                matches!(
                    b.style(),
                    ToolButtonStyle::Separator | ToolButtonStyle::Divider
                )
            })
        };
        let mut out = Vec::new();
        for (g, group) in groups.iter().enumerate() {
            // A separator between groups, and from the buttons before.
            let separate = if g == 0 {
                at > 0 && !is_sep(app, kids[at - 1])
            } else {
                true
            };
            if separate {
                let name = self.unique_name(app, "ToolButton");
                let sep = self.new_tool_button(app, name, ToolButtonStyle::Separator, "", -1);
                Self::place_on_bar(app, bar, sep, at);
                at += 1;
                out.push(sep);
            }
            for (caption, glyph) in group {
                let image = app.get_mut::<ImageList>(il).map_or(-1, |l| {
                    let img = ccl::glyphs::command_glyph(glyph)
                        .unwrap_or_else(|| Image::new(l.width, l.height));
                    let img = if img.width == l.width && img.height == l.height {
                        img
                    } else {
                        img.scaled(l.width, l.height)
                    };
                    l.add(img)
                });
                let mut name = format!("{caption}Button");
                let mut n = 1;
                while app.find_component(root, &name).is_some() {
                    n += 1;
                    name = format!("{caption}Button{n}");
                }
                let id = self.new_tool_button(app, name, ToolButtonStyle::Button, caption, image);
                if let Some(c) = app.control_mut(id) {
                    c.ctl_mut().set_hint(*caption);
                    c.ctl_mut().set_show_hint(true);
                }
                Self::place_on_bar(app, bar, id, at);
                at += 1;
                out.push(id);
            }
        }
        if let Some(c) = app.control_mut(bar) {
            c.ctl_mut().invalidate();
        }
        self.designer.selection = vec![bar];
        self.after_change(app);
        out
    }
}

/// The list's line for a button.
fn button_label(b: &StripButton) -> String {
    let kind = match b.style {
        Some(ToolButtonStyle::Separator) => " (separator)",
        Some(ToolButtonStyle::Divider) => " (divider)",
        Some(ToolButtonStyle::Check) => " (check)",
        Some(ToolButtonStyle::DropDown) => " (drop-down)",
        _ => "",
    };
    if b.caption.is_empty() || b.is_separator() || b.caption == b.name {
        format!("{}{kind}", b.name)
    } else {
        format!("{} - {}{kind}", b.name, b.caption)
    }
}

/// Asks which standard buttons to add (all ticked).  `None` when
/// canceled.
pub fn standard_buttons_dialog(app: &mut App) -> Option<Vec<&'static str>> {
    let all: Vec<(&'static str, &'static str)> = STANDARD_BUTTONS
        .iter()
        .flat_map(|g| g.iter().copied())
        .collect();
    let f = app.create_form::<Form>();
    let me = f.id();
    let h = 24 * all.len() as i32 + 96;
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption("Add Standard Buttons");
        form.form.ctl.set_size(300, h);
        form.form.set_position(Position::MainFormCenter);
        form.form.set_border_style(FormBorderStyle::Dialog);
    }
    let mut boxes = Vec::new();
    for (i, (caption, glyph)) in all.iter().enumerate() {
        let y = 14 + i as i32 * 24;
        let pic = app.create_control::<PaintBox>(Some(me), me);
        let img = ccl::glyphs::command_glyph(glyph);
        let pb = app.get_mut::<PaintBox>(pic).unwrap();
        pb.ctl_mut().set_bounds(16, y + 1, 16, 16);
        pb.on_paint = Some(Rc::new(move |c, _| {
            if let Some(img) = &img {
                c.draw_image(Point::new(0, 0), img);
            }
        }));
        let cb = app.create_control::<CheckBox>(Some(me), me);
        app[cb].set_caption(*caption);
        app[cb].set_checked(true);
        app[cb].ctl.set_bounds(42, y, 200, 20);
        boxes.push((cb, *caption));
    }
    let cw = app.control(me).map_or(300, |c| c.client_width());
    let ch = app.control(me).map_or(h, |c| c.client_height());
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, cw - 184),
        ("Cancel", ModalResult::Cancel, cw - 92),
    ] {
        let b = app.create_control::<Button>(Some(me), me);
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption(caption);
        btn.modal_result = result;
        btn.default = result == ModalResult::Ok;
        btn.cancel = result == ModalResult::Cancel;
        btn.ctl.set_bounds(x, ch - 38, 82, 26);
    }
    app.sync();
    let r = app.show_modal(me);
    let out = (r == ModalResult::Ok).then(|| {
        boxes
            .iter()
            .filter(|(cb, _)| app[*cb].checked())
            .map(|(_, c)| *c)
            .collect()
    });
    app.destroy(f);
    out
}

/// The Toolbar Editor for the tool bar `target` is (or is on), in the
/// designer `surface` of form `root`.
pub fn run(app: &mut App, surface: ComponentId, root: ComponentId, target: ComponentId) {
    let Some(bar) = DesignSurface::tool_bar_of(app, target) else {
        return;
    };
    let name = app
        .get_dyn(bar)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    let select = (target != bar).then_some(target);
    toolbar_editor_dialog(
        app,
        &format!("Toolbar Editor - {name}"),
        surface,
        root,
        bar,
        select,
    );
}

/// The Toolbar Editor dialog for tool bar `bar` (`select`: the button
/// selected first).
pub fn toolbar_editor_dialog(
    app: &mut App,
    title: &str,
    surface: ComponentId,
    root: ComponentId,
    bar: ComponentId,
    select: Option<ComponentId>,
) {
    let f = app.create_form::<Form>();
    {
        let form = app.get_mut::<Form>(f).unwrap();
        form.form.set_caption(title);
        form.form.ctl.set_size(820, 520);
        form.form.set_position(Position::MainFormCenter);
    }
    let fid = f.id();
    let top = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = app.get_mut::<Panel>(top).unwrap();
        p.ctl.set_height(36);
        p.ctl.set_align(Align::Top);
        p.bevel_outer = BevelKind::None;
    }
    let strip = app.create_control::<ToolStrip>(Some(fid), fid);
    app.get_mut::<ToolStrip>(strip)
        .unwrap()
        .ctl
        .set_align(Align::Top);
    let status = app.create_control::<Panel>(Some(fid), fid);
    {
        let p = app.get_mut::<Panel>(status).unwrap();
        p.ctl.set_height(24);
        p.ctl.set_align(Align::Bottom);
        p.bevel_outer = BevelKind::None;
        p.alignment = Alignment::LeftJustify;
        p.border_width = 6;
        p.set_caption("Drag buttons to reorder them.  Arrows select, Ctrl+arrows move, Ins adds, Del deletes, Ctrl+Z undoes.");
    }
    let list = app.create_control::<ListBox>(Some(fid), fid);
    {
        let l = app.get_mut::<ListBox>(list).unwrap();
        l.ctl.set_width(250);
        l.ctl.set_align(Align::Left);
    }
    let split = app.create_control::<Splitter>(Some(fid), fid);
    ControlAccess::ctl_mut(&mut app[split]).set_align(Align::Left);
    ControlAccess::ctl_mut(&mut app[split]).set_left(250);
    let grid = super::propgrid::create(app, fid, fid);
    app.get_mut::<PropertyGrid>(grid)
        .unwrap()
        .ctl
        .set_align(Align::Client);
    let (sid, lid, gid) = (strip.id(), list.id(), grid.id());

    // Undo reloads the form: the bar is found again by name.
    let bar_name = app
        .get_dyn(bar)
        .map(|c| c.name().to_string())
        .unwrap_or_default();
    type CurBar = Rc<dyn Fn(&App) -> Option<ComponentId>>;
    let cur_bar: CurBar = Rc::new(move |app: &App| {
        app.find_component(root, &bar_name)
            .filter(|b| app.get::<ToolBar>(*b).is_some())
    });

    // The strip, list and grid from the bar, `sel` selected (on the form
    // too).  When the bar is gone, so is the editor.
    let show: ShowItem = {
        let cur_bar = cur_bar.clone();
        Rc::new(move |app: &mut App, sel: Option<ComponentId>| {
            let Some(bar) = cur_bar(app) else {
                if let Some(form) = app.get_mut::<Form>(fid) {
                    form.form.set_modal_result(ModalResult::Cancel);
                }
                return;
            };
            ToolBar::arrange_of(app, bar);
            app.with_taken_as::<ToolStrip, _>(sid, |app, t| t.refresh(app, bar, sel));
            let (labels, index, sel, height) = {
                let t = app.get::<ToolStrip>(sid).unwrap();
                (
                    t.buttons().iter().map(button_label).collect::<Vec<_>>(),
                    t.selected_index().map_or(-1, |i| i as i32),
                    t.selected_button(),
                    t.needed_height(),
                )
            };
            if let Some(l) = app.get_mut::<ListBox>(lid) {
                if l.items().as_slice() != labels.as_slice() {
                    l.items_mut().set_from_vec(labels);
                }
                if l.item_index() != index {
                    l.set_item_index(index);
                }
            }
            if let Some(t) = app.get_mut::<ToolStrip>(sid)
                && t.ctl.height() != height
            {
                t.ctl.set_height(height);
            }
            app.with_taken_as::<PropertyGrid, _>(gid, |app, g| {
                g.set_targets(app, Some(root), sel.into_iter().collect())
            });
            super::action_editor::select_on_form(app, surface, sel);
        })
    };
    // Ctrl+Z / Ctrl+Y: the selected button is found again by name.
    {
        let show = show.clone();
        super::action_editor::undo_keys(
            app,
            fid,
            surface,
            Rc::new(move |app: &mut App| {
                let name = app
                    .get::<ToolStrip>(sid)
                    .and_then(|t| {
                        t.selected_index()
                            .and_then(|i| t.buttons().get(i))
                            .map(|b| b.name.clone())
                    })
                    .unwrap_or_default();
                let sel = (!name.is_empty())
                    .then(|| app.find_component(root, &name))
                    .flatten();
                show(app, sel);
            }),
        );
    }
    let change: Change = {
        let show = show.clone();
        Rc::new(move |app: &mut App, job: ChangeJob| {
            let sel = app
                .with_taken_as::<DesignSurface, _>(surface, |app, s| job(app, s))
                .flatten();
            show(app, sel);
        })
    };
    let selected = move |app: &App| -> (Option<ComponentId>, usize) {
        let t = app.get::<ToolStrip>(sid);
        (
            t.and_then(ToolStrip::selected_button),
            t.and_then(ToolStrip::selected_index).unwrap_or(usize::MAX),
        )
    };
    let insert = {
        let (change, cur_bar) = (change.clone(), cur_bar.clone());
        Rc::new(move |app: &mut App, style: ToolButtonStyle| {
            let (_, i) = selected(app);
            let at = if i == usize::MAX { usize::MAX } else { i + 1 };
            let Some(bar) = cur_bar(app) else { return };
            change(
                app,
                Box::new(move |app, s| Some(s.insert_tool_button(app, bar, at, style))),
            );
        })
    };
    let delete = {
        let (change, cur_bar) = (change.clone(), cur_bar.clone());
        Rc::new(move |app: &mut App| {
            let (Some(b), i) = selected(app) else { return };
            let Some(bar) = cur_bar(app) else { return };
            change(
                app,
                Box::new(move |app, s| {
                    s.delete_component(app, b);
                    let kids = app
                        .control(bar)
                        .map(|c| c.ctl().children().to_vec())
                        .unwrap_or_default();
                    kids.get(i).or(kids.last()).copied()
                }),
            );
        })
    };
    let shift = {
        let change = change.clone();
        Rc::new(move |app: &mut App, delta: i32| {
            let (Some(b), i) = selected(app) else { return };
            let Some(j) = i.checked_add_signed(delta as isize) else {
                return;
            };
            change(
                app,
                Box::new(move |app, s| {
                    s.move_tool_button(app, b, j);
                    Some(b)
                }),
            );
        })
    };
    let standard = {
        let (change, cur_bar) = (change.clone(), cur_bar.clone());
        Rc::new(move |app: &mut App| {
            let Some(names) = standard_buttons_dialog(app) else {
                return;
            };
            let (_, i) = selected(app);
            let at = if i == usize::MAX { usize::MAX } else { i + 1 };
            let Some(bar) = cur_bar(app) else { return };
            change(
                app,
                Box::new(move |app, s| {
                    s.add_standard_buttons(app, bar, at, &names)
                        .into_iter()
                        .find(|id| {
                            app.get::<ToolButton>(*id)
                                .is_some_and(|b| b.style() == ToolButtonStyle::Button)
                        })
                }),
            );
        })
    };

    // The strip's own requests.
    {
        let t = app.get_mut::<ToolStrip>(strip).unwrap();
        let show2 = show.clone();
        t.on_select.set(move |app, sender, a: &mut StripArgs| {
            let (b, show) = (a.button, show2.clone());
            app.defer_until_back(sender.base().id(), move |app| show(app, b));
        });
        let change2 = change.clone();
        t.on_move.set(move |app, sender, a: &mut StripMoveArgs| {
            let (b, index, change) = (a.button, a.index, change2.clone());
            app.defer_until_back(sender.base().id(), move |app| {
                change(
                    app,
                    Box::new(move |app, s| {
                        s.move_tool_button(app, b, index);
                        Some(b)
                    }),
                );
            });
        });
        let insert2 = insert.clone();
        t.on_add.set(move |app, sender, _| {
            let insert = insert2.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                insert(app, ToolButtonStyle::Button)
            });
        });
        let delete2 = delete.clone();
        t.on_delete.set(move |app, sender, _| {
            let delete = delete2.clone();
            app.defer_until_back(sender.base().id(), move |app| delete(app));
        });
    }
    {
        let show = show.clone();
        app.get_mut::<ListBox>(list)
            .unwrap()
            .on_selection_change
            .set(move |app, sender, _| {
                let i = sender
                    .downcast_ref::<ListBox>()
                    .map_or(-1, ListBox::item_index);
                let show = show.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    let b = usize::try_from(i).ok().and_then(|i| {
                        app.get::<ToolStrip>(sid)
                            .and_then(|t| t.buttons().get(i).map(|b| b.id))
                    });
                    if b.is_some() {
                        show(app, b);
                    }
                });
            });
    }
    // Property edits of the selected button.
    {
        let show = show.clone();
        app.get_mut::<PropertyGrid>(grid)
            .unwrap()
            .on_edit
            .set(move |app, sender, a| {
                a.handled = true;
                let (p, t) = (a.path.clone(), a.text.clone());
                let show = show.clone();
                app.defer_until_back(sender.base().id(), move |app| {
                    let Some(b) = selected(app).0 else { return };
                    app.with_taken_as::<DesignSurface, _>(surface, |app, s| {
                        s.set_property(app, b, &p, &t)
                    });
                    show(app, Some(b));
                });
            });
    }
    {
        // "..." of ImageIndex: the pictures of the bar's image list.
        let show = show.clone();
        app.get_mut::<PropertyGrid>(grid).unwrap().on_ellipsis.set(move |app, sender, a: &mut PropPathArgs| {
            if !a.path.eq_ignore_ascii_case("ImageIndex") {
                return;
            }
            a.handled = true;
            let show = show.clone();
            app.defer_until_back(sender.base().id(), move |app| {
                let Some(b) = selected(app).0 else { return };
                let Some(il) = super::image_list_for(app, b) else {
                    app.show_message("Set the tool bar's Images to an image list first (or use Standard Buttons, which makes one): its pictures are what ImageIndex picks from.");
                    return;
                };
                let images: Vec<Image> = app.get::<ImageList>(il).map(|l| (0..l.count() as i32).filter_map(|i| l.get(i).cloned()).collect()).unwrap_or_default();
                let now = app.get::<ToolButton>(b).map_or(-1, |t| t.image_index);
                let name = app.get_dyn(b).map(|c| c.name().to_string()).unwrap_or_default();
                if let Some(i) = super::picture::image_index_dialog(app, &format!("Picture of {name}"), images, now) {
                    app.with_taken_as::<DesignSurface, _>(surface, |app, s| s.set_property(app, b, "ImageIndex", &i.to_string()));
                    show(app, Some(b));
                }
            });
        });
    }

    // The button bar: icons, with the tooltip saying what each does; Close stays text.
    use super::iconbar::{self, SEP, tool};
    let ibar = iconbar::icon_bar(
        app,
        fid,
        top.id(),
        "ToolbarEd",
        vec![
            tool(
                "new",
                "square-plus",
                "New Button",
                "Ins",
                "a new button after the selected one",
            ),
            tool(
                "sep",
                "separator-vertical",
                "New Separator",
                "",
                "a separator after the selected button",
            ),
            tool(
                "check",
                "toggle-right",
                "New Check Button",
                "",
                "a new check button (Style tbsCheck)",
            ),
            SEP,
            tool(
                "delete",
                "trash",
                "Delete",
                "Del",
                "delete the selected button",
            ),
            SEP,
            tool(
                "left",
                "arrow-left",
                "Move Left",
                "Ctrl+Left",
                "move the button left",
            ),
            tool(
                "right",
                "arrow-right",
                "Move Right",
                "Ctrl+Right",
                "move the button right",
            ),
            SEP,
            tool(
                "standard",
                "list-plus",
                "Standard Buttons...",
                "",
                "add New, Open, Save, Cut, Copy, Paste and Undo with their pictures",
            ),
        ],
    );
    {
        // Between the left edge and Close; shrinks with a narrow dialog (the chevron lists the rest).
        let bw = 820 - 16 - 6 - 74 - 12 - 4;
        ibar.place(app, Rect::bounds(4, 3, bw, 30));
        ibar.set_anchors(
            app,
            Anchors::of(&[AnchorKind::Left, AnchorKind::Top, AnchorKind::Right]),
        );
    }
    {
        let b = app.create_control::<Button>(Some(fid), top.id());
        let btn = app.get_mut::<Button>(b).unwrap();
        btn.ctl.set_caption("Close");
        btn.ctl.set_bounds(820 - 16 - 6 - 74, 5, 74, 26);
        btn.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
        btn.modal_result = ModalResult::Ok;
        btn.cancel = true;
    }
    {
        let insert = insert.clone();
        ibar.on(app, "new", move |app| insert(app, ToolButtonStyle::Button));
    }
    {
        let insert = insert.clone();
        ibar.on(app, "sep", move |app| {
            insert(app, ToolButtonStyle::Separator)
        });
    }
    ibar.on(app, "check", move |app| insert(app, ToolButtonStyle::Check));
    ibar.on(app, "delete", move |app| delete(app));
    {
        let shift = shift.clone();
        ibar.on(app, "left", move |app| shift(app, -1));
    }
    ibar.on(app, "right", move |app| shift(app, 1));
    ibar.on(app, "standard", move |app| standard(app));
    show(app, select);
    app.sync();
    app.set_focus(sid);
    app.show_modal(fid);
    app.destroy(f);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(app: &mut App) -> (ComponentId, Vec<ComponentId>) {
        let f = app.create_form::<Form>();
        let src = "object F: Form\n  object ImageList1: ImageList\n  end\n  object ToolBar1: ToolBar\n    Images = ImageList1\n    object A: ToolButton\n      Caption = 'Alpha'\n      ImageIndex = 0\n    end\n    object S: ToolButton\n      Style = tbsSeparator\n    end\n    object B: ToolButton\n      Caption = 'Beta'\n      Style = tbsCheck\n    end\n  end\nend\n";
        ccl::rfm::load_into(app, f, src).unwrap();
        let il = app.find_component(f.id(), "ImageList1").unwrap();
        app.get_mut::<ImageList>(il)
            .unwrap()
            .add_command_glyph("open");
        let ids = ["A", "S", "B"]
            .iter()
            .map(|n| app.find_component(f.id(), n).unwrap())
            .collect();
        (app.find_component(f.id(), "ToolBar1").unwrap(), ids)
    }

    #[test]
    fn the_strip_lays_out_pictures_separators_and_captions() {
        let mut app = App::headless();
        let (tb, ids) = bar(&mut app);
        let b = strip_buttons(&app, tb);
        assert_eq!(b.iter().map(|b| b.id).collect::<Vec<_>>(), ids);
        assert!(b[0].picture.is_some() && b[2].picture.is_none());
        // 16 pixel pictures twice their size, pixel for pixel, with room
        // around them.
        let p = b[0].picture.as_ref().unwrap();
        assert_eq!((p.width, p.height), (32, 32));
        let il = app.get::<ToolBar>(tb).unwrap().images.unwrap();
        let src = app.get::<ImageList>(il).unwrap().get(0).unwrap().clone();
        assert!((0..32).all(|y| (0..32).all(|x| p.pixel(x, y) == src.pixel(x / 2, y / 2))));
        assert!(b[0].rect.width() >= 44 && b[0].rect.height() >= 44);
        assert_eq!(b[1].rect.width(), 14);
        assert_eq!(b[2].style, Some(ToolButtonStyle::Check));
        // Left to right, without overlap.
        assert!(b.windows(2).all(|w| w[0].rect.right < w[1].rect.left));
        assert_eq!(button_label(&b[0]), "A - Alpha");
        assert_eq!(button_label(&b[1]), "S (separator)");
        // Dropping A past B's middle: last; before S's middle: where it is.
        assert_eq!(drop_index(&b, 0, b[2].rect.right), 2);
        assert_eq!(drop_index(&b, 0, b[1].rect.left), 0);
        assert_eq!(drop_index(&b, 2, 0), 0);
    }

    #[test]
    fn a_drag_on_the_strip_asks_for_the_move_it_shows() {
        let mut app = App::headless();
        let (tb, ids) = bar(&mut app);
        let host = app.create_form::<Form>();
        let t = app.create_control::<ToolStrip>(Some(host.id()), host.id());
        app.with_taken_as::<ToolStrip, _>(t, |app, t| {
            t.ctl.set_bounds(0, 0, 500, 60);
            t.refresh(app, tb, None);
        });
        let moved = Rc::new(std::cell::RefCell::new(None));
        {
            let moved = moved.clone();
            app.get_mut::<ToolStrip>(t)
                .unwrap()
                .on_move
                .set(move |_, _, a: &mut StripMoveArgs| {
                    *moved.borrow_mut() = Some((a.button, a.index))
                });
        }
        let r: Vec<Rect> = app
            .get::<ToolStrip>(t)
            .unwrap()
            .buttons()
            .iter()
            .map(|b| b.rect)
            .collect();
        let y = r[0].top + 5;
        app.with_taken_as::<ToolStrip, _>(t, |app, s| {
            s.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: r[0].left + 3,
                    y,
                },
            );
            s.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: r[1].right,
                    y,
                },
            );
            s.mouse_move(
                app,
                &mut MouseMoveArgs {
                    shift: ShiftState::default(),
                    x: r[2].right - 2,
                    y,
                },
            );
            s.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: r[2].right - 2,
                    y,
                },
            );
        });
        assert_eq!(*moved.borrow(), Some((ids[0], 2)));
        // A click moves nothing; Ctrl+Left moves the selected one left.
        *moved.borrow_mut() = None;
        app.with_taken_as::<ToolStrip, _>(t, |app, s| {
            s.mouse_down(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: r[2].left + 3,
                    y,
                },
            );
            s.mouse_up(
                app,
                &mut MouseArgs {
                    button: MouseButton::Left,
                    shift: ShiftState::default(),
                    x: r[2].left + 3,
                    y,
                },
            );
        });
        assert!(moved.borrow().is_none());
        assert_eq!(
            app.get::<ToolStrip>(t).unwrap().selected_button(),
            Some(ids[2])
        );
        app.with_taken_as::<ToolStrip, _>(t, |app, s| {
            s.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::LEFT),
                    shift: ShiftState::of(&[ShiftKey::Ctrl]),
                },
            )
        });
        assert_eq!(*moved.borrow(), Some((ids[2], 1)));
    }
}
