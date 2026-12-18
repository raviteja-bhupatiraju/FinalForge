//! Design tokens: the one accent color, the severity colors, radii, spacing,
//! elevation, motion and the per-[`Density`] size table every control and
//! the IDE's chrome read, derived from the active [`Style`] (so they follow
//! light, dark, high contrast and imported VS Code themes) and re-derived
//! live when the style or the density changes.
//!
//! ```
//! use ccl::styles::tokens::{self, Density};
//! let t = tokens::current();              // for the active style and density
//! let row = t.metrics.row_height;         // 20 (Compact) or 26 (Comfortable) at 100 %
//! let row_150 = t.scaled(144).metrics.row_height; // 30 / 39 on a 150 % screen
//! assert!(Density::Comfortable.metrics().row_height >= Density::Compact.metrics().row_height);
//! assert_eq!(tokens::space(3), 8);        // spacing scale: 2 4 8 12 16 (index 1..=5)
//! ```
//!
//! # What the tokens are
//!
//! * **Accent** ([`DesignTokens::accent`] and `accent_hover`, `accent_pressed`,
//!   `accent_subtle`, `on_accent`, `accent_text`): `Accent` of the style (a
//!   `.ccls` named color, `clAccent`, a VS Code theme's `focusBorder` /
//!   `button.background`).  `on_accent` reads on every accent fill
//!   (>= 4.5:1), `accent_text` reads as text on the surfaces (>= 4.5:1), the
//!   focus ring (>= 3:1 against the surface).  Selected rows are
//!   `accent_subtle` when the list is unfocused and `accent` filled when focused.
//! * **Severity** ([`Severity`]): error, warning, info, success, hint; each a
//!   [`Tone`] with `text` (>= 4.5:1 on the surface), `icon` (>= 3:1) and
//!   a tinted `background`.  A style may name them (`Error`, `Warning`,
//!   `Info`, `Success`, `Hint`); the rest is derived.
//! * **Surfaces**: `surface` (`clWindow`), `face` (`clBtnFace`), `text`,
//!   `text_muted`, `border` (the one hairline color), `hover` (a subtle tint).
//! * **Shape and space**: `radius_small` 4, `radius_medium` 6, [`space`] and
//!   the focus ring.  Pixels are logical (100 %); [`DesignTokens::scaled`]
//!   multiplies for a screen PPI.
//! * **Density** ([`Density`], [`Metrics`]): Compact (the default, tight and
//!   information dense) and Comfortable (roomier).  See [`Metrics`] for the table.
//! * **Elevation** ([`Elevation`]) and **motion** ([`Motion`]): 90/140/220 ms,
//!   with `animations` off (the user's setting) or reduced motion (the
//!   system's, if [`Appearance::follow_system_motion`]) every duration is 0.
//!
//! # Loading and changing
//!
//! [`current`] derives the tokens from [`StyleManager::active_style`] and caches
//! them until the style, the density or the appearance changes.
//! [`set_density`] / [`set_appearance`] change them and run the handlers added
//! with [`on_tokens_changed`] (which also run after a style switch); a handler
//! re-styles what it owns (toolbars, tab strips, row heights) without a
//! restart.  [`Appearance`] is what the IDE persists (`appearance.density`...).

use std::cell::RefCell;
use std::rc::Rc;

use super::design::{StyleSlot, best_text, contrast_ratio, ensure_contrast};
use super::{Style, StyleManager};
use crate::app::App;
use crate::graphics::blend_colors;
use crate::types::{Color, SystemColor};

/// The spacing scale in logical pixels: `space(1)` = 2 (xs), 2 = 4 (sm),
/// 3 = 8 (md), 4 = 12 (lg), 5 = 16 (xl).  `0` is 0; larger `n` continue by 4.
pub const fn space(n: u8) -> i32 {
    match n {
        0 => 0,
        1 => 2,
        2 => 4,
        3 => 8,
        4 => 12,
        5 => 16,
        n => 16 + (n as i32 - 5) * 4,
    }
}
/// Named steps of the spacing scale.
pub const SPACE_XS: i32 = 2;
pub const SPACE_SM: i32 = 4;
pub const SPACE_MD: i32 = 8;
pub const SPACE_LG: i32 = 12;
pub const SPACE_XL: i32 = 16;

/// Scales a logical (100 %) pixel value to `ppi` (96 = 100 %), rounding.
pub fn scale_px(v: i32, ppi: i32) -> i32 {
    crate::dpi::mul_div(v, ppi.max(1), crate::dpi::DEFAULT_PPI)
}

/// How tight the chrome is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Density {
    /// Tight, information dense (the default).
    #[default]
    Compact,
    /// Roomier rows, controls and bars.
    Comfortable,
}

impl Density {
    pub const ALL: [Density; 2] = [Density::Compact, Density::Comfortable];
    /// The name in settings and menus.
    pub fn name(self) -> &'static str {
        match self {
            Density::Compact => "Compact",
            Density::Comfortable => "Comfortable",
        }
    }
    /// Parses a name (any case); `None` for anything else.
    pub fn parse(s: &str) -> Option<Density> {
        Density::ALL
            .into_iter()
            .find(|d| d.name().eq_ignore_ascii_case(s.trim()))
    }
    /// The size table of this density (logical pixels at 100 %).
    pub fn metrics(self) -> Metrics {
        match self {
            Density::Compact => Metrics {
                row_height: 20,
                control_height: 22,
                tab_height: 24,
                panel_tab_height: 22,
                toolbar_button: 22,
                icon_size: 16,
                status_bar_height: 20,
                menu_item_height: 22,
                panel_header_height: 22,
                padding_h: 4,
                padding_v: 2,
                splitter: 3,
                scrollbar: 8,
                font_ui: 12,
                font_mono: 12,
            },
            Density::Comfortable => Metrics {
                row_height: 26,
                control_height: 28,
                tab_height: 32,
                panel_tab_height: 28,
                toolbar_button: 30,
                icon_size: 18,
                status_bar_height: 24,
                menu_item_height: 28,
                panel_header_height: 28,
                padding_h: 8,
                padding_v: 4,
                splitter: 5,
                scrollbar: 12,
                font_ui: 13,
                font_mono: 13,
            },
        }
    }
}

/// The per-density sizes, in logical pixels at 100 % scale ([`DesignTokens::scaled`]
/// multiplies them for a screen).
///
/// | field                | Compact | Comfortable |
/// |----------------------|--------:|------------:|
/// | `row_height` (tree, list, grid, property rows) | 20 | 26 |
/// | `control_height` (edit, button, combo) | 22 | 28 |
/// | `tab_height` (editor strips) | 24 | 32 |
/// | `panel_tab_height` (panel strips) | 22 | 28 |
/// | `toolbar_button` | 22 | 30 |
/// | `icon_size` | 16 | 18 |
/// | `status_bar_height` | 20 | 24 |
/// | `menu_item_height` | 22 | 28 |
/// | `panel_header_height` | 22 | 28 |
/// | `padding_h` / `padding_v` | 4 / 2 | 8 / 4 |
/// | `splitter` | 3 | 5 |
/// | `scrollbar` (overlay thumb; expands on hover) | 8 | 12 |
/// | `font_ui` / `font_mono` (px) | 12 / 12 | 13 / 13 |
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub row_height: i32,
    pub control_height: i32,
    pub tab_height: i32,
    pub panel_tab_height: i32,
    pub toolbar_button: i32,
    pub icon_size: i32,
    pub status_bar_height: i32,
    pub menu_item_height: i32,
    pub panel_header_height: i32,
    pub padding_h: i32,
    pub padding_v: i32,
    pub splitter: i32,
    pub scrollbar: i32,
    pub font_ui: i32,
    pub font_mono: i32,
}

impl Metrics {
    fn fields(&self) -> [i32; 15] {
        [
            self.row_height,
            self.control_height,
            self.tab_height,
            self.panel_tab_height,
            self.toolbar_button,
            self.icon_size,
            self.status_bar_height,
            self.menu_item_height,
            self.panel_header_height,
            self.padding_h,
            self.padding_v,
            self.splitter,
            self.scrollbar,
            self.font_ui,
            self.font_mono,
        ]
    }
    /// Every size multiplied for `ppi` (96 = 100 %).
    pub fn scaled(&self, ppi: i32) -> Metrics {
        let s = |v| scale_px(v, ppi);
        Metrics {
            row_height: s(self.row_height),
            control_height: s(self.control_height),
            tab_height: s(self.tab_height),
            panel_tab_height: s(self.panel_tab_height),
            toolbar_button: s(self.toolbar_button),
            icon_size: s(self.icon_size),
            status_bar_height: s(self.status_bar_height),
            menu_item_height: s(self.menu_item_height),
            panel_header_height: s(self.panel_header_height),
            padding_h: s(self.padding_h),
            padding_v: s(self.padding_v),
            splitter: s(self.splitter),
            scrollbar: s(self.scrollbar),
            font_ui: s(self.font_ui),
            font_mono: s(self.font_mono),
        }
    }
    /// Whether every size is at least `other`'s.
    pub fn at_least(&self, other: &Metrics) -> bool {
        self.fields()
            .iter()
            .zip(other.fields())
            .all(|(a, b)| *a >= b)
    }
}

/// One severity's colors on the style's surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    /// As text: >= 4.5:1 against the surface.
    pub text: Color,
    /// As an icon or glyph: >= 3:1 against the surface.
    pub icon: Color,
    /// A tint for a row or banner; `text` reads on it (>= 4.5:1).
    pub background: Color,
}

/// The severity colors.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Severity {
    pub error: Tone,
    pub warning: Tone,
    pub info: Tone,
    pub success: Tone,
    pub hint: Tone,
}

impl Severity {
    pub fn all(&self) -> [(&'static str, Tone); 5] {
        [
            ("error", self.error),
            ("warning", self.warning),
            ("info", self.info),
            ("success", self.success),
            ("hint", self.hint),
        ]
    }
}

/// Shadow parameters for popups, menus and the design form (logical pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elevation {
    pub offset_y: i32,
    pub blur: i32,
    /// 0..=255 opacity of the shadow color.
    pub alpha: u8,
    pub color: Color,
}

/// Elevation levels: 1 = tooltip/menu, 2 = popup/dialog, 3 = the design form.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadows {
    pub tooltip: Elevation,
    pub popup: Elevation,
    pub form: Elevation,
}

/// Easing curves (the eased fraction of a time fraction `t` in 0..=1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Ease {
    /// Slow in, slow out: color and size changes.
    #[default]
    Standard,
    /// Fast, then settling: things that appear.
    Decelerate,
    /// Slow, then fast: things that leave.
    Accelerate,
}

impl Ease {
    pub fn apply(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Ease::Standard => {
                if t < 0.5 {
                    4.0 * t * t * t
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
            Ease::Decelerate => 1.0 - (1.0 - t).powi(3),
            Ease::Accelerate => t * t * t,
        }
    }
    /// The matching [`crate::animation::Easing`].
    #[cfg(feature = "animation")]
    pub fn to_animation(self) -> crate::animation::Easing {
        match self {
            Ease::Standard => crate::animation::Easing::CubicInOut,
            Ease::Decelerate => crate::animation::Easing::CubicOut,
            Ease::Accelerate => crate::animation::Easing::CubicIn,
        }
    }
}

/// Motion durations in milliseconds (0 when animations are off or reduced).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    /// Hover color changes, tooltip/menu fade-in: 90.
    pub fast: u32,
    /// Tab change, panel collapse/expand: 140.
    pub normal: u32,
    /// Larger moves: 220.
    pub slow: u32,
    /// Delay before a tooltip shows: 400 (not zeroed by reduced motion).
    pub tooltip_delay: u32,
    pub easing: Ease,
}

impl Motion {
    /// Whether anything should animate.
    pub fn enabled(&self) -> bool {
        self.fast > 0
    }
}

/// The user's appearance settings (the IDE keeps them as `appearance.*`).
#[derive(Clone, Debug, PartialEq)]
pub struct Appearance {
    pub density: Density,
    /// The UI font size in px (10..=16); `None`: the density's.
    pub ui_font_px: Option<i32>,
    /// The editor font size in px; `None`: the density's.
    pub editor_font_px: Option<i32>,
    /// Icon size override (16, 18 or 20); `None`: the density's.
    pub icon_size: Option<i32>,
    /// Animations on.
    pub animations: bool,
    /// Animations also off when the system asks for reduced motion.
    pub follow_system_motion: bool,
    /// Thin overlay scroll bars (no layout space, appear on hover or scroll)
    /// instead of always visible classic ones.
    pub overlay_scrollbars: bool,
    /// Tooltips on (the styled hint window).
    pub tooltips: bool,
    /// No shadows or translucency: flat, opaque popups.
    pub reduce_effects: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Appearance {
            density: Density::Compact,
            ui_font_px: None,
            editor_font_px: None,
            icon_size: None,
            animations: true,
            follow_system_motion: true,
            overlay_scrollbars: true,
            tooltips: true,
            reduce_effects: false,
        }
    }
}

/// The design tokens for one style, density and appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct DesignTokens {
    pub dark: bool,
    pub high_contrast: bool,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    /// A faint accent tint: the selected row of an unfocused list, hover of
    /// accent controls.
    pub accent_subtle: Color,
    /// Text and icons on `accent` (and its hover/pressed shades), >= 4.5:1.
    pub on_accent: Color,
    /// The accent as text or a thin line on `surface`/`face` (links, active
    /// tab text), >= 4.5:1.
    pub accent_text: Color,
    pub focus_ring: Color,
    pub focus_ring_width: i32,
    /// The active tab's indicator bar (2 px): the accent, or the theme's
    /// `tab.activeBorderTop` / `tab.activeBorder` (`TabActiveBorderTop`,
    /// `TabActiveBorder` named colors).
    pub tab_indicator: Color,
    /// The indicator goes on the tab's top edge (else its bottom edge).
    pub tab_indicator_top: bool,
    /// Progress bars (`Progress` named color, else the accent).
    pub progress: Color,
    pub radius_small: i32,
    pub radius_medium: i32,
    pub surface: Color,
    pub face: Color,
    pub text: Color,
    pub text_muted: Color,
    pub border: Color,
    pub hover: Color,
    pub severity: Severity,
    pub shadows: Shadows,
    pub motion: Motion,
    pub density: Density,
    /// Logical sizes (100 %): scale with [`DesignTokens::scaled`].
    pub metrics: Metrics,
    pub appearance: Appearance,
    /// The style asks for the Material 3 look (`[design] Look = material`).
    pub material: bool,
    /// The host is touch-first ([`set_touch`]).
    pub touch: bool,
}

fn rgb(c: Color) -> Color {
    let (r, g, b) = c.to_rgb_default();
    Color::Rgb(r, g, b)
}

/// Moves `c` toward white (`t > 0`) or black (`t < 0`).
fn shade(c: Color, t: f64) -> Color {
    if t >= 0.0 {
        blend_colors(c, Color::Rgb(255, 255, 255), t)
    } else {
        blend_colors(c, Color::Rgb(0, 0, 0), -t)
    }
}

impl DesignTokens {
    /// The tokens of `style` (`None`: the platform's colors, light unless
    /// `dark`) at `appearance`.  `style` may be any palette; the missing
    /// named colors are derived from its base colors.
    pub fn from_style(style: &Style, high_contrast: bool, appearance: &Appearance) -> DesignTokens {
        let dark = style.dark;
        let slot = |s: SystemColor| StyleSlot::System(s).resolve(style);
        let named = |n: &'static str| StyleSlot::Named(n).get(style).map(rgb);
        let surface = slot(SystemColor::Window);
        let face = slot(SystemColor::BtnFace);
        let text = slot(SystemColor::WindowText);
        let border = named("Border").unwrap_or_else(|| slot(SystemColor::BtnShadow));
        let text_muted = ensure_contrast(
            blend_colors(text, surface, 0.35),
            face_or_surface_worst(surface, face),
            4.5,
        );
        let hover = named("HoverBackground")
            .unwrap_or_else(|| blend_colors(surface, text, if dark { 0.10 } else { 0.06 }));

        // Accent: the style's, else the desktop's.
        let mut accent = StyleSlot::Named("Accent").resolve(style);
        if high_contrast {
            accent = slot(SystemColor::Highlight);
        }
        let accent = rgb(accent);
        let on_accent = named("AccentText")
            .filter(|c| contrast_ratio(*c, accent) >= 4.5)
            .unwrap_or_else(|| best_text(accent));
        // Hover/pressed move away from the text color so `on_accent` keeps its contrast.
        let away = if contrast_ratio(on_accent, Color::Rgb(255, 255, 255)) < 2.0 {
            -1.0
        } else {
            1.0
        };
        let accent_hover = shade(accent, away * 0.10);
        let accent_pressed = shade(accent, away * 0.20);
        let accent_subtle = blend_colors(surface, accent, if dark { 0.30 } else { 0.14 });
        let accent_text = ensure_contrast(
            named("Link").unwrap_or(accent),
            face_or_surface_worst(surface, face),
            4.5,
        );
        let focus_ring = ensure_contrast(accent, face_or_surface_worst(surface, face), 3.0);

        let tone = |key: &'static str, light: u32, darkv: u32| -> Tone {
            let base = named(key).unwrap_or_else(|| hex(if dark { darkv } else { light }));
            let worst = face_or_surface_worst(surface, face);
            let text = ensure_contrast(base, worst, 4.5);
            let icon = ensure_contrast(base, worst, 3.0);
            let mut background = blend_colors(surface, base, if dark { 0.22 } else { 0.12 });
            // The tint must keep the severity text readable.
            let text = ensure_contrast(text, background, 4.5);
            if contrast_ratio(text, background) < 4.5 {
                background = surface;
            }
            Tone {
                text,
                icon,
                background,
            }
        };
        let severity = Severity {
            error: tone("Error", 0xC62828, 0xF48771),
            warning: tone("Warning", 0x9A6700, 0xE2B340),
            info: tone("Info", 0x0B63B6, 0x4FA3F7),
            success: tone("Success", 0x1E7A34, 0x6CCB5F),
            hint: tone("Hint", 0x5F6B7A, 0x9AA5B1),
        };

        let shadow = |offset_y, blur, a_light: u8, a_dark: u8| Elevation {
            offset_y,
            blur,
            alpha: if dark { a_dark } else { a_light },
            color: Color::Rgb(0, 0, 0),
        };
        let mut shadows = Shadows {
            tooltip: shadow(2, 8, 40, 110),
            popup: shadow(4, 16, 56, 140),
            form: shadow(6, 24, 64, 160),
        };
        if appearance.reduce_effects || high_contrast {
            for e in [&mut shadows.tooltip, &mut shadows.popup, &mut shadows.form] {
                e.alpha = 0;
            }
        }

        let motion_on = appearance.animations
            && !(appearance.follow_system_motion && crate::utils::reduced_motion())
            && !high_contrast;
        let ms = |v: u32| if motion_on { v } else { 0 };
        let motion = Motion {
            fast: ms(90),
            normal: ms(140),
            slow: ms(220),
            tooltip_delay: 400,
            easing: Ease::Standard,
        };

        let mut metrics = appearance.density.metrics();
        if let Some(f) = appearance.ui_font_px {
            metrics.font_ui = f.clamp(10, 16);
            // A bigger UI font needs roomier rows and controls (never tighter than the density's).
            let extra = (metrics.font_ui - appearance.density.metrics().font_ui).max(0);
            metrics.row_height += extra;
            metrics.control_height += extra;
            metrics.menu_item_height += extra;
        }
        if let Some(f) = appearance.editor_font_px {
            metrics.font_mono = f.clamp(8, 32);
        }
        if let Some(i) = appearance.icon_size {
            metrics.icon_size = i.clamp(16, 24);
        }
        let (tab_indicator, tab_indicator_top) =
            match (named("TabActiveBorderTop"), named("TabActiveBorder")) {
                (Some(c), _) => (c, true),
                (None, Some(c)) => (c, false),
                _ => (accent, true),
            };
        let material = style
            .design_value("Look")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("material"));
        let touch = touch();
        if material {
            // Material: 48 dp targets and rows on touch, 40 with a pointer.
            let h = if touch { 48 } else { 40 };
            metrics.row_height = h;
            metrics.control_height = h;
            metrics.tab_height = h + 8;
            metrics.panel_tab_height = h;
            metrics.toolbar_button = h;
            metrics.menu_item_height = h;
            metrics.panel_header_height = h;
            metrics.status_bar_height = 40;
            metrics.icon_size = 24;
            metrics.padding_h = 16;
            metrics.padding_v = 8;
            metrics.splitter = if touch { 12 } else { 8 };
            metrics.scrollbar = 4;
        }
        let tab_indicator =
            ensure_contrast(tab_indicator, face_or_surface_worst(surface, face), 3.0);
        let progress = ensure_contrast(
            named("Progress").unwrap_or(accent),
            face_or_surface_worst(surface, face),
            3.0,
        );
        DesignTokens {
            dark,
            high_contrast,
            accent,
            accent_hover,
            accent_pressed,
            accent_subtle,
            on_accent,
            accent_text,
            focus_ring,
            focus_ring_width: if high_contrast { 3 } else { 2 },
            tab_indicator,
            tab_indicator_top,
            progress,
            radius_small: if material { 8 } else { 4 },
            radius_medium: if material { 12 } else { 6 },
            surface,
            face,
            text,
            text_muted,
            border,
            hover,
            severity,
            shadows,
            motion,
            density: appearance.density,
            metrics,
            appearance: appearance.clone(),
            material,
            touch,
        }
    }

    /// The same tokens with every size multiplied for `ppi` (96 = 100 %).
    pub fn scaled(&self, ppi: i32) -> ScaledTokens {
        ScaledTokens {
            metrics: self.metrics.scaled(ppi),
            radius_small: scale_px(self.radius_small, ppi),
            radius_medium: scale_px(self.radius_medium, ppi),
            focus_ring_width: scale_px(self.focus_ring_width, ppi).max(1),
            ppi,
        }
    }
    /// A color for an accent control in state `s`.
    pub fn accent_for(&self, hot: bool, pressed: bool) -> Color {
        if pressed {
            self.accent_pressed
        } else if hot {
            self.accent_hover
        } else {
            self.accent
        }
    }
    /// A tone by name (`error`, `warning`, `info`, `success`, `hint`).
    pub fn tone(&self, name: &str) -> Option<Tone> {
        self.severity
            .all()
            .into_iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, t)| t)
    }
}

/// Tokens in device pixels for one PPI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScaledTokens {
    pub metrics: Metrics,
    pub radius_small: i32,
    pub radius_medium: i32,
    pub focus_ring_width: i32,
    pub ppi: i32,
}

fn hex(v: u32) -> Color {
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Of two surfaces the one text/icons must read on: the one the
/// contrast is lower against a mid gray (so a color reading on it reads on
/// both in practice).
fn face_or_surface_worst(surface: Color, face: Color) -> Color {
    // The luminance extremes bound the contrast of anything between them:
    // the surface farther from the text side is the harder one.
    let dark = super::design::relative_luminance(surface) < 0.18;
    let (ls, lf) = (
        super::design::relative_luminance(surface),
        super::design::relative_luminance(face),
    );
    if dark {
        if ls > lf { surface } else { face }
    } else if ls < lf {
        surface
    } else {
        face
    }
}

// ---------------------------------------------------------------------------
// The shared state
// ---------------------------------------------------------------------------

type Handler = Box<dyn FnMut(&mut App, &DesignTokens)>;

struct State {
    appearance: Appearance,
    cache: Option<(Key, Rc<DesignTokens>)>,
    handlers: Vec<Handler>,
    hooked: bool,
    generation: u64,
}

struct Key {
    style: Option<Rc<Style>>,
    hc: bool,
    dark: bool,
    appearance: Appearance,
    reduced: bool,
    touch: bool,
}

impl PartialEq for Key {
    fn eq(&self, o: &Key) -> bool {
        let same = match (&self.style, &o.style) {
            (None, None) => true,
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            _ => false,
        };
        same && self.touch == o.touch
            && self.hc == o.hc
            && self.dark == o.dark
            && self.reduced == o.reduced
            && self.appearance == o.appearance
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State { appearance: Appearance::default(), cache: None, handlers: Vec::new(), hooked: false, generation: 0 });
}

fn key_of(appearance: &Appearance) -> Key {
    Key {
        style: StyleManager::active_style(),
        hc: StyleManager::high_contrast_active(),
        dark: super::is_dark(),
        appearance: appearance.clone(),
        reduced: crate::utils::reduced_motion(),
        touch: touch(),
    }
}

fn derive(key: &Key) -> Rc<DesignTokens> {
    Rc::new(match &key.style {
        Some(s) => DesignTokens::from_style(s, key.hc, &key.appearance),
        None => DesignTokens::from_style(&native_style(key.dark), key.hc, &key.appearance),
    })
}

/// The platform's colors as a style (for tokens when no style is active).
fn native_style(dark: bool) -> Style {
    if dark {
        super::builtin_dark()
    } else {
        Style::new("Native", false)
    }
}

/// The tokens for the active style, density and appearance (cached; cheap).
pub fn current() -> Rc<DesignTokens> {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let key = key_of(&s.appearance);
        if let Some((k, t)) = &s.cache
            && *k == key
        {
            return t.clone();
        }
        let fresh = derive(&key);
        s.cache = Some((key, fresh.clone()));
        s.generation += 1;
        fresh
    })
}

/// Bumps whenever [`current`] re-derived: a control can cache by it.
pub fn generation() -> u64 {
    let _ = current();
    STATE.with(|s| s.borrow().generation)
}

/// The tokens for `style` at the current appearance (a preview of another theme).
pub fn for_style(style: &Style) -> DesignTokens {
    DesignTokens::from_style(style, false, &appearance())
}

/// The current appearance settings.
pub fn appearance() -> Appearance {
    STATE.with(|s| s.borrow().appearance.clone())
}

/// The current density.
pub fn density() -> Density {
    STATE.with(|s| s.borrow().appearance.density)
}

/// Sets the density and runs the handlers (a no-op when unchanged).
pub fn set_density(app: &mut App, d: Density) {
    let mut a = appearance();
    a.density = d;
    set_appearance(app, a);
}

/// Sets the appearance and runs the handlers if it changed.
pub fn set_appearance(app: &mut App, a: Appearance) {
    let changed = STATE.with(|s| {
        let mut s = s.borrow_mut();
        let changed = s.appearance != a;
        s.appearance = a;
        changed
    });
    if changed {
        notify(app);
    }
}

/// The UI font size in points for text with no size of its own, when the
/// program opted into the tokens' chrome and the user picked a UI font size.
pub fn ui_font_pt() -> Option<i32> {
    if !chrome() {
        return None;
    }
    STATE
        .with(|s| s.borrow().appearance.ui_font_px)
        .map(|px| (px.clamp(10, 16) * 3 + 2) / 4)
}

thread_local! {
    static CHROME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TOUCH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static CELL_ROWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Marks the host as a character grid (the terminal widgetset): a row of a list, a tab strip or a tool bar is one
/// text row high even with the Material look, instead of 40 dp.
pub fn set_cell_rows(on: bool) {
    CELL_ROWS.with(|c| c.set(on));
}

/// Whether [`set_cell_rows`] is on.
pub fn cell_rows() -> bool {
    CELL_ROWS.with(|c| c.get())
}

/// Marks the host as touch-first (a phone or tablet: no pointer hover, fingers
/// for input).  With a style whose `[design] Look = material` the drawn
/// controls then get Material 48 dp hit targets and rows; desktops keep the
/// compact sizes.  The Skia widgetset's owner calls it when its host has no
/// multiple windows; the tokens are re-derived on the next [`current`].
pub fn set_touch(on: bool) {
    TOUCH.with(|c| c.set(on));
}

/// Whether [`set_touch`] is on.
pub fn touch() -> bool {
    TOUCH.with(|c| c.get())
}

/// Whether the active style asks for the Material 3 look of the drawn controls
/// (`[design] Look = material`) and the program opted into the chrome
/// ([`set_chrome`]).  Controls of the classic widgetsets never ask.
pub fn material_look() -> bool {
    chrome()
        && !StyleManager::high_contrast_active()
        && StyleManager::active_style().is_some_and(|s| {
            s.design_value("Look")
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("material"))
        })
}

/// Opts the program into the tokens' chrome on the widgetsets' own widgets
/// (GTK CSS accent, radius and density, the styled tooltip, overlay scroll
/// bars).  The IDE sets it; other programs keep the platform's look.
pub fn set_chrome(on: bool) {
    CHROME.with(|c| c.set(on));
}

/// Whether [`set_chrome`] opted in.
pub fn chrome() -> bool {
    CHROME.with(|c| c.get())
}

/// Sets the appearance without running handlers (startup, before any UI).
pub fn set_appearance_quiet(a: Appearance) {
    STATE.with(|s| s.borrow_mut().appearance = a);
}

/// Adds a handler run after the density or appearance changed and after a
/// style switch (the tokens passed are the new ones).
pub fn on_tokens_changed(f: impl FnMut(&mut App, &DesignTokens) + 'static) {
    let hook = STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.handlers.push(Box::new(f));
        !std::mem::replace(&mut s.hooked, true)
    });
    if hook {
        StyleManager::on_style_changed(|app, _| notify(app));
    }
}

/// Removes every handler (tests).
pub fn clear_tokens_handlers() {
    STATE.with(|s| s.borrow_mut().handlers.clear());
}

/// Runs the handlers with the current tokens.
pub fn notify(app: &mut App) {
    let t = current();
    let mut hs = STATE.with(|s| std::mem::take(&mut s.borrow_mut().handlers));
    for h in &mut hs {
        h(app, &t);
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        hs.append(&mut s.handlers);
        s.handlers = hs;
    });
    app.request_paint();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles() -> Vec<(String, Style, bool)> {
        let mut v = vec![
            ("light".to_string(), Style::new("Native", false), false),
            ("dark".to_string(), super::super::builtin_dark(), false),
        ];
        // High contrast black (the fallback palette used without a system one).
        let mut hc = Style::new("HC", true);
        for s in <SystemColor as crate::types::EnumValue>::ALL
            .iter()
            .copied()
        {
            let c = match s {
                SystemColor::Window
                | SystemColor::BtnFace
                | SystemColor::Form
                | SystemColor::Menu
                | SystemColor::MenuBar => 0x000000,
                SystemColor::Highlight | SystemColor::MenuHighlight | SystemColor::Accent => {
                    0x1AEBFF
                }
                SystemColor::HighlightText => 0x000000,
                SystemColor::GrayText => 0x3FF23F,
                _ => 0xFFFFFF,
            };
            hc.palette.set(s, Some(hex(c)));
        }
        v.push(("high contrast".to_string(), hc, true));
        #[cfg(feature = "styles-bundled")]
        for st in super::super::bundled::register_all() {
            v.push((st.name.clone(), (*st).clone(), false));
        }
        v
    }

    #[test]
    fn comfortable_is_never_smaller_than_compact() {
        assert!(
            Density::Comfortable
                .metrics()
                .at_least(&Density::Compact.metrics())
        );
        assert!(
            !Density::Compact
                .metrics()
                .at_least(&Density::Comfortable.metrics())
        );
        assert_eq!(Density::default(), Density::Compact);
        assert_eq!(Density::parse(" comfortable "), Some(Density::Comfortable));
    }

    #[test]
    fn the_spec_table() {
        let c = Density::Compact.metrics();
        assert_eq!(
            (
                c.row_height,
                c.control_height,
                c.tab_height,
                c.toolbar_button,
                c.icon_size,
                c.status_bar_height
            ),
            (20, 22, 24, 22, 16, 20)
        );
        let r = Density::Comfortable.metrics();
        assert_eq!(
            (
                r.row_height,
                r.control_height,
                r.tab_height,
                r.toolbar_button,
                r.icon_size,
                r.status_bar_height
            ),
            (26, 28, 32, 30, 18, 24)
        );
        assert_eq!(
            [space(1), space(2), space(3), space(4), space(5)],
            [2, 4, 8, 12, 16]
        );
    }

    #[test]
    fn sizes_scale_with_the_dpi() {
        let m = Density::Compact.metrics();
        assert_eq!(m.scaled(96), m);
        assert_eq!(m.scaled(144).row_height, 30);
        assert_eq!(m.scaled(192).tab_height, 48);
        assert!(m.scaled(120).scrollbar >= m.scrollbar);
        let t = DesignTokens::from_style(&Style::new("x", false), false, &Appearance::default());
        assert_eq!(t.scaled(144).radius_medium, 9);
        assert_eq!(t.scaled(48).focus_ring_width, 1);
        assert!(t.focus_ring_width >= 2);
    }

    #[test]
    fn token_pairs_have_contrast_in_every_builtin_style() {
        for (name, st, hc) in styles() {
            for density in Density::ALL {
                let t = DesignTokens::from_style(
                    &st,
                    hc,
                    &Appearance {
                        density,
                        ..Appearance::default()
                    },
                );
                let check = |what: &str, a: Color, b: Color, min: f64| {
                    let r = contrast_ratio(a, b);
                    assert!(r >= min, "{name}: {what} {r:.2} < {min}");
                };
                for acc in [t.accent, t.accent_hover, t.accent_pressed] {
                    check("on_accent/accent", t.on_accent, acc, 4.5);
                }
                for back in [t.surface, t.face] {
                    check("accent_text", t.accent_text, back, 4.5);
                    check("focus ring", t.focus_ring, back, 3.0);
                    check("text", t.text, back, 4.5);
                    check("text_muted", t.text_muted, back, 4.5);
                    for (n, tone) in t.severity.all() {
                        check(&format!("{n} text"), tone.text, back, 4.5);
                        check(&format!("{n} icon"), tone.icon, back, 3.0);
                    }
                }
                for (n, tone) in t.severity.all() {
                    check(
                        &format!("{n} text on tint"),
                        tone.text,
                        tone.background,
                        4.5,
                    );
                }
                // The selected unfocused row keeps its text readable.
                check("text on accent_subtle", t.text, t.accent_subtle, 4.5);
                check("tab indicator", t.tab_indicator, t.face, 3.0);
                check("progress", t.progress, t.surface, 3.0);
            }
        }
    }

    /// The states the drawn controls paint (hover, pressed, checked, selected,
    /// disabled) keep their text readable (4.5:1) and their icons / lines
    /// visible (3:1) in every built-in and bundled style.
    #[test]
    fn state_pairs_have_contrast_in_every_builtin_style() {
        for (name, st, hc) in styles() {
            if hc {
                continue; // High contrast paints system colors only (no tokens).
            }
            for density in Density::ALL {
                let t = DesignTokens::from_style(
                    &st,
                    hc,
                    &Appearance {
                        density,
                        ..Appearance::default()
                    },
                );
                let check = |what: &str, a: Color, b: Color, min: f64| {
                    let r = contrast_ratio(a, b);
                    assert!(r >= min, "{name}/{density:?}: {what} {r:.2} < {min}");
                };
                // Hover: a tool button / row tint carries text and muted text.
                check("text on hover", t.text, t.hover, 4.5);
                check("accent_text on hover", t.accent_text, t.hover, 3.0);
                // Checked: the faint accent behind an accent icon (3:1) and text (4.5:1).
                check(
                    "accent_text (checked icon) on accent_subtle",
                    t.accent_text,
                    t.accent_subtle,
                    3.0,
                );
                check("text on accent_subtle", t.text, t.accent_subtle, 4.5);
                // Pressed: a quarter of the way to the accent.
                let pressed = crate::graphics::blend_colors(t.accent_subtle, t.accent, 0.25);
                check("text on pressed", t.text, pressed, 4.5);
                // Selected rows: focused (accent) and unfocused (accent_subtle + 2 px accent bar).
                for acc in [t.accent, t.accent_hover, t.accent_pressed] {
                    check("on_accent on selected/default", t.on_accent, acc, 4.5);
                }
                check("accent bar on subtle", t.accent, t.accent_subtle, 1.0);
                // Hairlines and focus rings on both surfaces; thumbs and fills against them.
                for back in [t.surface, t.face] {
                    check("focus ring", t.focus_ring, back, 3.0);
                    check("accent thumb/fill", t.accent, back, 1.5);
                    check("text_muted thumb", t.text_muted, back, 3.0);
                }
                // Disabled text is exempt from the contrast rules, but the muted
                // text of a disabled control must not vanish on hover either.
                check("text_muted on hover", t.text_muted, t.hover, 3.0);
            }
        }
    }

    #[test]
    fn motion_follows_the_appearance() {
        let st = Style::new("x", false);
        let on = DesignTokens::from_style(
            &st,
            false,
            &Appearance {
                follow_system_motion: false,
                ..Appearance::default()
            },
        );
        assert_eq!(
            (
                on.motion.fast,
                on.motion.normal,
                on.motion.slow,
                on.motion.tooltip_delay
            ),
            (90, 140, 220, 400)
        );
        let off = DesignTokens::from_style(
            &st,
            false,
            &Appearance {
                animations: false,
                ..Appearance::default()
            },
        );
        assert!(!off.motion.enabled());
        assert_eq!(off.motion.tooltip_delay, 400);
        let hc = DesignTokens::from_style(
            &st,
            true,
            &Appearance {
                follow_system_motion: false,
                ..Appearance::default()
            },
        );
        assert_eq!(hc.motion.normal, 0);
    }

    #[test]
    fn overrides_are_clamped_and_easing_is_monotone() {
        let st = Style::new("x", false);
        let t = DesignTokens::from_style(
            &st,
            false,
            &Appearance {
                ui_font_px: Some(40),
                icon_size: Some(20),
                ..Appearance::default()
            },
        );
        assert_eq!((t.metrics.font_ui, t.metrics.icon_size), (16, 20));
        for e in [Ease::Standard, Ease::Decelerate, Ease::Accelerate] {
            let mut prev = -1.0;
            for i in 0..=20 {
                let v = e.apply(f64::from(i) / 20.0);
                assert!(v >= prev);
                prev = v;
            }
            assert!((e.apply(1.0) - 1.0).abs() < 1e-9 && e.apply(0.0).abs() < 1e-9);
        }
    }

    #[test]
    fn current_follows_density_changes() {
        let d0 = current().metrics.row_height;
        assert_eq!(d0, 20);
        set_appearance_quiet(Appearance {
            density: Density::Comfortable,
            ..Appearance::default()
        });
        assert_eq!(current().metrics.row_height, 26);
        set_appearance_quiet(Appearance::default());
        assert_eq!(current().metrics.row_height, 20);
    }

    #[test]
    fn reduced_effects_drop_the_shadows_and_a_bigger_font_grows_the_rows() {
        let st = Style::new("x", false);
        let plain = DesignTokens::from_style(&st, false, &Appearance::default());
        assert!(plain.shadows.popup.alpha > 0);
        let flat = DesignTokens::from_style(
            &st,
            false,
            &Appearance {
                reduce_effects: true,
                ..Appearance::default()
            },
        );
        assert_eq!(
            (
                flat.shadows.tooltip.alpha,
                flat.shadows.popup.alpha,
                flat.shadows.form.alpha
            ),
            (0, 0, 0)
        );
        let big = DesignTokens::from_style(
            &st,
            false,
            &Appearance {
                ui_font_px: Some(14),
                ..Appearance::default()
            },
        );
        assert_eq!(big.metrics.row_height, plain.metrics.row_height + 2);
        // A smaller font never makes the rows tighter than the density's.
        let small = DesignTokens::from_style(
            &st,
            false,
            &Appearance {
                ui_font_px: Some(10),
                ..Appearance::default()
            },
        );
        assert_eq!(small.metrics.row_height, plain.metrics.row_height);
    }

    #[test]
    fn the_chrome_flag_gates_the_font_override() {
        set_chrome(false);
        set_appearance_quiet(Appearance {
            ui_font_px: Some(14),
            ..Appearance::default()
        });
        assert_eq!(ui_font_pt(), None);
        set_chrome(true);
        assert_eq!(ui_font_pt(), Some(11));
        set_chrome(false);
        set_appearance_quiet(Appearance::default());
    }
}
