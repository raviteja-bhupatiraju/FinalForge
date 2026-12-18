//! `Chip` and `ChipGroup`: compact pills for tags, filters and choices (the
//! web's chips, WinUI's token items).
//!
//! A chip shows a caption, optionally an icon in front ([`crate::iconhook`])
//! and a close button behind.  A *selectable* chip (a filter chip) checks
//! and unchecks on a click and shows a check mark and the accent tint while
//! checked.  A [`ChipGroup`] lays out the chips of its `Items` in rows,
//! wrapping at its width, with one chip at a time having the keyboard
//! focus (the arrow keys move it, Space toggles, Delete removes).

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{ClassRegistry, Component};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, Pen, TextMetrics, round_rect_path};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `ChipVariant`: a tinted pill, or an outline only.
    #[derive(Default)]
    pub enum ChipVariant {
        #[default]
        Filled => "cvFilled",
        Outlined => "cvOutlined",
    }
}

crate::ccl_enum! {
    /// `ChipSelectionMode` of a [`ChipGroup`].
    #[derive(Default)]
    pub enum ChipSelectionMode {
        /// Chips only click (`OnItemClick`).
        #[default]
        None => "csmNone",
        /// At most one chip checked (a click on the checked one clears it).
        Single => "csmSingle",
        /// Any chips checked (filter chips).
        Multi => "csmMulti",
    }
}

/// `OnClose` of a [`Chip`], `OnItemClose` of a [`ChipGroup`]: set `allow`
/// to `false` to keep the chip.
#[derive(Clone, Debug, PartialEq)]
pub struct ChipCloseArgs {
    /// The item (a group's; -1 for a lone chip).
    pub index: i32,
    pub allow: bool,
}

/// `OnItemClick` of a [`ChipGroup`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChipClickArgs {
    pub index: i32,
}

// ---------------------------------------------------------------------------
// Painting (shared by Chip and ChipGroup)
// ---------------------------------------------------------------------------

/// The default chip height.
pub const CHIP_HEIGHT: i32 = 28;
const ICON: i32 = 16;
const CLOSE: i32 = 18;
const PAD: i32 = 12;
const GAP: i32 = 6;

/// What a chip looks like and shows.
#[derive(Clone, Debug, Default)]
struct ChipFace<'a> {
    caption: &'a str,
    icon: &'a str,
    closable: bool,
    checked: bool,
    variant: ChipVariant,
    color: Color,
    hot: f64,
    close_hot: bool,
    down: bool,
    focused: bool,
}

/// The width of a chip showing `face` in `font`.
fn chip_width(
    m: &dyn TextMetrics,
    font: &Font,
    caption: &str,
    icon: bool,
    check: bool,
    closable: bool,
) -> i32 {
    let lead = if icon || check { 8 + ICON + GAP } else { PAD };
    let trail = if closable { 4 + CLOSE + 5 } else { PAD };
    lead + m.text_width(caption, font) + trail
}

/// The close button's rectangle in a chip at `r`.
fn close_rect(r: Rect) -> Rect {
    Rect::bounds(
        r.right - 5 - CLOSE,
        r.top + (r.height() - CLOSE) / 2,
        CLOSE,
        CLOSE,
    )
}

/// The accent as a mark: lightened on a dark palette (as the focus ring).
fn accent_mark() -> Color {
    if crate::styles::is_dark() {
        crate::graphics::blend_colors(Color::ACCENT, Color::WHITE, 0.35)
    } else {
        Color::ACCENT
    }
}

/// Fills (antialiased) a round-cornered rectangle; `radius` 0: a pill.
fn fill_round(c: &mut dyn Canvas, r: Rect, radius: f64, color: Color) {
    let rad = if radius <= 0.0 {
        f64::from(r.height()) / 2.0
    } else {
        radius
    };
    let p = round_rect_path(
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right),
        f64::from(r.bottom),
        rad,
        rad,
    );
    c.fill_path(&[p], color, FillRule::NonZero);
}

/// A one pixel outline of a round-cornered rectangle.
fn frame_round(c: &mut dyn Canvas, r: Rect, radius: f64, color: Color, width: f64) {
    let rad = if radius <= 0.0 {
        f64::from(r.height()) / 2.0
    } else {
        radius
    };
    let (l, t, rr, b) = (
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right),
        f64::from(r.bottom),
    );
    let outer = round_rect_path(l, t, rr, b, rad, rad);
    let inner = round_rect_path(
        l + width,
        t + width,
        rr - width,
        b - width,
        (rad - width).max(0.0),
        (rad - width).max(0.0),
    );
    c.fill_path(&[outer, inner], color, FillRule::EvenOdd);
}

/// Strokes a polyline `w` pixels wide with round ends.
fn stroke(c: &mut dyn Canvas, pts: &[(f64, f64)], w: i32, color: Color) {
    let pen = Pen::new(color, w);
    let outline = crate::graphics::stroke_outline(pts, false, &pen);
    c.fill_path(&outline, color, FillRule::NonZero);
}

fn paint_chip(c: &mut dyn Canvas, r: Rect, f: &ChipFace, info: &PaintInfo) {
    if c.character_cell().is_some() {
        let mark = if f.checked { "* " } else { "" };
        let close = if f.closable { " x" } else { "" };
        let tc = if info.enabled {
            Color::WINDOW_TEXT
        } else {
            Color::GRAY_TEXT
        };
        c.text_out(
            Point::new(r.left, r.top),
            &format!("({mark}{}{close})", f.caption),
            &info.font,
            tc,
        );
        return;
    }
    let hc = crate::visuals::hc();
    let enabled = info.enabled;
    let hot = if enabled { f.hot.clamp(0.0, 1.0) } else { 0.0 };
    let tinted = f.color != Color::DEFAULT;
    // Fill, outline and text.
    let (mut fill, mut frame, mut text) = if hc {
        if f.checked && enabled {
            (
                Color::HIGHLIGHT,
                Some(Color::HIGHLIGHT),
                Color::HIGHLIGHT_TEXT,
            )
        } else {
            let frame = if !enabled {
                Color::GRAY_TEXT
            } else if hot >= 0.5 {
                Color::HIGHLIGHT
            } else {
                Color::WINDOW_TEXT
            };
            (
                info.color,
                Some(frame),
                if enabled {
                    Color::WINDOW_TEXT
                } else {
                    Color::GRAY_TEXT
                },
            )
        }
    } else {
        let text = if enabled {
            if info.font.color == Color::DEFAULT {
                Color::WINDOW_TEXT
            } else {
                info.font.color
            }
        } else {
            Color::GRAY_TEXT
        };
        let material = crate::visuals::ml::on();
        let neutral = if material {
            crate::visuals::ml::tonal()
        } else {
            crate::graphics::themed_color(
                Color::Rgb(233, 234, 238),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.13,
            )
        };
        let outline = if material {
            crate::visuals::ml::outline()
        } else {
            crate::graphics::themed_color(
                Color::Rgb(190, 192, 200),
                Color::BTN_FACE,
                Color::BTN_TEXT,
                0.32,
            )
        };
        if f.checked && material {
            (crate::visuals::ml::tonal(), None, text)
        } else if f.checked {
            let tint = crate::graphics::blend_colors(
                Color::ACCENT,
                info.color,
                if crate::styles::is_dark() { 0.62 } else { 0.84 },
            );
            (
                tint,
                Some(crate::graphics::blend_colors(
                    accent_mark(),
                    info.color,
                    0.35,
                )),
                text,
            )
        } else if tinted {
            let tint = crate::graphics::blend_colors(
                f.color,
                info.color,
                if crate::styles::is_dark() { 0.65 } else { 0.82 },
            );
            let line = crate::graphics::blend_colors(f.color, info.color, 0.3);
            match f.variant {
                ChipVariant::Filled => (tint, None, text),
                ChipVariant::Outlined => (info.color, Some(line), text),
            }
        } else {
            match f.variant {
                ChipVariant::Filled => (neutral, None, text),
                ChipVariant::Outlined => (info.color, Some(outline), text),
            }
        }
    };
    if !hc {
        if !enabled {
            fill = crate::visuals::mix(fill, info.color, 0.45);
            frame = frame.map(|fr| crate::visuals::mix(fr, info.color, 0.45));
        } else {
            let t = if f.down { 0.14 } else { 0.07 * hot };
            fill = crate::visuals::mix(fill, Color::WINDOW_TEXT, t);
        }
        if !enabled {
            text = Color::GRAY_TEXT;
        }
    }
    let old = c.set_antialias(true);
    let rad = if crate::visuals::ml::on() { 8.0 } else { 0.0 };
    fill_round(c, r, rad, fill);
    if let Some(fr) = frame {
        frame_round(c, r, rad, fr, if hc { 2.0 } else { 1.0 });
    }
    let mut x = r.left + PAD;
    let cy = r.top + r.height() / 2;
    let mark = if hc {
        if f.checked && enabled {
            Color::HIGHLIGHT_TEXT
        } else {
            text
        }
    } else if f.checked {
        accent_mark()
    } else {
        text
    };
    if f.checked || !f.icon.is_empty() {
        let ir = Rect::bounds(r.left + 8, cy - ICON / 2, ICON, ICON);
        if f.checked {
            let s = f64::from(ICON);
            let (ox, oy) = (f64::from(ir.left), f64::from(ir.top));
            stroke(
                c,
                &[
                    (ox + s * 0.18, oy + s * 0.52),
                    (ox + s * 0.42, oy + s * 0.76),
                    (ox + s * 0.84, oy + s * 0.28),
                ],
                2,
                mark,
            );
        } else {
            crate::iconhook::draw_icon(c, f.icon, ir, text);
        }
        x = ir.right + GAP;
    }
    let right = if f.closable {
        close_rect(r).left - 4
    } else {
        r.right - PAD
    };
    let tr = Rect::new(x, r.top, right.max(x), r.bottom);
    let caption = crate::graphics::fit_text(c, f.caption, tr.width(), &info.font);
    c.text_rect(
        tr,
        &caption,
        &info.font,
        text,
        Alignment::LeftJustify,
        TextLayout::Center,
    );
    if f.closable {
        let cr = close_rect(r);
        if f.close_hot && enabled {
            let back = if hc {
                Color::HIGHLIGHT
            } else {
                crate::visuals::mix(fill, text, 0.16)
            };
            c.fill_path(
                &[crate::graphics::ellipse_path(
                    f64::from(cr.left),
                    f64::from(cr.top),
                    f64::from(cr.right),
                    f64::from(cr.bottom),
                )],
                back,
                FillRule::NonZero,
            );
        }
        let xc = if hc && f.close_hot && enabled {
            Color::HIGHLIGHT_TEXT
        } else {
            text
        };
        let (cx, cyf) = (
            f64::from(cr.left) + f64::from(CLOSE) / 2.0,
            f64::from(cr.top) + f64::from(CLOSE) / 2.0,
        );
        let d = 3.5;
        stroke(c, &[(cx - d, cyf - d), (cx + d, cyf + d)], 1, xc);
        stroke(c, &[(cx + d, cyf - d), (cx - d, cyf + d)], 1, xc);
    }
    c.set_antialias(old);
    if f.focused {
        crate::visuals::draw_focus_ring(c, r.inflate(3, 3), (r.height() + 6) / 2);
    }
}

// ---------------------------------------------------------------------------
// Chip
// ---------------------------------------------------------------------------

/// `Chip`: one pill.  A click fires `OnClick`; a `Selectable` chip toggles
/// `Checked` first (then `OnChange`).  The close button (or Delete) fires
/// `OnClose`, which hides the chip unless the handler says otherwise.
#[derive(Debug)]
pub struct Chip {
    pub ctl: ControlBase,
    pub(crate) icon_name: String,
    pub(crate) closable: bool,
    pub(crate) selectable: bool,
    checked: bool,
    pub(crate) variant: ChipVariant,
    pub(crate) chip_color: Color,
    hover: crate::visuals::HoverFade,
    /// The mouse is over the close button.
    close_hot: bool,
    /// The mouse went down on the close button, on the body.
    down_close: bool,
    down: bool,
    pub on_change: Event<()>,
    pub on_close: Event<ChipCloseArgs>,
}

impl Default for Chip {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(72, CHIP_HEIGHT);
        ctl.tab_stop = true;
        ctl.auto_size = true;
        Chip {
            ctl,
            icon_name: String::new(),
            closable: false,
            selectable: false,
            checked: false,
            variant: ChipVariant::Filled,
            chip_color: Color::DEFAULT,
            hover: crate::visuals::HoverFade::new(),
            close_hot: false,
            down_close: false,
            down: false,
            on_change: Event::new(),
            on_close: Event::new(),
        }
    }
}

impl Chip {
    crate::property! {
        /// `IconName`: an icon in front of the caption ([`crate::iconhook`]).
        icon_name, set_icon_name: String => Dirty::PAINT | Dirty::CONTENT;
        /// `Closable`: a close button behind the caption.
        closable, set_closable: bool => Dirty::PAINT | Dirty::CONTENT;
        /// `Selectable`: a click checks and unchecks (a filter chip).
        selectable, set_selectable: bool => Dirty::PAINT | Dirty::CONTENT;
        /// `Variant`: filled or outlined.
        variant, set_variant: ChipVariant => Dirty::PAINT;
        /// `Color`: the chip's tint (`clDefault`: the theme's).
        chip_color, set_chip_color: Color => Dirty::PAINT;
    }
    /// `Checked`.
    pub fn checked(&self) -> bool {
        self.checked
    }
    /// `Checked` from code: no events.
    pub fn set_checked(&mut self, v: bool) {
        if v != self.checked {
            self.checked = v;
            self.ctl.mark_dirty(Dirty::PAINT | Dirty::CONTENT);
        }
    }
    /// The close button's rectangle (client coordinates; empty when not
    /// `Closable`).
    pub fn close_button_rect(&self) -> Rect {
        if !self.closable {
            return Rect::default();
        }
        close_rect(Rect::bounds(0, 0, self.ctl.width(), self.ctl.height()))
    }
    /// `Close`: as a click on the close button (`OnClose`, then hidden).
    pub fn close(&mut self, app: &mut App) {
        let mut a = ChipCloseArgs {
            index: -1,
            allow: true,
        };
        crate::fire!(self.on_close, app, self, &mut a);
        if a.allow {
            self.ctl.set_visible(false);
        }
    }
    fn on_close_button(&self, x: i32, y: i32) -> bool {
        self.closable
            && self
                .close_button_rect()
                .inflate(2, 2)
                .contains(Point::new(x, y))
    }
}

crate::impl_component!(Chip, class = "Chip", control = ctl);
impl Component for Chip {}

impl Control for Chip {
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let font = self.ctl.font();
        // (The pill is drawn 3 inside each side so that the focus ring fits: those 6 are part of the size.)
        let w = chip_width(
            m,
            font,
            self.ctl.caption(),
            !self.icon_name.is_empty(),
            self.checked && self.selectable,
            self.closable,
        ) + 6;
        Some(Size::new(w, self.ctl.height().max(m.text_height(font) + 8)))
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.down_close = self.on_close_button(args.x, args.y);
            self.down = !self.down_close;
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        if self.down {
            self.down = false;
            self.ctl.invalidate();
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let on = self.on_close_button(args.x, args.y);
        if on != self.close_hot {
            self.close_hot = on;
            self.ctl.invalidate();
        }
    }
    fn mouse_enter(&mut self, app: &mut App) {
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, Some(0));
        crate::fire!(self.ctl.on_mouse_enter, app, self, &mut ());
    }
    fn mouse_leave(&mut self, app: &mut App) {
        self.close_hot = false;
        crate::visuals::set_hover(&mut self.ctl, &mut self.hover, None);
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
    }
    fn click(&mut self, app: &mut App) {
        if std::mem::take(&mut self.down_close) {
            self.close(app);
            return;
        }
        if self.selectable {
            self.set_checked(!self.checked);
        }
        if let Some(action) = self.ctl.action
            && !self.ctl.on_click.is_assigned()
        {
            app.execute_action(action);
        } else {
            crate::fire!(self.ctl.on_click, app, self, &mut ());
        }
        if self.selectable {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        match args.key {
            Some(VirtualKey::SPACE) | Some(VirtualKey::RETURN) => {
                args.key = None;
                self.down_close = false;
                self.click(app);
            }
            Some(VirtualKey::DELETE) | Some(VirtualKey::BACK) if self.closable => {
                args.key = None;
                self.close(app);
            }
            _ => {}
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let designing = self.ctl.base.is_designing();
        let caption = if self.ctl.caption().is_empty() && designing {
            self.ctl.base.name()
        } else {
            self.ctl.caption()
        };
        // The pill a little inside the control, so that the focus ring fits.
        let h = (r.height() - 6).clamp(16, CHIP_HEIGHT.max(r.height() - 6));
        let pill = Rect::bounds(0, (r.height() - h) / 2, r.width(), h);
        let pill = if c.character_cell().is_some() {
            r
        } else {
            pill.inflate(-3, 0)
        };
        let face = ChipFace {
            caption,
            icon: &self.icon_name,
            closable: self.closable,
            checked: self.checked && self.selectable,
            variant: self.variant,
            color: self.chip_color,
            hot: self.hover.level(0),
            close_hot: self.close_hot,
            down: self.down,
            focused: crate::visuals::focus_visible(info),
        };
        paint_chip(c, pill, &face, info);
    }
}

crate::published! {
    impl Chip {
        @base ctl;
        Caption: Str { get(s) s.ctl.caption().to_string(); set(s, v) s.ctl.set_caption(v); }
        IconName: Str (icon_name, set_icon_name);
        Closable: Bool (closable, set_closable);
        Selectable: Bool (selectable, set_selectable);
        Checked: Bool { get(s) s.checked; set(s, v) s.set_checked(v); }
        Variant: Ident (variant, set_variant);
        Color: Color (chip_color, set_chip_color);
        AutoSize: Bool { get(s) s.ctl.auto_size(); set(s, v) s.ctl.set_auto_size(v); }
        OnChange: Event (on_change);
        OnClose: Event (on_close);
    }
}

// ---------------------------------------------------------------------------
// ChipGroup
// ---------------------------------------------------------------------------

/// One chip of a [`ChipGroup`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChipItem {
    pub caption: String,
    pub checked: bool,
    pub closable: bool,
    pub enabled_off: bool,
    pub hint: String,
    pub icon_name: String,
    pub tag: i64,
}

impl ChipItem {
    pub fn new(caption: impl Into<String>) -> Self {
        ChipItem {
            caption: caption.into(),
            ..Default::default()
        }
    }
    /// Whether the chip can be used (`Enabled`).
    pub fn enabled(&self) -> bool {
        !self.enabled_off
    }
}

impl CollectionItem for ChipItem {
    fn display_name(&self) -> String {
        self.caption.clone()
    }
}

crate::published! {
    impl ChipItem {
        Caption: Str (caption);
        Checked: Bool (checked);
        Closable: Bool (closable);
        Enabled: Bool { get(s) !s.enabled_off; set(s, v) s.enabled_off = !v; }
        Hint: Str (hint);
        IconName: Str (icon_name);
        Tag: Int (tag);
    }
}

/// `ChipGroup`: the chips of `Items` in rows that wrap at the control's
/// width.  `SelectionMode` says what a click does to `Checked`; the close
/// buttons (or Delete) remove chips after `OnItemClose`.
#[derive(Debug)]
pub struct ChipGroup {
    pub ctl: ControlBase,
    items: Collection<ChipItem>,
    pub(crate) selection_mode: ChipSelectionMode,
    pub(crate) variant: ChipVariant,
    pub(crate) chip_height: i32,
    pub(crate) spacing: i32,
    /// The chip with the keyboard focus.
    focus: usize,
    hot: Option<usize>,
    close_hot: Option<usize>,
    down: Option<(usize, bool)>,
    fade: crate::visuals::HoverFade,
    pub on_item_click: Event<ChipClickArgs>,
    pub on_item_close: Event<ChipCloseArgs>,
    pub on_selection_change: Event<()>,
}

impl Default for ChipGroup {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(260, 64);
        ctl.tab_stop = true;
        ChipGroup {
            ctl,
            items: Collection::new(),
            selection_mode: ChipSelectionMode::None,
            variant: ChipVariant::Filled,
            chip_height: CHIP_HEIGHT,
            spacing: 8,
            focus: 0,
            hot: None,
            close_hot: None,
            down: None,
            fade: crate::visuals::HoverFade::new(),
            on_item_click: Event::new(),
            on_item_close: Event::new(),
            on_selection_change: Event::new(),
        }
    }
}

/// The chips a designer shows in an empty group.
const SAMPLE: [&str; 4] = ["Design", "Rust", "Accessibility", "Docs"];

impl ChipGroup {
    crate::property! {
        /// `SelectionMode`: none, single or multi.
        selection_mode, set_selection_mode: ChipSelectionMode => Dirty::PAINT;
        /// `Variant`: filled or outlined chips.
        variant, set_variant: ChipVariant => Dirty::PAINT;
        /// `ChipHeight`.
        chip_height, set_chip_height: i32 => Dirty::PAINT | Dirty::CONTENT;
        /// `Spacing`: between chips and rows.
        spacing, set_spacing: i32 => Dirty::PAINT | Dirty::CONTENT;
    }
    pub fn items(&self) -> &Collection<ChipItem> {
        &self.items
    }
    pub fn items_mut(&mut self) -> &mut Collection<ChipItem> {
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::CONTENT);
        &mut self.items
    }
    /// Adds a chip; its index.
    pub fn add(&mut self, caption: impl Into<String>) -> usize {
        self.items_mut().push(ChipItem::new(caption))
    }
    /// The indices of the checked chips.
    pub fn checked_indices(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, i)| i.checked)
            .map(|(i, _)| i)
            .collect()
    }
    /// The captions of the checked chips.
    pub fn checked_captions(&self) -> Vec<String> {
        self.items
            .iter()
            .filter(|i| i.checked)
            .map(|i| i.caption.clone())
            .collect()
    }
    /// `ItemIndex`: the first checked chip, -1 for none.
    pub fn item_index(&self) -> i32 {
        self.items
            .iter()
            .position(|i| i.checked)
            .map_or(-1, |i| i as i32)
    }
    /// `ItemIndex` from code: only chip `i` checked (-1: none); no events.
    pub fn set_item_index(&mut self, i: i32) {
        for (k, it) in self.items.iter_mut().enumerate() {
            it.checked = k as i32 == i;
        }
        self.ctl.invalidate();
    }
    /// The chip with the keyboard focus.
    pub fn focus_index(&self) -> usize {
        self.focus.min(self.items.len().saturating_sub(1))
    }
    pub fn set_focus_index(&mut self, i: usize) {
        if i < self.items.len() && i != self.focus {
            self.focus = i;
            self.ctl.invalidate();
        }
    }
    pub(crate) fn shows_check(&self, it: &ChipItem) -> bool {
        it.checked && self.selection_mode != ChipSelectionMode::None
    }
    /// Where each chip goes (client coordinates) at `width`, in `font`.
    pub fn chip_rects_with(&self, m: &dyn TextMetrics, font: &Font, width: i32) -> Vec<Rect> {
        let h = self.chip_height.max(16);
        let sp = self.spacing.max(0);
        // Room for the focus ring around the chips.
        let (mut x, mut y) = (3, 3);
        let mut out = Vec::with_capacity(self.items.len());
        for it in self.items.iter() {
            let w = chip_width(
                m,
                font,
                &it.caption,
                !it.icon_name.is_empty(),
                self.shows_check(it),
                it.closable,
            )
            .min((width - 6).max(24));
            if x > 3 && x + w > width - 3 {
                x = 3;
                y += h + sp;
            }
            out.push(Rect::bounds(x, y, w, h));
            x += w + sp;
        }
        out
    }
    /// Where each chip goes at the control's width.
    pub fn chip_rects(&self, app: &App) -> Vec<Rect> {
        let font = app.effective_font(self.ctl.base.id());
        self.chip_rects_with(app.metrics(), &font, self.ctl.width())
    }
    /// The chip at a point and whether on its close button.
    pub fn hit_test(&self, app: &App, x: i32, y: i32) -> Option<(usize, bool)> {
        let p = Point::new(x, y);
        let rects = self.chip_rects(app);
        let i = rects.iter().position(|r| r.contains(p))?;
        let on_close = self.items.get(i).is_some_and(|it| it.closable)
            && close_rect(rects[i]).inflate(2, 2).contains(p);
        Some((i, on_close))
    }
    /// Clicks chip `i` as the mouse does: `Checked` by `SelectionMode`,
    /// `OnItemClick`, then `OnSelectionChange` when it changed.
    pub fn click_item(&mut self, app: &mut App, i: usize) {
        let Some(it) = self.items.get(i) else { return };
        if !it.enabled() {
            return;
        }
        self.focus = i;
        let before = self.checked_indices();
        match self.selection_mode {
            ChipSelectionMode::None => {}
            ChipSelectionMode::Single => {
                let on = !self.items.get(i).is_some_and(|x| x.checked);
                for (k, x) in self.items.iter_mut().enumerate() {
                    x.checked = on && k == i;
                }
            }
            ChipSelectionMode::Multi => {
                if let Some(x) = self.items.get_mut(i) {
                    x.checked = !x.checked;
                }
            }
        }
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::CONTENT);
        let mut a = ChipClickArgs { index: i as i32 };
        crate::fire!(self.on_item_click, app, self, &mut a);
        if self.checked_indices() != before {
            crate::fire!(self.on_selection_change, app, self, &mut ());
        }
    }
    /// Removes chip `i` after `OnItemClose` allows it; whether it went.
    pub fn close_item(&mut self, app: &mut App, i: usize) -> bool {
        if i >= self.items.len() {
            return false;
        }
        let mut a = ChipCloseArgs {
            index: i as i32,
            allow: true,
        };
        crate::fire!(self.on_item_close, app, self, &mut a);
        if !a.allow || i >= self.items.len() {
            return false;
        }
        let was_checked = self.items.get(i).is_some_and(|x| x.checked);
        self.items.delete(i);
        self.hot = None;
        self.close_hot = None;
        self.focus = self.focus.min(self.items.len().saturating_sub(1));
        self.ctl.mark_dirty(Dirty::PAINT | Dirty::CONTENT);
        if was_checked {
            crate::fire!(self.on_selection_change, app, self, &mut ());
        }
        true
    }
    fn faces_rects(&self, m: &dyn TextMetrics, font: &Font) -> (Vec<ChipItem>, Vec<Rect>) {
        if self.items.is_empty() && self.ctl.base.is_designing() {
            let mut g = ChipGroup {
                selection_mode: self.selection_mode,
                chip_height: self.chip_height,
                spacing: self.spacing,
                ..ChipGroup::default()
            };
            for (i, s) in SAMPLE.iter().enumerate() {
                g.items.push(ChipItem {
                    caption: s.to_string(),
                    checked: i == 1,
                    closable: i == 3,
                    ..Default::default()
                });
            }
            let r = g.chip_rects_with(m, font, self.ctl.width());
            return (g.items.iter().cloned().collect(), r);
        }
        (
            self.items.iter().cloned().collect(),
            self.chip_rects_with(m, font, self.ctl.width()),
        )
    }
}

crate::impl_component!(ChipGroup, class = "ChipGroup", control = ctl);
impl Component for ChipGroup {
    #[cfg(feature = "binding")]
    fn as_list_target(&self) -> Option<&dyn crate::binding::ListTarget> {
        Some(self)
    }
    #[cfg(feature = "binding")]
    fn as_list_target_mut(&mut self) -> Option<&mut dyn crate::binding::ListTarget> {
        Some(self)
    }
}

/// A `ListBinding` fills the chips (one per row) and keeps `ItemIndex`
/// in step with the source's current item.
#[cfg(feature = "binding")]
impl crate::binding::ListTarget for ChipGroup {
    fn set_bound_items(&mut self, items: &crate::binding::BoundItems) {
        let checked = self.item_index();
        let list = self.items_mut();
        list.clear();
        for i in 0..items.rows.len() {
            list.push(ChipItem::new(items.text(i)));
        }
        if checked >= 0
            && (checked as usize) < self.items.len()
            && self.selection_mode == ChipSelectionMode::Single
        {
            self.set_item_index(checked);
        }
    }
    fn bound_index(&self) -> Option<usize> {
        usize::try_from(self.item_index()).ok()
    }
    fn set_bound_index(&mut self, row: Option<usize>) {
        if self.selection_mode == ChipSelectionMode::Single {
            self.set_item_index(row.map_or(-1, |r| r as i32));
        }
        if let Some(r) = row {
            self.set_focus_index(r);
        }
    }
}

impl Control for ChipGroup {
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
                | VirtualKey::END
        )
    }
    /// Auto-size: the width stays, the height fits the rows.
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let rects = self.chip_rects_with(m, self.ctl.font(), self.ctl.width());
        let h = rects
            .iter()
            .map(|r| r.bottom)
            .max()
            .unwrap_or(self.chip_height)
            + 3;
        Some(Size::new(self.ctl.width(), h))
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            self.down = self.hit_test(app, args.x, args.y);
            if let Some((i, _)) = self.down {
                self.focus = i;
            }
            self.ctl.invalidate();
        }
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
        let Some((i, close)) = self.down.take() else {
            return;
        };
        self.ctl.invalidate();
        if self.hit_test(app, args.x, args.y) == Some((i, close)) {
            if close {
                self.close_item(app, i);
            } else {
                self.click_item(app, i);
            }
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        crate::fire!(self.ctl.on_mouse_move, app, self, args);
        let hit = self.hit_test(app, args.x, args.y);
        let hot = hit.map(|h| h.0);
        let close = hit.filter(|h| h.1).map(|h| h.0);
        if close != self.close_hot {
            self.close_hot = close;
            self.ctl.invalidate();
        }
        if hot != self.hot {
            self.hot = hot;
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, hot.map(|h| h as i32));
        }
    }
    fn mouse_leave(&mut self, app: &mut App) {
        crate::fire!(self.ctl.on_mouse_leave, app, self, &mut ());
        self.close_hot = None;
        if self.hot.take().is_some() {
            crate::visuals::set_hover(&mut self.ctl, &mut self.fade, None);
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let f = self.focus_index();
        let to = match args.key {
            Some(VirtualKey::LEFT) | Some(VirtualKey::UP) => f.saturating_sub(1),
            Some(VirtualKey::RIGHT) | Some(VirtualKey::DOWN) => (f + 1).min(n - 1),
            Some(VirtualKey::HOME) => 0,
            Some(VirtualKey::END) => n - 1,
            Some(VirtualKey::SPACE) | Some(VirtualKey::RETURN) => {
                args.key = None;
                self.click_item(app, f);
                return;
            }
            Some(VirtualKey::DELETE) | Some(VirtualKey::BACK)
                if self.items.get(f).is_some_and(|i| i.closable && i.enabled()) =>
            {
                args.key = None;
                self.close_item(app, f);
                return;
            }
            _ => return,
        };
        args.key = None;
        self.set_focus_index(to);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::bounds(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let coarse = c.character_cell().is_some();
        let (items, rects) = if coarse {
            // One chip after another on character rows.
            let mut x = 0;
            let mut y = 0;
            let cell = c.character_cell().unwrap_or(Size::new(8, 16));
            let items: Vec<ChipItem> = self.items.iter().cloned().collect();
            let rects = items
                .iter()
                .map(|it| {
                    let w = c.text_width(
                        &format!(
                            "({}{}{})",
                            if it.checked { "* " } else { "" },
                            it.caption,
                            if it.closable { " x" } else { "" }
                        ),
                        &info.font,
                    );
                    if x > 0 && x + w > r.width() {
                        x = 0;
                        y += cell.cy;
                    }
                    let rr = Rect::bounds(x, y, w, cell.cy);
                    x += w + cell.cx;
                    rr
                })
                .collect();
            (items, rects)
        } else {
            self.faces_rects(c, &info.font)
        };
        let focus = (crate::visuals::focus_visible(info) && !self.items.is_empty())
            .then(|| self.focus_index());
        for (i, (it, cr)) in items.iter().zip(rects).enumerate() {
            let face = ChipFace {
                caption: &it.caption,
                icon: &it.icon_name,
                closable: it.closable,
                checked: self.shows_check(it),
                variant: self.variant,
                color: Color::DEFAULT,
                hot: self.fade.level(i as i32),
                close_hot: self.close_hot == Some(i),
                down: self.down.is_some_and(|d| d.0 == i && !d.1),
                focused: focus == Some(i),
            };
            let item_info = PaintInfo {
                enabled: info.enabled && it.enabled(),
                ..info.clone()
            };
            paint_chip(c, cr, &face, &item_info);
        }
    }
}

crate::published! {
    impl ChipGroup {
        @base ctl;
        Items: Collection (items);
        SelectionMode: Ident (selection_mode, set_selection_mode);
        Variant: Ident (variant, set_variant);
        ChipHeight: Int (chip_height, set_chip_height);
        Spacing: Int (spacing, set_spacing);
        AutoSize: Bool { get(s) s.ctl.auto_size(); set(s, v) s.ctl.set_auto_size(v); }
        OnItemClick: Event (on_item_click);
        OnItemClose: Event (on_item_close);
        OnSelectionChange: Event (on_selection_change);
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    crate::event::register_args_type::<ChipClickArgs>("ccl::chip::ChipClickArgs");
    crate::event::register_args_type::<ChipCloseArgs>("ccl::chip::ChipCloseArgs");
    classes.register::<Chip>();
    classes.register::<ChipGroup>();
}

/// Key of a chip's close button among a group's accessible items.
pub const CLOSE_KEY: u32 = 0x10000;

#[cfg(feature = "accessibility")]
pub(crate) fn register_accessibility() {
    use crate::access::tree::{
        AccessAction, AccessActions, AccessibleItem, set_class_accessible_action,
        set_class_accessible_items,
    };
    use crate::access::{AccessibleRole as R, set_class_accessible_info};
    set_class_accessible_info::<Chip>(|t, _app, info| {
        if t.selectable {
            info.role = R::CheckButton;
            info.states.checked = Some(t.checked);
        }
        if t.closable && info.description.is_empty() {
            info.description = "Delete removes it".into();
        }
    });
    set_class_accessible_items::<Chip>(|t, _app, out| {
        if t.closable {
            let name = format!("Remove {}", t.ctl.caption());
            out.push(
                AccessibleItem::new(CLOSE_KEY, R::PushButton, name)
                    .with_bounds(t.close_button_rect())
                    .with_actions(AccessActions::CLICK),
            );
        }
    });
    set_class_accessible_action::<Chip>(|t, app, item, a| {
        if item == Some(CLOSE_KEY) && *a == AccessAction::Click {
            t.close(app);
            return Some(true);
        }
        None
    });
    set_class_accessible_items::<ChipGroup>(|g, app, out| {
        let rects = g.chip_rects(app);
        let role = if g.selection_mode == ChipSelectionMode::None {
            R::PushButton
        } else {
            R::CheckButton
        };
        for (i, (it, r)) in g.items.iter().zip(rects).enumerate() {
            let mut item = AccessibleItem::new(i as u32, role, it.caption.clone())
                .with_bounds(r)
                .with_actions(AccessActions::CLICK);
            item.description = it.hint.clone();
            if role == R::CheckButton {
                item.states.checked = Some(it.checked);
            }
            item.states.focused = i == g.focus_index();
            item.states.unavailable = !it.enabled();
            if it.closable {
                item.children.push(
                    AccessibleItem::new(
                        CLOSE_KEY + i as u32,
                        R::PushButton,
                        format!("Remove {}", it.caption),
                    )
                    .with_bounds(close_rect(r))
                    .with_actions(AccessActions::CLICK),
                );
            }
            out.push(item);
        }
    });
    set_class_accessible_action::<ChipGroup>(|g, app, item, a| {
        let k = item?;
        if *a != AccessAction::Click {
            return Some(false);
        }
        if k >= CLOSE_KEY {
            return Some(g.close_item(app, (k - CLOSE_KEY) as usize));
        }
        g.click_item(app, k as usize);
        Some(true)
    });
}
