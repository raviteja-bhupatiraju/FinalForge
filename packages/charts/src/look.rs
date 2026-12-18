//! Colors of a chart: palettes (including color-blind-safe and
//! monochrome ones), the theme (light, dark, high contrast) and color maps.

use ccl::types::Color;

use crate::model::{ChartPalette, ChartTheme, ColorMap};

/// The colors series get by default.
pub const PALETTE: [Color; 10] = [
    Color::Rgb(31, 119, 180),
    Color::Rgb(255, 127, 14),
    Color::Rgb(44, 160, 44),
    Color::Rgb(214, 39, 40),
    Color::Rgb(148, 103, 189),
    Color::Rgb(140, 86, 75),
    Color::Rgb(227, 119, 194),
    Color::Rgb(127, 127, 127),
    Color::Rgb(188, 189, 34),
    Color::Rgb(23, 190, 207),
];

/// Okabe and Ito's palette (2008).
pub const COLOR_BLIND: [Color; 8] = [
    Color::Rgb(0, 114, 178),
    Color::Rgb(230, 159, 0),
    Color::Rgb(0, 158, 115),
    Color::Rgb(213, 94, 0),
    Color::Rgb(86, 180, 233),
    Color::Rgb(204, 121, 167),
    Color::Rgb(240, 228, 66),
    Color::Rgb(0, 0, 0),
];

const MONO: [Color; 6] = [
    Color::Rgb(0, 0, 0),
    Color::Rgb(90, 90, 90),
    Color::Rgb(150, 150, 150),
    Color::Rgb(40, 40, 40),
    Color::Rgb(120, 120, 120),
    Color::Rgb(185, 185, 185),
];

const VIRIDIS8: [Color; 8] = [
    Color::Rgb(68, 1, 84),
    Color::Rgb(70, 50, 126),
    Color::Rgb(54, 92, 141),
    Color::Rgb(39, 127, 142),
    Color::Rgb(31, 161, 135),
    Color::Rgb(74, 193, 109),
    Color::Rgb(159, 218, 58),
    Color::Rgb(253, 231, 37),
];

/// The colors the parts of a chart are drawn in.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub back: Color,
    pub text: Color,
    pub dim: Color,
    pub axis: Color,
    pub grid: Color,
    pub grid_minor: Color,
    pub panel: Color,
    pub hint_back: Color,
    pub hint_edge: Color,
    pub accent: Color,
    pub dark: bool,
    pub high_contrast: bool,
}

fn luminance(c: Color) -> f64 {
    let (r, g, b) = c.to_rgb_default();
    (0.2126 * r as f64 + 0.7152 * g as f64 + 0.0722 * b as f64) / 255.0
}

fn mix(a: Color, b: Color, t: f64) -> Color {
    let (ar, ag, ab) = a.to_rgb_default();
    let (br, bg, bb) = b.to_rgb_default();
    let m = |x: u8, y: u8| {
        (x as f64 + (y as f64 - x as f64) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color::Rgb(m(ar, br), m(ag, bg), m(ab, bb))
}

impl Look {
    /// The look for a control painted on `control_color` (`theme` Auto: it
    /// decides light or dark).
    pub fn new(theme: ChartTheme, control_color: Color) -> Look {
        let hc = ccl::visuals::hc();
        let dark = match theme {
            ChartTheme::Light => false,
            ChartTheme::Dark => true,
            ChartTheme::Auto => luminance(control_color) < 0.45,
        };
        if hc && theme == ChartTheme::Auto {
            return Look {
                back: control_color,
                text: Color::WINDOW_TEXT,
                dim: Color::WINDOW_TEXT,
                axis: Color::WINDOW_TEXT,
                grid: Color::GRAY_TEXT,
                grid_minor: Color::GRAY_TEXT,
                panel: Color::WINDOW,
                hint_back: Color::WINDOW,
                hint_edge: Color::WINDOW_TEXT,
                accent: Color::HIGHLIGHT,
                dark,
                high_contrast: true,
            };
        }
        let back = match theme {
            ChartTheme::Auto => control_color,
            ChartTheme::Light => Color::Rgb(255, 255, 255),
            ChartTheme::Dark => Color::Rgb(30, 30, 34),
        };
        let (text, dim) = if dark {
            (Color::Rgb(232, 232, 236), Color::Rgb(170, 170, 178))
        } else {
            (Color::Rgb(25, 25, 28), Color::Rgb(90, 90, 96))
        };
        let ink = if dark {
            Color::Rgb(255, 255, 255)
        } else {
            Color::Rgb(0, 0, 0)
        };
        let (hint_back, hint_edge) = if dark {
            (Color::Rgb(52, 52, 58), Color::Rgb(120, 120, 130))
        } else {
            (Color::Rgb(255, 255, 225), Color::Rgb(110, 110, 110))
        };
        Look {
            back,
            text,
            dim,
            axis: mix(back, ink, 0.62),
            grid: mix(back, ink, 0.12),
            grid_minor: mix(back, ink, 0.06),
            panel: mix(back, ink, 0.04),
            hint_back,
            hint_edge,
            accent: if dark {
                Color::Rgb(90, 170, 255)
            } else {
                Color::Rgb(0, 90, 180)
            },
            dark,
            high_contrast: false,
        }
    }
}

/// The color of series `i` in `palette` on a background that is `dark` or not.
pub fn series_color(palette: ChartPalette, i: usize, dark: bool) -> Color {
    match palette {
        ChartPalette::Default => PALETTE[i % PALETTE.len()],
        ChartPalette::ColorBlind => {
            let c = COLOR_BLIND[i % COLOR_BLIND.len()];
            if dark && c == Color::Rgb(0, 0, 0) {
                Color::Rgb(255, 255, 255)
            } else {
                c
            }
        }
        ChartPalette::Monochrome => {
            let c = MONO[i % MONO.len()];
            if dark {
                mix(c, Color::Rgb(255, 255, 255), 1.0 - 0.0).to_inverse(c)
            } else {
                c
            }
        }
        ChartPalette::Viridis => VIRIDIS8[i % VIRIDIS8.len()],
    }
}

trait Inverse {
    fn to_inverse(self, orig: Color) -> Color;
}
impl Inverse for Color {
    /// The light-on-dark counterpart of a gray.
    fn to_inverse(self, orig: Color) -> Color {
        let (r, ..) = orig.to_rgb_default();
        let v = 255 - r;
        Color::Rgb(v, v, v)
    }
}

/// The color of `t` (0..1) in `map`.
pub fn colormap(map: ColorMap, t: f64) -> Color {
    const VIRIDIS: [(u8, u8, u8); 6] = [
        (68, 1, 84),
        (65, 68, 135),
        (42, 120, 142),
        (34, 168, 132),
        (122, 209, 81),
        (253, 231, 37),
    ];
    const PLASMA: [(u8, u8, u8); 6] = [
        (13, 8, 135),
        (106, 0, 168),
        (177, 42, 144),
        (225, 100, 98),
        (252, 166, 54),
        (240, 249, 33),
    ];
    const COOLWARM: [(u8, u8, u8); 5] = [
        (59, 76, 192),
        (141, 176, 254),
        (221, 221, 221),
        (244, 154, 123),
        (180, 4, 38),
    ];
    const GRAY: [(u8, u8, u8); 2] = [(20, 20, 20), (240, 240, 240)];
    let stops: &[(u8, u8, u8)] = match map {
        ColorMap::Viridis => &VIRIDIS,
        ColorMap::Plasma => &PLASMA,
        ColorMap::CoolWarm => &COOLWARM,
        ColorMap::Grayscale => &GRAY,
    };
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let p = t * (stops.len() - 1) as f64;
    let i = (p.floor() as usize).min(stops.len() - 2);
    let f = p - i as f64;
    let l = |a: u8, b: u8| (a as f64 + (b as f64 - a as f64) * f).round() as u8;
    Color::Rgb(
        l(stops[i].0, stops[i + 1].0),
        l(stops[i].1, stops[i + 1].1),
        l(stops[i].2, stops[i + 1].2),
    )
}

/// `color` over `back` with opacity `alpha` (0..1): the blend a canvas
/// without alpha can draw.
pub fn over(color: Color, back: Color, alpha: f64) -> Color {
    mix(back, color, alpha.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_are_distinct_and_the_color_blind_one_is_okabe_ito() {
        for p in [
            ChartPalette::Default,
            ChartPalette::ColorBlind,
            ChartPalette::Viridis,
        ] {
            let cs: Vec<Color> = (0..8).map(|i| series_color(p, i, false)).collect();
            for i in 0..8 {
                for j in i + 1..8 {
                    assert_ne!(cs[i], cs[j]);
                }
            }
        }
        assert_eq!(
            series_color(ChartPalette::ColorBlind, 1, false),
            Color::Rgb(230, 159, 0)
        );
        assert_eq!(
            series_color(ChartPalette::ColorBlind, 7, true),
            Color::Rgb(255, 255, 255),
            "black becomes white on dark"
        );
        let m: Vec<u8> = (0..6)
            .map(|i| {
                series_color(ChartPalette::Monochrome, i, false)
                    .to_rgb_default()
                    .0
            })
            .collect();
        assert!(m.iter().all(|v| *v <= 190));
        assert_eq!(
            series_color(ChartPalette::Default, 10, false),
            PALETTE[0],
            "wraps"
        );
    }

    #[test]
    fn colormaps_run_from_dark_to_bright() {
        assert_eq!(colormap(ColorMap::Viridis, 0.0), Color::Rgb(68, 1, 84));
        assert_eq!(colormap(ColorMap::Viridis, 1.0), Color::Rgb(253, 231, 37));
        assert_eq!(colormap(ColorMap::Viridis, f64::NAN), Color::Rgb(68, 1, 84));
        let mid = colormap(ColorMap::CoolWarm, 0.5);
        assert_eq!(mid, Color::Rgb(221, 221, 221));
    }

    #[test]
    fn the_theme_follows_the_control_color() {
        assert!(!Look::new(ChartTheme::Auto, Color::Rgb(255, 255, 255)).dark);
        assert!(Look::new(ChartTheme::Auto, Color::Rgb(20, 20, 20)).dark);
        assert!(Look::new(ChartTheme::Dark, Color::Rgb(255, 255, 255)).dark);
        let l = Look::new(ChartTheme::Light, Color::Rgb(0, 0, 0));
        assert_eq!(l.back, Color::Rgb(255, 255, 255));
        assert_ne!(l.grid, l.back);
    }
}
