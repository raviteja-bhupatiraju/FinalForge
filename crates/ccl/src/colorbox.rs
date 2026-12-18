//! `ColorBox` and `ColorListBox`: colors to pick by name, each with its
//! swatch; `Style` says which (standard, extended, system, None, Default,
//! a custom one through the color dialog).

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::{Control, ControlBase, Dirty, PaintInfo};
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::messages::*;
use crate::types::*;

crate::ccl_enum! {
    /// `Style` (`TColorBoxStyles`).
    pub enum ColorBoxStyle {
        StandardColors => "cbStandardColors",
        ExtendedColors => "cbExtendedColors",
        SystemColors => "cbSystemColors",
        IncludeNone => "cbIncludeNone",
        IncludeDefault => "cbIncludeDefault",
        CustomColor => "cbCustomColor",
        PrettyNames => "cbPrettyNames",
        CustomColors => "cbCustomColors",
    }
}
pub type ColorBoxStyles = EnumSet<ColorBoxStyle>;

fn default_style() -> ColorBoxStyles {
    ColorBoxStyles::of(&[
        ColorBoxStyle::StandardColors,
        ColorBoxStyle::ExtendedColors,
        ColorBoxStyle::SystemColors,
    ])
}

const STANDARD: [&str; 16] = [
    "clBlack",
    "clMaroon",
    "clGreen",
    "clOlive",
    "clNavy",
    "clPurple",
    "clTeal",
    "clGray",
    "clSilver",
    "clRed",
    "clLime",
    "clYellow",
    "clBlue",
    "clFuchsia",
    "clAqua",
    "clWhite",
];
const EXTENDED: [&str; 4] = ["clMoneyGreen", "clSkyBlue", "clCream", "clMedGray"];
const SYSTEM: [&str; 14] = [
    "clBtnFace",
    "clBtnText",
    "clBtnShadow",
    "clBtnHighlight",
    "clWindow",
    "clWindowText",
    "clHighlight",
    "clHighlightText",
    "clGrayText",
    "clInfoBk",
    "clInfoText",
    "clForm",
    "clMenu",
    "clMenuText",
];
/// The custom entry's name.
const CUSTOM: &str = "Custom...";

/// `clMoneyGreen` as `Money Green` (`cbPrettyNames`).
fn pretty(name: &str) -> String {
    let n = name.strip_prefix("cl").unwrap_or(name);
    let mut out = String::new();
    for (i, c) in n.chars().enumerate() {
        if i > 0 && c.is_uppercase() {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// The entries `style` lists: name and color.
pub fn color_entries(style: ColorBoxStyles, custom: Option<Color>) -> Vec<(String, Color)> {
    let mut out: Vec<(String, Color)> = Vec::new();
    if style.contains(ColorBoxStyle::CustomColor) {
        out.push((CUSTOM.into(), custom.unwrap_or(Color::BLACK)));
    }
    if style.contains(ColorBoxStyle::IncludeNone) {
        out.push(("clNone".into(), Color::NONE));
    }
    if style.contains(ColorBoxStyle::IncludeDefault) {
        out.push(("clDefault".into(), Color::DEFAULT));
    }
    let mut add = |names: &[&str]| {
        out.extend(
            names
                .iter()
                .filter_map(|n| Color::from_rfm(n).map(|c| (n.to_string(), c))),
        )
    };
    if style.contains(ColorBoxStyle::StandardColors) {
        add(&STANDARD);
    }
    if style.contains(ColorBoxStyle::ExtendedColors) {
        add(&EXTENDED);
    }
    if style.contains(ColorBoxStyle::SystemColors) {
        add(&SYSTEM);
    }
    if style.contains(ColorBoxStyle::PrettyNames) {
        for (n, _) in &mut out {
            if n != CUSTOM {
                *n = pretty(n);
            }
        }
    }
    out
}

/// `OnGetColors` (`cbCustomColors`): the handler adds `(name, color)`
/// entries to `items`; they are listed after the built-in ones.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GetColorsArgs {
    pub items: Vec<(String, Color)>,
}

/// What a color box shows beside the built-in entries, shared by
/// [`ColorBox`] and [`ColorListBox`].
#[derive(Clone, Debug, PartialEq)]
struct ColorExtras {
    /// The entries `OnGetColors` gave.
    custom: Vec<(String, Color)>,
    /// `NoneColorColor`: the swatch of `clNone` (`clNone`: a crossed box).
    none_color: Color,
    /// `DefaultColorColor`: the swatch of `clDefault`.
    default_color: Color,
}

impl Default for ColorExtras {
    fn default() -> Self {
        ColorExtras {
            custom: Vec::new(),
            none_color: Color::NONE,
            default_color: Color::DEFAULT,
        }
    }
}

impl ColorExtras {
    fn entries(&self, style: ColorBoxStyles, custom: Option<Color>) -> Vec<(String, Color)> {
        let mut e = color_entries(style, custom);
        if style.contains(ColorBoxStyle::CustomColors) {
            e.extend(self.custom.iter().cloned());
        }
        e
    }
    /// The color a swatch shows for entry color `c`.
    fn shown(&self, c: Color) -> Color {
        if c == Color::NONE {
            self.none_color
        } else if c == Color::DEFAULT {
            self.default_color
        } else {
            c
        }
    }
}

fn swatch(c: &mut dyn Canvas, r: Rect, color: Color) {
    if let Some(cc) = c.character_cell() {
        // Two cells of the color.
        c.fill_rect(Rect::bounds(r.left, r.top, cc.cx * 2, cc.cy), color);
        return;
    }
    if color == Color::NONE {
        c.fill_rect(r, Color::WINDOW);
        c.line(
            Point::new(r.left, r.bottom - 1),
            Point::new(r.right - 1, r.top),
            Color::RED,
            PenStyle::Solid,
        );
    } else {
        c.fill_rect(r, color);
    }
    c.frame_rect(
        r,
        crate::visuals::border_color(crate::graphics::themed_color(
            Color::Rgb(100, 100, 100),
            Color::WINDOW,
            Color::WINDOW_TEXT,
            0.5,
        )),
    );
}

// ---------------------------------------------------------------------------
// ColorListBox
// ---------------------------------------------------------------------------

/// `ColorListBox`: the colors in a list.
#[derive(Debug)]
pub struct ColorListBox {
    pub(crate) ctl: ControlBase,
    style: ColorBoxStyles,
    selected: Color,
    custom: Option<Color>,
    extras: ColorExtras,
    top: usize,
    pub on_change: Event<()>,
    /// `OnGetColors` (`cbCustomColors`): fired when the list is filled.
    pub on_get_colors: Event<GetColorsArgs>,
    /// Set by a click or Enter (a `ColorBox`'s list closes).
    pub(crate) picked: bool,
}

impl Default for ColorListBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(150, 160);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ColorListBox {
            ctl,
            style: default_style(),
            selected: Color::BLACK,
            custom: None,
            extras: ColorExtras::default(),
            top: 0,
            on_change: Event::new(),
            on_get_colors: Event::new(),
            picked: false,
        }
    }
}

impl ColorListBox {
    pub fn style(&self) -> ColorBoxStyles {
        self.style
    }
    pub fn set_style(&mut self, s: ColorBoxStyles) {
        self.style = s;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    /// `Selected`: the color chosen.
    pub fn selected(&self) -> Color {
        self.selected
    }
    pub fn set_selected(&mut self, c: Color) {
        self.selected = c;
        if !self.entries().iter().any(|(_, x)| *x == c)
            && self.style.contains(ColorBoxStyle::CustomColor)
        {
            self.custom = Some(c);
        }
        self.ctl.invalidate();
    }
    pub fn entries(&self) -> Vec<(String, Color)> {
        self.extras.entries(self.style, self.custom)
    }
    /// `Count`: how many colors the list shows.
    pub fn count(&self) -> usize {
        self.entries().len()
    }
    /// `Colors[i]`.
    pub fn colors(&self, i: usize) -> Option<Color> {
        self.entries().get(i).map(|e| e.1)
    }
    /// `ColorNames[i]`.
    pub fn color_names(&self, i: usize) -> Option<String> {
        self.entries().get(i).map(|e| e.0.clone())
    }
    /// `NoneColorColor`.
    pub fn none_color_color(&self) -> Color {
        self.extras.none_color
    }
    pub fn set_none_color_color(&mut self, c: Color) {
        self.extras.none_color = c;
        self.ctl.invalidate();
    }
    /// `DefaultColorColor`.
    pub fn default_color_color(&self) -> Color {
        self.extras.default_color
    }
    pub fn set_default_color_color(&mut self, c: Color) {
        self.extras.default_color = c;
        self.ctl.invalidate();
    }
    /// Fills the custom entries again from `OnGetColors`
    /// (`cbCustomColors`).
    pub fn refresh_colors(&mut self, app: &mut App) {
        if self.style.contains(ColorBoxStyle::CustomColors) {
            let mut a = GetColorsArgs::default();
            crate::fire!(self.on_get_colors, app, self, &mut a);
            self.extras.custom = a.items;
            self.ctl.invalidate();
        }
    }
    fn index(&self) -> Option<usize> {
        let e = self.entries();
        // The named entry first (the custom one only for other colors).
        e.iter()
            .position(|(n, c)| *c == self.selected && n != CUSTOM)
            .or_else(|| e.iter().position(|(_, c)| *c == self.selected))
    }
    fn item_height(&self, m: &dyn TextMetrics) -> i32 {
        m.character_cell()
            .map_or_else(|| m.text_height(&self.ctl.font) + 4, |cc| cc.cy)
    }
    fn choose(&mut self, app: &mut App, i: usize) {
        let entries = self.entries();
        let Some((name, mut color)) = entries.get(i).cloned() else {
            return;
        };
        if name == CUSTOM {
            let dlg = app.create::<crate::dialogs::ColorDialog>(None);
            app[dlg].set_color(self.custom.unwrap_or(self.selected));
            let chosen = app
                .with_taken_as::<crate::dialogs::ColorDialog, _>(dlg, |app, d| {
                    d.execute(app).then(|| d.color())
                })
                .flatten();
            app.destroy(dlg);
            let Some(c) = chosen else { return };
            self.custom = Some(c);
            color = c;
        }
        let changed = color != self.selected;
        self.selected = color;
        let vis = ((self.ctl.height() / self.item_height(app.metrics()).max(1)) as usize).max(1);
        if i < self.top {
            self.top = i;
        } else if i >= self.top + vis {
            self.top = i + 1 - vis;
        }
        self.ctl.invalidate();
        if changed {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
}

crate::impl_component!(ColorListBox, class = "ColorListBox", control = ctl);
impl Component for ColorListBox {}

impl Control for ColorListBox {
    fn accepts_children(&self) -> bool {
        false
    }
    fn handle_created(&mut self, app: &mut App) {
        if self.extras.custom.is_empty() {
            self.refresh_colors(app);
        }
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
        )
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        let Some(key) = args.key else { return };
        let n = self.entries().len();
        let i = self.index().unwrap_or(0);
        let to = match key {
            VirtualKey::UP => i.saturating_sub(1),
            VirtualKey::DOWN => (i + 1).min(n.saturating_sub(1)),
            VirtualKey::HOME => 0,
            VirtualKey::END => n.saturating_sub(1),
            VirtualKey::PRIOR => i.saturating_sub(8),
            VirtualKey::NEXT => (i + 8).min(n.saturating_sub(1)),
            VirtualKey::RETURN => {
                self.picked = true;
                args.key = None;
                crate::fire!(self.ctl.on_click, app, self, &mut ());
                return;
            }
            _ => return,
        };
        self.choose(app, to);
        args.key = None;
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button != MouseButton::Left {
            return;
        }
        app.set_focus(self.ctl.base.id());
        let i = self.top + (args.y / self.item_height(app.metrics()).max(1)) as usize;
        if i < self.entries().len() {
            self.choose(app, i);
            self.picked = true;
        }
    }
    fn mouse_wheel(&mut self, app: &mut App, args: &mut MouseWheelArgs) {
        crate::fire!(self.ctl.on_mouse_wheel, app, self, args);
        if !args.handled {
            let n = self.entries().len();
            self.top = if args.delta > 0 {
                self.top.saturating_sub(3)
            } else {
                (self.top + 3).min(n.saturating_sub(1))
            };
            self.ctl.invalidate();
            args.handled = true;
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        c.fill_rect(Rect::bounds(0, 0, w, h), info.color);
        let ih = self.item_height(c);
        let cell = c.character_cell().is_some();
        let sel = self.index();
        // High contrast shows the selection in the highlight colors, focused or not.
        let strong = info.focused || cell || crate::visuals::hc();
        for (i, (name, color)) in self.entries().iter().enumerate().skip(self.top) {
            let y = (i - self.top) as i32 * ih;
            if y >= h {
                break;
            }
            let r = Rect::bounds(0, y, w, ih);
            let selected = Some(i) == sel;
            if selected {
                c.fill_rect(
                    r,
                    if strong {
                        Color::HIGHLIGHT
                    } else {
                        crate::comctrls::down_fill()
                    },
                );
            }
            let cc = c.character_cell().unwrap_or_default();
            let sw = if cell {
                Rect::bounds(0, y, cc.cx * 2, cc.cy)
            } else {
                Rect::bounds(3, y + 2, 22, ih - 4)
            };
            swatch(
                c,
                sw,
                if name == CUSTOM {
                    self.custom.unwrap_or(Color::WINDOW)
                } else {
                    self.extras.shown(*color)
                },
            );
            let fg = if !info.enabled {
                Color::GRAY_TEXT
            } else if selected && strong {
                Color::HIGHLIGHT_TEXT
            } else {
                Color::WINDOW_TEXT
            };
            c.text_rect(
                Rect::new(sw.right + 4, y, w, y + ih),
                name,
                &info.font,
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        }
        if !cell {
            crate::visuals::ml::frame_or(
                c,
                Rect::bounds(0, 0, w, h),
                crate::graphics::themed_color(
                    Color::Rgb(122, 122, 122),
                    Color::WINDOW,
                    Color::WINDOW_TEXT,
                    0.45,
                ),
            );
        }
    }
}

crate::published! {
    impl ColorListBox {
        @base ctl;
        Style: Set { get(s) s.style; set(s, v) s.set_style(v); }
        Selected: Color { get(s) s.selected; set(s, v) s.set_selected(v); }
        NoneColorColor: Color { get(s) s.extras.none_color; set(s, v) s.set_none_color_color(v); }
        DefaultColorColor: Color { get(s) s.extras.default_color; set(s, v) s.set_default_color_color(v); }
        OnChange: Event (on_change);
        OnGetColors: Event (on_get_colors);
    }
}

// ---------------------------------------------------------------------------
// ColorBox
// ---------------------------------------------------------------------------

/// `ColorBox`: the chosen color, with the list to drop down.
#[derive(Debug)]
pub struct ColorBox {
    pub(crate) ctl: ControlBase,
    style: ColorBoxStyles,
    selected: Color,
    extras: ColorExtras,
    dropped: Option<ComponentId>,
    pub on_change: Event<()>,
    /// `OnGetColors` (`cbCustomColors`): fired when the list is filled.
    pub on_get_colors: Event<GetColorsArgs>,
}

impl Default for ColorBox {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(145, 23);
        ctl.tab_stop = true;
        ctl.color = Color::WINDOW;
        ColorBox {
            ctl,
            style: default_style(),
            selected: Color::BLACK,
            extras: ColorExtras::default(),
            dropped: None,
            on_change: Event::new(),
            on_get_colors: Event::new(),
        }
    }
}

impl ColorBox {
    pub fn style(&self) -> ColorBoxStyles {
        self.style
    }
    pub fn set_style(&mut self, s: ColorBoxStyles) {
        self.style = s;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    pub fn selected(&self) -> Color {
        self.selected
    }
    pub fn set_selected(&mut self, c: Color) {
        self.selected = c;
        self.ctl.invalidate();
    }
    /// The entries the list shows: name and color.
    pub fn entries(&self) -> Vec<(String, Color)> {
        self.extras.entries(self.style, None)
    }
    /// `Count`.
    pub fn count(&self) -> usize {
        self.entries().len()
    }
    /// `Colors[i]`.
    pub fn colors(&self, i: usize) -> Option<Color> {
        self.entries().get(i).map(|e| e.1)
    }
    /// `ColorNames[i]`.
    pub fn color_names(&self, i: usize) -> Option<String> {
        self.entries().get(i).map(|e| e.0.clone())
    }
    /// `NoneColorColor`.
    pub fn none_color_color(&self) -> Color {
        self.extras.none_color
    }
    pub fn set_none_color_color(&mut self, c: Color) {
        self.extras.none_color = c;
        self.ctl.invalidate();
    }
    /// `DefaultColorColor`.
    pub fn default_color_color(&self) -> Color {
        self.extras.default_color
    }
    pub fn set_default_color_color(&mut self, c: Color) {
        self.extras.default_color = c;
        self.ctl.invalidate();
    }
    /// Fills the custom entries again from `OnGetColors`
    /// (`cbCustomColors`).
    pub fn refresh_colors(&mut self, app: &mut App) {
        if self.style.contains(ColorBoxStyle::CustomColors) {
            let mut a = GetColorsArgs::default();
            crate::fire!(self.on_get_colors, app, self, &mut a);
            self.extras.custom = a.items;
            self.ctl.invalidate();
        }
    }
    /// The name shown for the chosen color.
    pub fn selected_name(&self) -> String {
        let entries = self.extras.entries(self.style, Some(self.selected));
        entries
            .iter()
            .find(|(n, c)| *c == self.selected && n != CUSTOM)
            .map_or_else(|| self.selected.to_rfm(), |(n, _)| n.clone())
    }
    fn step(&mut self, app: &mut App, d: i32) {
        let entries: Vec<(String, Color)> = self
            .entries()
            .into_iter()
            .filter(|(n, _)| n != CUSTOM)
            .collect();
        if entries.is_empty() {
            return;
        }
        let i = entries
            .iter()
            .position(|(_, c)| *c == self.selected)
            .map_or(0, |i| i as i32);
        if let Some((_, c)) = entries.get((i + d).clamp(0, entries.len() as i32 - 1) as usize)
            && *c != self.selected
        {
            self.selected = *c;
            self.ctl.invalidate();
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
    /// Opens (or closes) the list under the box.
    pub fn drop_down(&mut self, app: &mut App) {
        if let Some(l) = self.dropped.take() {
            app.destroy(l);
            return;
        }
        self.refresh_colors(app);
        let me = self.ctl.base.id();
        let Some(form) = self.ctl.parent().and_then(|p| app.parent_form(p)) else {
            return;
        };
        let b = self.ctl.bounds();
        let mut p = Point::new(b.left, b.bottom);
        let mut parent = self.ctl.parent();
        while let Some(pid) = parent.filter(|p| *p != form) {
            let Some(pc) = app.control(pid) else { break };
            let o = pc.client_origin();
            let pb = pc.ctl().bounds();
            p = Point::new(p.x + pb.left + o.x, p.y + pb.top + o.y);
            parent = pc.ctl().parent();
        }
        let list = app.create::<ColorListBox>(Some(form));
        {
            let l = &mut app[list];
            l.ctl.set_bounds(p.x, p.y + 1, b.width().max(150), 200);
            l.style = self.style;
            l.extras = self.extras.clone();
            l.set_selected(self.selected);
        }
        app.set_parent(list.id(), Some(form));
        let close = move |app: &mut App, id: ComponentId, take: bool| {
            app.defer_until_back(id, move |app| {
                let chosen = app.get::<ColorListBox>(id).map(|l| l.selected());
                app.destroy(id);
                let Some(cb) = app.get_mut::<ColorBox>(me) else {
                    return;
                };
                cb.dropped = None;
                cb.ctl.invalidate();
                if take && let Some(c) = chosen.filter(|c| *c != cb.selected) {
                    cb.selected = c;
                    app.with_taken_as::<ColorBox, _>(me, |app, cb| {
                        crate::fire!(cb.on_change, app, cb, &mut ())
                    });
                }
                app.set_focus(me);
            });
        };
        app[list].ctl.on_mouse_up.set(move |app, sender, _| {
            if sender
                .as_any()
                .downcast_ref::<ColorListBox>()
                .is_some_and(|l| l.picked)
            {
                close(app, sender.base().id(), true);
            }
        });
        app[list]
            .ctl
            .on_click
            .set(move |app, sender, _| close(app, sender.base().id(), true));
        app[list].ctl.on_key_down.set(move |app, sender, a| {
            if a.key == Some(VirtualKey::ESCAPE) {
                a.key = None;
                close(app, sender.base().id(), false);
            }
        });
        app[list].ctl.on_exit.set(move |app, sender, _| {
            let id = sender.base().id();
            if app
                .get::<ColorBox>(me)
                .is_some_and(|c| c.dropped == Some(id))
            {
                close(app, id, false);
            }
        });
        self.dropped = Some(list.id());
        app.set_focus(list.id());
    }
}

crate::impl_component!(ColorBox, class = "ColorBox", control = ctl);
impl Component for ColorBox {}

impl Control for ColorBox {
    fn accepts_children(&self) -> bool {
        false
    }
    fn handle_created(&mut self, app: &mut App) {
        if self.extras.custom.is_empty() {
            self.refresh_colors(app);
        }
    }
    fn wants_key(&self, key: VirtualKey, _shift: ShiftState) -> bool {
        matches!(key, VirtualKey::UP | VirtualKey::DOWN)
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        crate::fire!(self.ctl.on_key_down, app, self, args);
        match args.key {
            Some(VirtualKey::DOWN) if args.shift.contains(ShiftKey::Alt) => self.drop_down(app),
            Some(VirtualKey(0x73)) => self.drop_down(app), // F4
            Some(VirtualKey::UP) => self.step(app, -1),
            Some(VirtualKey::DOWN) => self.step(app, 1),
            _ => return,
        }
        args.key = None;
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
        if args.button == MouseButton::Left {
            app.set_focus(self.ctl.base.id());
            self.drop_down(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let (w, h) = (self.ctl.width(), self.ctl.height());
        let cell = c.character_cell().is_some();
        let area = crate::maskedit::paint_edit_box(c, w, h, info);
        let cc = c.character_cell().unwrap_or_default();
        let sw = if cell {
            Rect::bounds(0, area.top, cc.cx * 2, cc.cy)
        } else {
            Rect::bounds(4, 4, 22, h - 8)
        };
        swatch(c, sw, self.extras.shown(self.selected));
        let text_r = Rect::new(
            sw.right + 4,
            area.top,
            w - if crate::visuals::ml::on() { 40 } else { 18 },
            area.bottom,
        );
        if info.focused && !cell && !crate::visuals::ml::on() {
            c.fill_rect(text_r, Color::HIGHLIGHT);
        }
        c.text_rect(
            text_r,
            &self.selected_name(),
            &info.font,
            if info.focused && !cell && !crate::visuals::ml::on() {
                Color::HIGHLIGHT_TEXT
            } else if info.enabled {
                Color::WINDOW_TEXT
            } else {
                Color::GRAY_TEXT
            },
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        if cell {
            c.text_out(
                Point::new(w - c.character_cell().map_or(1, |cc| cc.cx), area.top),
                "▾",
                &info.font,
                Color::WINDOW_TEXT,
            );
        } else if crate::visuals::ml::on() {
            crate::visuals::ml::chevron(
                c,
                w - 20,
                h / 2,
                10,
                false,
                2,
                crate::visuals::ml::on_variant(),
            );
        } else {
            let (cx, cy) = (w - 9, h / 2);
            for k in 0..4 {
                c.line(
                    Point::new(cx - 3 + k, cy - 1 + k),
                    Point::new(cx + 4 - k, cy - 1 + k),
                    Color::BTN_TEXT,
                    PenStyle::Solid,
                );
            }
        }
    }
}

crate::published! {
    impl ColorBox {
        @base ctl;
        Style: Set { get(s) s.style; set(s, v) s.set_style(v); }
        Selected: Color { get(s) s.selected; set(s, v) s.set_selected(v); }
        NoneColorColor: Color { get(s) s.extras.none_color; set(s, v) s.set_none_color_color(v); }
        DefaultColorColor: Color { get(s) s.extras.default_color; set(s, v) s.set_default_color_color(v); }
        OnChange: Event (on_change);
        OnGetColors: Event (on_get_colors);
    }
}

/// Registers this module's classes and event argument types.
pub(crate) fn register_classes(classes: &mut crate::component::ClassRegistry) {
    let _ = classes;
    crate::event::register_args_type::<GetColorsArgs>("ccl::colorbox::GetColorsArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_list_the_colours_and_keys_choose() {
        let e = color_entries(
            ColorBoxStyles::of(&[
                ColorBoxStyle::StandardColors,
                ColorBoxStyle::IncludeNone,
                ColorBoxStyle::PrettyNames,
            ]),
            None,
        );
        assert_eq!(e.len(), 17);
        assert_eq!(e[0].0, "None");
        assert!(
            e.iter()
                .any(|(n, c)| n == "Fuchsia" && *c == Color::FUCHSIA)
        );
        assert_eq!(pretty("clMoneyGreen"), "Money Green");
        let mut app = App::headless();
        let cb = app.create::<ColorBox>(None);
        app[cb].set_selected(Color::RED);
        assert_eq!(app[cb].selected_name(), "clRed");
        app.with_taken_as::<ColorBox, _>(cb, |app, c| {
            c.key_down(
                app,
                &mut KeyArgs {
                    key: Some(VirtualKey::DOWN),
                    shift: ShiftState::empty(),
                },
            )
        });
        assert_eq!(app[cb].selected(), Color::LIME);
    }
}
