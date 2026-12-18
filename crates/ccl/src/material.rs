//! Material-style controls: the shapes, colors and motion people know from Android apps, drawn by CCL.
//!
//! `MdButton`, `MdFab`, `MdSwitch`, `MdCheck`, `MdRadio`, `MdSlider`, `MdTextField`, `MdCard`, `MdListTile`,
//! `MdAppBar`, `MdNavBar`, `MdSegmented`, `MdProgress`, `MdText` and `MdDivider`.  They take their colors from the
//! active style (the primary color is `clHighlight`, surfaces are `clForm` and `clBtnFace`), so a light or dark
//! `.ccls` style (`material-light.ccls`, `material-dark.ccls`) recolors them all.  Sizes are in dp: touch targets
//! are 48 high, corners are rounded.

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId, Handle};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, FillRule, PointF, TextMetrics, TextStyle, draw_text};
use crate::messages::*;
use crate::styles::{Style, StyleManager};
use crate::types::*;

/// The light and dark styles (`.ccls` text), registered by [`install`].
pub const LIGHT_STYLE: &str = include_str!("material_styles/material-light.ccls");
pub const DARK_STYLE: &str = include_str!("material_styles/material-dark.ccls");

/// Registers the Material light and dark styles ("Material Light", "Material Dark") without making either active:
/// what a form's `StyleName` needs, and what a form designer calls to show such a form as it will look.
pub fn register_styles() {
    for text in [LIGHT_STYLE, DARK_STYLE] {
        if let Ok(st) = Style::parse(text) {
            StyleManager::register_style(st);
        }
    }
}

/// Registers the Material light and dark styles, makes one active and turns on the design tokens' chrome
/// (rounded, accent-colored drawn controls).  Call again with the other `dark` to switch.
pub fn install(app: &mut App, dark: bool) {
    register_styles();
    crate::styles::tokens::set_chrome(true);
    crate::styles::tokens::set_density(app, crate::styles::tokens::Density::Comfortable);
    StyleManager::set_style(
        app,
        if dark {
            "Material Dark"
        } else {
            "Material Light"
        },
    );
    let cards: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| c.downcast_ref::<MdCard>().is_some())
        .map(|(id, _)| id)
        .collect();
    for id in cards {
        if let Some(c) = app.get_mut::<MdCard>(id) {
            c.refresh_color();
        }
    }
    // The controls that use the desktop's accent (stepper, buttons of an empty state...) take the primary color.
    let (r, g, b) = primary().to_rgb_default();
    crate::types::set_accent_rgb(Some(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)));
    app.request_paint();
}

/// Colors, type and shapes shared by the controls.
pub mod md {
    use super::*;
    use crate::visuals::mix;

    pub fn primary() -> Color {
        Color::HIGHLIGHT
    }
    pub fn on_primary() -> Color {
        Color::HIGHLIGHT_TEXT
    }
    pub fn surface() -> Color {
        Color::FORM
    }
    pub fn on_surface() -> Color {
        Color::WINDOW_TEXT
    }
    /// Secondary text and icons.
    pub fn on_variant() -> Color {
        Color::GRAY_TEXT
    }
    pub fn outline() -> Color {
        Color::System(SystemColor::WindowFrame)
    }
    /// A raised surface (cards, bars): the surface a little towards the primary color.
    pub fn container() -> Color {
        mix(surface(), primary(), 0.06)
    }
    /// The tonal fill of selected and secondary things.
    pub fn secondary_container() -> Color {
        mix(surface(), primary(), 0.16)
    }
    pub fn primary_container() -> Color {
        mix(surface(), primary(), 0.22)
    }
    pub fn error() -> Color {
        crate::styles::StyleManager::named_color("Error", Color::Rgb(0xB3, 0x26, 0x1E))
    }
    /// `base` with the state layer of `on` for the hover and press state.
    pub fn state(base: Color, on: Color, hover: bool, pressed: bool) -> Color {
        mix(
            base,
            on,
            if pressed {
                0.12
            } else if hover {
                0.08
            } else {
                0.0
            },
        )
    }
    /// A disabled color: `c` at 38 percent towards `bg`.
    pub fn disabled(c: Color, bg: Color) -> Color {
        mix(bg, c, 0.38)
    }
    /// The type scale: a size in dp (pixels at the control's scale) and whether it is the medium weight.
    pub fn font(px: f32, medium: bool) -> Font {
        Font {
            name: if medium {
                "sans-serif-medium".into()
            } else {
                "default".into()
            },
            size: (px * 0.75).round() as i32,
            color: Color::DEFAULT,
            style: EnumSet::empty(),
        }
    }
    pub fn title_large() -> Font {
        font(22.0, false)
    }
    pub fn title_medium() -> Font {
        font(16.0, true)
    }
    pub fn body_large() -> Font {
        font(16.0, false)
    }
    pub fn body_medium() -> Font {
        font(14.0, false)
    }
    pub fn label_large() -> Font {
        font(14.0, true)
    }
    pub fn label_small() -> Font {
        font(12.0, true)
    }

    /// The outline of a rounded rectangle, pixel-edge coordinates.
    pub fn rrect_pts(r: Rect, radius: f64) -> Vec<PointF> {
        let (l, t, rr, b) = (r.left as f64, r.top as f64, r.right as f64, r.bottom as f64);
        let rad = radius.min((rr - l) / 2.0).min((b - t) / 2.0).max(0.0);
        let n = 10;
        let mut p = Vec::with_capacity(4 * (n + 1));
        for (cx, cy, start) in [
            (rr - rad, t + rad, -90.0f64),
            (rr - rad, b - rad, 0.0),
            (l + rad, b - rad, 90.0),
            (l + rad, t + rad, 180.0),
        ] {
            for i in 0..=n {
                let a = (start + 90.0 * i as f64 / n as f64).to_radians();
                p.push((cx + rad * a.cos(), cy + rad * a.sin()));
            }
        }
        p
    }
    /// A filled rounded rectangle, smooth edges.
    pub fn fill_rr(c: &mut dyn Canvas, r: Rect, radius: i32, color: Color) {
        if r.is_empty() {
            return;
        }
        let old = c.set_antialias(true);
        c.fill_path(&[rrect_pts(r, radius as f64)], color, FillRule::NonZero);
        c.set_antialias(old);
    }
    /// The outline of a rounded rectangle, `w` wide, inside `r`.
    pub fn ring_rr(c: &mut dyn Canvas, r: Rect, radius: i32, w: i32, color: Color) {
        if r.is_empty() {
            return;
        }
        let old = c.set_antialias(true);
        c.fill_path(
            &[
                rrect_pts(r, radius as f64),
                rrect_pts(r.inflate(-w, -w), (radius - w).max(0) as f64),
            ],
            color,
            FillRule::EvenOdd,
        );
        c.set_antialias(old);
    }
    /// A soft shadow under a rounded rectangle on `bg`: `level` 1 to 3.
    pub fn shadow(c: &mut dyn Canvas, r: Rect, radius: i32, level: i32, bg: Color) {
        let k = level * 3;
        for i in (1..=k).rev() {
            let a = 0.05 * (k - i + 1) as f64 / k as f64 * level as f64;
            fill_rr(
                c,
                r.inflate(i, i).offset(0, level + i / 3),
                radius + i,
                mix(bg, Color::BLACK, a.min(0.3)),
            );
        }
    }
    /// A named line icon (Lucide) centered in `r`, when the program has icons.
    pub fn icon(c: &mut dyn Canvas, r: Rect, name: &str, color: Color, enabled: bool) {
        if name.is_empty() {
            return;
        }
        #[cfg(feature = "icons")]
        {
            crate::icons::register_all();
            crate::icons::draw_named(c, r, name, color, enabled);
        }
        #[cfg(not(feature = "icons"))]
        {
            let _ = (c, r, color, enabled);
        }
    }
    /// An icon of `size` centered on `(cx, cy)`.
    pub fn icon_at(
        c: &mut dyn Canvas,
        cx: i32,
        cy: i32,
        size: i32,
        name: &str,
        color: Color,
        enabled: bool,
    ) {
        icon(
            c,
            Rect::bounds(cx - size / 2, cy - size / 2, size, size),
            name,
            color,
            enabled,
        );
    }
}

use md::*;

// ---------------------------------------------------------------------------
// Shared machinery
// ---------------------------------------------------------------------------

/// `text` cut to `width` and ended with an ellipsis when it does not fit.
fn ellipsize(m: &dyn TextMetrics, text: &str, width: i32, font: &Font) -> String {
    if m.text_width(text, font) <= width {
        return text.to_string();
    }
    let mut cut = crate::graphics::fit_text(
        m,
        text,
        (width - m.text_width("\u{2026}", font)).max(0),
        font,
    );
    cut.push('\u{2026}');
    cut
}

/// Hover, press and focus of a drawn control.
#[derive(Debug, Default)]
struct Touch {
    pressed: bool,
}

fn client(ctl: &ControlBase) -> Rect {
    Rect::bounds(0, 0, ctl.width(), ctl.height())
}

fn text_color(info: &PaintInfo, c: Color) -> Color {
    if info.enabled {
        c
    } else {
        disabled(c, info.color)
    }
}

/// What every Material control repeats: the class glue and a `Reflect` with the control base.
macro_rules! md_control {
    ($ty:ident, $class:literal, { $($prop:tt)* }) => {
        crate::impl_component!($ty, class = $class, control = ctl);
        impl Component for $ty {}
        crate::published! { impl $ty { @base ctl; Caption: Str { get(s) s.ctl.text().to_string(); set(s, v) s.ctl.set_text(v); } $($prop)* } }
    };
}

// ---------------------------------------------------------------------------
// MdButton and MdFab
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// How an `MdButton` is drawn.
    pub enum MdButtonKind {
        Filled => "mbkFilled",
        Tonal => "mbkTonal",
        Outlined => "mbkOutlined",
        Text => "mbkText",
        Elevated => "mbkElevated",
    }
}

/// A button: filled, tonal, outlined, text or elevated, with an optional icon.
#[derive(Debug)]
pub struct MdButton {
    pub ctl: ControlBase,
    kind: MdButtonKind,
    icon: String,
    touch: Touch,
}

impl Default for MdButton {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(132, 48);
        ctl.tab_stop = true;
        MdButton {
            ctl,
            kind: MdButtonKind::Filled,
            icon: String::new(),
            touch: Touch::default(),
        }
    }
}

impl MdButton {
    crate::property! {
        /// `Kind`: the button's look.
        kind, set_kind: MdButtonKind => Dirty::PAINT;
        /// `IconName`: a line icon before the caption (`plus`, `send`...).
        icon, set_icon: String => Dirty::PAINT;
    }
}

impl Control for MdButton {
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        let w = m.text_width(self.ctl.text(), &label_large())
            + 48
            + if self.icon.is_empty() { 0 } else { 26 };
        Some(Size::new(w.max(64), 48))
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.touch.pressed = true;
        self.ctl.mark_dirty(Dirty::PAINT);
        crate::fire!(self.ctl.on_mouse_down, app, self, args);
    }
    fn mouse_up(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.touch.pressed = false;
        self.ctl.mark_dirty(Dirty::PAINT);
        crate::fire!(self.ctl.on_mouse_up, app, self, args);
    }
    fn mouse_enter(&mut self, _app: &mut App) {
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn mouse_leave(&mut self, _app: &mut App) {
        self.touch.pressed = false;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        if matches!(args.key, Some(VirtualKey::SPACE) | Some(VirtualKey::RETURN)) {
            args.key = None;
            self.click(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let r = all.inflate(0, -4);
        let hot = self.ctl.mouse_over && info.enabled;
        let down = self.touch.pressed && hot;
        let (bg, fg, outline_c) = match self.kind {
            MdButtonKind::Filled => (Some(primary()), on_primary(), None),
            MdButtonKind::Tonal => (Some(secondary_container()), on_surface(), None),
            MdButtonKind::Outlined => (None, primary(), Some(outline())),
            MdButtonKind::Text => (None, primary(), None),
            MdButtonKind::Elevated => (Some(container()), primary(), None),
        };
        let rad = r.height() / 2;
        if self.kind == MdButtonKind::Elevated && info.enabled {
            shadow(c, r, rad, 1, info.color);
        }
        let face = if info.enabled {
            match bg {
                Some(b) => Some(state(b, fg, hot, down)),
                None if hot || down => Some(state(info.color, fg, hot, down)),
                None => None,
            }
        } else {
            bg.map(|_| mix_off(info.color))
        };
        if let Some(f) = face {
            fill_rr(c, r, rad, f);
        }
        if let Some(o) = outline_c {
            ring_rr(
                c,
                r,
                rad,
                1,
                if info.enabled {
                    o
                } else {
                    disabled(o, info.color)
                },
            );
        }
        let fg = text_color(info, fg);
        let font = label_large();
        let tw = c.text_width(self.ctl.text(), &font);
        let iw = if self.icon.is_empty() { 0 } else { 26 };
        let x0 = (r.width() - tw - iw) / 2;
        if iw > 0 {
            icon_at(
                c,
                x0 + 9,
                r.top + r.height() / 2,
                18,
                &self.icon,
                fg,
                info.enabled,
            );
        }
        c.text_rect(
            Rect::new(r.left + x0 + iw, r.top, r.right, r.bottom),
            self.ctl.text(),
            &font,
            fg,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        crate::visuals::focus_ring(c, info, r, rad);
    }
}

fn mix_off(bg: Color) -> Color {
    crate::visuals::mix(bg, on_surface(), 0.12)
}

md_control!(MdButton, "MdButton", {
    Kind: Ident (kind, set_kind);
    IconName: Str (icon, set_icon);
});

/// A floating action button: a round icon button, or an extended one with a label.
#[derive(Debug)]
pub struct MdFab {
    pub ctl: ControlBase,
    icon: String,
    extended: bool,
    touch: Touch,
}

impl Default for MdFab {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(64, 64);
        ctl.tab_stop = true;
        MdFab {
            ctl,
            icon: "plus".into(),
            extended: false,
            touch: Touch::default(),
        }
    }
}

impl MdFab {
    crate::property! {
        icon, set_icon: String => Dirty::PAINT;
        /// `Extended`: the caption is shown beside the icon.
        extended, set_extended: bool => Dirty::PAINT;
    }
}

impl Control for MdFab {
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(if self.extended {
            Size::new(m.text_width(self.ctl.text(), &label_large()) + 76, 64)
        } else {
            Size::new(64, 64)
        })
    }
    fn mouse_down(&mut self, _app: &mut App, _args: &mut MouseArgs) {
        self.touch.pressed = true;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn mouse_up(&mut self, _app: &mut App, _args: &mut MouseArgs) {
        self.touch.pressed = false;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn mouse_enter(&mut self, _app: &mut App) {
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn mouse_leave(&mut self, _app: &mut App) {
        self.touch.pressed = false;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let r = all.inflate(-6, -6);
        let hot = self.ctl.mouse_over;
        let bg = state(
            primary_container(),
            primary(),
            hot,
            self.touch.pressed && hot,
        );
        shadow(
            c,
            r,
            16,
            if self.touch.pressed && hot { 1 } else { 2 },
            info.color,
        );
        fill_rr(c, r, 16, bg);
        let fg = primary();
        if self.extended {
            icon_at(
                c,
                r.left + 28,
                r.top + r.height() / 2,
                24,
                &self.icon,
                fg,
                true,
            );
            c.text_rect(
                Rect::new(r.left + 52, r.top, r.right - 12, r.bottom),
                self.ctl.text(),
                &label_large(),
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        } else {
            icon_at(
                c,
                r.left + r.width() / 2,
                r.top + r.height() / 2,
                24,
                &self.icon,
                fg,
                true,
            );
        }
        crate::visuals::focus_ring(c, info, r, 16);
    }
}

md_control!(MdFab, "MdFab", {
    IconName: Str (icon, set_icon);
    Extended: Bool (extended, set_extended);
});

// ---------------------------------------------------------------------------
// MdSwitch, MdCheck, MdRadio
// ---------------------------------------------------------------------------

const SLIDE_MS: u64 = 160;

/// An on/off switch with a label at its left (a settings row).
#[derive(Debug)]
pub struct MdSwitch {
    pub ctl: ControlBase,
    on: bool,
    slide: Option<std::time::Instant>,
    pub on_change: Event<()>,
}

impl Default for MdSwitch {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 56);
        ctl.tab_stop = true;
        MdSwitch {
            ctl,
            on: false,
            slide: None,
            on_change: Event::new(),
        }
    }
}

impl MdSwitch {
    pub fn is_on(&self) -> bool {
        self.on
    }
    /// `On` from code: no event.
    pub fn set_on(&mut self, on: bool) {
        if on != self.on {
            self.on = on;
            let now = std::time::Instant::now();
            // (A form loader sets `On` before the switch is registered: nothing to animate yet.)
            if let Some(id) = self.ctl.base.try_id() {
                self.slide = Some(now);
                crate::visuals::repaint_until(id, now + std::time::Duration::from_millis(SLIDE_MS));
            }
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
}

impl Control for MdSwitch {
    fn accepts_children(&self) -> bool {
        false
    }
    fn click(&mut self, app: &mut App) {
        let v = !self.on;
        self.set_on(v);
        crate::fire!(self.ctl.on_click, app, self, &mut ());
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let on_color = text_color(info, on_surface());
        c.text_rect(
            Rect::new(16, 0, all.right - 80, all.bottom),
            self.ctl.text(),
            &body_large(),
            on_color,
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        // The track sits 16 dp from the right edge; in a control too narrow for that (a bare switch) it moves left to stay whole.
        let tr = Rect::bounds(
            (all.right - 16 - 52).max(0),
            (all.height() - 32) / 2,
            52,
            32,
        );
        let frac = match self.slide {
            Some(s) => {
                let t = (s.elapsed().as_secs_f64() * 1000.0 / SLIDE_MS as f64).clamp(0.0, 1.0);
                let e = 1.0 - (1.0 - t) * (1.0 - t);
                if self.on { e } else { 1.0 - e }
            }
            None => f64::from(u8::from(self.on)),
        };
        let track = crate::visuals::mix(
            crate::visuals::mix(surface(), on_surface(), 0.1),
            primary(),
            frac,
        );
        fill_rr(
            c,
            tr,
            16,
            if info.enabled {
                track
            } else {
                mix_off(info.color)
            },
        );
        if frac < 0.98 {
            ring_rr(
                c,
                tr,
                16,
                2,
                crate::visuals::mix(outline(), primary(), frac),
            );
        }
        let size = 16.0 + 8.0 * frac;
        let cx = tr.left as f64 + 16.0 + 20.0 * frac;
        let thumb = crate::visuals::mix(outline(), on_primary(), frac);
        let tcy = tr.top as f64 + 16.0;
        c.set_antialias(true);
        c.fill_ellipse(
            Rect::new(
                (cx - size / 2.0).round() as i32,
                (tcy - size / 2.0).round() as i32,
                (cx + size / 2.0).round() as i32,
                (tcy + size / 2.0).round() as i32,
            ),
            thumb,
        );
        crate::visuals::focus_ring(c, info, tr, 16);
    }
}

md_control!(MdSwitch, "MdSwitch", {
    On: Bool { get(s) s.on; set(s, v) s.set_on(v); }
    OnChange: Event (on_change);
});

/// A check box with its caption at the right.
#[derive(Debug)]
pub struct MdCheck {
    pub ctl: ControlBase,
    checked: bool,
    pub on_change: Event<()>,
}

impl Default for MdCheck {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 48);
        ctl.tab_stop = true;
        MdCheck {
            ctl,
            checked: false,
            on_change: Event::new(),
        }
    }
}

impl MdCheck {
    pub fn checked(&self) -> bool {
        self.checked
    }
    pub fn set_checked(&mut self, v: bool) {
        if v != self.checked {
            self.checked = v;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
}

impl Control for MdCheck {
    fn accepts_children(&self) -> bool {
        false
    }
    fn click(&mut self, app: &mut App) {
        self.checked = !self.checked;
        self.ctl.mark_dirty(Dirty::PAINT);
        crate::fire!(self.ctl.on_click, app, self, &mut ());
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let b = Rect::bounds(14, (all.height() - 18) / 2, 18, 18);
        let hot = self.ctl.mouse_over && info.enabled;
        if hot {
            c.set_antialias(true);
            c.fill_ellipse(
                b.inflate(11, 11),
                crate::visuals::mix(info.color, on_surface(), 0.08),
            );
        }
        if self.checked {
            fill_rr(
                c,
                b,
                2,
                if info.enabled {
                    primary()
                } else {
                    mix_off(info.color)
                },
            );
            let fg = on_primary();
            let pts = [
                (b.left as f64 + 4.0, b.top as f64 + 9.5),
                (b.left as f64 + 7.5, b.top as f64 + 13.0),
                (b.left as f64 + 14.0, b.top as f64 + 5.5),
            ];
            for w in 0..2 {
                let pts: Vec<PointF> = pts.iter().map(|p| (p.0, p.1 + w as f64 * 0.6)).collect();
                c.polyline_f(&pts, fg, crate::graphics::PenStyle::Solid);
            }
        } else {
            ring_rr(c, b, 2, 2, text_color(info, on_variant()));
        }
        c.text_rect(
            Rect::new(52, 0, all.right - 8, all.bottom),
            self.ctl.text(),
            &body_large(),
            text_color(info, on_surface()),
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        crate::visuals::focus_ring(c, info, b.inflate(4, 4), 6);
    }
}

md_control!(MdCheck, "MdCheck", {
    Checked: Bool (checked, set_checked);
    OnChange: Event (on_change);
});

/// A radio button; the radio buttons of one parent are a group.
#[derive(Debug)]
pub struct MdRadio {
    pub ctl: ControlBase,
    checked: bool,
    pub on_change: Event<()>,
}

impl Default for MdRadio {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 48);
        ctl.tab_stop = true;
        MdRadio {
            ctl,
            checked: false,
            on_change: Event::new(),
        }
    }
}

impl MdRadio {
    pub fn checked(&self) -> bool {
        self.checked
    }
    pub fn set_checked(&mut self, v: bool) {
        if v != self.checked {
            self.checked = v;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
}

impl Control for MdRadio {
    fn accepts_children(&self) -> bool {
        false
    }
    fn click(&mut self, app: &mut App) {
        if !self.checked {
            self.checked = true;
            self.ctl.mark_dirty(Dirty::PAINT);
            let me = self.ctl.base.id();
            if let Some(parent) = self.ctl.parent() {
                let sibs: Vec<ComponentId> = app
                    .control(parent)
                    .map(|p| p.ctl().children().to_vec())
                    .unwrap_or_default();
                for s in sibs {
                    if s != me
                        && let Some(o) = app.get_mut::<MdRadio>(s)
                    {
                        o.set_checked(false);
                    }
                }
            }
            crate::fire!(self.on_change, app, self, &mut ());
        }
        crate::fire!(self.ctl.on_click, app, self, &mut ());
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        if args.key == Some(VirtualKey::SPACE) {
            args.key = None;
            self.click(app);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let b = Rect::bounds(13, (all.height() - 20) / 2, 20, 20);
        let hot = self.ctl.mouse_over && info.enabled;
        c.set_antialias(true);
        if hot {
            c.fill_ellipse(
                b.inflate(10, 10),
                crate::visuals::mix(info.color, on_surface(), 0.08),
            );
        }
        let ring = if self.checked {
            primary()
        } else {
            on_variant()
        };
        c.fill_ellipse(b, text_color(info, ring));
        c.fill_ellipse(b.inflate(-2, -2), info.color);
        if self.checked {
            c.fill_ellipse(b.inflate(-5, -5), text_color(info, primary()));
        }
        c.text_rect(
            Rect::new(52, 0, all.right - 8, all.bottom),
            self.ctl.text(),
            &body_large(),
            text_color(info, on_surface()),
            Alignment::LeftJustify,
            TextLayout::Center,
        );
        crate::visuals::focus_ring(c, info, b.inflate(4, 4), 14);
    }
}

md_control!(MdRadio, "MdRadio", {
    Checked: Bool (checked, set_checked);
    OnChange: Event (on_change);
});

// ---------------------------------------------------------------------------
// MdSlider and MdProgress
// ---------------------------------------------------------------------------

/// A slider: drag the thumb or tap the track.
#[derive(Debug)]
pub struct MdSlider {
    pub ctl: ControlBase,
    min: f64,
    max: f64,
    value: f64,
    step: f64,
    dragging: bool,
    pub on_change: Event<()>,
}

impl Default for MdSlider {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 48);
        ctl.tab_stop = true;
        MdSlider {
            ctl,
            min: 0.0,
            max: 100.0,
            value: 50.0,
            step: 0.0,
            dragging: false,
            on_change: Event::new(),
        }
    }
}

impl MdSlider {
    crate::property! {
        min, set_min: f64 => Dirty::PAINT;
        max, set_max: f64 => Dirty::PAINT;
        step, set_step: f64;
    }
    pub fn value(&self) -> f64 {
        self.value
    }
    pub fn set_value(&mut self, v: f64) {
        let (lo, hi) = (self.min.min(self.max), self.max.max(self.min));
        // `lo <= hi` is false for NaN bounds, where `clamp` would panic.
        let fit = |v: f64| if lo <= hi { v.clamp(lo, hi) } else { v };
        let mut v = fit(v);
        if self.step > 0.0 {
            // Rounding to the step may overshoot the range (`Max` 10, `Step` 4).
            v = fit(self.min + ((v - self.min) / self.step).round() * self.step);
        }
        if (v - self.value).abs() > f64::EPSILON {
            self.value = v;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    fn track(&self) -> (i32, i32) {
        (24, (self.ctl.width() - 24).max(25))
    }
    fn set_from_x(&mut self, app: &mut App, x: i32) {
        let (a, b) = self.track();
        let f = ((x - a) as f64 / (b - a) as f64).clamp(0.0, 1.0);
        let before = self.value;
        self.set_value(self.min + (self.max - self.min) * f);
        if self.value != before {
            crate::fire!(self.on_change, app, self, &mut ());
        }
    }
}

impl Control for MdSlider {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, app: &mut App, args: &mut MouseArgs) {
        self.dragging = true;
        self.set_from_x(app, args.x);
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn mouse_move(&mut self, app: &mut App, args: &mut MouseMoveArgs) {
        if self.dragging {
            self.set_from_x(app, args.x);
        }
    }
    fn mouse_up(&mut self, _app: &mut App, _args: &mut MouseArgs) {
        self.dragging = false;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn key_down(&mut self, app: &mut App, args: &mut KeyArgs) {
        let step = if self.step > 0.0 {
            self.step
        } else {
            (self.max - self.min) / 20.0
        };
        let delta = match args.key {
            Some(VirtualKey::LEFT) | Some(VirtualKey::DOWN) => -step,
            Some(VirtualKey::RIGHT) | Some(VirtualKey::UP) => step,
            _ => return,
        };
        args.key = None;
        self.set_value(self.value + delta);
        crate::fire!(self.on_change, app, self, &mut ());
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let (a, b) = self.track();
        let cy = all.height() / 2;
        let f = if self.max > self.min {
            (self.value - self.min) / (self.max - self.min)
        } else {
            0.0
        };
        let x = a + ((b - a) as f64 * f).round() as i32;
        let inactive = secondary_container();
        let active = if info.enabled {
            primary()
        } else {
            mix_off(info.color)
        };
        fill_rr(c, Rect::new(a - 2, cy - 2, b + 2, cy + 2), 2, inactive);
        fill_rr(c, Rect::new(a - 2, cy - 2, x, cy + 2), 2, active);
        let hot = self.ctl.mouse_over || self.dragging;
        c.set_antialias(true);
        if hot {
            c.fill_ellipse(
                Rect::bounds(x - 20, cy - 20, 40, 40),
                crate::visuals::mix(
                    info.color,
                    primary(),
                    if self.dragging { 0.16 } else { 0.1 },
                ),
            );
        }
        c.fill_ellipse(Rect::bounds(x - 10, cy - 10, 20, 20), active);
        if self.dragging {
            let label = format!("{}", self.value.round() as i64);
            let w = c.text_width(&label, &label_large()) + 20;
            let r = Rect::bounds(x - w / 2, cy - 48, w, 28);
            fill_rr(c, r, 14, primary());
            c.text_rect(
                r,
                &label,
                &label_large(),
                on_primary(),
                Alignment::Center,
                TextLayout::Center,
            );
        }
        crate::visuals::focus_ring(c, info, Rect::bounds(x - 12, cy - 12, 24, 24), 12);
    }
}

md_control!(MdSlider, "MdSlider", {
    Min: Float (min, set_min);
    Max: Float (max, set_max);
    Step: Float (step, set_step);
    Value: Float (value, set_value);
    OnChange: Event (on_change);
});

crate::ccl_enum! {
    pub enum MdProgressKind {
        Linear => "mpkLinear",
        Circular => "mpkCircular",
    }
}

/// A progress indicator, linear or circular; without a value it runs on its own.
#[derive(Debug)]
pub struct MdProgress {
    pub ctl: ControlBase,
    kind: MdProgressKind,
    /// 0 to 1; negative: indeterminate.
    value: f64,
    started: std::time::Instant,
}

impl Default for MdProgress {
    fn default() -> Self {
        MdProgress {
            ctl: ControlBase::with_size(320, 8),
            kind: MdProgressKind::Linear,
            value: -1.0,
            started: std::time::Instant::now(),
        }
    }
}

impl MdProgress {
    crate::property! {
        kind, set_kind: MdProgressKind => Dirty::PAINT;
    }
    pub fn value(&self) -> f64 {
        self.value
    }
    /// `Value` between 0 and 1, or a negative number for "working".
    pub fn set_value(&mut self, v: f64) {
        if (v - self.value).abs() > f64::EPSILON {
            self.value = v;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
}

impl Control for MdProgress {
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let t = self.started.elapsed().as_secs_f64();
        let busy = self.value < 0.0;
        if busy {
            crate::visuals::repaint_until(
                self.ctl.base.id(),
                std::time::Instant::now() + std::time::Duration::from_millis(40),
            );
        }
        match self.kind {
            MdProgressKind::Linear => {
                let r = Rect::bounds(0, (all.height() - 4) / 2, all.width(), 4);
                fill_rr(c, r, 2, secondary_container());
                if busy {
                    // Two bars chasing each other.
                    let p = (t * 0.9) % 1.0;
                    let (s, e) = if p < 0.5 {
                        (p * 0.0, p * 2.0 * 0.7)
                    } else {
                        ((p - 0.5) * 2.0 * 0.9, 0.7 + (p - 0.5) * 2.0 * 0.3)
                    };
                    let (x0, x1) = (
                        (r.width() as f64 * s) as i32,
                        (r.width() as f64 * e.max(s + 0.1).min(1.0)) as i32,
                    );
                    fill_rr(
                        c,
                        Rect::new(r.left + x0, r.top, r.left + x1, r.bottom),
                        2,
                        primary(),
                    );
                } else {
                    let x = (r.width() as f64 * self.value.clamp(0.0, 1.0)).round() as i32;
                    fill_rr(
                        c,
                        Rect::new(r.left, r.top, r.left + x, r.bottom),
                        2,
                        primary(),
                    );
                }
            }
            MdProgressKind::Circular => {
                let d = all.width().min(all.height()) - 8;
                let (cx, cy) = (all.width() as f64 / 2.0, all.height() as f64 / 2.0);
                let rad = d as f64 / 2.0 - 2.0;
                let mut ring = |a0: f64, a1: f64, color: Color| {
                    let n = 40;
                    let pts: Vec<PointF> = (0..=n)
                        .map(|i| {
                            let a = (a0 + (a1 - a0) * i as f64 / n as f64).to_radians();
                            (cx + rad * a.cos(), cy + rad * a.sin())
                        })
                        .collect();
                    pts.windows(2).for_each(|w| {
                        for k in 0..3 {
                            let o = k as f64 * 0.7 - 0.7;
                            let seg = [(w[0].0 + o, w[0].1), (w[1].0 + o, w[1].1)];
                            c_polyline(c, &seg, color);
                            let seg = [(w[0].0, w[0].1 + o), (w[1].0, w[1].1 + o)];
                            c_polyline(c, &seg, color);
                        }
                    });
                };
                ring(0.0, 360.0, secondary_container());
                if busy {
                    let start = (t * 280.0) % 360.0;
                    let sweep = 60.0 + 200.0 * ((t * 1.6).sin() * 0.5 + 0.5);
                    ring(start - 90.0, start - 90.0 + sweep, primary());
                } else {
                    ring(-90.0, -90.0 + 360.0 * self.value.clamp(0.0, 1.0), primary());
                }
            }
        }
    }
}

fn c_polyline(c: &mut dyn Canvas, pts: &[PointF], color: Color) {
    c.polyline_f(pts, color, crate::graphics::PenStyle::Solid);
}

md_control!(MdProgress, "MdProgress", {
    Kind: Ident (kind, set_kind);
    Value: Float (value, set_value);
});

// ---------------------------------------------------------------------------
// MdText, MdDivider, MdCard
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// The type scale role of an `MdText`.
    pub enum MdTextRole {
        Headline => "mtrHeadline",
        Title => "mtrTitle",
        Body => "mtrBody",
        Label => "mtrLabel",
        Caption => "mtrCaption",
    }
}

/// Text in one of the type scale's roles; it wraps and its height follows (`AutoSize`).
#[derive(Debug)]
pub struct MdText {
    pub ctl: ControlBase,
    role: MdTextRole,
    secondary: bool,
}

impl Default for MdText {
    fn default() -> Self {
        MdText {
            ctl: ControlBase::with_size(320, 24),
            role: MdTextRole::Body,
            secondary: false,
        }
    }
}

impl MdText {
    crate::property! {
        role, set_role: MdTextRole => Dirty::PAINT | Dirty::LAYOUT;
        /// `Secondary`: the dimmer text color.
        secondary, set_secondary: bool => Dirty::PAINT;
    }
    fn font(&self) -> Font {
        match self.role {
            MdTextRole::Headline => font(28.0, false),
            MdTextRole::Title => title_medium(),
            MdTextRole::Body => body_large(),
            MdTextRole::Label => label_large(),
            MdTextRole::Caption => font(12.0, false),
        }
    }
}

impl Control for MdText {
    fn accepts_children(&self) -> bool {
        false
    }
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> {
        Some(Size::new(
            m.text_width(self.ctl.text(), &self.font()),
            m.text_height(&self.font()) + 4,
        ))
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let color = text_color(
            info,
            if self.secondary {
                on_variant()
            } else {
                on_surface()
            },
        );
        let style = TextStyle {
            word_break: true,
            clipping: true,
            ..TextStyle::default()
        };
        draw_text(c, all, self.ctl.text(), &self.font(), color, &style, false);
    }
}

md_control!(MdText, "MdText", {
    Role: Ident (role, set_role);
    Secondary: Bool (secondary, set_secondary);
});

/// A hairline between groups.
#[derive(Debug)]
pub struct MdDivider {
    pub ctl: ControlBase,
}

impl Default for MdDivider {
    fn default() -> Self {
        MdDivider {
            ctl: ControlBase::with_size(320, 17),
        }
    }
}

impl Control for MdDivider {
    fn accepts_children(&self) -> bool {
        false
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let y = all.height() / 2;
        c.fill_rect(
            Rect::new(16, y, all.right - 16, y + 1),
            crate::visuals::mix(surface(), on_surface(), 0.12),
        );
    }
}

md_control!(MdDivider, "MdDivider", {});

crate::ccl_enum! {
    pub enum MdCardKind {
        Elevated => "mckElevated",
        Filled => "mckFilled",
        Outlined => "mckOutlined",
    }
}

/// A rounded container: elevated, filled or outlined.  Put controls on it.
#[derive(Debug)]
pub struct MdCard {
    pub ctl: ControlBase,
    kind: MdCardKind,
    radius: i32,
}

impl Default for MdCard {
    fn default() -> Self {
        MdCard {
            ctl: ControlBase::with_size(320, 160),
            kind: MdCardKind::Filled,
            radius: 16,
        }
    }
}

impl MdCard {
    crate::property! {
        radius, set_radius: i32 => Dirty::PAINT;
    }
    pub fn kind(&self) -> MdCardKind {
        self.kind
    }
    pub fn set_kind(&mut self, k: MdCardKind) {
        self.kind = k;
        self.refresh_color();
    }
    /// The card's face color for the style in effect.  It is the card's `Color`, so the controls on it (which take
    /// their parent's color) paint on it.
    pub fn refresh_color(&mut self) {
        let face = match self.kind {
            // The style's surface containers (the tonal fill of the other filled controls), not a tint of the primary.
            MdCardKind::Elevated => crate::visuals::ml::container(),
            MdCardKind::Filled => {
                crate::visuals::mix(crate::visuals::ml::container(), on_surface(), 0.05)
            }
            MdCardKind::Outlined => surface(),
        };
        self.ctl.set_color(face);
        self.ctl.mark_dirty(Dirty::PAINT);
    }
}

impl Control for MdCard {
    fn client_rect(&self) -> Rect {
        client(&self.ctl)
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        // The corners show what is behind the card.
        c.fill_rect(all, surface());
        let r = all.inflate(-4, -4);
        if self.kind == MdCardKind::Elevated {
            shadow(c, r, self.radius, 1, surface());
        }
        fill_rr(c, r, self.radius, info.color);
        if self.kind == MdCardKind::Outlined {
            ring_rr(c, r, self.radius, 1, outline());
        }
    }
}

md_control!(MdCard, "MdCard", {
    Kind: Ident (kind, set_kind);
    Radius: Int (radius, set_radius);
});

// ---------------------------------------------------------------------------
// MdTextField
// ---------------------------------------------------------------------------

/// An outlined text field: a floating label, an outline that thickens with the focus, supporting text.  It holds an
/// `Edit` (`input`) that does the editing.
#[derive(Debug)]
pub struct MdTextField {
    pub ctl: ControlBase,
    label: String,
    supporting: String,
    error: bool,
    leading: String,
    input: Option<ComponentId>,
}

impl Default for MdTextField {
    fn default() -> Self {
        MdTextField {
            ctl: ControlBase::with_size(320, 76),
            label: String::new(),
            supporting: String::new(),
            error: false,
            leading: String::new(),
            input: None,
        }
    }
}

impl MdTextField {
    crate::property! {
        /// `Label`: the floating label.
        label, set_label: String => Dirty::PAINT;
        /// `Supporting`: the line of help text below the field.
        supporting, set_supporting: String => Dirty::PAINT;
        /// `Error`: the outline and the supporting text turn red.
        error, set_error: bool => Dirty::PAINT;
        /// `LeadingIcon`: an icon at the left.
        leading, set_leading: String => Dirty::PAINT;
    }
    /// The `Edit` inside.
    pub fn input(&self) -> Option<Handle<crate::stdctrls::Edit>> {
        self.input.map(Handle::from_id)
    }
}

impl Component for MdTextField {
    fn after_construction(&mut self, app: &mut App) {
        let me = self.ctl.base.id();
        let e = app.create_named::<crate::stdctrls::Edit>(Some(me), "Input");
        app.set_parent(e.id(), Some(me));
        let c = app.control_mut(e).unwrap().ctl_mut();
        c.border_style = BorderStyle::None;
        c.parent_color = true;
        c.set_align(Align::Client);
        c.set_font(body_large());
        // The 56 dp field starts at the top of the control (its 76 dp hold the field, 4 dp and a 16 dp supporting line).
        // (The right side keeps 44 dp: the trailing icon is drawn there, and a child's area is cut out of its parent's paint.)
        c.set_border_spacing(BorderSpacing {
            left: 16,
            right: 44,
            top: 22,
            bottom: 24,
            around: 0,
        });
        self.input = Some(e.id());
    }
}

crate::impl_component!(MdTextField, class = "MdTextField", control = ctl);
crate::published! { impl MdTextField { @base ctl; Label: Str (label, set_label); Supporting: Str (supporting, set_supporting); Error: Bool (error, set_error); LeadingIcon: Str (leading, set_leading); } }

impl Control for MdTextField {
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let h = 56;
        let field = Rect::bounds(0, 0, all.width(), h);
        let me = self.ctl.base.id();
        let focused = app.focused().is_some_and(|f| app.is_ancestor_of(me, f));
        let empty = self
            .input
            .and_then(|i| app.get::<crate::stdctrls::Edit>(i))
            .is_none_or(|e| e.text().is_empty());
        let edge = if self.error {
            error()
        } else if focused {
            primary()
        } else {
            outline()
        };
        let lab_color = if self.error {
            error()
        } else if focused {
            primary()
        } else {
            on_variant()
        };
        let _ = empty;
        ring_rr(c, field, 8, if focused || self.error { 2 } else { 1 }, edge);
        // The label sits small inside the top of the box; the edit has the rest (a child control paints over the middle of
        // the box, so the label cannot be drawn there).
        c.text_out(
            Point::new(16, field.top + 7),
            &self.label,
            &font(12.0, false),
            lab_color,
        );
        if !self.leading.is_empty() {
            icon_at(
                c,
                all.right - 28,
                field.top + h / 2,
                22,
                &self.leading,
                on_variant(),
                true,
            );
        }
        if !self.supporting.is_empty() {
            c.text_out(
                Point::new(16, field.bottom + 4),
                &self.supporting,
                &font(12.0, false),
                if self.error { error() } else { on_variant() },
            );
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        c.fill_rect(client(&self.ctl), info.color);
    }
}

// ---------------------------------------------------------------------------
// MdListTile
// ---------------------------------------------------------------------------

/// A list row: a leading circle (an icon or initials), a title, a second line, a trailing text or icon.
#[derive(Debug)]
pub struct MdListTile {
    pub ctl: ControlBase,
    subtitle: String,
    leading: String,
    trailing: String,
    selected: bool,
    touch: Touch,
}

impl Default for MdListTile {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(320, 72);
        ctl.tab_stop = true;
        MdListTile {
            ctl,
            subtitle: String::new(),
            leading: String::new(),
            trailing: String::new(),
            selected: false,
            touch: Touch::default(),
        }
    }
}

impl MdListTile {
    crate::property! {
        subtitle, set_subtitle: String => Dirty::PAINT | Dirty::LAYOUT;
        /// `Leading`: an icon name (`user`), or up to two letters shown on a colored circle.
        leading, set_leading: String => Dirty::PAINT;
        /// `Trailing`: text at the right, or an icon name.
        trailing, set_trailing: String => Dirty::PAINT;
        selected, set_selected: bool => Dirty::PAINT;
    }
}

impl Control for MdListTile {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, _app: &mut App, _args: &mut MouseArgs) {
        self.touch.pressed = true;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn mouse_up(&mut self, _app: &mut App, _args: &mut MouseArgs) {
        self.touch.pressed = false;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn mouse_enter(&mut self, _app: &mut App) {
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn mouse_leave(&mut self, _app: &mut App) {
        self.touch.pressed = false;
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        let hot = self.ctl.mouse_over && info.enabled;
        let base = if self.selected {
            secondary_container()
        } else {
            info.color
        };
        c.fill_rect(
            all,
            state(base, on_surface(), hot, self.touch.pressed && hot),
        );
        let cy = all.height() / 2;
        let mut x = 16;
        if !self.leading.is_empty() {
            let d = Rect::bounds(16, cy - 20, 40, 40);
            c.set_antialias(true);
            let letters = self.leading.chars().count() <= 2
                && self
                    .leading
                    .chars()
                    .all(|ch| !ch.is_ascii_lowercase() || self.leading.len() == 1);
            if letters {
                // A color from the letters, the same every time.
                let h: u32 = self
                    .leading
                    .bytes()
                    .fold(7, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
                let tint = [0.25, 0.4, 0.55, 0.7][(h % 4) as usize];
                c.fill_ellipse(d, crate::visuals::mix(surface(), primary(), tint));
                c.text_rect(
                    d,
                    &self.leading,
                    &label_large(),
                    if tint > 0.45 { on_primary() } else { primary() },
                    Alignment::Center,
                    TextLayout::Center,
                );
            } else {
                c.fill_ellipse(d, primary_container());
                icon_at(
                    c,
                    d.left + 20,
                    d.top + 20,
                    22,
                    &self.leading,
                    primary(),
                    true,
                );
            }
            x = 72;
        }
        let right = all.right
            - 16
            - if self.trailing.is_empty() {
                0
            } else {
                c.text_width(&self.trailing, &label_small()).max(24) + 8
            };
        if self.subtitle.is_empty() {
            c.text_rect(
                Rect::new(x, 0, right, all.bottom),
                self.ctl.text(),
                &body_large(),
                text_color(info, on_surface()),
                Alignment::LeftJustify,
                TextLayout::Center,
            );
        } else {
            c.text_rect(
                Rect::new(x, cy - 24, right, cy),
                self.ctl.text(),
                &body_large(),
                text_color(info, on_surface()),
                Alignment::LeftJustify,
                TextLayout::Bottom,
            );
            c.text_rect(
                Rect::new(x, cy + 1, right, cy + 25),
                &self.subtitle,
                &body_medium(),
                text_color(info, on_variant()),
                Alignment::LeftJustify,
                TextLayout::Top,
            );
        }
        if !self.trailing.is_empty() {
            let r = Rect::new(right, 0, all.right - 16, all.bottom);
            if self
                .trailing
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch == '-')
                && self.trailing.len() > 2
                && !self.trailing.contains(' ')
            {
                icon_at(c, r.right - 12, cy, 22, &self.trailing, on_variant(), true);
            } else {
                c.text_rect(
                    r,
                    &self.trailing,
                    &label_small(),
                    on_variant(),
                    Alignment::RightJustify,
                    TextLayout::Center,
                );
            }
        }
        crate::visuals::focus_ring(c, info, all.inflate(-2, -2), 8);
    }
}

md_control!(MdListTile, "MdListTile", {
    Subtitle: Str (subtitle, set_subtitle);
    Leading: Str (leading, set_leading);
    Trailing: Str (trailing, set_trailing);
    Selected: Bool (selected, set_selected);
});

// ---------------------------------------------------------------------------
// MdAppBar, MdNavBar, MdSegmented
// ---------------------------------------------------------------------------

/// How a bar is padded for the system bar it sits under or over (the status bar for the app bar, the navigation bar
/// for the bottom bar): `pad` extra pixels, added to the height the program gave the bar.
#[derive(Debug, Default, Clone, Copy)]
struct SystemBar {
    pad: i32,
    /// The height the program gave, and the height this made of it.
    base: i32,
    last: i32,
}

impl SystemBar {
    /// Makes the bar `pad` taller than its own height (that height may be set again at any time; the padding is
    /// added back at the next [`apply_safe_area`]).
    fn fit(&mut self, ctl: &mut ControlBase, pad: i32) {
        let cur = ctl.height();
        if self.last == 0 || cur != self.last {
            self.base = cur;
        }
        let want = self.base + pad;
        self.pad = pad;
        if want != cur {
            ctl.set_height(want);
        }
        self.last = want;
    }
}

/// Pads the app bars and navigation bars of every form for the system bars: the status bar height goes over the
/// top app bar (its background extends under the status bar), the gesture or navigation bar height under the bottom
/// navigation bar, the status bar height above the items of a rail.  The Skia widgetset tells (an
/// `OnSettingChange` with `Insets`) when they change, and Material apps that size the bars themselves call this
/// after doing so.  A no-op where no system bar covers the window.
pub fn apply_safe_area(app: &mut App) {
    #[cfg(feature = "skia")]
    let s = crate::widgetsets::skia::safe_area();
    #[cfg(not(feature = "skia"))]
    let s = (0, 0);
    #[cfg(feature = "skia")]
    let (top, bottom) = (s.top, s.bottom);
    #[cfg(not(feature = "skia"))]
    let (top, bottom) = s;
    let bars: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| c.downcast_ref::<MdAppBar>().is_some())
        .map(|(id, _)| id)
        .collect();
    for id in bars {
        if let Some(b) = app.get_mut::<MdAppBar>(id) {
            let pad = if b.ctl.align == Align::Top { top } else { 0 };
            let ctl = &mut b.ctl;
            b.bar.fit(ctl, pad);
        }
    }
    let navs: Vec<ComponentId> = app
        .registry
        .iter()
        .filter(|(_, c)| c.downcast_ref::<MdNavBar>().is_some())
        .map(|(id, _)| id)
        .collect();
    for id in navs {
        if let Some(n) = app.get_mut::<MdNavBar>(id) {
            if n.rail {
                // A rail keeps its width; its items start below the status bar.
                n.bar.pad = top;
                n.ctl.mark_dirty(Dirty::PAINT);
            } else {
                let pad = if n.ctl.align == Align::Bottom {
                    bottom
                } else {
                    0
                };
                let ctl = &mut n.ctl;
                n.bar.fit(ctl, pad);
            }
        }
    }
    app.request_paint();
}

thread_local! {
    static FOLLOW_SYSTEM: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// Whether the Material style follows the system's light/dark setting live (a phone's quick settings, the desktop's
/// theme): on by default.  Turn off for an app that has its own theme switch only.
pub fn follow_system_theme(on: bool) {
    FOLLOW_SYSTEM.with(|f| f.set(on));
}

/// Called by the application on `OnSettingChange`: the system bars moved (`Insets`), or the system theme changed
/// (`Theme`) and the Material style is the one installed.
pub(crate) fn setting_changed(app: &mut App, section: &str) {
    match section {
        "Insets" => apply_safe_area(app),
        "Theme" => {
            let active = StyleManager::active_style_name();
            if FOLLOW_SYSTEM.with(|f| f.get()) && active.starts_with("Material") {
                let dark = app.dark_mode();
                install(app, dark);
            }
        }
        _ => {}
    }
}

/// A top app bar: a navigation icon, the title, action icons.
#[derive(Debug)]
pub struct MdAppBar {
    pub ctl: ControlBase,
    nav_icon: String,
    actions: Vec<String>,
    centered: bool,
    last_x: i32,
    bar: SystemBar,
    pub on_nav: Event<()>,
    pub on_action: Event<usize>,
}

impl Default for MdAppBar {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(360, 64);
        ctl.align = Align::Top;
        MdAppBar {
            ctl,
            nav_icon: "menu".into(),
            actions: Vec::new(),
            centered: false,
            last_x: 0,
            bar: SystemBar::default(),
            on_nav: Event::new(),
            on_action: Event::new(),
        }
    }
}

impl MdAppBar {
    crate::property! {
        /// `NavIcon`: the icon at the left (`menu`, `arrow-left`; empty: none).
        nav_icon, set_nav_icon: String => Dirty::PAINT;
        centered, set_centered: bool => Dirty::PAINT;
    }
    pub fn actions(&self) -> &[String] {
        &self.actions
    }
    pub fn set_actions(&mut self, a: &[&str]) {
        self.actions = a.iter().map(|s| s.to_string()).collect();
        self.ctl.mark_dirty(Dirty::PAINT);
    }
}

impl Control for MdAppBar {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, _app: &mut App, args: &mut MouseArgs) {
        self.last_x = args.x;
    }
    fn click(&mut self, app: &mut App) {
        let x = self.last_x;
        let w = self.ctl.width();
        if !self.nav_icon.is_empty() && x < 56 {
            crate::fire!(self.on_nav, app, self, &mut ());
            return;
        }
        let n = self.actions.len() as i32;
        if x > w - 48 * n - 8 {
            let i = ((x - (w - 48 * n - 8)) / 48) as usize;
            if i < self.actions.len() {
                crate::fire!(self.on_action, app, self, &mut i.clone());
            }
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        // The bar is painted under the status bar; its content sits below it.
        let pad = self.bar.pad.min(all.height());
        let mid = pad + (all.height() - pad) / 2;
        c.fill_rect(all, surface());
        let fg = on_surface();
        if !self.nav_icon.is_empty() {
            icon_at(c, 32, mid, 24, &self.nav_icon, fg, true);
        }
        let left = if self.nav_icon.is_empty() { 16 } else { 64 };
        let right = all.right - 48 * self.actions.len() as i32 - 8;
        c.text_rect(
            Rect::new(left, pad, right, all.bottom),
            self.ctl.text(),
            &title_large(),
            fg,
            if self.centered {
                Alignment::Center
            } else {
                Alignment::LeftJustify
            },
            TextLayout::Center,
        );
        for (i, a) in self.actions.iter().enumerate() {
            icon_at(
                c,
                right + 24 + 48 * i as i32,
                mid,
                24,
                a,
                on_variant(),
                true,
            );
        }
        let _ = info;
    }
}

md_control!(MdAppBar, "MdAppBar", {
    Actions: Str { get(s) s.actions.join("|"); set(s, v) s.set_actions(&v.split('|').filter(|p| !p.is_empty()).collect::<Vec<_>>()); }
    NavIcon: Str (nav_icon, set_nav_icon);
    Centered: Bool (centered, set_centered);
    OnNav: Event (on_nav);
    OnAction: Event (on_action);
});

/// A bottom navigation bar of three to five destinations, or (`Rail`) a navigation rail at the side of a wide window.
#[derive(Debug)]
pub struct MdNavBar {
    pub ctl: ControlBase,
    items: Vec<(String, String)>,
    selected: usize,
    /// A navigation rail (vertical) instead of a bar.
    rail: bool,
    last_x: i32,
    last_y: i32,
    bar: SystemBar,
    pub on_select: Event<usize>,
}

impl Default for MdNavBar {
    fn default() -> Self {
        let mut ctl = ControlBase::with_size(360, 80);
        ctl.align = Align::Bottom;
        MdNavBar {
            ctl,
            items: Vec::new(),
            selected: 0,
            rail: false,
            last_x: 0,
            last_y: 0,
            bar: SystemBar::default(),
            on_select: Event::new(),
        }
    }
}

impl MdNavBar {
    /// The room kept at both ends of the bar (dp): the destinations share the rest in equal slots.
    const SIDE: i32 = 8;
    crate::property! {
        /// `Rail`: vertical, for wide windows.
        rail, set_rail: bool => Dirty::PAINT;
    }
    /// The destinations: (icon name, label).
    pub fn set_items(&mut self, items: &[(&str, &str)]) {
        self.items = items
            .iter()
            .map(|(i, l)| (i.to_string(), l.to_string()))
            .collect();
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    pub fn selected(&self) -> usize {
        self.selected
    }
    pub fn set_selected(&mut self, i: usize) {
        if i != self.selected && i < self.items.len() {
            self.selected = i;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// The height of a rail item: 72, less when the rail is short (a phone held sideways), so that every
    /// destination fits; below 56 the labels are left out and only the icons show.
    fn pitch(&self) -> i32 {
        let n = self.items.len().max(1) as i32;
        72.min((self.ctl.height() - 16 - self.bar.pad) / n).max(36)
    }
    /// The destination at a point.
    fn item_at(&self, x: i32, y: i32) -> usize {
        let n = self.items.len().max(1) as i32;
        if self.rail {
            ((y - 8 - self.bar.pad) / self.pitch()).clamp(0, n - 1) as usize
        } else {
            ((x - Self::SIDE) * n / (self.ctl.width() - 2 * Self::SIDE).max(1)).clamp(0, n - 1)
                as usize
        }
    }
}

impl Control for MdNavBar {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, _app: &mut App, args: &mut MouseArgs) {
        self.last_x = args.x;
        self.last_y = args.y;
    }
    fn click(&mut self, app: &mut App) {
        let i = self.item_at(self.last_x, self.last_y);
        if i != self.selected {
            self.selected = i;
            self.ctl.mark_dirty(Dirty::PAINT);
            let mut v = i;
            crate::fire!(self.on_select, app, self, &mut v);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        let _ = info;
        if self.rail {
            c.fill_rect(all, surface());
            for (i, (ic, label)) in self.items.iter().enumerate() {
                let cx = all.width() / 2;
                let top = 8 + self.bar.pad + self.pitch() * i as i32;
                let sel = i == self.selected;
                if sel {
                    fill_rr(
                        c,
                        Rect::bounds(cx - 28, top, 56, 32),
                        16,
                        secondary_container(),
                    );
                }
                icon_at(
                    c,
                    cx,
                    top + 16,
                    24,
                    ic,
                    if sel { on_surface() } else { on_variant() },
                    true,
                );
                if self.pitch() >= 56 {
                    // (A larger system font shortens a label with an ellipsis rather than run into the edge.)
                    let label = ellipsize(c, label, all.width() - 8, &label_small());
                    c.text_rect(
                        Rect::new(0, top + 36, all.right, top + 56),
                        &label,
                        &label_small(),
                        if sel { on_surface() } else { on_variant() },
                        Alignment::Center,
                        TextLayout::Top,
                    );
                }
            }
            // (A Material 3 rail has no divider line along its edge.)
            return;
        }
        c.fill_rect(all, container());
        let n = self.items.len().max(1) as i32;
        let w = (all.width() - 2 * Self::SIDE) / n;
        let pill = 64.min(w - 4);
        for (i, (ic, label)) in self.items.iter().enumerate() {
            let x0 = Self::SIDE + w * i as i32;
            let cx = x0 + w / 2;
            let sel = i == self.selected;
            if sel {
                fill_rr(
                    c,
                    Rect::bounds(cx - pill / 2, 12, pill, 32),
                    16,
                    secondary_container(),
                );
            }
            icon_at(
                c,
                cx,
                28,
                24,
                ic,
                if sel { on_surface() } else { on_variant() },
                true,
            );
            // Each label keeps a little room on both sides: a larger system font ends in an ellipsis.
            let label = ellipsize(c, label, w - 8, &label_small());
            c.text_rect(
                Rect::new(x0, 48, x0 + w, all.bottom - 6 - self.bar.pad),
                &label,
                &label_small(),
                if sel { on_surface() } else { on_variant() },
                Alignment::Center,
                TextLayout::Top,
            );
        }
    }
}

md_control!(MdNavBar, "MdNavBar", {
    Items: Str { get(s) s.items.iter().map(|(i, l)| format!("{i}:{l}")).collect::<Vec<_>>().join("|"); set(s, v) {
        let pairs: Vec<(String, String)> = v.split('|').filter(|p| !p.is_empty()).map(|p| p.split_once(':').map_or((String::new(), p.to_string()), |(i, l)| (i.to_string(), l.to_string()))).collect();
        let refs: Vec<(&str, &str)> = pairs.iter().map(|(i, l)| (i.as_str(), l.as_str())).collect();
        s.set_items(&refs);
    }; }
    Rail: Bool (rail, set_rail);
    OnSelect: Event (on_select);
});

/// Segmented buttons: one of a few choices.
#[derive(Debug)]
pub struct MdSegmented {
    pub ctl: ControlBase,
    items: Vec<String>,
    selected: usize,
    last_x: i32,
    /// The segments' widths as last painted (they follow the labels), for the hit test.
    widths: std::cell::RefCell<Vec<i32>>,
    pub on_select: Event<usize>,
}

impl Default for MdSegmented {
    fn default() -> Self {
        MdSegmented {
            ctl: ControlBase::with_size(320, 48),
            items: Vec::new(),
            selected: 0,
            last_x: 0,
            widths: Default::default(),
            on_select: Event::new(),
        }
    }
}

impl MdSegmented {
    pub fn set_items(&mut self, items: &[&str]) {
        self.items = items.iter().map(|s| s.to_string()).collect();
        self.ctl.mark_dirty(Dirty::PAINT);
    }
    pub fn selected(&self) -> usize {
        self.selected
    }
    pub fn set_selected(&mut self, i: usize) {
        if i != self.selected && i < self.items.len() {
            self.selected = i;
            self.ctl.mark_dirty(Dirty::PAINT);
        }
    }
    /// The room of the selected segment's check mark and its gap.
    const CHECK: i32 = 22;
    /// The segments' widths in `total`: each as wide as its label (with the room of the check mark), the spare
    /// room shared equally; when the labels do not fit, in proportion (the labels then end in an ellipsis).
    fn segment_widths(&self, c: &dyn TextMetrics, total: i32) -> Vec<i32> {
        let font = label_large();
        let need: Vec<i32> = self
            .items
            .iter()
            .map(|l| c.text_width(l, &font) + 24 + Self::CHECK)
            .collect();
        let n = need.len().max(1) as i32;
        let sum: i32 = need.iter().sum::<i32>().max(1);
        let mut out: Vec<i32> = if sum <= total {
            need.iter().map(|w| w + (total - sum) / n).collect()
        } else {
            need.iter().map(|w| w * total / sum).collect()
        };
        let used: i32 = out.iter().sum();
        if let Some(last) = out.last_mut() {
            *last += total - used;
        }
        out
    }
}

impl Control for MdSegmented {
    fn accepts_children(&self) -> bool {
        false
    }
    fn mouse_down(&mut self, _app: &mut App, args: &mut MouseArgs) {
        self.last_x = args.x;
    }
    fn click(&mut self, app: &mut App) {
        let n = self.items.len().max(1) as i32;
        let widths = self.widths.borrow();
        let mut edge = 1;
        let by_width = widths.iter().position(|w| {
            edge += w;
            self.last_x < edge
        });
        let i = by_width
            .unwrap_or(((self.last_x * n) / self.ctl.width().max(1)).clamp(0, n - 1) as usize)
            .min(self.items.len().saturating_sub(1));
        drop(widths);
        if i != self.selected {
            self.selected = i;
            self.ctl.mark_dirty(Dirty::PAINT);
            let mut v = i;
            crate::fire!(self.on_select, app, self, &mut v);
        }
    }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) {
        let all = client(&self.ctl);
        c.fill_rect(all, info.color);
        let r = all.inflate(-1, -4);
        let n = self.items.len().max(1) as i32;
        let widths = self.segment_widths(c, r.width());
        *self.widths.borrow_mut() = widths.clone();
        let rad = r.height() / 2;
        let mut x = r.left;
        for (i, label) in self.items.iter().enumerate() {
            let seg = Rect::new(x, r.top, x + widths[i], r.bottom);
            x = seg.right;
            if i == self.selected {
                // The selected segment is tonal, rounded where it meets the ends.
                let l = if i == 0 { rad } else { 0 };
                let rr = if i as i32 == n - 1 { rad } else { 0 };
                fill_rr(
                    c,
                    seg,
                    rad.min(if l > 0 || rr > 0 { rad } else { 0 }),
                    secondary_container(),
                );
                if l == 0 || rr == 0 {
                    // Square off the inner side.
                    let sq = if l == 0 {
                        Rect::new(seg.left, seg.top, seg.left + rad, seg.bottom)
                    } else {
                        Rect::new(seg.right - rad, seg.top, seg.right, seg.bottom)
                    };
                    if n > 1 {
                        c.fill_rect(sq, secondary_container());
                    }
                }
            }
            // Tonal content is on_surface in this palette, selected or not.
            let fg = on_surface();
            // The check mark and the label are one group, centered in the segment.
            let check = i == self.selected;
            let room = (seg.width() - 16).max(0) - if check { Self::CHECK } else { 0 };
            let label = ellipsize(c, label, room, &label_large());
            let tw = c.text_width(&label, &label_large());
            let group = tw + if check { Self::CHECK } else { 0 };
            let left = seg.left + (seg.width() - group) / 2;
            if check {
                icon_at(
                    c,
                    left + 8,
                    seg.top + seg.height() / 2,
                    16,
                    "check",
                    fg,
                    true,
                );
            }
            c.text_rect(
                Rect::new(
                    left + if check { Self::CHECK } else { 0 },
                    seg.top,
                    left + group,
                    seg.bottom,
                ),
                &label,
                &label_large(),
                fg,
                Alignment::LeftJustify,
                TextLayout::Center,
            );
            if i > 0 {
                c.fill_rect(
                    Rect::new(seg.left, r.top + 1, seg.left + 1, r.bottom - 1),
                    outline(),
                );
            }
        }
        ring_rr(c, r, rad, 1, outline());
    }
}

md_control!(MdSegmented, "MdSegmented", {
    Items: Str { get(s) s.items.join("|"); set(s, v) s.set_items(&v.split('|').collect::<Vec<_>>()); }
    Selected: Int { get(s) s.selected as i32; set(s, v) s.set_selected({ let n: i32 = v; n.max(0) as usize }); }
    OnSelect: Event (on_select);
});

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<MdButton>();
    classes.register::<MdFab>();
    classes.register::<MdSwitch>();
    classes.register::<MdCheck>();
    classes.register::<MdRadio>();
    classes.register::<MdSlider>();
    classes.register::<MdProgress>();
    classes.register::<MdText>();
    classes.register::<MdDivider>();
    classes.register::<MdCard>();
    classes.register::<MdTextField>();
    classes.register::<MdListTile>();
    classes.register::<MdAppBar>();
    classes.register::<MdNavBar>();
    classes.register::<MdSegmented>();
}
