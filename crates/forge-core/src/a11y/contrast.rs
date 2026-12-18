//! WCAG 2.1 contrast ratios of the colors a theme pairs.
//!
//! [`style_ratios`] computes the ratio of every text pair a style defines
//! (window text on window, button text on button face, menu text on menu,
//! selected text on the selection, tool tip text, caption text, and the
//! named colors on the window).  Normal text needs [`AA`] (4.5:1); the IDE's
//! high contrast themes need [`AAA`] (7:1).  The unit test of this module
//! runs the check on every bundled theme and on the IDE's own.

use ccl::styles::Style;
use ccl::types::{Color, SystemColor};

/// WCAG AA for normal text.
pub const AA: f64 = 4.5;
/// WCAG AAA for normal text (what the high contrast themes keep).
pub const AAA: f64 = 7.0;

/// What a pair is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Text people read all the time: must reach the minimum.
    Text,
    /// Disabled text, inactive captions and status colors: WCAG exempts
    /// disabled and inactive text; reported, held to a lower floor.
    Soft,
}

/// A foreground on a background, by system color (or style named color).
#[derive(Clone, Copy, Debug)]
pub struct Pair {
    pub name: &'static str,
    pub fg: Src,
    pub bg: Src,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug)]
pub enum Src {
    Sys(SystemColor),
    Named(&'static str),
}

use Kind::{Soft, Text};
use Src::{Named, Sys};

/// The pairs checked.
pub const PAIRS: &[Pair] = &[
    Pair {
        name: "WindowText on Window",
        fg: Sys(SystemColor::WindowText),
        bg: Sys(SystemColor::Window),
        kind: Text,
    },
    Pair {
        name: "BtnText on BtnFace",
        fg: Sys(SystemColor::BtnText),
        bg: Sys(SystemColor::BtnFace),
        kind: Text,
    },
    Pair {
        name: "MenuText on Menu",
        fg: Sys(SystemColor::MenuText),
        bg: Sys(SystemColor::Menu),
        kind: Text,
    },
    Pair {
        name: "InfoText on InfoBk",
        fg: Sys(SystemColor::InfoText),
        bg: Sys(SystemColor::InfoBk),
        kind: Text,
    },
    Pair {
        name: "CaptionText on ActiveCaption",
        fg: Sys(SystemColor::CaptionText),
        bg: Sys(SystemColor::ActiveCaption),
        kind: Text,
    },
    Pair {
        name: "HighlightText on Highlight",
        fg: Sys(SystemColor::HighlightText),
        bg: Sys(SystemColor::Highlight),
        kind: Text,
    },
    Pair {
        name: "Link on Window",
        fg: Named("Link"),
        bg: Sys(SystemColor::Window),
        kind: Text,
    },
    Pair {
        name: "Error on Window",
        fg: Named("Error"),
        bg: Sys(SystemColor::Window),
        kind: Text,
    },
    Pair {
        name: "GrayText on Window",
        fg: Sys(SystemColor::GrayText),
        bg: Sys(SystemColor::Window),
        kind: Soft,
    },
    Pair {
        name: "GrayText on BtnFace",
        fg: Sys(SystemColor::GrayText),
        bg: Sys(SystemColor::BtnFace),
        kind: Soft,
    },
    Pair {
        name: "InactiveCaptionText on InactiveCaption",
        fg: Sys(SystemColor::InactiveCaptionText),
        bg: Sys(SystemColor::InactiveCaption),
        kind: Soft,
    },
    Pair {
        name: "Warning on Window",
        fg: Named("Warning"),
        bg: Sys(SystemColor::Window),
        kind: Soft,
    },
    Pair {
        name: "Success on Window",
        fg: Named("Success"),
        bg: Sys(SystemColor::Window),
        kind: Soft,
    },
    Pair {
        name: "AccentText on Accent",
        fg: Named("AccentText"),
        bg: Named("Accent"),
        kind: Soft,
    },
];

/// The sRGB of `c` as the style defines it (system colors resolved
/// through the style's palette; `None` where the style leaves it to the
/// platform).
pub fn resolve(style: &Style, c: Color) -> Option<(u8, u8, u8)> {
    let mut cur = c;
    for _ in 0..6 {
        match cur {
            Color::Rgb(r, g, b) => return Some((r, g, b)),
            Color::System(s) => cur = style.color(s)?,
        }
    }
    None
}

fn source(style: &Style, s: Src) -> Option<(u8, u8, u8)> {
    match s {
        Sys(c) => style.color(c).and_then(|c| resolve(style, c)),
        Named(n) => style.named_color(n).and_then(|c| resolve(style, c)),
    }
}

/// WCAG relative luminance.
pub fn luminance((r, g, b): (u8, u8, u8)) -> f64 {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.03928 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// The contrast ratio of two colors, 1 to 21.
pub fn ratio(a: (u8, u8, u8), b: (u8, u8, u8)) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// One measured pair.
#[derive(Clone, Debug)]
pub struct Measured {
    pub pair: &'static str,
    pub kind: Kind,
    pub ratio: f64,
}

/// The ratio of every pair of [`PAIRS`] the style defines both colors of.
pub fn style_ratios(style: &Style) -> Vec<Measured> {
    PAIRS
        .iter()
        .filter_map(|p| {
            let (fg, bg) = (source(style, p.fg)?, source(style, p.bg)?);
            Some(Measured {
                pair: p.name,
                kind: p.kind,
                ratio: ratio(fg, bg),
            })
        })
        .collect()
}

/// The pairs of `kind` below `min`.
pub fn below(style: &Style, kind: Kind, min: f64) -> Vec<Measured> {
    style_ratios(style)
        .into_iter()
        .filter(|m| m.kind == kind && m.ratio < min)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::a11y::themes;

    #[test]
    fn contrast_ratio_matches_wcag_reference_values_and_the_aa_boundary() {
        assert!((ratio((0, 0, 0), (255, 255, 255)) - 21.0).abs() < 0.01);
        assert!((ratio((255, 255, 255), (255, 255, 255)) - 1.0).abs() < 1e-9);
        // #777 on white is 4.48:1, just under AA.
        assert!(ratio((0x77, 0x77, 0x77), (255, 255, 255)) < AA);
        assert!(ratio((0x76, 0x76, 0x76), (255, 255, 255)) >= AA);
    }

    /// Bundled theme pairs that are below AA today (measured, so a change
    /// to the bundled files shows up here: the list must stay exact).
    /// Adwaita's selection color and gray text are the GNOME palette's.
    const KNOWN_BELOW_AA: &[(&str, &str)] = &[
        ("Adwaita Light", "HighlightText on Highlight"),
        ("Adwaita Light", "GrayText on Window"),
        ("Adwaita Light", "GrayText on BtnFace"),
        ("Adwaita Light", "InactiveCaptionText on InactiveCaption"),
        ("Adwaita Light", "Warning on Window"),
        ("Adwaita Light", "Success on Window"),
        ("Adwaita Light", "AccentText on Accent"),
        ("Adwaita Dark", "GrayText on Window"),
        ("Adwaita Dark", "GrayText on BtnFace"),
        ("Adwaita Dark", "InactiveCaptionText on InactiveCaption"),
        ("Adwaita Dark", "AccentText on Accent"),
    ];

    #[test]
    fn bundled_themes_reach_aa_for_their_text_except_the_listed() {
        let mut actual: Vec<(String, String)> = Vec::new();
        for (name, _) in ccl::styles::bundled::ALL {
            let style = ccl::styles::bundled::style(name).expect("bundled style parses");
            let all = style_ratios(&style);
            assert!(
                all.len() >= 8,
                "{name}: the text pairs are defined: {}",
                all.len()
            );
            // The primary reading pairs must always pass.
            for m in all.iter().filter(|m| m.kind == Kind::Text && m.ratio < AA) {
                actual.push((name.to_string(), m.pair.to_string()));
            }
            for m in all.iter().filter(|m| m.kind == Kind::Soft && m.ratio < AA) {
                actual.push((name.to_string(), m.pair.to_string()));
                assert!(m.ratio >= 2.0, "{name}: {} is {:.2}:1", m.pair, m.ratio);
            }
        }
        let mut expected: Vec<(String, String)> = KNOWN_BELOW_AA
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        actual.sort();
        expected.sort();
        assert_eq!(
            actual, expected,
            "bundled themes below 4.5:1 changed: fix the theme or update KNOWN_BELOW_AA"
        );
        // Windows 11's themes: all reading text is AA.
        for name in ["Windows11 Light", "Windows11 Dark"] {
            let style = ccl::styles::bundled::style(name).unwrap();
            assert!(below(&style, Kind::Text, AA).is_empty(), "{name}");
        }
    }

    #[test]
    fn ide_high_contrast_themes_reach_aaa() {
        for style in [themes::high_contrast_dark(), themes::high_contrast_light()] {
            let all = style_ratios(&style);
            assert!(all.len() >= 12, "{}: every pair is defined", style.name);
            for m in &all {
                assert!(
                    m.ratio >= AAA,
                    "{}: {} is {:.2}:1 (needs {AAA}:1)",
                    style.name,
                    m.pair,
                    m.ratio
                );
            }
        }
    }
}
