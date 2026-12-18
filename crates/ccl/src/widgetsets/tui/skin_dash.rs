//! The dashboard and data controls as terminal cells: key-figure cards, gauges, sparklines, heat maps, Gantt and
//! flame graphs.  They paint pixels (with a one-line text form for the text widgetset), so these forms are drawn from
//! the controls' own data: braille dots for lines and arcs (2 x 4 dots a cell), eighth blocks for bars, cell
//! backgrounds for areas and heat maps.  Colors are the dashboard's (status colors, the data series, the sequential
//! ramp), so they match what the pixel widgetsets draw.

use super::canvas::{CELL, CellCanvas, CellMetrics, rgb_of, snap_cells};
use super::cell::*;
use super::skin::*;
use crate::app::App;
use crate::component::ComponentId;
#[cfg(any(
    feature = "sparkline",
    feature = "gauge",
    feature = "kpi-card",
    feature = "heatmap",
    feature = "gantt",
    feature = "flame-graph"
))]
use crate::dashboard as dash;
use crate::types::Rect;

type Cells = (i32, i32, i32, i32);

/// The colors of a card or a chart, from the active style.
#[derive(Clone, Copy)]
pub(super) struct Pal {
    pub parent: Rgb,
    pub face: Rgb,
    pub line: Rgb,
    pub text: Rgb,
    pub muted: Rgb,
    pub acc: Rgb,
    pub good: Rgb,
    pub bad: Rgb,
    pub warn: Rgb,
}

pub(super) fn pal(parent: Rgb) -> Pal {
    #[cfg(any(
        feature = "sparkline",
        feature = "gauge",
        feature = "kpi-card",
        feature = "heatmap",
        feature = "gantt",
        feature = "flame-graph"
    ))]
    let (face, line, muted, good, bad, warn) = (
        rgb_of(dash::surface_color()),
        rgb_of(dash::outline_color()),
        rgb_of(dash::muted_text_color()),
        rgb_of(dash::good_color()),
        rgb_of(dash::critical_color()),
        rgb_of(dash::warning_color()),
    );
    #[cfg(not(any(
        feature = "sparkline",
        feature = "gauge",
        feature = "kpi-card",
        feature = "heatmap",
        feature = "gantt",
        feature = "flame-graph"
    )))]
    let (face, line, muted, good, bad, warn) = (
        parent.mix(k_text(), 0.03),
        parent.mix(k_text(), 0.20),
        parent.mix(k_text(), 0.62),
        Rgb(47, 191, 74),
        Rgb(230, 103, 103),
        Rgb(250, 178, 25),
    );
    // A face that is the form's own color (a flat style) is lifted a step so that a card still reads as one.
    let face = if face == parent { hot(parent) } else { face };
    Pal {
        parent,
        face,
        line: line.mix(face, 0.25),
        text: k_text(),
        muted,
        acc: k_accent(),
        good,
        bad,
        warn,
    }
}

// ----- braille dots -----

/// A plot of dots, 2 across and 4 down a cell, flushed as braille characters.
pub(super) struct Dots {
    c0: i32,
    r0: i32,
    pub cols: i32,
    pub rows: i32,
    bits: Vec<u8>,
}

impl Dots {
    pub fn new((c0, r0, c1, r1): Cells) -> Dots {
        let (cols, rows) = ((c1 - c0).max(0), (r1 - r0).max(0));
        Dots {
            c0,
            r0,
            cols,
            rows,
            bits: vec![0; (cols * rows) as usize],
        }
    }
    pub fn w(&self) -> i32 {
        self.cols * 2
    }
    pub fn h(&self) -> i32 {
        self.rows * 4
    }
    pub fn set(&mut self, x: i32, y: i32) {
        if x < 0 || y < 0 || x >= self.w() || y >= self.h() {
            return;
        }
        let (cx, cy) = (x / 2, y / 4);
        let bit = match (x % 2, y % 4) {
            (0, 0) => 0x01,
            (0, 1) => 0x02,
            (0, 2) => 0x04,
            (1, 0) => 0x08,
            (1, 1) => 0x10,
            (1, 2) => 0x20,
            (0, _) => 0x40,
            _ => 0x80,
        };
        self.bits[(cy * self.cols + cx) as usize] |= bit;
    }
    /// A line, Bresenham, `thick` dots tall.
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, thick: i32) {
        let (mut x, mut y) = (x0, y0);
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x1 < x0 { -1 } else { 1 }, if y1 < y0 { -1 } else { 1 });
        let mut err = dx + dy;
        loop {
            for t in 0..thick {
                self.set(x, y + t);
            }
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }
    pub fn bit_at(&self, col: i32, row: i32) -> u8 {
        self.bits[(row * self.cols + col) as usize]
    }
    /// Writes the dots as characters in `fg` (over what the cells have for a background).
    pub fn flush(&self, cv: &mut CellCanvas<'_>, fg: Rgb) {
        for r in 0..self.rows {
            for c in 0..self.cols {
                let b = self.bit_at(c, r);
                if b != 0 {
                    cv.k_mark(
                        self.c0 + c,
                        self.r0 + r,
                        char::from_u32(0x2800 + b as u32).unwrap_or(' '),
                        fg,
                        0,
                    );
                }
            }
        }
    }
}

fn fill(cv: &mut CellCanvas<'_>, (c0, r0, c1, r1): Cells, bg: Rgb) {
    for r in r0..r1 {
        for c in c0..c1 {
            cv.k_set(c, r, ' ', k_text(), bg, 0);
        }
    }
}

/// A card: the face filled and a rounded outline.
fn card(cv: &mut CellCanvas<'_>, (c0, r0, c1, r1): Cells, p: &Pal, line: Rgb) {
    fill(cv, (c0, r0, c1, r1), p.face);
    if c1 - c0 < 3 || r1 - r0 < 3 {
        return;
    }
    for c in c0 + 1..c1 - 1 {
        cv.k_set(c, r0, '─', line, p.face, 0);
        cv.k_set(c, r1 - 1, '─', line, p.face, 0);
    }
    for r in r0 + 1..r1 - 1 {
        cv.k_set(c0, r, '│', line, p.face, 0);
        cv.k_set(c1 - 1, r, '│', line, p.face, 0);
    }
    cv.k_set(c0, r0, '╭', line, p.face, 0);
    cv.k_set(c1 - 1, r0, '╮', line, p.face, 0);
    cv.k_set(c0, r1 - 1, '╰', line, p.face, 0);
    cv.k_set(c1 - 1, r1 - 1, '╯', line, p.face, 0);
}

/// Text right-aligned to the column `end` (exclusive); the columns used.
fn text_right(
    cv: &mut CellCanvas<'_>,
    end: i32,
    row: i32,
    s: &str,
    fg: Rgb,
    attrs: u8,
    max: i32,
) -> i32 {
    let w = (text_width(s) as i32).min(max);
    cv.k_text(end - w, row, s, fg, attrs, w);
    w
}

/// `s` cut to `max` columns, with an ellipsis.
pub(super) fn fit(s: &str, max: i32) -> String {
    if text_width(s) as i32 <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for ch in s.chars() {
        let cw = char_width(ch) as i32;
        if w + cw > max - 1 {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

// ----- sparklines -----

/// `values` as a sparkline in `cells` on `bg`: a braille line (with a tinted area under it) or bars.
#[cfg(feature = "sparkline")]
pub(super) fn spark(
    cv: &mut CellCanvas<'_>,
    cells: Cells,
    values: &[f64],
    kind: dash::sparkline::SparklineKind,
    color: Rgb,
    neg: Rgb,
    bg: Rgb,
) {
    use dash::sparkline::SparklineKind as K;
    let (c0, r0, c1, r1) = cells;
    if values.is_empty() || c1 <= c0 || r1 <= r0 {
        return;
    }
    let (mut lo, mut hi) = values
        .iter()
        .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    if kind == K::Bar {
        lo = lo.min(0.0);
    }
    if kind == K::WinLoss {
        lo = -1.0;
        hi = 1.0;
    }
    if hi - lo < 1e-12 {
        hi = lo + 1.0;
    }
    match kind {
        K::Line | K::Area if r1 - r0 <= 2 => {
            // One or two rows: eighth blocks (braille dots are too fine to read at this height).
            let n = values.len();
            let rows = r1 - r0;
            let total = rows * 8;
            let cols = (c1 - c0) as usize;
            for ci in 0..cols {
                let pos = if cols == 1 || n == 1 {
                    0.0
                } else {
                    ci as f64 * (n - 1) as f64 / (cols - 1) as f64
                };
                let (i0, fr) = (pos.floor() as usize, pos - pos.floor());
                let v = values[i0] + (values[(i0 + 1).min(n - 1)] - values[i0]) * fr;
                let lvl = (((v - lo) / (hi - lo)) * (total - 1) as f64).round() as i32 + 1;
                for r in 0..rows {
                    let rb = (rows - 1 - r) * 8;
                    let covered = (lvl - rb).clamp(0, 8);
                    let ch = if covered >= 8 {
                        '█'
                    } else if covered > 0 {
                        ['▁', '▂', '▃', '▄', '▅', '▆', '▇'][(covered - 1) as usize]
                    } else {
                        continue;
                    };
                    cv.k_set(c0 + ci as i32, r0 + r, ch, color, bg, 0);
                }
            }
        }
        K::Line | K::Area => {
            let mut d = Dots::new(cells);
            let (w, h) = (d.w(), d.h());
            let n = values.len();
            let y_of = |v: f64| ((h - 1) as f64 * (1.0 - (v - lo) / (hi - lo))).round() as i32;
            let x_of = |i: usize| {
                if n == 1 {
                    w / 2
                } else {
                    ((w - 1) as f64 * i as f64 / (n - 1) as f64).round() as i32
                }
            };
            let mut top = vec![h; w as usize];
            for i in 0..n {
                let (x, y) = (x_of(i), y_of(values[i]));
                if i + 1 < n {
                    d.line(
                        x,
                        y,
                        x_of(i + 1),
                        y_of(values[i + 1]),
                        if d.rows <= 3 { 2 } else { 1 },
                    );
                }
                if n == 1 {
                    d.set(x, y);
                }
            }
            for x in 0..w {
                for y in 0..h {
                    let c = x / 2;
                    if d.bit_at(c, y / 4) != 0 {
                        // The line's top on this dot column.
                        let bits = d.bit_at(c, y / 4);
                        let yy = y % 4;
                        let col = x % 2;
                        let mask = match (col, yy) {
                            (0, 0) => 0x01,
                            (0, 1) => 0x02,
                            (0, 2) => 0x04,
                            (1, 0) => 0x08,
                            (1, 1) => 0x10,
                            (1, 2) => 0x20,
                            (0, _) => 0x40,
                            _ => 0x80,
                        };
                        if bits & mask != 0 && top[x as usize] == h {
                            top[x as usize] = y;
                        }
                    }
                }
            }
            if kind == K::Area {
                let tint = bg.mix(color, 0.22);
                for c in 0..d.cols {
                    let t = top[(c * 2) as usize].min(top[(c * 2 + 1) as usize]);
                    for r in 0..d.rows {
                        if r * 4 > t && t < h {
                            // Fully under the line.
                            cv.k_set(c0 + c, r0 + r, ' ', color, tint, 0);
                        } else if r * 4 + 3 >= t && t < h {
                            cv.k_set(c0 + c, r0 + r, ' ', color, bg.mix(color, 0.10), 0);
                        }
                    }
                }
            }
            d.flush(cv, color);
            // The last point: a dot that stands out.
            let (lx, ly) = (x_of(n - 1), y_of(values[n - 1]));
            let (cc, cr) = (c0 + lx / 2, r0 + ly / 4);
            cv.k_mark(cc, cr, '●', color, attr::BOLD);
        }
        K::Bar => {
            let cols = (c1 - c0) as usize;
            let rows = r1 - r0;
            let total = rows * 8;
            let n = values.len();
            // One column per value; fewer values than columns widen the bars, more drop the oldest.
            let per = (cols / n).max(1);
            let take = (cols / per).min(n);
            let vals = &values[n - take..];
            let zero = ((0.0 - lo) / (hi - lo) * total as f64).round() as i32;
            for (i, v) in vals.iter().enumerate() {
                let level = (((v - lo) / (hi - lo)) * total as f64).round() as i32;
                let (a, b) = (
                    zero.min(level),
                    zero.max(level).max(zero + 1).max(a_min(zero, level)),
                );
                let col_color = if *v < 0.0 { neg } else { color };
                for k in 0..per {
                    let c = c0 + (i * per + k) as i32;
                    if c >= c1 {
                        break;
                    }
                    let gap = per >= 3 && k == per - 1;
                    if gap {
                        continue;
                    }
                    for r in 0..rows {
                        // Row `r` counted from the bottom covers eighths [r*8, r*8+8).
                        let rb = (rows - 1 - r) * 8;
                        let covered = (b.min(rb + 8) - a.max(rb)).max(0);
                        let row = r0 + r;
                        if covered >= 8 {
                            cv.k_set(c, row, '█', col_color, bg, 0);
                        } else if covered > 0 {
                            let from_bottom = a <= rb;
                            if from_bottom {
                                cv.k_set(
                                    c,
                                    row,
                                    ['▁', '▂', '▃', '▄', '▅', '▆', '▇'][(covered - 1) as usize],
                                    col_color,
                                    bg,
                                    0,
                                );
                            } else {
                                cv.k_set(
                                    c,
                                    row,
                                    if covered >= 4 { '▀' } else { '▔' },
                                    col_color,
                                    bg,
                                    0,
                                );
                            }
                        }
                    }
                }
            }
        }
        K::WinLoss => {
            let cols = (c1 - c0) as usize;
            let take = cols.min(values.len());
            let mid = (r0 + r1 - 1) / 2;
            for (i, v) in values[values.len() - take..].iter().enumerate() {
                let c = c0 + i as i32;
                if *v > 0.0 {
                    cv.k_set(c, mid, '▀', color, bg, 0);
                } else if *v < 0.0 {
                    cv.k_set(c, mid, '▄', neg, bg, 0);
                } else {
                    cv.k_set(c, mid, '─', color.mix(bg, 0.5), bg, 0);
                }
            }
        }
    }
}

#[cfg(feature = "sparkline")]
fn a_min(a: i32, b: i32) -> i32 {
    a.min(b)
}

/// Where the skins for the dashboard classes are dispatched from `skin_control`.
pub(super) fn skin(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
    class: &str,
) {
    if cells.2 - cells.0 < 1 || cells.3 - cells.1 < 1 {
        return;
    }
    match class {
        #[cfg(feature = "kpi-card")]
        "KpiCard" => kpi(cv, sk, app, id, cells),
        #[cfg(feature = "sparkline")]
        "Sparkline" => sparkline(cv, sk, app, id, cells),
        #[cfg(feature = "gauge")]
        "LinearGauge" => linear_gauge(cv, sk, app, id, cells),
        #[cfg(feature = "gauge")]
        "RadialGauge" => radial_gauge(cv, sk, app, id, cells),
        #[cfg(feature = "heatmap")]
        "HeatMap" => heatmap(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "gantt")]
        "Gantt" => gantt(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "flame-graph")]
        "FlameGraph" => flame(cv, sk, app, id, cells),
        _ => skin_modern(cv, sk, app, id, bounds, cells, class),
    }
}

#[cfg(feature = "sparkline")]
fn spark_colors(p: &Pal, st_line: crate::types::Color, st_neg: crate::types::Color) -> (Rgb, Rgb) {
    let line = if st_line == crate::types::Color::DEFAULT {
        rgb_of(dash::data_color(0))
    } else {
        rgb_of(st_line)
    };
    let neg = if st_neg == crate::types::Color::DEFAULT {
        p.bad
    } else {
        rgb_of(st_neg)
    };
    (line, neg)
}

// ----- KpiCard -----

#[cfg(feature = "kpi-card")]
fn kpi(cv: &mut CellCanvas<'_>, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
    let Some(k) = app.get::<dash::kpicard::KpiCard>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let mut p = pal(parent);
    let enabled = app.is_enabled(id);
    let over = sk.under == Some(id) && enabled;
    let down = sk.pressed == Some(id) && over;
    let focus = sk.focused == Some(id);
    if !k.show_border {
        p.face = parent;
    }
    let line = if focus {
        p.acc
    } else if down {
        p.acc.mix(p.face, 0.4)
    } else if over {
        p.line.mix(p.acc, 0.55)
    } else {
        p.line
    };
    if over && !down {
        p.face = hot(p.face);
    }
    let (w, h) = (c1 - c0, r1 - r0);
    if k.show_border && h >= 3 && w >= 6 {
        card(cv, cells, &p, line);
    } else {
        fill(cv, cells, p.face);
    }
    let framed = k.show_border && h >= 3 && w >= 6;
    let (x0, x1) = if framed { (c0 + 2, c1 - 2) } else { (c0, c1) };
    let top = if framed { r0 + 1 } else { r0 };
    let rows = if framed { h - 2 } else { h };
    let muted = if enabled {
        p.muted
    } else {
        p.muted.mix(p.face, 0.5)
    };
    let txt = if enabled {
        p.text
    } else {
        p.muted.mix(p.face, 0.5)
    };
    // The icon: an accent-tinted tile at the top right.
    let mut right = x1;
    if !k.icon_name.is_empty() && x1 - x0 > 16 {
        let glyph = match k.icon_name.as_str() {
            "dollar-sign" | "circle-dollar-sign" => "$",
            "users" | "user" => "☺",
            "activity" | "chart-column" => "▥",
            "timer" | "clock" => "◷",
            "star" => "★",
            "target" => "◎",
            _ => "◆",
        };
        let ic = if k.icon_color == crate::types::Color::DEFAULT {
            p.acc
        } else {
            rgb_of(k.icon_color)
        };
        let tile = p.face.mix(ic, 0.22);
        let at = x1 - 5;
        for c in at..x1 {
            cv.k_set(c, top, ' ', ic, tile, 0);
        }
        cv.k_text(at + 2, top, glyph, ic, attr::BOLD, 1);
        right = at - 1;
    }
    let tw = (right - x0).max(1);
    cv.k_text(x0, top, &fit(&k.title, tw), muted, 0, tw);
    let value = k.display_value();
    let vrow = top + if rows >= 4 { 1 } else { 1.min(rows - 1) };
    if rows >= 2 {
        let vw = (x1 - x0).max(1);
        cv.k_text(x0, vrow, &fit(&value, vw), txt, attr::BOLD, vw);
    }
    // The change: an arrow, the figure and its caption.
    let mut spark_from = None;
    if k.show_delta && rows >= 3 {
        let drow = vrow + 1;
        let (arrow, color) = match (k.trend(), k.is_good()) {
            (dash::kpicard::Trend::Flat, _) => ('▬', muted),
            (dash::kpicard::Trend::Up, Some(true)) => ('▲', p.good),
            (dash::kpicard::Trend::Up, _) => ('▲', p.bad),
            (_, Some(true)) => ('▼', p.good),
            _ => ('▼', p.bad),
        };
        let color = if enabled { color } else { muted };
        cv.k_set(x0, drow, arrow, color, p.face, 0);
        let fig = k.display_delta();
        let used = cv.k_text(
            x0 + 2,
            drow,
            &fit(&fig, (x1 - x0 - 2).max(1)),
            color,
            attr::BOLD,
            (x1 - x0 - 2).max(1),
        );
        if !k.delta_caption.is_empty() {
            let at = x0 + 2 + used + 1;
            if at < x1 {
                cv.k_text(at, drow, &fit(&k.delta_caption, x1 - at), muted, 0, x1 - at);
            }
        }
        spark_from = Some(drow + 1);
    }
    // The history: under the figures when the card has the rows, else nothing.
    if !k.values().is_empty() {
        let first = spark_from.unwrap_or(vrow + 1);
        let last = if framed { r1 - 1 } else { r1 };
        if last - first >= 1 && x1 - x0 >= 6 {
            let (line_c, neg) = spark_colors(&p, k.spark_color, crate::types::Color::DEFAULT);
            let line_c = if k.spark_color == crate::types::Color::DEFAULT {
                p.acc
            } else {
                line_c
            };
            spark(
                cv,
                (x0, first, x1, last),
                k.values(),
                k.spark_kind,
                line_c,
                neg,
                p.face,
            );
        }
    }
}

// ----- Sparkline -----

#[cfg(feature = "sparkline")]
fn sparkline(cv: &mut CellCanvas<'_>, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
    let Some(s) = app.get::<dash::sparkline::Sparkline>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let st = s.spark_style();
    let enabled = app.is_enabled(id);
    fill(cv, cells, parent);
    let (color, neg) = spark_colors(&p, st.line_color, st.negative_color);
    let color = if enabled {
        color
    } else {
        p.muted.mix(parent, 0.4)
    };
    spark(cv, cells, s.values(), st.kind, color, neg, parent);
    // The hovered point: a marker and its value above the line.
    if sk.under == Some(id)
        && let Some((pc, _)) = sk.pointer
        && s.show_hover
    {
        let n = s.values().len();
        if n > 0 {
            let i = (((pc - c0) as f64 / (c1 - c0).max(1) as f64) * n as f64)
                .floor()
                .clamp(0.0, n as f64 - 1.0) as usize;
            let label = s.format(s.values()[i]);
            let at = (pc - text_width(&label) as i32 / 2)
                .clamp(c0, (c1 - text_width(&label) as i32).max(c0));
            for (k, ch) in label.chars().enumerate() {
                cv.k_set(at + k as i32, r0, ch, readable(p.acc), p.acc, attr::BOLD);
            }
            let _ = r1;
        }
    }
}

// ----- gauges -----

#[cfg(feature = "gauge")]
fn linear_gauge(cv: &mut CellCanvas<'_>, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
    let Some(g) = app.get::<dash::gauge::LinearGauge>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let over = sk.under == Some(id) && enabled;
    let core = g.core();
    let v = core.shown_value();
    let frac = core.fraction(v);
    let color = rgb_of(core.value_draw_color(g.bands(), v, enabled));
    fill(cv, cells, parent);
    let vertical = g.vertical();
    let title = core.title.clone();
    let val = if core.show_value {
        core.value_text(v)
    } else {
        String::new()
    };
    if vertical {
        let (w, h) = (c1 - c0, r1 - r0);
        let lane = c0 + (w - 1) / 2;
        let (t0, t1) = (
            r0 + if val.is_empty() { 0 } else { 1 },
            r1 - if title.is_empty() { 0 } else { 1 },
        );
        let len = (t1 - t0).max(1);
        let eighths = (len * 8) as f64 * frac;
        for i in 0..len {
            let r = t1 - 1 - i;
            let cover = (eighths - (i * 8) as f64).clamp(0.0, 8.0).round() as i32;
            let (ch, fg, bg) = if cover >= 8 {
                (' ', color, color)
            } else if cover <= 0 {
                (' ', color, p.parent.mix(p.text, 0.14))
            } else {
                (
                    ['▁', '▂', '▃', '▄', '▅', '▆', '▇'][(cover - 1) as usize],
                    color,
                    p.parent.mix(p.text, 0.14),
                )
            };
            cv.k_set(lane, r, ch, fg, bg, 0);
        }
        if !val.is_empty() {
            cv.k_text(
                (c0 + (w - text_width(&val) as i32) / 2).max(c0),
                r0,
                &fit(&val, w),
                p.text,
                attr::BOLD,
                w,
            );
        }
        if !title.is_empty() {
            cv.k_text(
                (c0 + (w - text_width(&title) as i32) / 2).max(c0),
                r1 - 1,
                &fit(&title, w),
                p.muted,
                0,
                w,
            );
        }
        let _ = h;
        return;
    }
    let w = c1 - c0;
    let header = !title.is_empty() || !val.is_empty();
    // The title and the value sit on the first row and the bar on the next; a one-row gauge has room for the bar
    // only (the header used to be painted and then overwritten by it).
    let header = header && r1 - r0 >= 2;
    let hrow = r0;
    if header {
        if !val.is_empty() {
            let vw = text_right(
                cv,
                c1,
                hrow,
                &val,
                if enabled { p.text } else { p.muted },
                attr::BOLD,
                w,
            );
            if !title.is_empty() {
                cv.k_text(
                    c0,
                    hrow,
                    &fit(&title, (w - vw - 1).max(1)),
                    p.muted,
                    0,
                    (w - vw - 1).max(1),
                );
            }
        } else {
            cv.k_text(c0, hrow, &fit(&title, w), p.muted, 0, w);
        }
    }
    let brow = if header { hrow + 1 } else { (r0 + r1 - 1) / 2 };
    let brow = brow.min(r1 - 1);
    // The bar: a slim line, the value part heavy; ends capped.
    let track = p.parent.mix(p.text, 0.22);
    let len = w;
    let at = (frac * len as f64 * 8.0).round() as i32;
    for i in 0..len {
        let cover = (at - i * 8).clamp(0, 8);
        let lane_bg = p.parent;
        if cover >= 8 {
            cv.k_set(c0 + i, brow, '━', color, lane_bg, 0);
        } else if cover >= 4 {
            cv.k_set(c0 + i, brow, '╸', color, lane_bg, 0);
            cv.k_set(c0 + i, brow, '╸', color, lane_bg, 0);
        } else {
            cv.k_set(c0 + i, brow, '─', track, lane_bg, 0);
        }
    }
    // A knob where the value is.
    let kc = (c0 + ((frac * (len - 1) as f64).round() as i32)).clamp(c0, c1 - 1);
    if enabled && (over || !core.read_only) {
        cv.k_set(
            kc,
            brow,
            '●',
            color.mix(Rgb(255, 255, 255), if over { 0.3 } else { 0.0 }),
            lane_bg_of(cv, kc, brow),
            attr::BOLD,
        );
    }
    // Bands: a strip of colored ticks under the bar.
    let mut next = brow + 1;
    if !g.bands().is_empty() && next < r1 {
        for b in g.bands().iter() {
            let (a, z) = (
                core.fraction(b.start_value.min(b.end_value)),
                core.fraction(b.start_value.max(b.end_value)),
            );
            let (ca, cz) = (
                (a * len as f64).round() as i32,
                (z * len as f64).round() as i32,
            );
            for c in ca..cz.min(len) {
                cv.k_set(c0 + c, next, '▔', rgb_of(b.draw_color()), p.parent, 0);
            }
        }
        next += 1;
    }
    // The scale: the end values.
    if core.show_tick_labels && next < r1 {
        let (lo, hi) = (core.value_text(core.min), core.value_text(core.max));
        cv.k_text(c0, next, &lo, p.muted, attr::DIM, w);
        text_right(cv, c1, next, &hi, p.muted, attr::DIM, w);
    }
}

#[cfg(feature = "gauge")]
fn lane_bg_of(cv: &CellCanvas<'_>, c: i32, r: i32) -> Rgb {
    cv.k_bg(c, r)
}

#[cfg(feature = "gauge")]
fn radial_gauge(cv: &mut CellCanvas<'_>, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
    let Some(g) = app.get::<dash::gauge::RadialGauge>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let over = sk.under == Some(id) && enabled;
    let core = g.core();
    let v = core.shown_value();
    let frac = core.fraction(v);
    let color = rgb_of(core.value_draw_color(g.bands(), v, enabled));
    fill(cv, cells, parent);
    let (w, h) = (c1 - c0, r1 - r0);
    let val = core.value_text(v);
    if h < 3 || w < 10 {
        // One or two rows: a dial in a row (pie, title, value).
        let row = (r0 + r1 - 1) / 2;
        let glyph = ['○', '◔', '◑', '◕', '●'][(frac * 4.0).round() as usize];
        cv.k_set(c0, row, glyph, color, parent, attr::BOLD);
        let s = format!("{} {}", core.title, val);
        cv.k_text(
            c0 + 2,
            row,
            &fit(s.trim(), w - 2),
            p.text,
            attr::BOLD,
            w - 2,
        );
        return;
    }
    let mut d = Dots::new(cells);
    let (dw, dh) = (d.w(), d.h());
    // A dot is 4 x 6 pixels (a cell is 8 x 24): work in pixels.
    let (cxp, cyp) = (dw as f64 * 4.0 / 2.0, dh as f64 * 6.0 / 2.0);
    let rad = (cxp.min(cyp) - 2.0).max(10.0);
    let start = g.start_angle.to_radians();
    let sweep = g.sweep_angle.clamp(1.0, 360.0).to_radians();
    let pt = |a: f64, r: f64| {
        (
            ((cxp + r * a.cos()) / 4.0).floor() as i32,
            ((cyp + r * a.sin()) / 6.0).floor() as i32,
        )
    };
    let track = p.parent.mix(p.text, 0.20);
    let mut track_d = Dots::new(cells);
    let mut value_d = Dots::new(cells);
    // Every dot whose center is in the ring and in the sweep: the ring is solid, its edges as fine as a dot.
    let thick = 12.0;
    for y in 0..dh {
        for x in 0..dw {
            let (dx, dy) = ((x as f64 + 0.5) * 4.0 - cxp, (y as f64 + 0.5) * 6.0 - cyp);
            let r = (dx * dx + dy * dy).sqrt();
            if r > rad || r < rad - thick {
                continue;
            }
            let rel = (dy.atan2(dx) - start).rem_euclid(std::f64::consts::TAU);
            if rel > sweep {
                continue;
            }
            if rel / sweep <= frac {
                value_d.set(x, y);
            } else {
                track_d.set(x, y);
            }
        }
    }
    let _ = (&mut d, pt);
    track_d.flush(cv, track);
    value_d.flush(cv, color);
    let mid = r0 + h / 2;
    cv.k_text(
        c0 + (w - text_width(&val) as i32) / 2,
        mid,
        &fit(&val, w),
        if enabled { p.text } else { p.muted },
        attr::BOLD,
        w,
    );
    if !core.title.is_empty() {
        let row = (mid + 1).min(r1 - 1);
        cv.k_text(
            c0 + (w - text_width(&core.title) as i32).max(0) / 2,
            row,
            &fit(&core.title, w),
            p.muted,
            0,
            w,
        );
    }
    if over {
        let _ = sk;
    }
}

// ----- HeatMap -----

#[cfg(feature = "heatmap")]
fn heatmap(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    let Some(m) = app.get::<dash::heatmap::HeatMap>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let font = app.effective_font(id);
    let lay = m.layout_with(&CellMetrics, &font, bounds.width(), bounds.height());
    fill(cv, cells, parent);
    let sn = |r: Rect| snap_cells(r.offset(bounds.left, bounds.top));
    let (gc0, gr0, gc1, gr1) = sn(lay.grid);
    let (rows, cols) = (lay.rows as i32, lay.cols as i32);
    if rows == 0 || cols == 0 || gc1 <= gc0 || gr1 <= gr0 {
        return;
    }
    let (gw, gh) = (gc1 - gc0, gr1 - gr0);
    // More data rows than cell rows: two to a cell, as half blocks (their values are left out).
    let hres = if rows > gh { 2 } else { 1 };
    let hh = gh * hres;
    let row_of = |hr: i32| (hr * rows / hh).min(rows - 1);
    // The half rows of data row `r`.
    let span = |r: i32| -> (i32, i32) {
        let a = (0..hh).find(|hr| row_of(*hr) == r).unwrap_or(0);
        let b = (a..hh)
            .take_while(|hr| row_of(*hr) == r)
            .last()
            .map_or(a, |x| x + 1);
        (a, b.max(a + 1).min(hh))
    };
    let col_of = |c: i32| (c * cols / gw.max(1)).min(cols - 1);
    let xe = |c: i32| gc0 + gw * c / cols;
    let (rl, cl) = (m.row_labels(), m.column_labels());
    let sel = m.selected();
    let pointer = if sk.under == Some(id) {
        sk.pointer
    } else {
        None
    };
    let hot_cell = pointer.and_then(|(pc, pr)| {
        if pc < gc0 || pc >= gc1 || pr < gr0 || pr >= gr1 {
            return None;
        }
        Some((
            row_of((pr - gr0) * hres) as usize,
            col_of(pc - gc0) as usize,
        ))
    });
    let color_at = |r: i32, c: i32| -> Rgb {
        let v = m.value(r as usize, c as usize).filter(|v| v.is_finite());
        let mut bg = match v {
            Some(v) => rgb_of(m.color_of(v)),
            None => parent.mix(p.text, 0.08),
        };
        if !enabled {
            bg = bg.mix(parent, 0.6);
        }
        if hot_cell == Some((r as usize, c as usize)) {
            bg = bg.mix(Rgb(255, 255, 255), 0.18);
        }
        bg
    };
    for cr in 0..gh {
        for cc in 0..gw {
            let c = col_of(cc);
            let top = color_at(row_of(cr * hres), c);
            let bot = color_at(row_of(cr * hres + hres - 1), c);
            if top == bot {
                cv.k_set(gc0 + cc, gr0 + cr, ' ', p.text, top, 0);
            } else {
                cv.k_set(gc0 + cc, gr0 + cr, '▀', top, bot, 0);
            }
        }
    }
    // The gap between columns: a hairline of the form's color on the last eighth of a wide cell.
    for c in 0..cols {
        if xe(c + 1) - xe(c) >= 4 {
            for cr in 0..gh {
                let bg = cv.k_bg(xe(c + 1) - 1, gr0 + cr);
                cv.k_set(xe(c + 1) - 1, gr0 + cr, '▕', parent, bg, 0);
            }
        }
    }
    // Values (whole-cell rows only).
    if hres == 1 && m.show_values {
        for r in 0..rows {
            let (a, b) = span(r);
            let row = gr0 + a + (b - a - 1) / 2;
            for c in 0..cols {
                let Some(v) = m.value(r as usize, c as usize).filter(|v| v.is_finite()) else {
                    continue;
                };
                let s = dash::format_value(v, m.value_format());
                let (ca, cb) = (
                    xe(c),
                    xe(c + 1) - if xe(c + 1) - xe(c) >= 4 { 1 } else { 0 },
                );
                let sw = text_width(&s) as i32;
                if sw <= cb - ca {
                    let bg = cv.k_bg(ca, row);
                    let selected = sel == Some((r as usize, c as usize));
                    cv.k_text(
                        ca + (cb - ca - sw) / 2,
                        row,
                        &s,
                        readable(bg),
                        if selected {
                            attr::BOLD | attr::UNDERLINE
                        } else {
                            0
                        },
                        cb - ca,
                    );
                }
            }
        }
    }
    // The selected cell, when the heat map has the focus: its frame.
    if let Some((sr, sc)) = sel
        && enabled
        && sk.focused == Some(id)
        && (sr as i32) < rows
        && (sc as i32) < cols
    {
        let (a, b) = span(sr as i32);
        let (ca, cb) = (xe(sc as i32), xe(sc as i32 + 1));
        for cr in a / hres..((b + hres - 1) / hres).min(gh) {
            let bg_l = cv.k_bg(ca, gr0 + cr);
            let bg_r = cv.k_bg(cb - 1, gr0 + cr);
            cv.k_set(ca, gr0 + cr, '▌', Rgb(255, 255, 255), bg_l, 0);
            cv.k_set(cb - 1, gr0 + cr, '▐', Rgb(255, 255, 255), bg_r, 0);
        }
    }
    // Column labels over their columns; when they do not fit, every k-th one.
    let widest = cl
        .iter()
        .map(|s| text_width(s) as i32)
        .max()
        .unwrap_or(1)
        .max(1);
    let colw = ((gw + cols - 1) / cols).max(1);
    let k = ((widest + 1 + colw - 1) / colw).max(1);
    let label_row = gr0 - 1;
    if label_row >= r0 {
        for c in (0..cols).step_by(k as usize) {
            if let Some(s) = cl.get(c as usize) {
                let (ca, cb) = (xe(c), xe((c + k).min(cols)));
                // Labels spread over several columns keep a blank between them.
                let room = (cb - ca - i32::from(k > 1)).max(1);
                let s = fit(s, room);
                let at = ca + ((cb - ca) - text_width(&s) as i32).max(0) / 2;
                cv.k_text(at, label_row, &s, p.muted, 0, room);
            }
        }
    }
    let mut last_row = i32::MIN;
    for r in 0..rows {
        if let Some(s) = rl.get(r as usize) {
            let (a, b) = span(r);
            let row = gr0 + (a + (b - a - 1) / 2) / hres;
            if row == last_row {
                continue;
            }
            last_row = row;
            let room = (gc0 - c0 - 1).max(0);
            let s = fit(s, room);
            cv.k_text(gc0 - 1 - text_width(&s) as i32, row, &s, p.muted, 0, room);
        }
    }
    // The legend: a gradient bar with its ends.
    let (lg0, lgr0, lg1, lgr1) = sn(lay.legend_bar);
    if lg1 > lg0 && lgr1 > lgr0 {
        let (lo, hi) = m.range();
        let horizontal = (lg1 - lg0) >= (lgr1 - lgr0);
        if horizontal {
            let row = lgr0 + (lgr1 - lgr0 - 1) / 2;
            for c in lg0..lg1 {
                let t = (c - lg0) as f64 / (lg1 - lg0 - 1).max(1) as f64;
                cv.k_set(
                    c,
                    row,
                    ' ',
                    p.text,
                    rgb_of(m.color_of(lo + (hi - lo) * t)),
                    0,
                );
            }
        } else {
            let len = lgr1 - lgr0;
            let col = lg0 + (lg1 - lg0 - 1) / 2;
            for r in lgr0..lgr1 {
                let t = 1.0 - (r - lgr0) as f64 / (len - 1).max(1) as f64;
                let c = rgb_of(m.color_of(lo + (hi - lo) * t));
                cv.k_set(col, r, ' ', p.text, c, 0);
                if col + 1 < c1 {
                    cv.k_set(col + 1, r, ' ', p.text, c, 0);
                }
            }
            let hi_s = dash::format_value(hi, m.value_format());
            let lo_s = dash::format_value(lo, m.value_format());
            if col + 5 < c1 {
                cv.k_text(
                    col + 3,
                    lgr0,
                    &fit(&hi_s, c1 - col - 3),
                    p.muted,
                    0,
                    c1 - col - 3,
                );
                cv.k_text(
                    col + 3,
                    lgr1 - 1,
                    &fit(&lo_s, c1 - col - 3),
                    p.muted,
                    0,
                    c1 - col - 3,
                );
            }
        }
    }
    let _ = r1;
}

// ----- Gantt -----

#[cfg(feature = "gantt")]
fn gantt(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    use dash::gantt::GanttZoom;
    let Some(g) = app.get::<dash::gantt::Gantt>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let font = app.effective_font(id);
    let (w, h) = (bounds.width(), bounds.height());
    let l = g.layout_with(&CellMetrics, &font, w, h);
    fill(cv, cells, parent);
    let cx = CELL.cx as f64;
    let col_f = |x: f64| c0 as f64 + x / cx;
    let (names_c1, body_c0) = (
        c0 + (l.names.right + 4) / CELL.cx,
        c0 + (l.body.left + 4) / CELL.cx,
    );
    let hdr_rows = (l.header.height() / CELL.cy).max(1);
    let body_r0 = r0 + hdr_rows;
    let rh = (l.row_height / CELL.cy).max(1);
    let scroll_rows = g.scroll_pos().1 / CELL.cy;
    let band = parent.mix(p.text, 0.06);
    let grid = parent.mix(p.text, 0.16);
    let hover = if sk.under == Some(id) {
        sk.pointer
    } else {
        None
    };
    let tasks = g.view();
    let today = g.today();
    let zoom = g.zoom();
    // ---- header ----
    for r in r0..body_r0.min(r1) {
        for c in c0..c1 {
            cv.k_set(c, r, ' ', p.text, band, 0);
        }
    }
    let first = g.date_at(&l, l.body.left);
    let last = g.date_at(&l, w).add_days(1);
    let month_name =
        |d: &crate::datetime::Date| crate::datetime::MONTH_NAMES[(d.month - 1) as usize];
    // The upper row: months (years when zoomed out); the lower: weeks, days or months.
    let put_units = |cv: &mut CellCanvas<'_>,
                     row: i32,
                     units: Vec<(crate::datetime::Date, crate::datetime::Date, String)>,
                     bold: bool| {
        for (d0, d1, label) in units {
            let (a, b) = (
                col_f(g.date_x(&l, d0)).round() as i32,
                col_f(g.date_x(&l, d1)).round() as i32,
            );
            if b <= body_c0 || a >= c1 {
                continue;
            }
            let from = a.max(body_c0);
            cv.k_set(
                from,
                row,
                if a >= body_c0 { '▏' } else { ' ' },
                grid,
                band,
                0,
            );
            let room = (b.min(c1) - from - 1).max(0);
            if room >= 1 && text_width(&label) as i32 <= room {
                cv.k_text(
                    from + 1,
                    row,
                    &label,
                    if bold { p.text } else { p.muted },
                    if bold { attr::BOLD } else { 0 },
                    room,
                );
            }
        }
    };
    {
        let mut upper = Vec::new();
        let mut d = crate::datetime::Date { day: 1, ..first };
        if zoom == GanttZoom::Month {
            d = crate::datetime::Date {
                year: first.year,
                month: 1,
                day: 1,
            };
            while d <= last {
                let next = crate::datetime::Date {
                    year: d.year + 1,
                    month: 1,
                    day: 1,
                };
                upper.push((d, next, d.year.to_string()));
                d = next;
            }
        } else {
            while d <= last {
                let next = d.add_months(1);
                upper.push((d, next, format!("{} {}", month_name(&d), d.year)));
                d = next;
            }
        }
        put_units(cv, r0, upper, true);
        let mut lower = Vec::new();
        match zoom {
            GanttZoom::Day => {
                let mut d = first;
                while d <= last {
                    lower.push((d, d.add_days(1), format!("{}", d.day)));
                    d = d.add_days(1);
                }
            }
            GanttZoom::Week => {
                let mut d = first.add_days(-(((first.weekday() + 6) % 7) as i64));
                while d <= last {
                    lower.push((
                        d,
                        d.add_days(7),
                        format!("{} {}", &month_name(&d)[..3], d.day),
                    ));
                    d = d.add_days(7);
                }
            }
            GanttZoom::Month => {
                let mut d = crate::datetime::Date { day: 1, ..first };
                while d <= last {
                    let next = d.add_months(1);
                    lower.push((d, next, month_name(&d)[..3].to_string()));
                    d = next;
                }
            }
        }
        if hdr_rows >= 2 {
            put_units(cv, r0 + 1, lower, false);
        }
    }
    // The names column's heading.
    cv.k_text(
        c0 + 1,
        r0 + hdr_rows - 1,
        "Task",
        p.muted,
        attr::BOLD,
        (names_c1 - c0 - 2).max(0),
    );
    // ---- rows ----
    let groups: Vec<String> = {
        let mut gs: Vec<String> = Vec::new();
        for t in &tasks {
            if !gs.contains(&t.group) {
                gs.push(t.group.clone());
            }
        }
        gs
    };
    let today_col = col_f(g.date_x(&l, today) + zoom.day_width() / 2.0).floor() as i32;
    for (i, t) in tasks.iter().enumerate() {
        let r = body_r0 + i as i32 * rh - scroll_rows;
        if r < body_r0 || r >= r1 {
            continue;
        }
        let sel = g.selected() == Some(i);
        let over = hover.is_some_and(|(_, pr)| pr >= r && pr < r + rh);
        let mut row_bg = if i % 2 == 1 {
            parent.mix(p.text, 0.035)
        } else {
            parent
        };
        if sel {
            row_bg = parent.mix(p.acc, 0.20);
        } else if over {
            row_bg = hot(row_bg);
        }
        for rr in r..(r + rh).min(r1) {
            for c in c0..c1 {
                cv.k_set(c, rr, ' ', p.text, row_bg, 0);
            }
        }
        // Weekends: a quiet shade on their columns.
        if g.show_weekends && zoom != GanttZoom::Month {
            let mut d = first;
            while d <= last {
                if d.weekday() == 0 || d.weekday() == 6 {
                    let (a, b) = (
                        col_f(g.date_x(&l, d)).round() as i32,
                        col_f(g.date_x(&l, d.add_days(1))).round() as i32,
                    );
                    for c in a.max(body_c0)..b.min(c1) {
                        for rr in r..(r + rh).min(r1) {
                            cv.k_set(c, rr, ' ', p.text, row_bg.mix(p.text, 0.045), 0);
                        }
                    }
                }
                d = d.add_days(1);
            }
        }
        if today_col >= body_c0 && today_col < c1 {
            for rr in r..(r + rh).min(r1) {
                cv.k_mark(today_col, rr, '┊', p.bad.mix(row_bg, 0.2), 0);
            }
        }
        let mid = r + (rh - 1) / 2;
        // The name (and the share done at its right).
        let name_w = (names_c1 - c0 - 2).max(1);
        let share = if t.milestone {
            String::new()
        } else {
            format!("{}%", t.progress)
        };
        let sw = text_width(&share) as i32;
        cv.k_text(
            c0 + 1,
            mid,
            &fit(t.title(), (name_w - sw - 1).max(1)),
            if enabled { p.text } else { p.muted },
            if sel { attr::BOLD } else { 0 },
            (name_w - sw - 1).max(1),
        );
        if !share.is_empty() && name_w > sw + 4 {
            cv.k_text(names_c1 - 1 - sw, mid, &share, p.muted, 0, sw);
        }
        // The bar.
        let color = rgb_of(if t.color != crate::types::Color::DEFAULT {
            t.color
        } else {
            dash::data_color(groups.iter().position(|x| *x == t.group).unwrap_or(0))
        });
        let color = if enabled {
            color
        } else {
            color.mix(parent, 0.6)
        };
        let a = col_f(g.date_x(&l, t.start));
        if t.milestone {
            let c = a.round() as i32;
            if c >= body_c0 && c < c1 {
                cv.k_mark(c, mid, '◆', p.warn, attr::BOLD);
                let label = fit(t.title(), (c1 - c - 2).max(1));
                cv.k_text(c + 2, mid, &label, p.text, 0, c1 - c - 2);
            }
            continue;
        }
        let b = col_f(g.date_x(&l, t.finish.add_days(1)));
        let (cs, mut ce) = (a.round() as i32, b.round() as i32);
        if ce <= cs {
            ce = cs + 1;
        }
        let (cs2, ce2) = (cs.max(body_c0), ce.min(c1));
        if ce2 <= cs2 {
            continue;
        }
        let done = (((ce - cs) as f64) * t.progress.clamp(0, 100) as f64 / 100.0).round() as i32;
        let rest = color.mix(row_bg, 0.55);
        for c in cs2..ce2 {
            let bg = if c - cs < done { color } else { rest };
            cv.k_set(c, mid, ' ', readable(bg), bg, 0);
        }
        // Rounded ends where the bar is not cut off.
        if ce - cs >= 3 {
            if cs >= body_c0 {
                cv.k_set(cs, mid, '▐', if done > 0 { color } else { rest }, row_bg, 0);
            }
            if ce <= c1 {
                cv.k_set(
                    ce - 1,
                    mid,
                    '▌',
                    if done >= ce - cs { color } else { rest },
                    row_bg,
                    0,
                );
            }
        }
        let inner = (ce2 - cs2 - 2).max(0);
        let label = t.title().to_string();
        if text_width(&label) as i32 <= inner && inner > 0 {
            let mut x = cs2 + 1;
            for ch in label.chars() {
                let bg = if x - cs < done { color } else { rest };
                cv.k_text(x, mid, &ch.to_string(), readable(bg), attr::BOLD, 1);
                x += char_width(ch) as i32;
            }
        } else if ce2 + 2 < c1 {
            cv.k_text(
                ce2 + 1,
                mid,
                &fit(&label, c1 - ce2 - 2),
                p.muted,
                0,
                c1 - ce2 - 2,
            );
        }
    }
    // The rule between the names and the timeline, and under the header.
    for r in r0..r1 {
        cv.k_mark(names_c1, r, '│', grid, 0);
    }
    if body_r0 > r0 && body_r0 - 1 < r1 {
        for c in c0..c1 {
            let cell = *cv.grid.at(c as usize, (body_r0 - 1) as usize);
            if cell.ch == ' ' {
                cv.k_set(c, body_r0 - 1, '▁', grid, band, 0);
            }
        }
    }
}

// ----- FlameGraph -----

#[cfg(feature = "flame-graph")]
fn flame(cv: &mut CellCanvas<'_>, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
    let Some(f) = app.get::<dash::flamegraph::FlameGraph>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    f.cell_px.set(CELL.cy);
    fill(cv, cells, parent);
    let rows = r1 - r0;
    let bars = f.cell_bars(rows);
    if bars.is_empty() {
        cv.k_text(c0 + 1, r0, &f.empty_text, p.muted, 0, c1 - c0 - 1);
        return;
    }
    let w = (c1 - c0) as f64;
    for b in &bars {
        let (cs, ce) = (
            (c0 as f64 + b.x * w).round() as i32,
            (c0 as f64 + (b.x + b.w) * w).round() as i32,
        );
        if ce <= cs {
            continue;
        }
        let row = if b.icicle {
            r0 + b.level as i32
        } else {
            r1 - 1 - b.level as i32
        };
        if row < r0 || row >= r1 {
            continue;
        }
        let mut col = rgb_of(b.color);
        if !enabled {
            col = col.mix(parent, 0.6);
        } else if b.dim {
            col = col.mix(parent, 0.7);
        } else if b.hot {
            col = col.mix(Rgb(255, 255, 255), 0.22);
        }
        if b.selected {
            col = p.acc;
        }
        for c in cs..ce {
            cv.k_set(c, row, ' ', readable(col), col, 0);
        }
        // A hairline between neighbors: the last eighth of a frame is the form's.
        if ce - cs >= 2 {
            cv.k_set(ce - 1, row, '▕', parent, col, 0);
        }
        let fg = if b.selected {
            readable(p.acc)
        } else {
            readable(col)
        };
        let room = ce - cs - 2;
        if room >= 2 {
            cv.k_text(
                cs + 1,
                row,
                &fit(&b.name, room),
                fg,
                if b.hit {
                    attr::BOLD | attr::UNDERLINE
                } else {
                    0
                },
                room,
            );
        }
    }
    // The hovered frame's values: a strip on the row farthest from the root.
    if sk.under == Some(id)
        && f.show_hover
        && let Some(b) = bars.iter().find(|b| b.hot)
    {
        let text = format!(" {} ", b.text);
        let row = if b.icicle { r1 - 1 } else { r0 };
        for (k, ch) in text.chars().enumerate() {
            if c0 + (k as i32) < c1 {
                cv.k_set(c0 + k as i32, row, ch, readable(p.acc), p.acc, attr::BOLD);
            }
        }
    }
}

// ----- the modern controls -----

/// A pill of `n` cells: rounded ends in `face`, the middle filled.
fn pill_at(cv: &mut CellCanvas<'_>, col: i32, row: i32, n: i32, face: Rgb, parent: Rgb) {
    cv.k_pill(col, row, n, face, parent, None);
}

fn skin_modern(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
    class: &str,
) {
    match class {
        #[cfg(feature = "rating")]
        "Rating" => rating(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "avatar")]
        "Avatar" => avatar(cv, app, id, cells),
        #[cfg(feature = "avatar")]
        "AvatarGroup" => avatar_group(cv, app, id, cells),
        "Skeleton" | "SkeletonPanel" => skeleton(cv, sk, app, id, cells),
        #[cfg(feature = "empty-state")]
        "EmptyState" => empty_state(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "stepper")]
        "Stepper" => stepper(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "breadcrumb")]
        "Breadcrumb" => breadcrumb(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "chip")]
        "ChipGroup" => chip_group(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "buttongroup")]
        "CategoryButtons" => category_buttons(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "colorbutton")]
        "ColorButton" => color_button(cv, sk, app, id, cells),
        _ => super::skin_nav::skin(cv, sk, app, id, bounds, cells, class),
    }
}

#[cfg(feature = "rating")]
fn rating(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    let Some(r) = app.get::<crate::rating::Rating>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let row = (r0 + r1 - 1) / 2;
    fill(cv, cells, parent);
    let shown = r.hover_value().unwrap_or(r.value());
    let n = r.max_value.max(1);
    let gold = if r.star_color == crate::types::Color::DEFAULT {
        Rgb(246, 189, 46)
    } else {
        rgb_of(r.star_color)
    };
    let lit = if !enabled {
        p.muted.mix(parent, 0.5)
    } else if r.hover_value().is_some() {
        gold.mix(Rgb(255, 255, 255), 0.25)
    } else {
        gold
    };
    let empty = parent.mix(p.text, 0.26);
    for i in 0..n {
        let rect = r.star_rect(i);
        let col = c0 + ((rect.left + rect.right) / 2).div_euclid(CELL.cx);
        let part = (shown - i as f64).clamp(0.0, 1.0);
        let (ch, fg) = if part >= 0.99 {
            ('★', lit)
        } else if part >= 0.45 {
            ('★', lit.mix(empty, 0.5))
        } else {
            ('☆', empty.mix(p.text, 0.1))
        };
        if col < c1 {
            cv.k_mark(col, row, ch, fg, if part >= 0.45 { attr::BOLD } else { 0 });
        }
    }
    let _ = (sk, bounds);
}

#[cfg(feature = "avatar")]
fn avatar_fill(name: &str, color: crate::types::Color, enabled: bool, parent: Rgb) -> Rgb {
    let c = rgb_of(if color == crate::types::Color::DEFAULT {
        crate::avatar::avatar_color(name)
    } else {
        color
    });
    if enabled { c } else { c.mix(parent, 0.55) }
}

#[cfg(feature = "avatar")]
fn status_color(p: &Pal, s: crate::avatar::AvatarStatus) -> Option<Rgb> {
    use crate::avatar::AvatarStatus as S;
    match s {
        S::None => None,
        S::Online => Some(p.good),
        S::Away => Some(p.warn),
        S::Busy => Some(p.bad),
        S::Offline => Some(p.muted),
    }
}

#[cfg(feature = "avatar")]
fn avatar(cv: &mut CellCanvas<'_>, app: &App, id: ComponentId, cells: Cells) {
    let Some(a) = app.get::<crate::avatar::Avatar>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    fill(cv, cells, parent);
    let name = k_prop_str(app, id, "Caption");
    let text = if a.initials.is_empty() {
        crate::avatar::initials(&name)
    } else {
        a.initials.clone()
    };
    let text = if text.is_empty() {
        "?".to_string()
    } else {
        text
    };
    let face = avatar_fill(&name, a.avatar_color, enabled, parent);
    let row = (r0 + r1 - 1) / 2;
    let w = (text_width(&text) as i32 + 2).max(4).min(c1 - c0);
    cv.k_pill(c0, row, w, face, parent, None);
    let at = c0 + (w - text_width(&text) as i32) / 2;
    cv.k_text(at, row, &text, readable(face), attr::BOLD, w - 2);
    if let Some(sc) = status_color(&p, a.status)
        && c0 + w < c1
    {
        cv.k_set(c0 + w, row, '●', sc, parent, attr::BOLD);
    }
}

#[cfg(feature = "avatar")]
fn avatar_group(cv: &mut CellCanvas<'_>, app: &App, id: ComponentId, cells: Cells) {
    let Some(g) = app.get::<crate::avatar::AvatarGroup>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    fill(cv, cells, parent);
    let row = (r0 + r1 - 1) / 2;
    let (shown, more) = g.visible_counts();
    let mut x = c0;
    // `◖AL◖GH◖+3◗`: each avatar's round start overlaps the end of the one before.
    let mut prev: Option<Rgb> = None;
    let mut draw = |cv: &mut CellCanvas<'_>, x: &mut i32, label: &str, face: Rgb, last: bool| {
        if *x + 3 > c1 {
            return;
        }
        cv.k_set(*x, row, '▐', face, prev.unwrap_or(parent), 0);
        cv.k_set(*x + 1, row, ' ', readable(face), face, 0);
        cv.k_set(*x + 2, row, ' ', readable(face), face, 0);
        cv.k_text(*x + 1, row, label, readable(face), attr::BOLD, 2);
        if last && *x + 3 < c1 {
            cv.k_set(*x + 3, row, '▌', face, parent, 0);
        }
        prev = Some(face);
        *x += 3;
    };
    let items: Vec<_> = g.items().iter().take(shown).collect();
    let n = items.len();
    for (i, it) in items.iter().enumerate() {
        let face = avatar_fill(&it.name, crate::types::Color::DEFAULT, enabled, parent);
        let label: String = crate::avatar::initials(&it.name).chars().take(2).collect();
        draw(cv, &mut x, &label, face, i + 1 == n && more == 0);
    }
    if more > 0 {
        let face = parent.mix(p.text, 0.20);
        draw(cv, &mut x, &format!("+{more}"), face, true);
    }
    let _ = r1;
}

fn skeleton(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    (c0, r0, c1, r1): Cells,
) {
    // What the control filled itself with is the ground; whatever differs from it is a placeholder shape.
    let ground = app
        .paint_info(id)
        .map_or_else(|| cv.k_bg(c0, r0), |i| rgb_of(i.color));
    let base = ground.mix(k_text(), 0.08);
    // The shimmer: a soft band that travels across.
    let span = (c1 - c0 + 12).max(1) as u64;
    let center = ((sk.tick * 2) % (span * 2)) as i32 / 2 - 6 + c0;
    for r in r0..r1 {
        for c in c0..c1 {
            let Some(cell) = cv.grid.get(c, r) else {
                continue;
            };
            if cell.bg != ground && cell.ch == ' ' || (cell.bg != ground && "▀▄".contains(cell.ch))
            {
                let d = (c - center).abs();
                let glow = if d <= 6 {
                    (1.0 - d as f32 / 7.0) * 0.40
                } else {
                    0.0
                };
                let bg = base.mix(k_text(), glow);
                if cell.ch == ' ' {
                    cv.k_set(c, r, ' ', k_text(), bg, 0);
                } else {
                    let g = cell.ch;
                    cv.k_set(c, r, g, bg, ground, 0);
                }
            } else if cell.fg != ground && "▀▄".contains(cell.ch) && cell.bg == ground {
                let d = (c - center).abs();
                let glow = if d <= 6 {
                    (1.0 - d as f32 / 7.0) * 0.40
                } else {
                    0.0
                };
                cv.k_set(c, r, cell.ch, base.mix(k_text(), glow), ground, 0);
            }
        }
    }
}

#[cfg(feature = "empty-state")]
fn icon_glyph(name: &str) -> &'static str {
    let n = name.split('|').next().unwrap_or("");
    match n {
        "inbox" | "mail" => "✉",
        "search" => "⌕",
        "folder" => "▣",
        "file" | "file-text" => "▤",
        "bell" => "♪",
        "star" => "★",
        "heart" => "♥",
        "image" => "▨",
        "users" | "user" => "☺",
        "cloud" => "☁",
        "info" => "ⓘ",
        _ => "◌",
    }
}

#[cfg(feature = "empty-state")]
fn empty_state(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    let Some(e) = app.get::<crate::emptystate::EmptyState>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let font = app.effective_font(id);
    let l = e.layout(&CellMetrics, &font);
    let sn = |r: Rect| snap_cells(r.offset(bounds.left, bounds.top));
    let tr0 = l.title.first().map(|(r, _)| sn(*r).1).unwrap_or(r0 + 1);
    let mid = (c0 + c1) / 2;
    // The icon: a glyph on an accent-tinted tile above the title, 7 cells wide and up to 3 rows high.
    if !e.icon_name.is_empty() {
        let glyph = icon_glyph(&e.icon_name);
        let ic = if enabled { p.acc } else { p.muted };
        let tint = parent.mix(ic, 0.22);
        let rows = if tr0 - r0 >= 4 { 3 } else { 1 };
        let top = (tr0 - rows - if rows == 3 { 1 } else { 0 }).max(r0);
        for r in top..top + rows {
            for c in mid - 3..mid + 4 {
                cv.k_set(c, r, ' ', ic, tint, 0);
            }
        }
        cv.k_text(mid, top + rows / 2, glyph, ic, attr::BOLD, 2);
    }
    if let Some(b) = l.button {
        let (bc0, br0, bc1, br1) = sn(b);
        let row = (br0 + br1 - 1) / 2;
        let caption = e.button_caption();
        let w = (text_width(&caption) as i32 + 4).max(6);
        let (a, z) = (mid - w / 2, mid - w / 2 + w);
        let over = sk.under == Some(id)
            && sk
                .pointer
                .is_some_and(|(pc, pr)| pc >= a && pc < z && pr == row);
        let down = over && sk.pressed == Some(id);
        let mut face = if enabled && e.button_enabled() {
            p.acc
        } else {
            parent.mix(p.text, 0.15)
        };
        if down {
            face = face.mix(Rgb(0, 0, 0), 0.2);
        } else if over {
            face = face.mix(Rgb(255, 255, 255), 0.12);
        }
        for r in br0..br1 {
            for c in (bc0 - 1).max(c0)..(bc1 + 1).min(c1) {
                cv.k_set(c, r, ' ', p.text, parent, 0);
            }
        }
        cv.k_pill(a, row, w, face, parent, None);
        cv.k_text(
            a + (w - text_width(&caption) as i32) / 2,
            row,
            &caption,
            readable(face),
            attr::BOLD,
            w - 2,
        );
    }
    let _ = r1;
}

#[cfg(feature = "stepper")]
fn stepper(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    use crate::stepper::StepStatus as S;
    let Some(s) = app.get::<crate::stepper::Stepper>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    fill(cv, cells, parent);
    let views = s.views();
    let rects = s.step_rects(CELL.cy);
    let sn = |r: Rect| snap_cells(r.offset(bounds.left, bounds.top));
    let acc = p.acc;
    let hover_step = if sk.under == Some(id) {
        sk.pointer.and_then(|(pc, pr)| {
            rects.iter().position(|r| {
                let c = sn(r.cell);
                pc >= c.0 && pc < c.2 && pr >= c.1 && pr < c.3
            })
        })
    } else {
        None
    };
    let vertical = rects.len() > 1
        && rects[1].circle.top > rects[0].circle.bottom
        && rects[1].circle.left <= rects[0].circle.right;
    let centers: Vec<(i32, i32)> = rects
        .iter()
        .map(|r| {
            let c = sn(r.circle);
            ((c.0 + c.2 - 1) / 2, (c.1 + c.3 - 1) / 2)
        })
        .collect();
    // The connectors, under the markers.
    for i in 0..centers.len().saturating_sub(1) {
        let done = matches!(s.status(i), S::Done) && !matches!(s.status(i + 1), S::Disabled);
        let (a, b) = (centers[i], centers[i + 1]);
        let (col, ch) = if done && enabled {
            (acc, '━')
        } else {
            (parent.mix(p.text, 0.28), '─')
        };
        if !vertical {
            for c in a.0 + 3..b.0 - 2 {
                cv.k_set(c, a.1, ch, col, parent, 0);
            }
        } else {
            for r in a.1 + 1..b.1 {
                cv.k_set(
                    a.0,
                    r,
                    if done && enabled { '┃' } else { '│' },
                    col,
                    parent,
                    0,
                );
            }
        }
    }
    for (i, (v, sr)) in views.iter().zip(&rects).enumerate() {
        let st = s.status(i);
        let (cx, cy) = centers[i];
        let hot_step = hover_step == Some(i) && enabled;
        let (face, fg, glyph) = match st {
            S::Done => (acc, readable(acc), "✓".to_string()),
            S::Current => (acc, readable(acc), (i + 1).to_string()),
            S::Error => (p.bad, Rgb(255, 255, 255), "!".to_string()),
            S::Disabled => (
                parent.mix(p.text, 0.10),
                p.muted.mix(parent, 0.5),
                (i + 1).to_string(),
            ),
            S::Upcoming => (parent.mix(p.text, 0.18), p.text, (i + 1).to_string()),
        };
        let face = if !enabled {
            face.mix(parent, 0.55)
        } else if hot_step {
            face.mix(Rgb(255, 255, 255), 0.14)
        } else {
            face
        };
        pill_at(cv, cx - 1, cy, 3, face, parent);
        cv.k_set(cx, cy, ' ', fg, face, 0);
        cv.k_text(
            cx - (text_width(&glyph) as i32 - 1) / 2,
            cy,
            &glyph,
            fg,
            attr::BOLD,
            2,
        );
        let cap = sn(sr.caption);
        let cap_w = (cap.2 - cap.0).max(1);
        let cap_text = fit(&v.caption, cap_w);
        let (cc, cr) = if vertical {
            (cap.0, cap.1)
        } else {
            (
                cap.0 + (cap_w - text_width(&cap_text) as i32).max(0) / 2,
                cap.1,
            )
        };
        let cap_fg = match st {
            S::Current | S::Done => p.text,
            S::Error => p.bad,
            S::Disabled => p.muted.mix(parent, 0.5),
            S::Upcoming => p.muted,
        };
        if cr < r1 {
            cv.k_text(
                cc,
                cr,
                &cap_text,
                cap_fg,
                if st == S::Current { attr::BOLD } else { 0 },
                cap_w,
            );
        }
        if !v.description.is_empty() {
            let d = sn(sr.description);
            let dw = (d.2 - d.0).max(1);
            let dt = fit(&v.description, dw);
            let dc = if vertical {
                d.0
            } else {
                d.0 + (dw - text_width(&dt) as i32).max(0) / 2
            };
            if d.1 < r1 {
                cv.k_text(dc, d.1, &dt, p.muted, attr::DIM, dw);
            }
        }
        if sk.focused == Some(id) && s.focused_step() == i as i32 {
            cv.k_set(cx - 2, cy, '▕', acc, parent, 0);
            cv.k_set(cx + 2, cy, '▏', acc, parent, 0);
        }
    }
    let _ = c1;
}

#[cfg(feature = "breadcrumb")]
fn breadcrumb(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    use crate::breadcrumb::CrumbPart;
    let Some(b) = app.get::<crate::breadcrumb::Breadcrumb>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let font = app.effective_font(id);
    let parts = b.layout(&CellMetrics, &font);
    let n = b.items().len();
    fill(cv, cells, parent);
    let sn = |r: Rect| snap_cells(r.offset(bounds.left, bounds.top));
    let row_of = |c: (i32, i32, i32, i32)| (c.1 + c.3 - 1) / 2;
    let pointer = if sk.under == Some(id) {
        sk.pointer
    } else {
        None
    };
    for part in &parts {
        match part {
            CrumbPart::Separator(sr) => {
                let c = sn(*sr);
                cv.k_text(
                    (c.0 + c.2 - 1) / 2,
                    row_of(c),
                    "›",
                    p.muted.mix(parent, 0.4),
                    0,
                    1,
                );
            }
            CrumbPart::Item(i, hr, caption) => {
                let c = sn(*hr);
                let current = *i == n - 1;
                let over = pointer
                    .is_some_and(|(pc, pr)| pc >= c.0 && pc < c.2 && pr >= c.1 && pr < c.3)
                    && !current;
                let w = text_width(caption) as i32;
                let at = c.0 + ((c.2 - c.0) - w).max(0) / 2;
                let fg = if !enabled {
                    p.muted.mix(parent, 0.5)
                } else if current {
                    p.text
                } else if over {
                    p.acc
                } else {
                    p.muted.mix(p.acc, 0.35)
                };
                cv.k_text(
                    at,
                    row_of(c),
                    caption,
                    fg,
                    if current {
                        attr::BOLD
                    } else if over {
                        attr::UNDERLINE
                    } else {
                        0
                    },
                    (c1 - at).max(0),
                );
            }
            CrumbPart::Overflow(hr, _) => {
                let c = sn(*hr);
                let over =
                    pointer.is_some_and(|(pc, pr)| pc >= c.0 && pc < c.2 && pr >= c.1 && pr < c.3);
                cv.k_text(
                    (c.0 + c.2 - 1) / 2,
                    row_of(c),
                    "…",
                    if over { p.acc } else { p.muted },
                    0,
                    1,
                );
            }
        }
    }
    let _ = r1;
}

#[cfg(feature = "chip")]
fn chip_group(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    let Some(g) = app.get::<crate::chip::ChipGroup>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    fill(cv, cells, parent);
    let pointer = if sk.under == Some(id) {
        sk.pointer
    } else {
        None
    };
    // The control's own character layout: a chip is its caption with a cell either side, one cell between, rows a
    // cell high.
    let (mut x, mut y) = (c0, r0);
    for it in g.items().iter() {
        let checked = g.shows_check(it);
        let body = format!("{}{}", if checked { "✓ " } else { "" }, it.caption);
        let w = text_width(&body) as i32 + 2 + if it.closable { 2 } else { 0 };
        if x > c0 && x + w > c1 {
            x = c0;
            y += 1;
        }
        if y >= r1 {
            break;
        }
        let over = pointer.is_some_and(|(pc, pr)| pr == y && pc >= x && pc < x + w);
        let down = over && sk.pressed == Some(id);
        let ok = enabled && it.enabled();
        let base = if checked {
            p.acc
        } else {
            parent.mix(p.text, 0.13)
        };
        let mut face = if down {
            base.mix(Rgb(0, 0, 0), 0.2)
        } else if over {
            if checked {
                base.mix(Rgb(255, 255, 255), 0.12)
            } else {
                hot(base)
            }
        } else {
            base
        };
        if !ok {
            face = parent.mix(p.text, 0.08);
        }
        let fg = if !ok {
            p.muted.mix(parent, 0.5)
        } else {
            readable(face)
        };
        cv.k_pill(x, y, w, face, parent, None);
        cv.k_text(
            x + 1,
            y,
            &body,
            fg,
            if checked { attr::BOLD } else { 0 },
            w - 2 - if it.closable { 2 } else { 0 },
        );
        if it.closable {
            cv.k_set(x + w - 3, y, '×', fg, face, 0);
        }
        x += w + 1;
    }
    let _ = bounds;
}

#[cfg(feature = "buttongroup")]
fn category_buttons(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    use crate::buttongroup::CategoryHit;
    let Some(b) = app.get::<crate::buttongroup::CategoryButtons>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let (hits, _) = b.layout(&CellMetrics);
    let top = b.scroll_top();
    let band = parent.mix(p.text, 0.10);
    for (hit, r) in hits {
        let CategoryHit::Header(i) = hit else {
            continue;
        };
        let c = snap_cells(r.offset(bounds.left, bounds.top - top));
        let row = c.1;
        if row < r0 || row >= r1 {
            continue;
        }
        let collapsed = b.categories().get(i).is_some_and(|x| x.collapsed);
        let over = sk.under == Some(id) && sk.pointer.is_some_and(|(_, pr)| pr == row);
        let bg = if over { hot(band) } else { band };
        for col in c.0.max(c0)..c.2.min(c1) {
            cv.k_set(col, row, ' ', p.text, bg, 0);
        }
        let ch = if collapsed { '▸' } else { '▾' };
        cv.k_set(
            c.0 + 1,
            row,
            ch,
            if enabled { p.acc } else { p.muted },
            bg,
            attr::BOLD,
        );
        let caption = b
            .categories()
            .get(i)
            .map(|x| x.caption.clone())
            .unwrap_or_default();
        cv.k_text(
            c.0 + 3,
            row,
            &fit(&caption, (c.2 - c.0 - 4).max(1)),
            if enabled { p.text } else { p.muted },
            attr::BOLD,
            (c.2 - c.0 - 4).max(1),
        );
    }
}

#[cfg(feature = "colorbutton")]
fn color_button(cv: &mut CellCanvas<'_>, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
    let Some(b) = app.get::<crate::colorbutton::ColorButton>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let row = (r0 + r1 - 1) / 2;
    let face = cv.k_bg(c0 + 1, row);
    let enabled = app.is_enabled(id);
    let caption = b.caption().replace('&', "");
    let w = c1 - c0;
    if w < 8 {
        return;
    }
    for c in c0 + 1..c1 - 1 {
        cv.k_set(c, row, ' ', k_text(), face, 0);
    }
    // The swatch: two cells of the color, between hairlines of the text color.
    let sw = rgb_of(if enabled {
        b.button_color()
    } else {
        crate::types::Color::GRAY_TEXT
    });
    let edge = face.mix(k_text(), 0.45);
    cv.k_set(c0 + 2, row, '▐', edge, face, 0);
    cv.k_set(c0 + 3, row, ' ', sw, sw, 0);
    cv.k_set(c0 + 4, row, ' ', sw, sw, 0);
    cv.k_set(c0 + 5, row, '▌', edge, face, 0);
    let label = if caption.is_empty() {
        b.button_color()
            .to_rfm()
            .trim_start_matches("cl")
            .to_string()
    } else {
        caption
    };
    let room = (c1 - c0 - 9).max(0);
    cv.k_text(
        c0 + 7,
        row,
        &fit(&label, room),
        if enabled {
            k_text()
        } else {
            face.mix(k_text(), 0.5)
        },
        0,
        room,
    );
    let _ = sk;
}
