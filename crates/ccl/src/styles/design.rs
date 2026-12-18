//! Designing styles: WCAG contrast ratios, the text/background pairs a
//! style should keep readable ([`check_contrast`]), whole palettes derived
//! from one accent color ([`derive_from_accent`]) and the light or dark
//! counterpart of a style ([`counterpart`]).  The IDE's Style Designer is
//! made of these; a program's own theme editor can use them too.
//!
//! ```
//! use ccl::styles::design::{check_contrast, derive_from_accent};
//! use ccl::types::Color;
//! let st = derive_from_accent("Ocean Dark", Color::Rgb(0, 120, 212), true);
//! assert!(check_contrast(&st).iter().all(|c| c.passes()));
//! ```

use super::Style;
use crate::types::{Color, SystemColor};

/// The WCAG 2 AA minimum for body text (4.5:1).
pub const AA_TEXT: f64 = 4.5;
/// The WCAG 2 AA minimum for large text and user interface parts (3:1).
pub const AA_LARGE: f64 = 3.0;
/// The WCAG 2 AAA minimum for body text (7:1).
pub const AAA_TEXT: f64 = 7.0;

/// A color of a style: one of its system colors or a named color
/// (`Accent`, `Link`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StyleSlot {
    System(SystemColor),
    Named(&'static str),
}

impl StyleSlot {
    /// The key in a `.ccls` file (`clWindow`, `Accent`).
    pub fn key(self) -> &'static str {
        use crate::types::EnumValue;
        match self {
            StyleSlot::System(s) => s.ident(),
            StyleSlot::Named(n) => n,
        }
    }
    /// The color `style` gives it (`None`: the platform's, or no such
    /// named color).
    pub fn get(self, style: &Style) -> Option<Color> {
        match self {
            StyleSlot::System(s) => style.color(s),
            StyleSlot::Named(n) => style.named_color(n),
        }
    }
    /// Sets (`Some`) or clears the color in `style`.
    pub fn set(self, style: &mut Style, c: Option<Color>) {
        match (self, c) {
            (StyleSlot::System(s), c) => style.set_color(s, c),
            (StyleSlot::Named(n), Some(c)) => style.set_named_color(n, c),
            (StyleSlot::Named(n), None) => style.named.retain(|(k, _)| !k.eq_ignore_ascii_case(n)),
        }
    }
    /// The color it paints with in `style`: its own, else what stands in
    /// for it (the platform's light default, the built-in dark palette for
    /// a dark style, `clAccent` for `Accent`...).
    pub fn resolve(self, style: &Style) -> Color {
        if let Some(c) = self.get(style) {
            return rgb_of(c);
        }
        match self {
            StyleSlot::System(s) => fallback(style, s),
            StyleSlot::Named(n) => match n.to_ascii_lowercase().as_str() {
                "accent" => StyleSlot::System(SystemColor::Accent).resolve(style),
                "accenttext" => best_text(StyleSlot::Named("Accent").resolve(style)),
                "link" => StyleSlot::System(SystemColor::HotLight).resolve(style),
                "border" => StyleSlot::System(SystemColor::BtnShadow).resolve(style),
                "hoverbackground" => crate::graphics::blend_colors(
                    fallback(style, SystemColor::BtnFace),
                    fallback(style, SystemColor::BtnText),
                    0.06,
                ),
                "pressedbackground" => crate::graphics::blend_colors(
                    fallback(style, SystemColor::BtnFace),
                    fallback(style, SystemColor::BtnText),
                    0.11,
                ),
                "selectedinactive" => crate::graphics::blend_colors(
                    fallback(style, SystemColor::Window),
                    fallback(style, SystemColor::WindowText),
                    0.12,
                ),
                _ => fallback(style, SystemColor::WindowText),
            },
        }
    }
}

fn rgb_of(c: Color) -> Color {
    let (r, g, b) = match c {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::System(s) => {
            let v = s.default_rgb();
            ((v >> 16) as u8, (v >> 8) as u8, v as u8)
        }
    };
    Color::Rgb(r, g, b)
}

/// A system color `style` leaves to the platform.
fn fallback(style: &Style, s: SystemColor) -> Color {
    if let Some(c) = style.color(s) {
        return rgb_of(c);
    }
    if style.dark
        && let Some(c) = super::builtin_dark().color(s)
    {
        return rgb_of(c);
    }
    rgb_of(Color::System(s))
}

// ---------------------------------------------------------------------------
// Contrast
// ---------------------------------------------------------------------------

/// The WCAG relative luminance of a color (0 black ..= 1 white; system
/// colors as their light default).
pub fn relative_luminance(c: Color) -> f64 {
    let Color::Rgb(r, g, b) = rgb_of(c) else {
        unreachable!()
    };
    let lin = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// The WCAG contrast ratio of two colors (1 ..= 21).
pub fn contrast_ratio(a: Color, b: Color) -> f64 {
    let (la, lb) = (relative_luminance(a), relative_luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// Black or white, whichever reads better on `back`.
pub fn best_text(back: Color) -> Color {
    if contrast_ratio(Color::Rgb(0, 0, 0), back) >= contrast_ratio(Color::Rgb(255, 255, 255), back)
    {
        Color::Rgb(0, 0, 0)
    } else {
        Color::Rgb(255, 255, 255)
    }
}

/// A text (or user interface part) color on a background color that a
/// style should keep readable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastPair {
    /// What it is about (`Window text`).
    pub label: &'static str,
    pub fore: StyleSlot,
    pub back: StyleSlot,
    /// The ratio it needs (`AA_TEXT`, `AA_LARGE`).
    pub min: f64,
}

/// The pairs [`check_contrast`] measures.
pub const CONTRAST_PAIRS: &[ContrastPair] = {
    use StyleSlot::{Named as N, System as Y};
    use SystemColor as S;
    &[
        ContrastPair {
            label: "Window text",
            fore: Y(S::WindowText),
            back: Y(S::Window),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Button text",
            fore: Y(S::BtnText),
            back: Y(S::BtnFace),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Text on the form",
            fore: Y(S::WindowText),
            back: Y(S::Form),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Selected text",
            fore: Y(S::HighlightText),
            back: Y(S::Highlight),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Menu text",
            fore: Y(S::MenuText),
            back: Y(S::Menu),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Highlighted menu item",
            fore: Y(S::MenuText),
            back: Y(S::MenuHighlight),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Hint text",
            fore: Y(S::InfoText),
            back: Y(S::InfoBk),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Title bar text",
            fore: Y(S::CaptionText),
            back: Y(S::ActiveCaption),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Links",
            fore: N("Link"),
            back: Y(S::Window),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Hot-tracked items",
            fore: Y(S::HotLight),
            back: Y(S::Window),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Text on the accent",
            fore: N("AccentText"),
            back: N("Accent"),
            min: AA_TEXT,
        },
        ContrastPair {
            label: "Accent on the window (focus, toggles)",
            fore: N("Accent"),
            back: Y(S::Window),
            min: AA_LARGE,
        },
        ContrastPair {
            label: "Disabled text",
            fore: Y(S::GrayText),
            back: Y(S::BtnFace),
            min: AA_LARGE,
        },
    ]
};

/// One measured [`ContrastPair`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastCheck {
    pub pair: ContrastPair,
    pub fore: Color,
    pub back: Color,
    pub ratio: f64,
}

impl ContrastCheck {
    /// Whether the pair reaches its minimum.
    pub fn passes(&self) -> bool {
        self.ratio + 1e-9 >= self.pair.min
    }
    /// `4.62:1`.
    pub fn ratio_text(&self) -> String {
        format!("{:.2}:1", self.ratio)
    }
    /// `AAA`, `AA`, `AA large` or `fails` (for text pairs).
    pub fn grade(&self) -> &'static str {
        if self.ratio >= AAA_TEXT {
            "AAA"
        } else if self.ratio >= AA_TEXT {
            "AA"
        } else if self.ratio >= AA_LARGE {
            "AA large"
        } else {
            "fails"
        }
    }
}

/// Measures every [`CONTRAST_PAIRS`] pair in `style`.
pub fn check_contrast(style: &Style) -> Vec<ContrastCheck> {
    CONTRAST_PAIRS
        .iter()
        .map(|p| {
            let (fore, back) = (p.fore.resolve(style), p.back.resolve(style));
            ContrastCheck {
                pair: *p,
                fore,
                back,
                ratio: contrast_ratio(fore, back),
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Deriving a palette
// ---------------------------------------------------------------------------

/// `(hue 0..360, saturation 0..=1, lightness 0..=1)` of a color.
pub fn to_hsl(c: Color) -> (f64, f64, f64) {
    let Color::Rgb(r, g, b) = rgb_of(c) else {
        unreachable!()
    };
    let (r, g, b) = (
        f64::from(r) / 255.0,
        f64::from(g) / 255.0,
        f64::from(b) / 255.0,
    );
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-12 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

/// The color of `(hue, saturation, lightness)` (see [`to_hsl`]).
pub fn from_hsl(h: f64, s: f64, l: f64) -> Color {
    let (s, l) = (s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    let to = |v: f64| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    if s <= 0.0 {
        return Color::Rgb(to(l), to(l), to(l));
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let h = h.rem_euclid(360.0) / 360.0;
    let hue = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    Color::Rgb(to(hue(h + 1.0 / 3.0)), to(hue(h)), to(hue(h - 1.0 / 3.0)))
}

/// `c` with its lightness moved (hue and saturation kept) until its
/// contrast with `against` reaches `min`: darker on a light background,
/// lighter on a dark one.  Black or white when even that is not enough.
pub fn ensure_contrast(c: Color, against: Color, min: f64) -> Color {
    let c = rgb_of(c);
    if contrast_ratio(c, against) >= min {
        return c;
    }
    let darken = relative_luminance(against) > 0.18;
    let (h, s, mut l) = to_hsl(c);
    for _ in 0..200 {
        l += if darken { -0.005 } else { 0.005 };
        if !(0.0..=1.0).contains(&l) {
            break;
        }
        let n = from_hsl(h, s, l);
        if contrast_ratio(n, against) >= min {
            return n;
        }
    }
    if darken {
        Color::Rgb(0, 0, 0)
    } else {
        Color::Rgb(255, 255, 255)
    }
}

/// A whole light (`dark == false`) or dark palette made from one accent
/// color: neutral surfaces with a trace of its hue, text, borders, the
/// selection and links in shades of it that keep every
/// [`CONTRAST_PAIRS`] pair readable, plus the usual named colors
/// (`Accent`, `AccentText`, `Link`, `HoverBackground`, `Error`...) and
/// design values.
pub fn derive_from_accent(name: &str, accent: Color, dark: bool) -> Style {
    use SystemColor as S;
    let accent = rgb_of(accent);
    let (h, s, l) = to_hsl(accent);
    // The surfaces: grays with a trace of the accent's hue.
    let ns = (s * 0.10).min(0.07);
    let n = |l: f64| from_hsl(h, ns, l);
    let mix = crate::graphics::blend_colors;
    let mut st = Style::new(name, dark);
    st.description = format!("Derived from the accent color {}", super::hex(accent));
    let white = Color::Rgb(255, 255, 255);
    let set = |st: &mut Style, s: S, c: Color| st.set_color(s, Some(c));
    if !dark {
        let (window, face, text) = (white, n(0.953), n(0.10));
        let gray = ensure_contrast(n(0.45), face, AA_LARGE + 0.2);
        let accent_ui = ensure_contrast(accent, face, AA_LARGE + 0.1);
        let highlight = ensure_contrast(from_hsl(h, s, l.min(0.5)), white, AA_TEXT + 0.1);
        let hot = ensure_contrast(accent, face, AA_TEXT + 0.1);
        for (k, c) in [
            (S::Window, window),
            (S::WindowText, text),
            (S::BtnFace, face),
            (S::Form, face),
            (S::BtnText, text),
            (S::BtnShadow, n(0.80)),
            (S::BtnHighlight, white),
            (S::Light3D, n(0.985)),
            (S::DkShadow3D, n(0.55)),
            (S::WindowFrame, n(0.78)),
            (S::ActiveBorder, n(0.85)),
            (S::InactiveBorder, n(0.90)),
            (S::Highlight, highlight),
            (S::HighlightText, white),
            (S::GrayText, gray),
            (S::InfoBk, n(0.985)),
            (S::InfoText, text),
            (S::Menu, n(0.985)),
            (S::MenuText, text),
            (S::MenuBar, face),
            (S::MenuHighlight, mix(n(0.985), accent_ui, 0.14)),
            (S::ScrollBar, n(0.94)),
            (S::Background, n(0.30)),
            (S::AppWorkSpace, n(0.91)),
            (S::ActiveCaption, face),
            (S::GradientActiveCaption, face),
            (S::CaptionText, text),
            (S::InactiveCaption, n(0.93)),
            (S::GradientInactiveCaption, n(0.93)),
            (
                S::InactiveCaptionText,
                ensure_contrast(n(0.45), n(0.93), AA_TEXT),
            ),
            (S::HotLight, hot),
            (S::Accent, accent_ui),
        ] {
            set(&mut st, k, c);
        }
        for (k, c) in [
            ("Accent", accent_ui),
            ("AccentText", best_text(accent_ui)),
            ("Border", n(0.80)),
            ("HoverBackground", mix(face, text, 0.06)),
            ("PressedBackground", mix(face, text, 0.11)),
            ("SelectedInactive", n(0.88)),
            ("Link", hot),
            ("Error", Color::Rgb(0xC4, 0x2B, 0x1C)),
            ("Warning", Color::Rgb(0x9D, 0x5D, 0x00)),
            ("Success", Color::Rgb(0x0F, 0x7B, 0x0F)),
        ] {
            st.set_named_color(k, c);
        }
    } else {
        let (window, face, text) = (n(0.098), n(0.125), white);
        let gray = ensure_contrast(n(0.56), face, AA_LARGE + 0.2);
        let accent_ui = ensure_contrast(from_hsl(h, s, l.max(0.62)), face, AA_TEXT + 0.1);
        let highlight = ensure_contrast(from_hsl(h, s, l.min(0.42)), white, AA_TEXT + 0.1);
        let hot = ensure_contrast(from_hsl(h, s, l.max(0.72)), face, AA_TEXT + 1.5);
        for (k, c) in [
            (S::Window, window),
            (S::WindowText, text),
            (S::BtnFace, face),
            (S::Form, face),
            (S::BtnText, text),
            (S::BtnShadow, n(0.27)),
            (S::BtnHighlight, n(0.235)),
            (S::Light3D, n(0.18)),
            (S::DkShadow3D, Color::Rgb(0, 0, 0)),
            (S::WindowFrame, n(0.235)),
            (S::ActiveBorder, n(0.235)),
            (S::InactiveBorder, n(0.17)),
            (S::Highlight, highlight),
            (S::HighlightText, white),
            (S::GrayText, gray),
            (S::InfoBk, n(0.17)),
            (S::InfoText, text),
            (S::Menu, n(0.17)),
            (S::MenuText, text),
            (S::MenuBar, face),
            (S::MenuHighlight, n(0.24)),
            (S::ScrollBar, n(0.17)),
            (S::Background, Color::Rgb(0, 0, 0)),
            (S::AppWorkSpace, n(0.11)),
            (S::ActiveCaption, face),
            (S::GradientActiveCaption, face),
            (S::CaptionText, text),
            (S::InactiveCaption, n(0.17)),
            (S::GradientInactiveCaption, n(0.17)),
            (
                S::InactiveCaptionText,
                ensure_contrast(n(0.62), n(0.17), AA_TEXT),
            ),
            (S::HotLight, hot),
            (S::Accent, accent_ui),
        ] {
            set(&mut st, k, c);
        }
        for (k, c) in [
            ("Accent", accent_ui),
            ("AccentText", best_text(accent_ui)),
            ("Border", n(0.235)),
            ("HoverBackground", mix(face, white, 0.06)),
            ("PressedBackground", mix(face, white, 0.10)),
            ("SelectedInactive", n(0.23)),
            ("Link", hot),
            ("Error", Color::Rgb(0xFF, 0x99, 0xA4)),
            ("Warning", Color::Rgb(0xFC, 0xE1, 0x00)),
            ("Success", Color::Rgb(0x6C, 0xCB, 0x5F)),
        ] {
            st.set_named_color(k, c);
        }
    }
    for (k, v) in [
        ("CornerRadius", "4"),
        ("FocusRingWidth", "2"),
        ("Padding", "8"),
    ] {
        st.set_design_value(k, Some(v));
    }
    st
}

/// The accent color of `style`: its `Accent`, else `clAccent`, else
/// `clHighlight`.
pub fn accent_of(style: &Style) -> Color {
    style
        .named_color("Accent")
        .or_else(|| style.color(SystemColor::Accent))
        .or_else(|| style.color(SystemColor::Highlight))
        .map(rgb_of)
        .unwrap_or(Color::Rgb(0x00, 0x78, 0xD4))
}

/// `Ocean Light` for `Ocean Dark` and back; `Ocean Dark` for `Ocean`.
pub fn counterpart_name(name: &str, dark: bool) -> String {
    let (from, to) = if dark {
        ("Dark", "Light")
    } else {
        ("Light", "Dark")
    };
    if let Some(i) = name.rfind(from) {
        return format!("{}{to}{}", &name[..i], &name[i + from.len()..]);
    }
    format!("{name} {to}")
}

/// The dark counterpart of a light style (and the light one of a dark
/// style): a palette derived from its accent color, its design values
/// and description kept.
pub fn counterpart(style: &Style) -> Style {
    let mut st = derive_from_accent(
        &counterpart_name(&style.name, style.dark),
        accent_of(style),
        !style.dark,
    );
    if !style.description.is_empty() {
        st.description = style.description.clone();
    }
    st.design = style.design.clone();
    st
}
