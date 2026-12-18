//! The Style Designer window: the colors by group on the left (with the
//! selected color's editor: swatch, hex entry, Pick..., Reset and its
//! contrast), metrics and design values, the style's name, kind and the
//! derive-from-accent helper with the contrast report; the live preview
//! on the right.  Ctrl+Z and Ctrl+Y undo and redo, Ctrl+S saves.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use ccl::app::App;
use ccl::buttongroup::{ButtonGroup, GrpButtonItem, GrpButtonOption};
use ccl::comctrls::{PageControl, TabSheet};
use ccl::component::{Component, ComponentId};
use ccl::controls::*;
use ccl::forms::{Form, ScrollBox};
use ccl::graphics::{Canvas, PenStyle};
use ccl::messages::*;
use ccl::stdctrls::{Button, CheckBox, ComboBox, ComboBoxStyle, Edit, Label};
use ccl::styles::Style;
use ccl::styles::design::{self, ContrastCheck, StyleSlot, check_contrast};
use ccl::types::*;

use super::preview::{StylePreview, Variant};
use super::{GROUPS, METRICS, StyleDoc, all_entries};
use crate::designer::editors2::ui;

// ---------------------------------------------------------------------------
// The color list
// ---------------------------------------------------------------------------

/// A row of the color list.
#[derive(Clone, Debug, PartialEq)]
pub enum Row {
    Header(&'static str),
    Entry {
        slot: StyleSlot,
        label: &'static str,
        /// The style's own color (`None`: the platform's / derived).
        own: Option<Color>,
        /// What it paints with.
        color: Color,
        /// Some contrast pair with it fails.
        warn: bool,
    },
}

/// The colors of a style by group: the arrows, Home, End and the page
/// keys move between colors, Enter (or a double click) edits the
/// selected one, Delete resets it.
#[derive(Debug)]
pub struct ColorList {
    pub ctl: ControlBase,
    rows: Vec<Row>,
    selected: usize,
    top: usize,
    hot: Option<usize>,
    pub on_select: ccl::event::Event<()>,
    pub on_activate: ccl::event::Event<()>,
    pub on_reset: ccl::event::Event<()>,
}

/// A row's height.
pub const ROW_H: i32 = 28;

impl Default for ColorList {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(380, 400);
        ctl.tab_stop = true;
        ColorList {
            ctl,
            rows: Vec::new(),
            selected: 1,
            top: 0,
            hot: None,
            on_select: ccl::event::Event::new(),
            on_activate: ccl::event::Event::new(),
            on_reset: ccl::event::Event::new(),
        }
    }
}

impl ColorList {
    /// The rows of `style`.
    pub fn set_style(&mut self, style: &Style) {
        let checks = check_contrast(style);
        let failing: Vec<StyleSlot> = checks
            .iter()
            .filter(|c| !c.passes())
            .flat_map(|c| [c.pair.fore, c.pair.back])
            .collect();
        let mut rows = Vec::new();
        for g in GROUPS {
            rows.push(Row::Header(g.name));
            for e in g.entries {
                rows.push(Row::Entry {
                    slot: e.slot,
                    label: e.label,
                    own: e.slot.get(style),
                    color: e.slot.resolve(style),
                    warn: failing.contains(&e.slot),
                });
            }
        }
        if rows != self.rows {
            self.rows = rows;
            self.ctl.invalidate();
        }
        if !matches!(self.rows.get(self.selected), Some(Row::Entry { .. })) {
            self.selected = 1;
        }
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    /// The selected color.
    pub fn selected_slot(&self) -> Option<StyleSlot> {
        match self.rows.get(self.selected) {
            Some(Row::Entry { slot, .. }) => Some(*slot),
            _ => None,
        }
    }
    /// Selects `slot`'s row.
    pub fn select_slot(&mut self, slot: StyleSlot) -> bool {
        let Some(i) = self
            .rows
            .iter()
            .position(|r| matches!(r, Row::Entry { slot: s, .. } if *s == slot))
        else {
            return false;
        };
        self.select(i);
        true
    }
    fn select(&mut self, i: usize) {
        if i != self.selected {
            self.selected = i;
            self.ctl.invalidate();
        }
        self.scroll_into_view();
    }
    fn page(&self) -> usize {
        (self.ctl.height() / ROW_H).max(1) as usize
    }
    fn max_top(&self) -> usize {
        self.rows.len().saturating_sub(self.page())
    }
    fn scroll_into_view(&mut self) {
        // The group header above the first color shows too.
        let want_top = if self.selected > 0
            && matches!(self.rows.get(self.selected - 1), Some(Row::Header(_)))
        {
            self.selected - 1
        } else {
            self.selected
        };
        if want_top < self.top {
            self.top = want_top;
            self.ctl.invalidate();
        } else if self.selected >= self.top + self.page() {
            self.top = (self.selected + 1)
                .saturating_sub(self.page())
                .min(self.max_top());
            self.ctl.invalidate();
        }
    }
    fn row_at(&self, y: i32) -> Option<usize> {
        let i = self.top + (y.max(0) / ROW_H) as usize;
        (i < self.rows.len()).then_some(i)
    }
    /// The color row `delta` rows from the selected one (headers
    /// skipped), clamped.
    fn step(&self, delta: i32) -> usize {
        let entries: Vec<usize> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| matches!(r, Row::Entry { .. }))
            .map(|(i, _)| i)
            .collect();
        let Some(pos) = entries.iter().position(|i| *i == self.selected) else {
            return entries.first().copied().unwrap_or(0);
        };
        let p = (pos as i32 + delta).clamp(0, entries.len() as i32 - 1) as usize;
        entries[p]
    }
    fn pick(&mut self, app: &mut App, i: usize) {
        if i != self.selected {
            self.select(i);
            ccl::fire!(self.on_select, app, self, &mut ());
        } else {
            self.scroll_into_view();
        }
    }
}

ccl::impl_component!(ColorList, class = "StyleColorList", control = ctl);
ccl::published! { impl ColorList { @base ctl; } }
impl Component for ColorList {}

impl Control for ColorList {
    fn accepts_children(&self) -> bool {
        false
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(
            key,
            VirtualKey::UP
                | VirtualKey::DOWN
                | VirtualKey::HOME
                | VirtualKey::END
                | VirtualKey::PRIOR
                | VirtualKey::NEXT
                | VirtualKey::RETURN
                | VirtualKey::DELETE
        )
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        ccl::fire!(self.ctl.on_mouse_down, app, self, args);
        if let Some(i) = self.row_at(args.y)
            && matches!(self.rows[i], Row::Entry { .. })
        {
            self.pick(app, i);
        }
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        ccl::fire!(self.ctl.on_mouse_move, app, self, args);
        let h = self
            .row_at(args.y)
            .filter(|i| matches!(self.rows[*i], Row::Entry { .. }));
        if h != self.hot {
            self.hot = h;
            self.ctl.invalidate();
        }
    }
    fn mouse_leave(&mut self, _app: &mut App) {
        if self.hot.take().is_some() {
            self.ctl.invalidate();
        }
    }
    fn mouse_wheel(&mut self, _app: &mut App, args: &mut MouseWheelArgs) {
        let rows = if args.delta > 0 { -3 } else { 3 };
        let t = (self.top as i32 + rows).clamp(0, self.max_top() as i32) as usize;
        if t != self.top {
            self.top = t;
            self.ctl.invalidate();
        }
        args.handled = true;
    }
    fn dbl_click(&mut self, app: &mut App) {
        if self.selected_slot().is_some() {
            ccl::fire!(self.on_activate, app, self, &mut ());
        }
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        ccl::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let page = self.page() as i32 - 1;
        let next = match key {
            VirtualKey::DOWN => self.step(1),
            VirtualKey::UP => self.step(-1),
            VirtualKey::NEXT => self.step(page),
            VirtualKey::PRIOR => self.step(-page),
            VirtualKey::HOME => self.step(-10_000),
            VirtualKey::END => self.step(10_000),
            VirtualKey::RETURN => {
                ccl::fire!(self.on_activate, app, self, &mut ());
                args.key = None;
                return;
            }
            VirtualKey::DELETE => {
                ccl::fire!(self.on_reset, app, self, &mut ());
                args.key = None;
                return;
            }
            _ => return,
        };
        self.pick(app, next);
        args.key = None;
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::new(0, 0, w, h), Color::WINDOW);
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let mut small = info.font.clone();
        small.size = 8;
        let warn_color = ccl::styles::StyleManager::named_color(
            "Warning",
            ccl::styles::pick(Color::Rgb(0x9D, 0x5D, 0x00), Color::Rgb(0xFC, 0xE1, 0x00)),
        );
        for (k, row) in self.rows.iter().enumerate().skip(self.top) {
            let y = (k - self.top) as i32 * ROW_H;
            if y >= h {
                break;
            }
            let r = Rect::new(0, y, w, y + ROW_H);
            match row {
                Row::Header(name) => {
                    if k > 0 {
                        c.line(
                            Point::new(10, y + 4),
                            Point::new(w - 10, y + 4),
                            ccl::visuals::mix(Color::WINDOW, Color::WINDOW_TEXT, 0.12),
                            PenStyle::Solid,
                        );
                    }
                    c.text_rect(
                        Rect::new(12, y + 6, w - 12, r.bottom),
                        name,
                        &bold,
                        Color::WINDOW_TEXT,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                }
                Row::Entry {
                    slot,
                    label,
                    own,
                    color,
                    warn,
                } => {
                    let sel = k == self.selected;
                    let back = if sel && info.focused {
                        Color::HIGHLIGHT
                    } else if sel {
                        ccl::visuals::mix(Color::WINDOW, Color::WINDOW_TEXT, 0.10)
                    } else if self.hot == Some(k) {
                        ccl::visuals::mix(Color::WINDOW, Color::WINDOW_TEXT, 0.05)
                    } else {
                        Color::WINDOW
                    };
                    let fore = if sel && info.focused {
                        Color::HIGHLIGHT_TEXT
                    } else {
                        Color::WINDOW_TEXT
                    };
                    let inner = Rect::new(4, y + 1, w - 4, r.bottom - 1);
                    if back != Color::WINDOW {
                        c.fill_rect(inner, back);
                    }
                    // The swatch.
                    let sw = Rect::bounds(16, y + 6, 26, ROW_H - 12);
                    c.fill_rect(sw, *color);
                    c.frame_rect(sw, ccl::visuals::mix(*color, Color::WINDOW_TEXT, 0.35));
                    if own.is_none() {
                        // Not set: a slash through the swatch.
                        c.line(
                            Point::new(sw.left + 1, sw.bottom - 2),
                            Point::new(sw.right - 2, sw.top + 1),
                            ccl::visuals::mix(*color, Color::WINDOW_TEXT, 0.5),
                            PenStyle::Solid,
                        );
                    }
                    let hex_w = 84;
                    c.text_rect(
                        Rect::new(52, y, w - hex_w - 12, r.bottom),
                        label,
                        &info.font,
                        fore,
                        Alignment::LeftJustify,
                        TextLayout::Center,
                    );
                    let hex = match own {
                        Some(c) => ccl::styles::hex(*c),
                        None => "default".into(),
                    };
                    let hex_fore = if own.is_some() {
                        fore
                    } else if sel && info.focused {
                        Color::HIGHLIGHT_TEXT
                    } else {
                        Color::GRAY_TEXT
                    };
                    c.text_rect(
                        Rect::new(w - hex_w - 10, y, w - 12, r.bottom),
                        &hex,
                        &info.font,
                        hex_fore,
                        Alignment::RightJustify,
                        TextLayout::Center,
                    );
                    if *warn {
                        let ir = Rect::bounds(w - hex_w - 30, y + (ROW_H - 16) / 2, 16, 16);
                        let col = if sel && info.focused {
                            Color::HIGHLIGHT_TEXT
                        } else {
                            warn_color
                        };
                        if !ccl::icons::draw_named(c, ir, "triangle-alert", col, true) {
                            c.text_rect(ir, "!", &bold, col, Alignment::Center, TextLayout::Center);
                        }
                    }
                    let _ = slot;
                    if sel {
                        ccl::visuals::focus_ring(c, info, inner, 4);
                    }
                }
            }
        }
        // A thin scroll indicator when not everything fits.
        let total = self.rows.len() as i32;
        let page = self.page() as i32;
        if total > page {
            let th = (h * page / total).max(24);
            let y = (h - th) * self.top as i32 / (total - page).max(1);
            c.fill_rect(
                Rect::new(w - 5, y + 2, w - 2, y + th - 2),
                ccl::visuals::mix(Color::WINDOW, Color::WINDOW_TEXT, 0.35),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A swatch and the contrast report
// ---------------------------------------------------------------------------

/// A color swatch.
#[derive(Debug)]
pub struct Swatch {
    pub ctl: ControlBase,
    pub color: Color,
    /// Whether the color is the style's own (else a slash shows it is
    /// the platform's).
    pub own: bool,
}

impl Default for Swatch {
    fn default() -> Self {
        Swatch {
            ctl: ControlBase::with_size(48, 48),
            color: Color::WHITE,
            own: true,
        }
    }
}

ccl::impl_component!(Swatch, class = "StyleSwatch", control = ctl);
ccl::published! { impl Swatch { @base ctl; } }
impl Component for Swatch {}

impl Control for Swatch {
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let r = Rect::new(0, 0, self.ctl.width(), self.ctl.height());
        c.fill_rect(r, info.color);
        let old = c.set_antialias(true);
        let path = vec![ccl::graphics::round_rect_path(
            0.5,
            0.5,
            f64::from(r.right) - 0.5,
            f64::from(r.bottom) - 0.5,
            6.0,
            6.0,
        )];
        c.fill_path(&path, self.color, ccl::graphics::FillRule::NonZero);
        c.polyline_f(
            &path[0],
            ccl::visuals::mix(self.color, Color::WINDOW_TEXT, 0.35),
            PenStyle::Solid,
        );
        c.set_antialias(old);
        if !self.own {
            c.line(
                Point::new(6, r.bottom - 7),
                Point::new(r.right - 7, 6),
                ccl::visuals::mix(self.color, Color::WINDOW_TEXT, 0.5),
                PenStyle::Solid,
            );
        }
    }
}

/// Every contrast pair of a style: a sample, what it is, the ratio and
/// whether it passes.
#[derive(Debug)]
pub struct ContrastList {
    pub ctl: ControlBase,
    pub checks: Vec<ContrastCheck>,
}

impl Default for ContrastList {
    fn default() -> Self {
        ContrastList {
            ctl: ControlBase::with_size(360, 380),
            checks: Vec::new(),
        }
    }
}

ccl::impl_component!(ContrastList, class = "StyleContrastList", control = ctl);
ccl::published! { impl ContrastList { @base ctl; } }
impl Component for ContrastList {}

/// A row of the contrast list.
const CONTRAST_ROW: i32 = 30;

impl Control for ContrastList {
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let w = self.ctl.width();
        c.fill_rect(Rect::new(0, 0, w, self.ctl.height()), info.color);
        let mut bold = info.font.clone();
        bold.style.include(FontStyle::Bold);
        let ok = ccl::styles::StyleManager::named_color(
            "Success",
            ccl::styles::pick(Color::Rgb(0x0F, 0x7B, 0x0F), Color::Rgb(0x6C, 0xCB, 0x5F)),
        );
        let bad = ccl::styles::StyleManager::named_color(
            "Error",
            ccl::styles::pick(Color::Rgb(0xC4, 0x2B, 0x1C), Color::Rgb(0xFF, 0x99, 0xA4)),
        );
        for (i, ch) in self.checks.iter().enumerate() {
            let y = i as i32 * CONTRAST_ROW;
            // The sample: "Aa" in the pair's colors.
            let s = Rect::bounds(0, y + 3, 40, CONTRAST_ROW - 6);
            c.fill_rect(s, ch.back);
            c.frame_rect(s, ccl::visuals::mix(ch.back, Color::WINDOW_TEXT, 0.3));
            c.text_rect(
                s,
                "Aa",
                &bold,
                ch.fore,
                Alignment::Center,
                TextLayout::Center,
            );
            c.text_rect(
                Rect::new(50, y, w - 120, y + CONTRAST_ROW),
                ch.pair.label,
                &info.font,
                Color::WINDOW_TEXT,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            c.text_rect(
                Rect::new(w - 120, y, w - 58, y + CONTRAST_ROW),
                &ch.ratio_text(),
                &info.font,
                Color::WINDOW_TEXT,
                Alignment::RightJustify,
                TextLayout::Center,
            );
            let (badge, col) = if ch.passes() {
                (
                    if ch.pair.min >= design::AA_TEXT {
                        ch.grade()
                    } else {
                        "OK"
                    },
                    ok,
                )
            } else {
                ("Low", bad)
            };
            let b = Rect::new(w - 50, y + 7, w - 2, y + CONTRAST_ROW - 7);
            let old = c.set_antialias(true);
            let path = vec![ccl::graphics::round_rect_path(
                f64::from(b.left),
                f64::from(b.top),
                f64::from(b.right),
                f64::from(b.bottom),
                8.0,
                8.0,
            )];
            c.fill_path(
                &path,
                ccl::visuals::mix(info.color, col, 0.18),
                ccl::graphics::FillRule::NonZero,
            );
            c.set_antialias(old);
            c.text_rect(
                b,
                badge,
                &info.font,
                col,
                Alignment::Center,
                TextLayout::Center,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The window
// ---------------------------------------------------------------------------

/// What the designer was closed with.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Closed.
    Closed,
    /// Use in Project: put this style into the open project.
    UseInProject(Box<Style>),
}

/// The design values offered on the Metrics page: (key, label, hint).
pub const DESIGN_ROWS: &[(&str, &str, &str)] = &[
    ("CornerRadius", "Corner radius", "px; buttons, edits, cards"),
    ("FocusRingWidth", "Focus ring width", "px"),
    ("Padding", "Padding", "px inside buttons and edits"),
    ("ControlHeight", "Control height", "px; buttons, edits"),
    ("FontName", "Font face", "empty: the platform's"),
    ("FontSize", "Font size", "points"),
];

/// The designer's controls and its document.
#[derive(Clone)]
pub struct Designer {
    pub form: ComponentId,
    pub doc: Rc<RefCell<StyleDoc>>,
    pub start: ComponentId,
    pub undo: ComponentId,
    pub redo: ComponentId,
    pub save: ComponentId,
    pub use_in_project: ComponentId,
    pub pages: ComponentId,
    pub list: ComponentId,
    pub swatch: ComponentId,
    pub entry_name: ComponentId,
    pub entry_key: ComponentId,
    pub hex: ComponentId,
    pub pick: ComponentId,
    pub reset: ComponentId,
    pub entry_contrast: ComponentId,
    /// Design value edits (by [`DESIGN_ROWS`]), then metric edits (by
    /// [`METRICS`]).
    pub design_edits: Vec<ComponentId>,
    pub metric_edits: Vec<ComponentId>,
    pub name: ComponentId,
    pub description: ComponentId,
    pub dark: ComponentId,
    pub accent_swatch: ComponentId,
    pub accent_hex: ComponentId,
    pub derive_kind: ComponentId,
    pub derive: ComponentId,
    pub counterpart: ComponentId,
    pub contrast: ComponentId,
    pub variant: ComponentId,
    pub zoom: ComponentId,
    pub preview_note: ComponentId,
    pub preview: ComponentId,
    pub status: ComponentId,
    /// Whether a project is open (Use in Project).
    pub has_project: bool,
    /// Set while the controls are filled from the document (their change
    /// events are not edits).
    filling: Rc<std::cell::Cell<bool>>,
}

/// The start choices of the "Start from" box: (caption, style).
fn start_list() -> Vec<(String, Option<Style>)> {
    let mut v: Vec<(String, Option<Style>)> = vec![("Start from...".into(), None)];
    for s in super::start_styles() {
        v.push((s.name.clone(), Some(s)));
    }
    v.push((
        "New light style (from the accent)".into(),
        Some(super::new_from(None)),
    ));
    let mut d = design::derive_from_accent("My Dark Style", Color::Rgb(0x00, 0x78, 0xD4), true);
    d.description.clear();
    v.push(("New dark style (from the accent)".into(), Some(d)));
    v
}

#[allow(clippy::too_many_arguments)] // a form-building helper: positional geometry like its siblings
fn small_button(
    app: &mut App,
    f: ComponentId,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
    hint: &str,
) -> ComponentId {
    ui::button(app, f, parent, caption, Rect::bounds(x, y, w, 28), hint)
}

fn edit(app: &mut App, f: ComponentId, parent: ComponentId, x: i32, y: i32, w: i32) -> ComponentId {
    let e = app.create_control::<Edit>(Some(f), parent).id();
    app.get_mut::<Edit>(e).unwrap().ctl.set_bounds(x, y, w, 26);
    e
}

#[allow(clippy::too_many_arguments)] // a form-building helper: positional geometry like its siblings
fn label_for(
    app: &mut App,
    f: ComponentId,
    parent: ComponentId,
    caption: &str,
    x: i32,
    y: i32,
    w: i32,
    target: ComponentId,
) -> ComponentId {
    let l = ui::label(app, f, parent, caption, x, y, w);
    if let Some(l) = app.get_mut::<Label>(l) {
        l.set_focus_control(Some(target));
    }
    l
}

fn gray(app: &mut App, id: ComponentId) {
    if let Some(l) = app.get_mut::<Label>(id) {
        l.ctl.font_mut().color = Color::GRAY_TEXT;
    }
}

fn segmented(
    app: &mut App,
    f: ComponentId,
    parent: ComponentId,
    items: &[&str],
    x: i32,
    w: i32,
) -> ComponentId {
    let g = app.create_control::<ButtonGroup>(Some(f), parent).id();
    let bg = app.get_mut::<ButtonGroup>(g).unwrap();
    for s in items {
        bg.items_mut().push(GrpButtonItem {
            caption: s.to_string(),
            ..Default::default()
        });
    }
    bg.set_button_width(w);
    bg.set_button_height(28);
    bg.set_options(EnumSet::of(&[
        GrpButtonOption::ShowCaptions,
        GrpButtonOption::GroupStyle,
    ]));
    bg.set_item_index(0);
    bg.ctl.border_style = BorderStyle::None;
    bg.ctl.set_bounds(x, 8, w * items.len() as i32 + 2, 30);
    g
}

/// Builds the Style Designer on `doc`.  `has_project`: Use in Project is
/// offered.  [`style_designer_dialog`] shows it modally.
pub fn build(app: &mut App, doc: StyleDoc, has_project: bool) -> Designer {
    ccl::icons::register_all();
    const W: i32 = 1240;
    const H: i32 = 820;
    const LEFT: i32 = 420;
    let f = ui::form(app, "Style Designer", W, H);
    if let Some(fm) = app.get_mut::<Form>(f) {
        fm.form.set_key_preview(true);
    }
    // The tool bar.
    let bar = ui::panel(app, f, f, Align::Top, 46);
    let start = app.create_control::<ComboBox>(Some(f), bar).id();
    {
        let cb = app.get_mut::<ComboBox>(start).unwrap();
        cb.ctl.set_bounds(12, 10, 210, 26);
        cb.set_style(ComboBoxStyle::DropDownList);
        cb.items_mut()
            .set_from_vec(start_list().into_iter().map(|(c, _)| c).collect());
        cb.set_item_index(0);
        cb.ctl.set_hint("Start over from a bundled style, the style in use or a palette derived from an accent color (undo goes back)");
        cb.ctl.set_show_hint(true);
    }
    let ibar = {
        use super::super::iconbar::{self, SEP, tool};
        iconbar::icon_bar(
            app,
            f,
            bar,
            "StyleDes",
            vec![
                tool(
                    "open",
                    "folder-open",
                    "Open...",
                    "",
                    "open a style file (.ccls or JSON)",
                ),
                tool("save", "save", "Save", "Ctrl+S", "save the style"),
                tool(
                    "saveas",
                    "save-all",
                    "Save As...",
                    "",
                    "save the style to another file",
                ),
                SEP,
                tool(
                    "import",
                    "file-down",
                    "Import...",
                    "",
                    "take the colors of another style file, keeping this style's name and design values",
                ),
                tool(
                    "export",
                    "file-up",
                    "Export...",
                    "",
                    "write a copy as .ccls, JSON or Rust code",
                ),
                SEP,
                tool("undo", "undo-2", "Undo", "Ctrl+Z", "undo the last change"),
                tool("redo", "redo-2", "Redo", "Ctrl+Y", "redo the change undone"),
            ],
        )
    };
    ibar.place(app, Rect::bounds(232, 8, 360, 30));
    let id_of = |n: &str| ibar.button(app, n).unwrap();
    let (open, save, save_as, import, export, undo, redo) = (
        id_of("open"),
        id_of("save"),
        id_of("saveas"),
        id_of("import"),
        id_of("export"),
        id_of("undo"),
        id_of("redo"),
    );
    let use_in_project = small_button(
        app,
        f,
        bar,
        "Use in Project",
        W - 16 - 132,
        9,
        132,
        "Put the style into the open project as its application style, and close",
    );
    app.get_mut::<Button>(use_in_project)
        .unwrap()
        .ctl
        .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    // The bottom bar.
    let bottom = ui::panel(app, f, f, Align::Bottom, 46);
    let status = ui::label(app, f, bottom, "", 16, 15, W - 160);
    app.get_mut::<Label>(status)
        .unwrap()
        .ctl
        .set_anchors(Anchors::of(&[
            AnchorKind::Left,
            AnchorKind::Top,
            AnchorKind::Right,
        ]));
    let close = small_button(app, f, bottom, "Close", W - 16 - 90, 9, 90, "");
    {
        let b = app.get_mut::<Button>(close).unwrap();
        b.modal_result = ModalResult::Cancel;
        b.cancel = true;
        b.ctl
            .set_anchors(Anchors::of(&[AnchorKind::Top, AnchorKind::Right]));
    }
    // The left side: pages.
    let left = ui::panel(app, f, f, Align::Left, LEFT);
    app.get_mut::<ccl::extctrls::Panel>(left)
        .unwrap()
        .border_width = 8;
    let pages = app.create_control::<PageControl>(Some(f), left).id();
    app.control_mut(pages)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    let sheet = |app: &mut App, caption: &str| {
        let s = app.create_control::<TabSheet>(Some(f), pages);
        app.get_mut::<TabSheet>(s).unwrap().set_caption(caption);
        s.id()
    };
    let colors_sheet = sheet(app, "Colors");
    let metrics_sheet = sheet(app, "Metrics");
    let style_sheet = sheet(app, "Style and Contrast");

    // Colors: the editor below the list.
    let ed = ui::panel(app, f, colors_sheet, Align::Bottom, 168);
    let swatch = app.create_control::<Swatch>(Some(f), ed).id();
    app.get_mut::<Swatch>(swatch)
        .unwrap()
        .ctl
        .set_bounds(12, 12, 56, 56);
    let entry_name = ui::label(app, f, ed, "", 80, 12, 300);
    if let Some(l) = app.get_mut::<Label>(entry_name) {
        let mut fnt = l.ctl.font().clone();
        fnt.style.include(FontStyle::Bold);
        fnt.size = 11;
        l.ctl.set_font(fnt);
        l.ctl.set_height(22);
    }
    let entry_key = ui::label(app, f, ed, "", 80, 36, 300);
    gray(app, entry_key);
    let hex = edit(app, f, ed, 116, 80, 96);
    label_for(app, f, ed, "&Hex:", 80, 84, 36, hex);
    app.get_mut::<Edit>(hex)
        .unwrap()
        .set_text_hint("#RRGGBB".to_string());
    let pick = small_button(
        app,
        f,
        ed,
        "Pick...",
        220,
        79,
        76,
        "Choose the color in the color dialog",
    );
    let reset = small_button(
        app,
        f,
        ed,
        "Reset",
        302,
        79,
        76,
        "Back to the platform's color (Delete in the list)",
    );
    let entry_contrast = ui::label(app, f, ed, "", 12, 116, LEFT - 40);
    if let Some(l) = app.get_mut::<Label>(entry_contrast) {
        l.ctl.set_height(48);
        l.set_word_wrap(true);
    }
    let list = app.create_control::<ColorList>(Some(f), colors_sheet).id();
    app.get_mut::<ColorList>(list)
        .unwrap()
        .ctl
        .set_align(Align::Client);

    // Metrics.
    let mut y = 14;
    let h = ui::label(
        app,
        f,
        metrics_sheet,
        "Design values (hints for owner-drawn controls; empty: not set)",
        12,
        y,
        LEFT - 40,
    );
    gray(app, h);
    y += 26;
    let mut design_edits = Vec::new();
    for (key, label, hint) in DESIGN_ROWS {
        let e = edit(
            app,
            f,
            metrics_sheet,
            150,
            y,
            if *key == "FontName" { 170 } else { 70 },
        );
        label_for(
            app,
            f,
            metrics_sheet,
            &format!("{label}:"),
            12,
            y + 4,
            136,
            e,
        );
        if *key != "FontName" {
            let hl = ui::label(app, f, metrics_sheet, hint, 228, y + 4, LEFT - 260);
            gray(app, hl);
        }
        app.control_mut(e).unwrap().ctl_mut().set_hint(
            ccl::styles::DESIGN_KEYS
                .iter()
                .find(|(k, _)| k == key)
                .map_or("", |(_, d)| d),
        );
        design_edits.push(e);
        y += 34;
    }
    y += 10;
    let h = ui::label(
        app,
        f,
        metrics_sheet,
        "System metrics (logical pixels; empty: the platform's)",
        12,
        y,
        LEFT - 40,
    );
    gray(app, h);
    y += 26;
    let mut metric_edits = Vec::new();
    for (_, label) in METRICS {
        let e = edit(app, f, metrics_sheet, 150, y, 70);
        label_for(
            app,
            f,
            metrics_sheet,
            &format!("{label}:"),
            12,
            y + 4,
            136,
            e,
        );
        metric_edits.push(e);
        y += 34;
    }

    // Style and contrast.
    let name = edit(app, f, style_sheet, 110, 14, LEFT - 140);
    label_for(app, f, style_sheet, "&Name:", 12, 18, 96, name);
    let description = edit(app, f, style_sheet, 110, 48, LEFT - 140);
    label_for(
        app,
        f,
        style_sheet,
        "&Description:",
        12,
        52,
        96,
        description,
    );
    let dark = app.create_control::<CheckBox>(Some(f), style_sheet).id();
    {
        let c = app.get_mut::<CheckBox>(dark).unwrap();
        c.ctl.set_bounds(110, 82, 260, 22);
        c.ctl
            .set_caption("Dark style (dark title bars and controls)");
    }
    let dh = ui::label(
        app,
        f,
        style_sheet,
        "Derive a palette from one accent color",
        12,
        120,
        LEFT - 40,
    );
    if let Some(l) = app.get_mut::<Label>(dh) {
        l.ctl.font_mut().style.include(FontStyle::Bold);
    }
    let accent_swatch = app.create_control::<Swatch>(Some(f), style_sheet).id();
    app.get_mut::<Swatch>(accent_swatch)
        .unwrap()
        .ctl
        .set_bounds(12, 146, 28, 28);
    let accent_hex = edit(app, f, style_sheet, 110, 147, 90);
    label_for(app, f, style_sheet, "A&ccent:", 48, 151, 60, accent_hex);
    let derive_kind = app.create_control::<ComboBox>(Some(f), style_sheet).id();
    {
        let cb = app.get_mut::<ComboBox>(derive_kind).unwrap();
        cb.ctl.set_bounds(208, 147, 76, 26);
        cb.set_style(ComboBoxStyle::DropDownList);
        cb.items_mut()
            .set_from_vec(vec!["Light".into(), "Dark".into()]);
        cb.set_item_index(0);
    }
    let derive = small_button(
        app,
        f,
        style_sheet,
        "Derive",
        292,
        146,
        92,
        "Make every color from the accent color, with readable contrast (undo goes back)",
    );
    let counterpart = small_button(
        app,
        f,
        style_sheet,
        "Make Dark Variant",
        110,
        182,
        160,
        "Turn this style into its dark (or light) counterpart, derived from its accent",
    );
    let ch = ui::label(
        app,
        f,
        style_sheet,
        "Contrast (WCAG 2: 4.5:1 for text, 3:1 for large text and parts)",
        12,
        226,
        LEFT - 40,
    );
    gray(app, ch);
    let contrast = app
        .create_control::<ContrastList>(Some(f), style_sheet)
        .id();
    app.get_mut::<ContrastList>(contrast)
        .unwrap()
        .ctl
        .set_bounds(12, 250, LEFT - 46, 13 * CONTRAST_ROW);

    // The preview.
    let right = ui::panel(app, f, f, Align::Client, 0);
    let head = ui::panel(app, f, right, Align::Top, 46);
    let ph = ui::label(app, f, head, "Preview", 16, 14, 70);
    if let Some(l) = app.get_mut::<Label>(ph) {
        l.ctl.font_mut().style.include(FontStyle::Bold);
    }
    let variant = segmented(app, f, head, &["Light", "Dark"], 90, 70);
    let zoom = segmented(app, f, head, &["100%", "150%", "200%"], 250, 64);
    let preview_note = ui::label(app, f, head, "", 452, 14, 340);
    gray(app, preview_note);
    let sbox = app.create_control::<ScrollBox>(Some(f), right).id();
    app.control_mut(sbox)
        .unwrap()
        .ctl_mut()
        .set_align(Align::Client);
    app.control_mut(sbox)
        .unwrap()
        .ctl_mut()
        .set_color(Color::System(SystemColor::AppWorkSpace));
    let preview = app.create_control::<StylePreview>(Some(f), sbox).id();
    {
        let p = app.get_mut::<StylePreview>(preview).unwrap();
        let (w, h) = p.size_at_zoom();
        p.ctl.set_bounds(0, 0, w, h);
    }

    let d = Designer {
        form: f,
        doc: Rc::new(RefCell::new(doc)),
        start,
        undo,
        redo,
        save,
        use_in_project,
        pages,
        list,
        swatch,
        entry_name,
        entry_key,
        hex,
        pick,
        reset,
        entry_contrast,
        design_edits,
        metric_edits,
        name,
        description,
        dark,
        accent_swatch,
        accent_hex,
        derive_kind,
        derive,
        counterpart,
        contrast,
        variant,
        zoom,
        preview_note,
        preview,
        status,
        has_project,
        filling: Rc::new(std::cell::Cell::new(false)),
    };
    if !has_project && let Some(b) = app.get_mut::<Button>(use_in_project) {
        b.ctl.set_enabled(false);
        b.ctl.set_hint("Open a Rust project to use the style in it");
    }
    wire(app, &d, open, save_as, import, export);
    {
        let st = d.doc.borrow().style.clone();
        let kind = i32::from(st.dark);
        if let Some(b) = app.get_mut::<ButtonGroup>(d.variant) {
            b.set_item_index(kind);
        }
        if let Some(p) = app.get_mut::<StylePreview>(d.preview) {
            p.set_variant(if st.dark {
                Variant::Dark
            } else {
                Variant::Light
            });
        }
    }
    refresh(app, &d);
    d
}

/// Runs `f` once the sender (taken out while its event runs) is back.
fn later(app: &mut App, sender: ComponentId, f: impl FnOnce(&mut App) + 'static) {
    app.defer_until_back(sender, f);
}

fn on_click(app: &mut App, id: ComponentId, d: &Designer, f: fn(&mut App, &Designer)) {
    let d = d.clone();
    if let Some(c) = app.control_mut(id) {
        c.ctl_mut().on_click.set(move |app, sender, _| {
            let d = d.clone();
            later(app, sender.base().id(), move |app| f(app, &d));
        });
    }
}

fn on_edit_change(
    app: &mut App,
    id: ComponentId,
    d: &Designer,
    f: fn(&mut App, &Designer, String),
) {
    let d = d.clone();
    if let Some(e) = app.get_mut::<Edit>(id) {
        e.on_change.set(move |app, sender, _| {
            if d.filling.get() {
                return;
            }
            let text = sender
                .downcast_ref::<Edit>()
                .map(|e| e.text().to_string())
                .unwrap_or_default();
            let d = d.clone();
            later(app, sender.base().id(), move |app| f(app, &d, text));
        });
    }
}

fn wire(
    app: &mut App,
    d: &Designer,
    open: ComponentId,
    save_as: ComponentId,
    import: ComponentId,
    export: ComponentId,
) {
    // The list.
    {
        let dd = d.clone();
        let l = app.get_mut::<ColorList>(d.list).unwrap();
        l.on_select.set(move |app, sender, _| {
            let d = dd.clone();
            later(app, sender.base().id(), move |app| {
                d.doc.borrow_mut().seal();
                refresh(app, &d);
            });
        });
        let dd = d.clone();
        l.on_activate.set(move |app, sender, _| {
            let d = dd.clone();
            later(app, sender.base().id(), move |app| {
                app.set_focus(d.hex);
                if let Some(e) = app.get_mut::<Edit>(d.hex) {
                    e.select_all();
                }
            });
        });
        let dd = d.clone();
        l.on_reset.set(move |app, sender, _| {
            let d = dd.clone();
            later(app, sender.base().id(), move |app| reset_selected(app, &d));
        });
    }
    on_edit_change(app, d.hex, d, |app, d, text| {
        if let Some(c) = ccl::styles::parse_color(&text).filter(|_| text.trim().len() >= 4)
            && let Some(slot) = selected_slot(app, d)
        {
            set_color(app, d, slot, Some(c));
        }
    });
    if let Some(e) = app.get_mut::<Edit>(d.hex) {
        let dd = d.clone();
        e.ctl.on_key_down.set(move |app, _sender, args| {
            if args.key == Some(VirtualKey::RETURN) {
                args.key = None;
                dd.doc.borrow_mut().seal();
                app.set_focus(dd.list);
            }
        });
        let dd = d.clone();
        e.ctl
            .on_exit
            .set(move |_app, _sender, _| dd.doc.borrow_mut().seal());
    }
    on_click(app, d.pick, d, |app, d| {
        let Some(slot) = selected_slot(app, d) else {
            return;
        };
        let cur = slot.resolve(&d.doc.borrow().style);
        if let Some(c) = pick_color(app, cur) {
            set_color(app, d, slot, Some(c));
            d.doc.borrow_mut().seal();
        }
    });
    on_click(app, d.reset, d, reset_selected);
    on_click(app, d.undo, d, |app, d| {
        undo(app, d);
    });
    on_click(app, d.redo, d, |app, d| {
        redo(app, d);
    });
    on_click(app, d.save, d, |app, d| {
        save(app, d, false);
    });
    {
        let dd = d.clone();
        app.control_mut(save_as)
            .unwrap()
            .ctl_mut()
            .on_click
            .set(move |app, s, _| {
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    save(app, &d, true);
                });
            });
        let dd = d.clone();
        app.control_mut(open)
            .unwrap()
            .ctl_mut()
            .on_click
            .set(move |app, s, _| {
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    if let Some(p) = file_dialog(app, false, "Open Style", "") {
                        open_file(app, &d, &p, true);
                    }
                });
            });
        let dd = d.clone();
        app.control_mut(import)
            .unwrap()
            .ctl_mut()
            .on_click
            .set(move |app, s, _| {
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    if let Some(p) = file_dialog(app, false, "Import Style Colors", "") {
                        open_file(app, &d, &p, false);
                    }
                });
            });
        let dd = d.clone();
        app.control_mut(export)
            .unwrap()
            .ctl_mut()
            .on_click
            .set(move |app, s, _| {
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    let name = format!("{}.ccls", super::slug(&d.doc.borrow().style.name));
                    if let Some(p) = file_dialog(app, true, "Export Style", &name) {
                        let r = d.doc.borrow().export(&p);
                        set_status(
                            app,
                            &d,
                            &match r {
                                Ok(()) => format!("Exported to {}.", p.display()),
                                Err(e) => e,
                            },
                        );
                    }
                });
            });
    }
    on_click(app, d.use_in_project, d, |app, d| {
        if let Some(f) = app.get_mut::<Form>(d.form) {
            f.form.set_modal_result(ModalResult::Yes);
        }
    });
    // Start from.
    {
        let dd = d.clone();
        app.get_mut::<ComboBox>(d.start)
            .unwrap()
            .on_change
            .set(move |app, s, _| {
                let i = s.downcast_ref::<ComboBox>().map_or(0, |c| c.item_index());
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    if let Some((caption, Some(st))) =
                        start_list().into_iter().nth(i.max(0) as usize)
                    {
                        let st = if caption.starts_with("New ") {
                            st
                        } else {
                            super::new_from(Some(&st))
                        };
                        start_from(app, &d, st);
                    }
                    if let Some(c) = app.get_mut::<ComboBox>(d.start) {
                        c.set_item_index(0);
                    }
                });
            });
    }
    // Metrics and design values.
    for (i, e) in d.design_edits.clone().into_iter().enumerate() {
        let dd = d.clone();
        if let Some(ed) = app.get_mut::<Edit>(e) {
            ed.on_change.set(move |app, s, _| {
                if dd.filling.get() {
                    return;
                }
                let text = s
                    .downcast_ref::<Edit>()
                    .map(|e| e.text().to_string())
                    .unwrap_or_default();
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    let key = DESIGN_ROWS[i].0;
                    let numeric = key != "FontName";
                    if numeric && !text.trim().is_empty() && text.trim().parse::<i32>().is_err() {
                        set_status(
                            app,
                            &d,
                            &format!("{}: a whole number, please.", DESIGN_ROWS[i].1),
                        );
                        return;
                    }
                    if d.doc.borrow_mut().set_design(key, Some(&text)) {
                        refresh(app, &d);
                    }
                });
            });
        }
    }
    for (i, e) in d.metric_edits.clone().into_iter().enumerate() {
        let dd = d.clone();
        if let Some(ed) = app.get_mut::<Edit>(e) {
            ed.on_change.set(move |app, s, _| {
                if dd.filling.get() {
                    return;
                }
                let text = s
                    .downcast_ref::<Edit>()
                    .map(|e| e.text().to_string())
                    .unwrap_or_default();
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    let v = text.trim();
                    let v = if v.is_empty() {
                        None
                    } else if let Ok(n) = v.parse::<i32>() {
                        Some(n)
                    } else {
                        return;
                    };
                    if d.doc.borrow_mut().set_metric(METRICS[i].0, v) {
                        refresh(app, &d);
                    }
                });
            });
        }
    }
    // Name, description, kind.
    on_edit_change(app, d.name, d, |app, d, text| {
        if !text.trim().is_empty()
            && d.doc
                .borrow_mut()
                .edit_merging("Name", Some("name"), |st| st.name = text.trim().to_string())
        {
            refresh(app, d);
        }
    });
    on_edit_change(app, d.description, d, |app, d, text| {
        if d.doc
            .borrow_mut()
            .edit_merging("Description", Some("description"), |st| {
                st.description = text
            })
        {
            refresh(app, d);
        }
    });
    {
        let dd = d.clone();
        app.get_mut::<CheckBox>(d.dark)
            .unwrap()
            .on_change
            .set(move |app, s, _| {
                if dd.filling.get() {
                    return;
                }
                let on = s.downcast_ref::<CheckBox>().is_some_and(|c| c.checked());
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    if d.doc.borrow_mut().edit("Dark", |st| st.dark = on) {
                        refresh(app, &d);
                    }
                });
            });
    }
    on_edit_change(app, d.accent_hex, d, |app, d, text| {
        if let Some(c) = ccl::styles::parse_color(&text)
            && let Some(s) = app.get_mut::<Swatch>(d.accent_swatch)
        {
            s.color = c;
            s.ctl.invalidate();
        }
    });
    on_click(app, d.derive, d, |app, d| {
        let accent = app
            .get::<Edit>(d.accent_hex)
            .and_then(|e| ccl::styles::parse_color(e.text()));
        let dark = app
            .get::<ComboBox>(d.derive_kind)
            .is_some_and(|c| c.item_index() == 1);
        match accent {
            Some(a) => derive(app, d, a, dark),
            None => set_status(app, d, "The accent color: #RRGGBB, please."),
        }
    });
    on_click(app, d.counterpart, d, |app, d| {
        let cp = design::counterpart(&d.doc.borrow().style);
        let what = if cp.dark {
            "Make Dark Variant"
        } else {
            "Make Light Variant"
        };
        d.doc.borrow_mut().replace(what, cp, true);
        refresh(app, d);
    });
    // The preview's switches.
    {
        let dd = d.clone();
        app.get_mut::<ButtonGroup>(d.variant)
            .unwrap()
            .on_button_clicked
            .set(move |app, s, _| {
                let i = s
                    .downcast_ref::<ButtonGroup>()
                    .map_or(0, |g| g.item_index());
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    set_variant(
                        app,
                        &d,
                        if i == 1 {
                            Variant::Dark
                        } else {
                            Variant::Light
                        },
                    )
                });
            });
        let dd = d.clone();
        app.get_mut::<ButtonGroup>(d.zoom)
            .unwrap()
            .on_button_clicked
            .set(move |app, s, _| {
                let i = s
                    .downcast_ref::<ButtonGroup>()
                    .map_or(0, |g| g.item_index());
                let d = dd.clone();
                later(app, s.base().id(), move |app| {
                    set_zoom(app, &d, [1.0, 1.5, 2.0][i.clamp(0, 2) as usize])
                });
            });
    }
    // Shortcuts.
    {
        let dd = d.clone();
        app.get_mut::<Form>(d.form)
            .unwrap()
            .on_short_cut
            .set(move |app, _s, args| {
                if !args.shift.contains(ShiftKey::Ctrl) || args.shift.contains(ShiftKey::Alt) {
                    return;
                }
                let d = dd.clone();
                let f = d.form;
                let shift = args.shift.contains(ShiftKey::Shift);
                let action: Option<fn(&mut App, &Designer)> = match args.key {
                    k if k == VirtualKey(b'Z' as u16) && shift => Some(|app, d| {
                        redo(app, d);
                    }),
                    k if k == VirtualKey(b'Z' as u16) => Some(|app, d| {
                        undo(app, d);
                    }),
                    k if k == VirtualKey(b'Y' as u16) => Some(|app, d| {
                        redo(app, d);
                    }),
                    k if k == VirtualKey(b'S' as u16) => Some(|app, d| {
                        save(app, d, false);
                    }),
                    _ => None,
                };
                if let Some(a) = action {
                    args.handled = true;
                    later(app, f, move |app| a(app, &d));
                }
            });
    }
}

/// The color selected in the list.
pub fn selected_slot(app: &App, d: &Designer) -> Option<StyleSlot> {
    app.get::<ColorList>(d.list).and_then(|l| l.selected_slot())
}

/// Selects a color in the list.
pub fn select_slot(app: &mut App, d: &Designer, slot: StyleSlot) -> bool {
    let ok = app
        .get_mut::<ColorList>(d.list)
        .is_some_and(|l| l.select_slot(slot));
    d.doc.borrow_mut().seal();
    refresh(app, d);
    ok
}

/// Sets a color (an undo step; typing merges) and refreshes.
pub fn set_color(app: &mut App, d: &Designer, slot: StyleSlot, c: Option<Color>) {
    if d.doc.borrow_mut().set_color(slot, c) {
        refresh_keeping(app, d, Some(d.hex));
    }
}

/// Types `text` into the hex box (as the user would).
pub fn type_hex(app: &mut App, d: &Designer, text: &str) {
    if let Some(e) = app.get_mut::<Edit>(d.hex) {
        e.set_text(text);
    }
    app.sync();
    if let Some(c) = ccl::styles::parse_color(text)
        && let Some(slot) = selected_slot(app, d)
    {
        // The change event runs deferred in a live window; make it sure.
        set_color(app, d, slot, Some(c));
    }
}

fn reset_selected(app: &mut App, d: &Designer) {
    if let Some(slot) = selected_slot(app, d) {
        d.doc.borrow_mut().seal();
        set_color(app, d, slot, None);
        d.doc.borrow_mut().seal();
        refresh(app, d);
    }
}

/// Undo; what was undone.
pub fn undo(app: &mut App, d: &Designer) -> Option<String> {
    let w = d.doc.borrow_mut().undo();
    refresh(app, d);
    set_status(
        app,
        d,
        &w.as_ref()
            .map_or_else(|| "Nothing to undo.".into(), |w| format!("Undid {w}.")),
    );
    w
}

/// Redo; what was done again.
pub fn redo(app: &mut App, d: &Designer) -> Option<String> {
    let w = d.doc.borrow_mut().redo();
    refresh(app, d);
    set_status(
        app,
        d,
        &w.as_ref()
            .map_or_else(|| "Nothing to redo.".into(), |w| format!("Redid {w}.")),
    );
    w
}

/// Derive from Accent: every color from `accent` (name, metrics and
/// design values kept).
pub fn derive(app: &mut App, d: &Designer, accent: Color, dark: bool) {
    let name = d.doc.borrow().style.name.clone();
    let st = design::derive_from_accent(&name, accent, dark);
    d.doc.borrow_mut().replace("Derive from Accent", st, false);
    if dark
        != (app
            .get::<StylePreview>(d.preview)
            .is_some_and(|p| p.variant() == Variant::Dark))
    {
        set_variant(app, d, if dark { Variant::Dark } else { Variant::Light });
    }
    refresh(app, d);
    set_status(
        app,
        d,
        &format!(
            "Derived a {} palette from {}.",
            if dark { "dark" } else { "light" },
            ccl::styles::hex(accent)
        ),
    );
}

/// Starts over from `st` (an undo step).
pub fn start_from(app: &mut App, d: &Designer, st: Style) {
    let dark = st.dark;
    d.doc.borrow_mut().replace("Start From", st, true);
    set_variant(app, d, if dark { Variant::Dark } else { Variant::Light });
    refresh(app, d);
}

/// Shows the light or dark preview.
pub fn set_variant(app: &mut App, d: &Designer, v: Variant) {
    if let Some(p) = app.get_mut::<StylePreview>(d.preview) {
        p.set_variant(v);
    }
    if let Some(b) = app.get_mut::<ButtonGroup>(d.variant) {
        b.set_item_index(i32::from(v == Variant::Dark));
    }
    refresh(app, d);
}

/// Previews at `z` (1.0, 1.5, 2.0).
pub fn set_zoom(app: &mut App, d: &Designer, z: f64) {
    if let Some(p) = app.get_mut::<StylePreview>(d.preview) {
        p.set_zoom(z);
    }
    if let Some(b) = app.get_mut::<ButtonGroup>(d.zoom) {
        b.set_item_index(if z >= 1.9 {
            2
        } else if z >= 1.4 {
            1
        } else {
            0
        });
    }
    if let Some(p) = app.control(d.preview).and_then(|c| c.ctl().parent()) {
        app.invalidate(p);
    }
}

fn open_file(app: &mut App, d: &Designer, p: &std::path::Path, whole: bool) {
    match Style::load(p) {
        Ok(st) => {
            let dark = st.dark;
            if whole {
                // DESIGN-08: Open starts a new document; the changes of the
                // current one are asked about first.
                let (modified, name) = {
                    let doc = d.doc.borrow();
                    (doc.is_modified(), doc.style.name.clone())
                };
                if modified {
                    let r = app.message_dlg(
                        "Style Designer",
                        &format!("Save the changes to {name}?"),
                        MsgDlgType::Confirmation,
                        MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
                    );
                    match r {
                        ModalResult::Yes => {
                            if !save(app, d, false) {
                                return;
                            }
                        }
                        ModalResult::No => {}
                        _ => return,
                    }
                }
            }
            {
                let mut doc = d.doc.borrow_mut();
                if whole {
                    let mut fresh = StyleDoc::new(st);
                    fresh.path = Some(p.to_path_buf());
                    *doc = fresh;
                } else {
                    doc.replace("Import", st, false);
                }
            }
            set_variant(app, d, if dark { Variant::Dark } else { Variant::Light });
            set_status(
                app,
                d,
                &format!(
                    "{} {}.",
                    if whole {
                        "Opened"
                    } else {
                        "Imported the colors of"
                    },
                    p.display()
                ),
            );
        }
        Err(e) => set_status(app, d, &e),
    }
}

/// Save (`as_new`: Save As); whether it saved.
pub fn save(app: &mut App, d: &Designer, as_new: bool) -> bool {
    let path = if as_new {
        None
    } else {
        d.doc.borrow().path.clone()
    };
    let path = match path {
        Some(p) => p,
        None => {
            let name = format!("{}.ccls", super::slug(&d.doc.borrow().style.name));
            match file_dialog(app, true, "Save Style", &name) {
                Some(p) => p,
                None => return false,
            }
        }
    };
    let r = d.doc.borrow_mut().save(&path);
    refresh(app, d);
    match r {
        Ok(()) => {
            set_status(app, d, &format!("Saved {}.", path.display()));
            true
        }
        Err(e) => {
            set_status(app, d, &e);
            false
        }
    }
}

fn file_dialog(app: &mut App, save: bool, title: &str, name: &str) -> Option<PathBuf> {
    let filter = if save {
        "CCL style (*.ccls)|*.ccls|JSON style (*.json)|*.json|Rust code (*.rs)|*.rs"
    } else {
        "CCL styles (*.ccls;*.json)|*.ccls;*.json|All files (*.*)|*.*"
    };
    let setup = |d: &mut ccl::dialogs::FileDialogBase| {
        d.title = title.into();
        d.filter = filter.into();
        d.file_name = name.into();
        d.default_ext = "ccls".into();
    };
    let r = if save {
        let dlg = app.create::<ccl::dialogs::SaveDialog>(None);
        setup(&mut app[dlg].dlg);
        let r = app
            .with_taken_as::<ccl::dialogs::SaveDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        r
    } else {
        let dlg = app.create::<ccl::dialogs::OpenDialog>(None);
        setup(&mut app[dlg].dlg);
        let r = app
            .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        r
    };
    r.filter(|f| !f.is_empty()).map(PathBuf::from)
}

fn pick_color(app: &mut App, cur: Color) -> Option<Color> {
    let dlg = app.create::<ccl::dialogs::ColorDialog>(None);
    app[dlg].color = cur;
    let r = app
        .with_taken_as::<ccl::dialogs::ColorDialog, _>(dlg, |app, d| {
            d.execute(app).then_some(d.color)
        })
        .flatten();
    app.destroy(dlg);
    r
}

fn set_status(app: &mut App, d: &Designer, text: &str) {
    if let Some(l) = app.get_mut::<Label>(d.status) {
        l.set_caption(text);
    }
}

fn set_edit(app: &mut App, id: ComponentId, text: &str, keep: Option<ComponentId>) {
    if Some(id) == keep {
        return;
    }
    if let Some(e) = app.get_mut::<Edit>(id)
        && e.text() != text
    {
        e.set_text(text);
    }
}

/// Shows the document in every control.
pub fn refresh(app: &mut App, d: &Designer) {
    refresh_keeping(app, d, None);
}

/// [`refresh`], leaving edit `keep` (being typed in) alone.
fn refresh_keeping(app: &mut App, d: &Designer, keep: Option<ComponentId>) {
    d.filling.set(true);
    let (st, path, modified, can_undo, can_redo, undo_name, redo_name) = {
        let doc = d.doc.borrow();
        (
            doc.style.clone(),
            doc.path.clone(),
            doc.is_modified(),
            doc.can_undo(),
            doc.can_redo(),
            doc.undo_name().map(str::to_string),
            doc.redo_name().map(str::to_string),
        )
    };
    if let Some(l) = app.get_mut::<ColorList>(d.list) {
        l.set_style(&st);
    }
    // The selected color.
    if let Some(slot) = selected_slot(app, d) {
        let own = slot.get(&st);
        let col = slot.resolve(&st);
        if let Some(s) = app.get_mut::<Swatch>(d.swatch) {
            s.color = col;
            s.own = own.is_some();
            s.ctl.invalidate();
        }
        if let Some(l) = app.get_mut::<Label>(d.entry_name) {
            l.set_caption(super::entry_label(slot));
        }
        let key = match own {
            Some(_) => slot.key().to_string(),
            None => format!(
                "{}  (not set: {} stands in)",
                slot.key(),
                ccl::styles::hex(col)
            ),
        };
        if let Some(l) = app.get_mut::<Label>(d.entry_key) {
            l.set_caption(key);
        }
        set_edit(
            app,
            d.hex,
            &own.map(ccl::styles::hex).unwrap_or_default(),
            keep,
        );
        let lines: Vec<String> = check_contrast(&st)
            .iter()
            .filter(|c| c.pair.fore == slot || c.pair.back == slot)
            .map(|c| {
                format!(
                    "{} {}: {} ({})",
                    if c.passes() { "\u{2713}" } else { "\u{26A0}" },
                    c.pair.label,
                    c.ratio_text(),
                    if c.passes() { c.grade() } else { "too low" }
                )
            })
            .collect();
        let text = if lines.is_empty() {
            "No contrast pair uses this color.".to_string()
        } else {
            lines.join("\n")
        };
        if let Some(l) = app.get_mut::<Label>(d.entry_contrast) {
            l.set_caption(text);
        }
    }
    // Metrics.
    for (i, (key, _, _)) in DESIGN_ROWS.iter().enumerate() {
        set_edit(
            app,
            d.design_edits[i],
            st.design_value(key).unwrap_or(""),
            keep,
        );
    }
    for (i, (m, _)) in METRICS.iter().enumerate() {
        set_edit(
            app,
            d.metric_edits[i],
            &st.metric(*m).map(|v| v.to_string()).unwrap_or_default(),
            keep,
        );
    }
    // Style page.
    let focused = app.focused();
    let not_focused = |id: ComponentId| if focused == Some(id) { Some(id) } else { keep };
    set_edit(app, d.name, &st.name, not_focused(d.name));
    set_edit(
        app,
        d.description,
        &st.description,
        not_focused(d.description),
    );
    if let Some(c) = app.get_mut::<CheckBox>(d.dark)
        && c.checked() != st.dark
    {
        c.set_checked(st.dark);
    }
    let accent = design::accent_of(&st);
    if focused != Some(d.accent_hex) {
        set_edit(app, d.accent_hex, &ccl::styles::hex(accent), None);
        if let Some(s) = app.get_mut::<Swatch>(d.accent_swatch) {
            s.color = accent;
            s.ctl.invalidate();
        }
        if let Some(c) = app.get_mut::<ComboBox>(d.derive_kind) {
            c.set_item_index(i32::from(st.dark));
        }
    }
    if let Some(b) = app.get_mut::<Button>(d.counterpart) {
        let cap = if st.dark {
            "Make Light Variant"
        } else {
            "Make Dark Variant"
        };
        if b.ctl.caption() != cap {
            b.ctl.set_caption(cap);
        }
    }
    let checks = check_contrast(&st);
    let failing = checks.iter().filter(|c| !c.passes()).count();
    if let Some(c) = app.get_mut::<ContrastList>(d.contrast) {
        c.checks = checks.clone();
        c.ctl.invalidate();
    }
    // The preview.
    let note = if let Some(p) = app.get_mut::<StylePreview>(d.preview) {
        p.set_style(&st);
        if p.shows_counterpart() {
            format!(
                "Derived {} counterpart: {}",
                if st.dark { "light" } else { "dark" },
                p.shown().name
            )
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    if let Some(l) = app.get_mut::<Label>(d.preview_note) {
        l.set_caption(note);
    }
    // Commands.
    for (id, on, hint) in [
        (
            d.undo,
            can_undo,
            undo_name.map(|w| format!("Undo {w} (Ctrl+Z)")),
        ),
        (
            d.redo,
            can_redo,
            redo_name.map(|w| format!("Redo {w} (Ctrl+Y)")),
        ),
    ] {
        if let Some(b) = app.get_mut::<ccl::comctrls::ToolButton>(id) {
            if b.ctl.enabled() != on {
                b.ctl.set_enabled(on);
            }
            b.ctl.set_hint(hint.unwrap_or_else(|| {
                if id == d.undo {
                    "Undo (Ctrl+Z): undo the last change".into()
                } else {
                    "Redo (Ctrl+Y): redo the change undone".into()
                }
            }));
        }
    }
    // Title and status.
    let file = path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| format!(" ({})", n.to_string_lossy()))
        .unwrap_or_default();
    let title = format!(
        "Style Designer - {}{file}{}",
        st.name,
        if modified { " *" } else { "" }
    );
    if let Some(f) = app.get_mut::<Form>(d.form)
        && f.form.caption() != title
    {
        f.form.set_caption(title);
    }
    let summary = if failing == 0 {
        format!("All {} contrast checks pass.", checks.len())
    } else {
        format!(
            "{failing} of {} contrast checks are too low (see Style and Contrast).",
            checks.len()
        )
    };
    set_status(app, d, &summary);
    d.filling.set(false);
}

/// The Style Designer, modal, on `doc`; what it was closed with.
pub fn style_designer_dialog(app: &mut App, doc: StyleDoc, has_project: bool) -> Outcome {
    let d = build(app, doc, has_project);
    app.sync();
    app.set_focus(d.list);
    let r = app.show_modal(d.form);
    let out = match r {
        ModalResult::Yes => Outcome::UseInProject(Box::new(d.doc.borrow().style.clone())),
        _ => Outcome::Closed,
    };
    app.destroy(d.form);
    out
}

/// Every color row of the designer's list in order (for tests).
pub fn entry_slots() -> Vec<StyleSlot> {
    all_entries().into_iter().map(|(_, e)| e.slot).collect()
}
