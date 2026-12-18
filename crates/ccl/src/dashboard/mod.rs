//! Dashboard components, a feature each (`dashboard` is all):
//! [`Sparkline`](sparkline::Sparkline), [`RadialGauge`](gauge::RadialGauge)
//! and [`LinearGauge`](gauge::LinearGauge), [`KpiCard`](kpicard::KpiCard),
//! [`HeatMap`](heatmap::HeatMap) and [`Gantt`](gantt::Gantt).
//!
//! All are custom-drawn with antialiasing (crisp at any DPI), themed by
//! the style (light, dark, high contrast), focusable with the focus ring,
//! told to screen readers, streamed in `.rfm` files, and show sample data
//! in the designer until they get their own.  This module holds what they
//! share: the data colors, number formats and value animation.

use std::time::{Duration, Instant};

use crate::component::{ClassRegistry, ComponentId};
use crate::types::Color;

#[cfg(feature = "flame-graph")]
pub mod flamegraph;
#[cfg(feature = "gantt")]
pub mod gantt;
#[cfg(feature = "gauge")]
pub mod gauge;
#[cfg(feature = "heatmap")]
pub mod heatmap;
#[cfg(feature = "kpi-card")]
pub mod kpicard;
#[cfg(feature = "sparkline")]
pub mod sparkline;

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    let _ = &classes;
    #[cfg(feature = "sparkline")]
    sparkline::register_classes(classes);
    #[cfg(feature = "gauge")]
    gauge::register_classes(classes);
    #[cfg(feature = "kpi-card")]
    kpicard::register_classes(classes);
    #[cfg(feature = "heatmap")]
    heatmap::register_classes(classes);
    #[cfg(feature = "gantt")]
    gantt::register_classes(classes);
    #[cfg(feature = "flame-graph")]
    flamegraph::register_classes(classes);
}

// ---------------------------------------------------------------------------
// Colors
// ---------------------------------------------------------------------------

/// The categorical data colors, light and dark steps of the same eight
/// hues (blue, orange, aqua, yellow, magenta, green, violet, red), in an
/// order whose neighbors stay apart for color-blind readers.
const SERIES_LIGHT: [u32; 8] = [
    0x2a78d6, 0xeb6834, 0x1baf7a, 0xeda100, 0xe87ba4, 0x008300, 0x6250d6, 0xe34948,
];
const SERIES_DARK: [u32; 8] = [
    0x3987e5, 0xd95926, 0x199e70, 0xc98500, 0xd55181, 0x008300, 0x9085e9, 0xe66767,
];

fn rgb(v: u32) -> Color {
    Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Data color `i` (series, task bars, gauge bands): fixed by position,
/// never cycled past eight (the ninth is the eighth); stepped for dark
/// styles; in high contrast the highlight color.
pub fn data_color(i: usize) -> Color {
    if crate::visuals::hc() {
        return Color::HIGHLIGHT;
    }
    let i = i.min(7);
    if i == 0 && crate::visuals::ml::on() {
        // Material: the first series is the primary color.
        return crate::visuals::ml::primary();
    }
    rgb(if crate::styles::is_dark() {
        SERIES_DARK[i]
    } else {
        SERIES_LIGHT[i]
    })
}

/// The status colors (never themed; always beside an arrow, icon or
/// label, never alone).
pub fn good_color() -> Color {
    if crate::visuals::hc() {
        Color::WINDOW_TEXT
    } else if crate::styles::is_dark() {
        rgb(0x2fbf4a)
    } else {
        rgb(0x0a8a0a)
    }
}
pub fn warning_color() -> Color {
    if crate::visuals::hc() {
        Color::WINDOW_TEXT
    } else {
        rgb(0xfab219)
    }
}
pub fn serious_color() -> Color {
    if crate::visuals::hc() {
        Color::WINDOW_TEXT
    } else {
        rgb(0xec835a)
    }
}
pub fn critical_color() -> Color {
    if crate::visuals::hc() {
        Color::WINDOW_TEXT
    } else if crate::styles::is_dark() {
        rgb(0xe66767)
    } else {
        rgb(0xd03b3b)
    }
}

/// The sequential ramp (one hue, light to dark) for magnitudes: `t` 0..=1.
/// On a dark style it runs from the surface's dark blue to light blue
/// (more is brighter there).
pub fn sequential_color(t: f64) -> Color {
    const RAMP: [u32; 13] = [
        0xcde2fb, 0xb7d3f6, 0x9ec5f4, 0x86b6ef, 0x6da7ec, 0x5598e7, 0x3987e5, 0x2a78d6, 0x256abf,
        0x1c5cab, 0x184f95, 0x104281, 0x0d366b,
    ];
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let t = if crate::styles::is_dark() { 1.0 - t } else { t };
    ramp(&RAMP, t)
}

/// The diverging ramp: blue (`t` = 0) through a neutral gray (0.5) to red
/// (1).
pub fn diverging_color(t: f64) -> Color {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.5
    };
    let mid = if crate::styles::is_dark() {
        0x383835
    } else {
        0xf0efec
    };
    let blue = if crate::styles::is_dark() {
        0x3987e5
    } else {
        0x1c5cab
    };
    let red = if crate::styles::is_dark() {
        0xe66767
    } else {
        0xb8302f
    };
    if t < 0.5 {
        ramp(&[blue, mid], t * 2.0)
    } else {
        ramp(&[mid, red], t * 2.0 - 1.0)
    }
}

fn ramp(steps: &[u32], t: f64) -> Color {
    let x = t * (steps.len() - 1) as f64;
    let i = (x.floor() as usize).min(steps.len() - 2);
    let f = x - i as f64;
    let (a, b) = (steps[i], steps[i + 1]);
    let ch = |s: u32| -> u8 {
        let (ca, cb) = (((a >> s) & 0xFF) as f64, ((b >> s) & 0xFF) as f64);
        (ca + (cb - ca) * f).round() as u8
    };
    Color::Rgb(ch(16), ch(8), ch(0))
}

/// The face of a card or plot: the window color, a step off the form's
/// in dark styles.
pub fn surface_color() -> Color {
    crate::graphics::themed_color(Color::WINDOW, Color::WINDOW, Color::WINDOW_TEXT, 0.03)
}

/// A card's outline.
pub fn outline_color() -> Color {
    if crate::visuals::ml::on() {
        return crate::visuals::ml::outline_variant();
    }
    crate::visuals::border_color(crate::graphics::themed_color(
        Color::Rgb(0xE1, 0xE1, 0xE1),
        Color::WINDOW,
        Color::WINDOW_TEXT,
        0.16,
    ))
}

/// Grid lines and axes: recessive.
pub fn grid_color() -> Color {
    if crate::visuals::ml::on() {
        return crate::visuals::mix(
            crate::visuals::ml::surface(),
            crate::visuals::ml::outline_variant(),
            0.6,
        );
    }
    crate::graphics::themed_color(
        Color::Rgb(0xE8, 0xE8, 0xE6),
        Color::WINDOW,
        Color::WINDOW_TEXT,
        0.12,
    )
}

/// Secondary text (labels, captions).
pub fn muted_text_color() -> Color {
    if crate::visuals::hc() {
        return Color::WINDOW_TEXT;
    }
    crate::graphics::themed_color(
        Color::Rgb(0x5E, 0x5D, 0x59),
        Color::WINDOW,
        Color::WINDOW_TEXT,
        0.68,
    )
}

// ---------------------------------------------------------------------------
// Numbers
// ---------------------------------------------------------------------------

/// `v` shown with `pattern`: a `FormatFloat` pattern (`0`, `0.0`,
/// `#,##0.00`, text around it: `$#,##0`, `0.0 ms`), `%` multiplies by 100
/// (`0.0%`), and a trailing `K`/`M`/`B` after the digits scales
/// (`0.0K` for thousands) — `compact` picks K, M or B by size (`1.2M`).
/// An empty pattern: up to two decimals, as needed.
pub fn format_value(v: f64, pattern: &str) -> String {
    if !v.is_finite() {
        return "–".into();
    }
    let p = pattern.trim();
    if p.is_empty() {
        let s = format!("{:.2}", v);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        return if s == "-0" { "0".into() } else { s.to_string() };
    }
    if p.eq_ignore_ascii_case("compact") {
        let a = v.abs();
        let (d, suffix) = if a >= 1e9 {
            (v / 1e9, "B")
        } else if a >= 1e6 {
            (v / 1e6, "M")
        } else if a >= 1e3 {
            (v / 1e3, "K")
        } else {
            (v, "")
        };
        let s = if (suffix.is_empty() && d.fract() == 0.0) || d.abs() >= 100.0 {
            format!("{d:.0}")
        } else {
            format!("{d:.1}")
        };
        let s = if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s
        };
        return s + suffix;
    }
    // The digits: from the first `0`/`#` to the last digit placeholder.
    let start = p.find(['0', '#']).unwrap_or(p.len());
    let end = p[start..]
        .rfind(['0', '#'])
        .map_or(start, |e| start + e + 1);
    let (pre, digits, post) = (&p[..start], &p[start..end], &p[end..]);
    let mut v = v;
    if pre.contains('%') || post.contains('%') {
        v *= 100.0;
    }
    let scale = post
        .trim_start()
        .chars()
        .next()
        .filter(|c| matches!(c, 'K' | 'M' | 'B'));
    v /= match scale {
        Some('K') => 1e3,
        Some('M') => 1e6,
        Some('B') => 1e9,
        _ => 1.0,
    };
    let decimals = digits.split_once('.').map_or(0, |(_, d)| {
        d.chars().filter(|c| *c == '0' || *c == '#').count()
    });
    let min_decimals = digits
        .split_once('.')
        .map_or(0, |(_, d)| d.chars().filter(|c| *c == '0').count());
    let grouped = digits.contains(',');
    let neg = v < 0.0;
    let mut s = format!("{:.*}", decimals, v.abs());
    // Optional (`#`) decimals drop trailing zeros.
    if decimals > min_decimals && s.contains('.') {
        while s.ends_with('0')
            && s.split_once('.')
                .is_some_and(|(_, d)| d.len() > min_decimals)
        {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_string(), Some(f.to_string())),
        None => (s.clone(), None),
    };
    let int = if grouped {
        let b = int.as_bytes();
        let mut out = String::new();
        for (i, c) in b.iter().enumerate() {
            if i > 0 && (b.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(*c as char);
        }
        out
    } else {
        int
    };
    let mut num = int;
    if let Some(f) = frac {
        num.push('.');
        num.push_str(&f);
    }
    let zero = num.chars().all(|c| c == '0' || c == '.' || c == ',');
    // A `+` in the pattern is the sign: `−` below zero.
    let pre = if neg && !zero {
        pre.replacen('+', "", 1)
    } else {
        pre.to_string()
    };
    format!(
        "{}{}{}{}",
        if neg && !zero { "−" } else { "" },
        pre,
        num,
        post
    )
}

/// Numbers in a property's text: `3, 5.5, -2` (commas, semicolons or
/// spaces between; anything else is skipped).
pub fn parse_values(s: &str) -> Vec<f64> {
    s.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter_map(|t| t.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
        .collect()
}

/// The text form of [`parse_values`]: `3, 5.5, -2`.
pub fn values_text(v: &[f64]) -> String {
    v.iter()
        .map(|x| format_value(*x, ""))
        .collect::<Vec<_>>()
        .join(", ")
}

// ---------------------------------------------------------------------------
// Animation
// ---------------------------------------------------------------------------

/// A value easing towards its target over a duration (time based: read
/// when painting).  No animation with reduced motion, in high contrast,
/// or with a duration of 0.
#[derive(Clone, Debug, PartialEq)]
pub struct Tween {
    from: f64,
    to: f64,
    started: Option<Instant>,
    ms: u64,
}

impl Tween {
    pub fn new(v: f64) -> Tween {
        Tween {
            from: v,
            to: v,
            started: None,
            ms: 0,
        }
    }
    /// The value to show now.
    pub fn value(&self) -> f64 {
        self.value_at(Instant::now())
    }
    pub fn value_at(&self, now: Instant) -> f64 {
        let Some(s) = self.started else {
            return self.to;
        };
        let t = (now.saturating_duration_since(s).as_secs_f64() * 1000.0 / self.ms.max(1) as f64)
            .clamp(0.0, 1.0);
        // Ease out cubic: quick, then settling.
        let e = 1.0 - (1.0 - t).powi(3);
        self.from + (self.to - self.from) * e
    }
    /// Where it is going.
    pub fn target(&self) -> f64 {
        self.to
    }
    /// Moves towards `v` over `ms` milliseconds (from the value shown now);
    /// at once when `ms` is 0 or animations are off.  Returns when it ends
    /// (`None`: at once).
    pub fn set(&mut self, v: f64, ms: u64) -> Option<Instant> {
        let now = Instant::now();
        let from = self.value_at(now);
        self.to = v;
        if ms == 0 || !crate::visuals::animations_enabled() || (from - v).abs() < 1e-12 {
            self.from = v;
            self.started = None;
            return None;
        }
        self.from = from;
        self.ms = ms;
        self.started = Some(now);
        Some(now + Duration::from_millis(ms))
    }
    /// Jumps to `v`.
    pub fn jump(&mut self, v: f64) {
        self.from = v;
        self.to = v;
        self.started = None;
    }
    /// Whether it is moving.
    pub fn running(&self) -> bool {
        self.started
            .is_some_and(|s| Instant::now() < s + Duration::from_millis(self.ms))
    }
}

/// Keeps control `id` repainting while `until` is ahead.
pub fn repaint_until(id: ComponentId, until: Option<Instant>) {
    if let Some(u) = until {
        crate::visuals::repaint_until(id, u);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_value_handles_grouping_percent_suffix_and_compact() {
        assert_eq!(format_value(1234.5, "#,##0.0"), "1,234.5");
        assert_eq!(format_value(0.256, "0.0%"), "25.6%");
        assert_eq!(format_value(1234567.0, "$#,##0"), "$1,234,567");
        assert_eq!(format_value(12345.0, "0.0K"), "12.3K");
        assert_eq!(format_value(1_260_000.0, "compact"), "1.3M");
        assert_eq!(format_value(-3.0, "0"), "−3");
        assert_eq!(format_value(2.5, ""), "2.5");
        assert_eq!(format_value(2.0, "0.##"), "2");
        assert_eq!(format_value(12.0, "0 ms"), "12 ms");
    }

    #[test]
    fn values_round_trip() {
        assert_eq!(parse_values("3, 5.5;-2 x 7"), vec![3.0, 5.5, -2.0, 7.0]);
        assert_eq!(values_text(&[3.0, 5.5, -2.0]), "3, 5.5, -2");
    }
}

// ---------------------------------------------------------------------------
// Drawing
// ---------------------------------------------------------------------------

/// Antialiased drawing for the dashboard controls, in logical pixels with
/// fractional coordinates (the canvas scales them for the DPI).
pub mod draw {
    use crate::graphics::{Canvas, FillRule, Pen, PenEndCap, PenJoinStyle, PenPattern, PointF};
    use crate::types::Color;

    /// Fills the closed contours `path` (nonzero), smoothed.
    pub fn fill(c: &mut dyn Canvas, path: &[Vec<PointF>], color: Color) {
        let aa = c.set_antialias(true);
        c.fill_path(path, color, FillRule::NonZero);
        c.set_antialias(aa);
    }

    /// The polyline `pts` stroked `width` wide with round caps and joins.
    pub fn stroke(c: &mut dyn Canvas, pts: &[PointF], width: f64, color: Color) {
        if pts.len() < 2 {
            return;
        }
        let pen = Pen {
            color,
            width: width.round().max(1.0) as i32,
            style: PenPattern::Solid,
            end_cap: PenEndCap::Round,
            join_style: PenJoinStyle::Round,
        };
        let outline = crate::graphics::stroke_outline(pts, false, &pen);
        fill(c, &outline, color);
    }

    /// A disc of radius `r` around `(x, y)`.
    pub fn disc(c: &mut dyn Canvas, x: f64, y: f64, r: f64, color: Color) {
        fill(
            c,
            &[crate::graphics::ellipse_path(x - r, y - r, x + r, y + r)],
            color,
        );
    }

    /// A rectangle with corners rounded by `radius`.
    pub fn round_rect(
        c: &mut dyn Canvas,
        l: f64,
        t: f64,
        r: f64,
        b: f64,
        radius: f64,
        color: Color,
    ) {
        if r - l <= 0.0 || b - t <= 0.0 {
            return;
        }
        fill(
            c,
            &[crate::graphics::round_rect_path(l, t, r, b, radius, radius)],
            color,
        );
    }

    /// A one pixel outline of a rounded rectangle just inside `l, t, r, b`.
    pub fn round_frame(
        c: &mut dyn Canvas,
        l: f64,
        t: f64,
        r: f64,
        b: f64,
        radius: f64,
        color: Color,
    ) {
        if r - l <= 2.0 || b - t <= 2.0 {
            return;
        }
        let outer = crate::graphics::round_rect_path(l, t, r, b, radius, radius);
        let mut inner = crate::graphics::round_rect_path(
            l + 1.0,
            t + 1.0,
            r - 1.0,
            b - 1.0,
            (radius - 1.0).max(0.0),
            (radius - 1.0).max(0.0),
        );
        inner.reverse();
        fill(c, &[outer, inner], color);
    }

    /// Points on a circle around `(cx, cy)` from `start` degrees through
    /// `sweep` degrees, clockwise on the screen (0: three o'clock).
    pub fn arc(cx: f64, cy: f64, r: f64, start: f64, sweep: f64) -> Vec<PointF> {
        let n = ((r * sweep.abs().to_radians()) / 1.5)
            .clamp(2.0, 720.0)
            .ceil() as usize;
        (0..=n)
            .map(|i| {
                let a = (start + sweep * i as f64 / n as f64).to_radians();
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    }

    /// A ring segment (an annulus sector) between radii `r0` < `r1`.
    pub fn ring_segment(cx: f64, cy: f64, r0: f64, r1: f64, start: f64, sweep: f64) -> Vec<PointF> {
        let mut p = arc(cx, cy, r1, start, sweep);
        let mut inner = arc(cx, cy, r0, start, sweep);
        inner.reverse();
        p.extend(inner);
        p
    }

    /// `text` cut with an ellipsis to fit `width`.
    pub fn fit_text(c: &dyn Canvas, text: &str, font: &crate::types::Font, width: i32) -> String {
        if c.text_width(text, font) <= width {
            return text.to_string();
        }
        let mut chars: Vec<char> = text.chars().collect();
        while !chars.is_empty() {
            chars.pop();
            let s: String = chars.iter().collect::<String>().trim_end().to_string() + "…";
            if c.text_width(&s, font) <= width {
                return s;
            }
        }
        String::new()
    }
}
