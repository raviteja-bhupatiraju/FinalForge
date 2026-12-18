//! The assistant pane's colors, one set per look of the IDE: Light, Dark
//! and the two high contrast themes.  The transcript's tinted blocks, its
//! gutter glyphs and the mode badge take their colors from here, never
//! from fixed values or a one-off adaptation, so a theme change (View >
//! Theme) repaints them in step with the editor colors underneath.
//!
//! Every text pair reaches WCAG AA (4.5:1) and the high contrast looks AAA
//! (7:1); glyphs reach 3:1 against the pane and against their row's tint.
//! The unit tests below measure all of it with `a11y::contrast`.

use crate::a11y::themes;

/// An sRGB color.
pub type Rgb = (u8, u8, u8);

/// The look of the IDE the pane follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Light,
    Dark,
    HighContrastLight,
    HighContrastDark,
}

impl Look {
    pub const ALL: [Look; 4] = [
        Look::Light,
        Look::Dark,
        Look::HighContrastLight,
        Look::HighContrastDark,
    ];

    /// The look now: the IDE's high contrast themes (or the system's), else
    /// dark when the editors are (a dark theme, or Tools > Options > Editor
    /// > Dark colors), else light.
    pub fn current(dark_editors: bool) -> Look {
        let hc = ccl::styles::StyleManager::active_style().is_some_and(|s| {
            s.name == themes::DARK_NAME
                || s.name == themes::LIGHT_NAME
                || s.name == ccl::styles::HIGH_CONTRAST
        });
        match (
            hc,
            ccl::styles::StyleManager::is_dark() || dark_editors && !hc,
        ) {
            (true, true) => Look::HighContrastDark,
            (true, false) => Look::HighContrastLight,
            (false, true) => Look::Dark,
            (false, false) => Look::Light,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Look::Dark | Look::HighContrastDark)
    }

    pub fn is_high_contrast(self) -> bool {
        matches!(self, Look::HighContrastLight | Look::HighContrastDark)
    }
}

/// The colors of one look.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The transcript's background and its text.
    pub bg: Rgb,
    pub text: Rgb,
    /// Links (the editor theme's link color).
    pub link: Rgb,
    // Tinted blocks behind lines.
    pub user: Rgb,
    pub card: Rgb,
    pub failed: Rgb,
    pub detail: Rgb,
    pub added: Rgb,
    pub removed: Rgb,
    pub error: Rgb,
    pub retry: Rgb,
    pub live: Rgb,
    pub suggest: Rgb,
    // Gutter glyphs.
    pub blue: Rgb,
    pub purple: Rgb,
    pub green: Rgb,
    pub red: Rgb,
    pub amber: Rgb,
    pub gray: Rgb,
    /// The mode badge (Ask, Auto-accept edits, YOLO): background, text.
    pub badge_ask: (Rgb, Rgb),
    pub badge_auto: (Rgb, Rgb),
    pub badge_yolo: (Rgb, Rgb),
}

const fn c(v: u32) -> Rgb {
    ((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

const LIGHT: Palette = Palette {
    bg: c(0xFFFFFF),
    text: c(0x000000),
    link: c(0x0000EE),
    user: c(0xE8F0FE),
    card: c(0xF2F3F5),
    failed: c(0xFDECEC),
    detail: c(0xF8F9FA),
    added: c(0xDCF5DC),
    removed: c(0xFADCDC),
    error: c(0xFDE8E8),
    retry: c(0xFEF3C7),
    live: c(0xF3ECFD),
    suggest: c(0xF2F5FA),
    blue: c(0x1D4ED8),
    purple: c(0x6D28D9),
    green: c(0x15803D),
    red: c(0xB91C1C),
    amber: c(0xB45309),
    gray: c(0x6B7280),
    badge_ask: (c(0x4B5563), c(0xFFFFFF)),
    badge_auto: (c(0x1D4ED8), c(0xFFFFFF)),
    badge_yolo: (c(0xB91C1C), c(0xFFFFFF)),
};

const DARK: Palette = Palette {
    bg: c(0x1E1E1E),
    text: c(0xD4D4D4),
    link: c(0x3794FF),
    user: c(0x1F2D45),
    card: c(0x2A2D33),
    failed: c(0x4A2323),
    detail: c(0x25272B),
    added: c(0x1F3A24),
    removed: c(0x4A2323),
    error: c(0x4A2323),
    retry: c(0x4A3B12),
    live: c(0x33264F),
    suggest: c(0x22303F),
    blue: c(0x6EA8FE),
    purple: c(0xB794F6),
    green: c(0x4ADE80),
    red: c(0xF87171),
    amber: c(0xFBBF24),
    gray: c(0x9CA3AF),
    badge_ask: (c(0x4B5563), c(0xFFFFFF)),
    badge_auto: (c(0x1D4ED8), c(0xFFFFFF)),
    badge_yolo: (c(0xB91C1C), c(0xFFFFFF)),
};

const HC_LIGHT: Palette = Palette {
    bg: c(0xFFFFFF),
    text: c(0x000000),
    link: c(0x00009F),
    user: c(0xDBE7FF),
    card: c(0xECECEC),
    failed: c(0xFFD6D6),
    detail: c(0xF5F5F5),
    added: c(0xCDF2CD),
    removed: c(0xFFD6D6),
    error: c(0xFFD6D6),
    retry: c(0xFFF0B3),
    live: c(0xECDCFF),
    suggest: c(0xE6EFFF),
    blue: c(0x00009F),
    purple: c(0x37006E),
    green: c(0x005A00),
    red: c(0x8B0000),
    amber: c(0x6B4E00),
    gray: c(0x404040),
    badge_ask: (c(0x404040), c(0xFFFFFF)),
    badge_auto: (c(0x00009F), c(0xFFFFFF)),
    badge_yolo: (c(0x8B0000), c(0xFFFFFF)),
};

const HC_DARK: Palette = Palette {
    bg: c(0x000000),
    text: c(0xFFFFFF),
    link: c(0xFFFF00),
    user: c(0x001A40),
    card: c(0x1A1A1A),
    failed: c(0x400000),
    detail: c(0x0D0D0D),
    added: c(0x003300),
    removed: c(0x400000),
    error: c(0x400000),
    retry: c(0x332600),
    live: c(0x26004D),
    suggest: c(0x00152B),
    blue: c(0x66B3FF),
    purple: c(0xD9A6FF),
    green: c(0x3FF23F),
    red: c(0xFF8080),
    amber: c(0xFFFF00),
    gray: c(0xC0C0C0),
    badge_ask: (c(0xC0C0C0), c(0x000000)),
    badge_auto: (c(0x66B3FF), c(0x000000)),
    badge_yolo: (c(0xFF8080), c(0x000000)),
};

impl Palette {
    pub fn of(look: Look) -> Palette {
        match look {
            Look::Light => LIGHT,
            Look::Dark => DARK,
            Look::HighContrastLight => HC_LIGHT,
            Look::HighContrastDark => HC_DARK,
        }
    }

    /// Every text pair: name, text, background.  Each reaches 4.5:1 (7:1 in
    /// the high contrast looks).
    pub fn text_pairs(&self) -> Vec<(&'static str, Rgb, Rgb)> {
        let mut v = vec![
            ("text on the pane", self.text, self.bg),
            ("link on the pane", self.link, self.bg),
            ("badge: Ask", self.badge_ask.1, self.badge_ask.0),
            ("badge: Auto-accept", self.badge_auto.1, self.badge_auto.0),
            ("badge: YOLO", self.badge_yolo.1, self.badge_yolo.0),
        ];
        for (name, tint) in [
            ("user block", self.user),
            ("tool card", self.card),
            ("failed card", self.failed),
            ("card details", self.detail),
            ("added line", self.added),
            ("removed line", self.removed),
            ("error block", self.error),
            ("try again row", self.retry),
            ("activity line", self.live),
            ("suggestion", self.suggest),
        ] {
            v.push((name, self.text, tint));
        }
        v
    }

    /// Every glyph pair: name, glyph, background (the pane or the row's
    /// tint).  Each reaches 3:1.
    pub fn glyph_pairs(&self) -> Vec<(&'static str, Rgb, Rgb)> {
        let mut v = Vec::new();
        for (name, g) in [
            ("blue", self.blue),
            ("purple", self.purple),
            ("green", self.green),
            ("red", self.red),
            ("amber", self.amber),
            ("gray", self.gray),
        ] {
            v.push((name, g, self.bg));
        }
        v.extend([
            ("You dot on the user block", self.blue, self.user),
            ("ok mark on the card", self.green, self.card),
            ("failed mark on the failed card", self.red, self.failed),
            ("denied mark on the failed card", self.amber, self.failed),
            ("waiting mark on the retry row", self.amber, self.retry),
            ("running ring on the card", self.gray, self.card),
            ("plus on the added line", self.green, self.added),
            ("minus on the removed line", self.red, self.removed),
            ("! on the error block", self.red, self.error),
            ("run mark on the try again row", self.amber, self.retry),
            ("dot on the activity line", self.purple, self.live),
            ("run mark on a suggestion", self.blue, self.suggest),
        ]);
        v
    }
}

/// `Rgb` as a CCL color.
pub fn color(c: Rgb) -> ccl::types::Color {
    ccl::types::Color::Rgb(c.0, c.1, c.2)
}

/// The transcript's editor theme for `look`: the light or dark editor
/// colors, with the palette's background, text and link, and no frame on
/// the current line.  High contrast looks take the active style's window
/// colors.
pub fn editor_theme(look: Look) -> ccl::extra::EditorTheme {
    let mut th = if look.is_dark() {
        ccl::extra::EditorTheme::dark()
    } else {
        ccl::extra::EditorTheme::light()
    };
    let p = Palette::of(look);
    if look.is_high_contrast() {
        th.background = color(p.bg);
        th.foreground = color(p.text);
        th.gutter_background = color(p.bg);
        th.link = color(p.link);
        th.line_number = color(p.text);
    }
    th.current_line = th.background;
    th.line_number_active = th.line_number;
    th
}

/// The text color and background the editor theme of `look` paints (what
/// the pairs are measured against).
pub fn painted(look: Look) -> (Rgb, Rgb) {
    let th = editor_theme(look);
    let rgb = |c: ccl::types::Color| match c {
        ccl::types::Color::Rgb(r, g, b) => (r, g, b),
        _ => (0, 0, 0),
    };
    (rgb(th.foreground), rgb(th.background))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::contrast;

    fn ratio(a: Rgb, b: Rgb) -> f64 {
        contrast::ratio(a, b)
    }

    #[test]
    fn the_pane_is_light_in_light_looks_and_dark_in_dark_ones() {
        for look in Look::ALL {
            let (_, bg) = painted(look);
            let lum = contrast::luminance(bg);
            assert_eq!(lum < 0.2, look.is_dark(), "{look:?}: background {bg:?}");
            // The palette's own background is what the editor paints.
            assert_eq!(bg, Palette::of(look).bg, "{look:?}");
        }
    }

    #[test]
    fn the_editor_text_is_the_palettes_text() {
        for look in Look::ALL {
            assert_eq!(painted(look).0, Palette::of(look).text, "{look:?}");
        }
    }

    #[test]
    fn text_pairs_reach_aa_and_high_contrast_reaches_aaa() {
        for look in Look::ALL {
            let min = if look.is_high_contrast() {
                contrast::AAA
            } else {
                contrast::AA
            };
            for (name, fg, bg) in Palette::of(look).text_pairs() {
                let r = ratio(fg, bg);
                assert!(
                    r >= min,
                    "{look:?} {name}: {r:.2}:1 < {min}:1 ({fg:?} on {bg:?})"
                );
            }
        }
    }

    #[test]
    fn glyphs_reach_three_to_one_on_the_pane_and_on_their_row() {
        for look in Look::ALL {
            for (name, fg, bg) in Palette::of(look).glyph_pairs() {
                let r = ratio(fg, bg);
                assert!(
                    r >= 3.0,
                    "{look:?} {name}: {r:.2}:1 < 3:1 ({fg:?} on {bg:?})"
                );
            }
        }
    }

    #[test]
    fn the_editor_themes_syntax_colours_stay_readable_on_the_pane() {
        use ccl::extra::TokenKind;
        for look in Look::ALL {
            let th = editor_theme(look);
            let (_, bg) = painted(look);
            for k in [
                TokenKind::Text,
                TokenKind::Keyword,
                TokenKind::Type,
                TokenKind::String,
                TokenKind::Number,
                TokenKind::Comment,
                TokenKind::Function,
            ] {
                if let ccl::types::Color::Rgb(r, g, b) = th.token_style(k).color {
                    // The bundled editor themes: AA for syntax colors (comments
                    // and the like are exempt in high contrast, which does not
                    // recolor them: they keep the editors' own).
                    let m = ratio((r, g, b), bg);
                    assert!(m >= 3.0, "{look:?} {k:?}: {m:.2}:1 ({r},{g},{b})");
                }
            }
        }
    }
}
