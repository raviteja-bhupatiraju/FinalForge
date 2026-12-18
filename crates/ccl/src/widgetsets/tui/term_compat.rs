//! What a terminal that is not truecolor, or not UTF-8, gets of the design.
//!
//! The widgets paint into a grid of 24-bit colors.  A 256-color terminal is served by the encoder's nearest-color
//! mapping alone, but sixteen colors (or eight, or none) cannot tell the surface levels, the accent and the outline
//! apart by "nearest": every dark surface is black, the accent turns to a muddy blue, gray text vanishes on gray.
//! [`adapt`] runs over the finished frame, before it reaches the terminal, and chooses the colors the way the design
//! would have: each background takes the surface level (black, gray, silver, white) or the hue it stands for, and
//! each foreground the nearest color that still reads on that background.  The result holds exact palette colors, so
//! the encoder writes what was chosen.
//!
//! The glyphs have the same two stages: a Linux console draws the box and block characters of its font only, a
//! terminal in a non-UTF-8 locale or a VT100 draws ASCII only, and [`Glyphs`] says which; [`adapt`] folds the
//! characters the terminal cannot show into ones it can (`┌` to `+`, `█` to `#`, `⣿` to `*`).

use super::cell::{ColorDepth, Grid, Rgb, attr};

/// The characters a terminal shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyphs {
    /// Unicode: everything.
    Full,
    /// The Linux console: the single and double box lines, the half and full blocks, shades and arrows of its font.
    Console,
    /// ASCII only (a locale that is not UTF-8, a VT100).
    Ascii,
}

impl Glyphs {
    /// What the environment allows.  `unicode` is [`Caps::unicode`](super::cell::Caps).
    pub fn from_env(unicode: bool, env: impl Fn(&str) -> Option<String>) -> Glyphs {
        let term = env("TERM").unwrap_or_default();
        if !unicode
            || term == "dumb"
            || term == "vt52"
            || (term.starts_with("vt") && term[2..].starts_with(|c: char| c.is_ascii_digit()))
            || term == "ansi"
            || term == "cons25"
        {
            Glyphs::Ascii
        } else if term == "linux" {
            Glyphs::Console
        } else {
            Glyphs::Full
        }
    }
}

/// Whether the locale says the terminal speaks UTF-8: `LC_ALL`, else `LC_CTYPE`, else `LANG`; a locale that names a
/// charset other than UTF-8 (or is `C`/`POSIX`) is not.  No locale at all is taken as UTF-8 (a bare container whose
/// terminal is a modern one).
pub fn locale_is_utf8(env: impl Fn(&str) -> Option<String>) -> bool {
    for k in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Some(v) = env(k).filter(|v| !v.is_empty()) {
            let l = v.to_ascii_lowercase();
            return l.contains("utf-8") || l.contains("utf8");
        }
    }
    true
}

// ----- glyphs -----

/// The character to show in place of `ch` on a terminal that shows `level` (`ch` itself when it can).
pub fn fold(ch: char, level: Glyphs) -> char {
    if level == Glyphs::Full || ch.is_ascii() {
        return ch;
    }
    let o = ch as u32;
    if level == Glyphs::Console {
        match o {
            // Box drawing the console font has: single and double lines (not the heavy, dashed or rounded ones).
            0x2500 | 0x2502 | 0x250C | 0x2510 | 0x2514 | 0x2518 | 0x251C | 0x2524 | 0x252C
            | 0x2534 | 0x253C => return ch,
            0x2550..=0x256C => return ch,
            0x2580 | 0x2584 | 0x2588 | 0x258C | 0x2590 | 0x2591 | 0x2592 | 0x2593 => return ch,
            0x25B2
            | 0x25BA
            | 0x25BC
            | 0x25C4
            | 0x25A0
            | 0x2022
            | 0x00B7
            | 0x2190..=0x2193
            | 0x2195 => return ch,
            0x00A0..=0x00FF => return ch,
            _ => {}
        }
    }
    match o {
        // Box drawing: heavy and dashed lines are light ones, arcs are corners.
        0x2500
        | 0x2501
        | 0x2504..=0x2505
        | 0x2508..=0x2509
        | 0x254C..=0x254D
        | 0x2574
        | 0x2576
        | 0x2578
        | 0x257A
        | 0x257C
        | 0x257E => {
            if level == Glyphs::Ascii {
                '-'
            } else {
                '─'
            }
        }
        0x2502
        | 0x2503
        | 0x2506..=0x2507
        | 0x250A..=0x250B
        | 0x254E..=0x254F
        | 0x2575
        | 0x2577
        | 0x2579
        | 0x257B
        | 0x257D
        | 0x257F => {
            if level == Glyphs::Ascii {
                '|'
            } else {
                '│'
            }
        }
        0x2550 => '=',
        0x2551 => '|',
        0x250C..=0x2513 | 0x2514..=0x254B | 0x2552..=0x256C | 0x2570..=0x2573 | 0x256D..=0x256F => {
            if level == Glyphs::Ascii {
                '+'
            } else {
                match o {
                    0x250C | 0x250D | 0x250E | 0x250F | 0x256D => '┌',
                    0x2510..=0x2513 | 0x256E => '┐',
                    0x2514..=0x2517 | 0x2570 => '└',
                    0x2518..=0x251B | 0x256F => '┘',
                    0x251C..=0x2523 => '├',
                    0x2524..=0x252B => '┤',
                    0x252C..=0x2533 => '┬',
                    0x2534..=0x253B => '┴',
                    _ => '┼',
                }
            }
        }
        // Blocks.
        0x2580 => {
            if level == Glyphs::Ascii {
                '"'
            } else {
                '▀'
            }
        }
        0x2581 => '_',
        0x2582..=0x2586 => {
            if level == Glyphs::Ascii {
                '_'
            } else {
                '▄'
            }
        }
        0x2587 | 0x2588 => {
            if level == Glyphs::Ascii {
                '#'
            } else {
                '█'
            }
        }
        0x2589..=0x258A => {
            if level == Glyphs::Ascii {
                '#'
            } else {
                '█'
            }
        }
        0x258B..=0x258E => {
            if level == Glyphs::Ascii {
                '|'
            } else {
                '▌'
            }
        }
        0x258F => '|',
        0x2590 => {
            if level == Glyphs::Ascii {
                '|'
            } else {
                '▐'
            }
        }
        0x2591 => '.',
        0x2592 => ':',
        0x2593 => '#',
        0x2594 => '"',
        0x2595 => '|',
        0x2596..=0x259F => {
            if level == Glyphs::Ascii {
                '#'
            } else {
                '█'
            }
        }
        // Braille (charts, sparklines): a dot where something is drawn.
        0x2800 => ' ',
        0x2801..=0x28FF => {
            if (o - 0x2800).count_ones() >= 4 {
                '*'
            } else {
                '.'
            }
        }
        // Shapes and marks.
        0x25A0 | 0x25A1 | 0x25AA | 0x25AB | 0x25FC | 0x25FB | 0x2610 | 0x2611 | 0x2612 | 0x25A3 => {
            match ch {
                '☑' => 'x',
                '▣' => '-',
                '☐' => ' ',
                _ => '#',
            }
        }
        0x25B2 | 0x25B4 | 0x25B3 | 0x2191 | 0x2303 => '^',
        0x25BC | 0x25BE | 0x25BD | 0x2193 | 0x2304 => 'v',
        0x25C0 | 0x25C4 | 0x25C2 | 0x25C1 | 0x2190 | 0x2039 => '<',
        0x25B6 | 0x25BA | 0x25B8 | 0x25B7 | 0x2192 | 0x203A => '>',
        0x25CF | 0x25C9 | 0x25CB | 0x25CE | 0x25EF | 0x2022 | 0x25E6 | 0x2219 | 0x00B7 => '*',
        0x25C6 | 0x25C7 | 0x25CA => '*',
        0x2713 | 0x2714 | 0x2705 => 'v',
        0x2715..=0x2718 | 0x00D7 | 0x2A2F => 'x',
        0x2026 => '.',
        0x2013 | 0x2014 | 0x2212 => '-',
        0x2018 | 0x2019 => '\'',
        0x201C | 0x201D => '"',
        0x2195 => '|',
        0x2630 | 0x2261 => '=',
        0x00A0 => ' ',
        // Accented Latin: the letter.
        0x00C0..=0x00C5 => 'A',
        0x00C7 => 'C',
        0x00C8..=0x00CB => 'E',
        0x00CC..=0x00CF => 'I',
        0x00D1 => 'N',
        0x00D2..=0x00D6 | 0x00D8 => 'O',
        0x00D9..=0x00DC => 'U',
        0x00E0..=0x00E5 => 'a',
        0x00E7 => 'c',
        0x00E8..=0x00EB => 'e',
        0x00EC..=0x00EF => 'i',
        0x00F1 => 'n',
        0x00F2..=0x00F6 | 0x00F8 => 'o',
        0x00F9..=0x00FC => 'u',
        0x00FD | 0x00FF => 'y',
        _ => '?',
    }
}

/// Folds the glyphs of `grid` for `level`: a wide character becomes one `?`-like character in a one-cell cell.
fn fold_grid(grid: &mut Grid, level: Glyphs) {
    for c in grid.cells.iter_mut() {
        if c.width == 0 {
            // The second half of a wide character: a blank of its own.
            c.ch = ' ';
            c.width = 1;
        } else if c.width == 2 {
            c.ch = '?';
            c.width = 1;
        } else if !c.ch.is_ascii() {
            // (A folded character is one column wide.)
            c.ch = fold(c.ch, level);
        }
    }
}

// ----- colors -----

/// The 16 colors as the encoder and `xterm` know them (what a palette "should" be: terminals differ, the relations
/// between the colors do not).
const REF: [Rgb; 16] = [
    Rgb(0, 0, 0),
    Rgb(205, 0, 0),
    Rgb(0, 205, 0),
    Rgb(205, 205, 0),
    Rgb(0, 0, 238),
    Rgb(205, 0, 205),
    Rgb(0, 205, 205),
    Rgb(229, 229, 229),
    Rgb(127, 127, 127),
    Rgb(255, 0, 0),
    Rgb(0, 255, 0),
    Rgb(255, 255, 0),
    Rgb(92, 92, 255),
    Rgb(255, 0, 255),
    Rgb(0, 255, 255),
    Rgb(255, 255, 255),
];

fn dist(a: Rgb, b: Rgb) -> i32 {
    let (dr, dg, db) = (
        a.0 as i32 - b.0 as i32,
        a.1 as i32 - b.1 as i32,
        a.2 as i32 - b.2 as i32,
    );
    2 * dr * dr + 4 * dg * dg + 3 * db * db
}

fn lum_of(i: u8) -> i32 {
    REF[i as usize].lum() as i32
}

/// Hue in degrees (0 to 360) of a color that is not gray.
fn hue(c: Rgb) -> f32 {
    let (r, g, b) = (c.0 as f32, c.1 as f32, c.2 as f32);
    let mx = r.max(g).max(b);
    let mn = r.min(g).min(b);
    let d = (mx - mn).max(1.0);
    let h = if mx == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if mx == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h * 60.0
}

/// The palette index of a background: surface levels for the grays, the hue for the colored ones.
/// `bright`: the terminal has the bright colors as backgrounds (16 colors), else only the first eight.
pub fn bg_index(c: Rgb, bright: bool) -> u8 {
    let mx = c.0.max(c.1).max(c.2) as i32;
    let mn = c.0.min(c.1).min(c.2) as i32;
    let chroma = mx - mn;
    if mx >= 105 && chroma >= 40 && chroma * 100 / mx.max(1) >= 30 {
        let h = hue(c);
        let base: u8 = match h {
            h if !(30.0..330.0).contains(&h) => 1,
            h if h < 90.0 => 3,
            h if h < 160.0 => 2,
            h if h < 200.0 => 6,
            h if h < 270.0 => 4,
            _ => 5,
        };
        return if bright && c.lum() >= 170 {
            base + 8
        } else {
            base
        };
    }
    let l = c.lum();
    if !bright {
        return if l < 120 { 0 } else { 7 };
    }
    if super::theme::textual() {
        // The Textual surfaces are close steps: the screen and the fields are one level (a field is underlined), the
        // panels (buttons, bars, menus) the next.
        return match l {
            0..36 => 0,
            36..150 => 8,
            150..212 => 7,
            _ => 15,
        };
    }
    match l {
        0..52 => 0,
        52..150 => 8,
        150..236 => 7,
        _ => 15,
    }
}

/// The palette index of a foreground `c` over background index `bg`: the nearest color that is `min` apart in
/// brightness from the background (so text reads, a faint line becomes a visible gray one).
pub fn fg_index(c: Rgb, bg: u8, colors: u8, min: i32) -> u8 {
    let lb = lum_of(bg);
    // A gray stays a gray: its nearest colors are the neutral ones (else a faint line would turn red).
    let chroma = c.0.max(c.1).max(c.2) as i32 - c.0.min(c.1).min(c.2) as i32;
    let mut order: Vec<u8> = (0..colors)
        .filter(|i| chroma >= 40 || matches!(i, 0 | 7 | 8 | 15))
        .collect();
    order.sort_by_key(|i| dist(c, REF[*i as usize]));
    // Colored text (not a line) is the nearest color that reads at 4.5:1 too, when there is one: the palette's
    // blue and red are dim on black.
    if min >= 100
        && chroma >= 40
        && let Some(i) = order.iter().copied().find(|i| {
            !matches!(i, 0 | 7 | 8 | 15)
                && (lum_of(*i) - lb).abs() >= min
                && contrast(REF[*i as usize], REF[bg as usize]) >= 4.5
        })
    {
        return i;
    }
    if let Some(i) = order
        .iter()
        .copied()
        .find(|i| (lum_of(*i) - lb).abs() >= min)
    {
        return i;
    }
    // Nothing is far enough (an 8-color terminal on a middle background): black or white.
    if lb > 120 {
        0
    } else if colors > 8 {
        15
    } else {
        7
    }
}

/// The WCAG contrast ratio of two colors.
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let lin = |v: u8| {
        let s = v as f32 / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let l = |c: Rgb| 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
    let (la, lb) = (l(a), l(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Whether `ch` is a line or a block (it is drawn, it is not read: a lower contrast will do).
fn is_graphic(ch: char) -> bool {
    matches!(ch as u32, 0x2500..=0x259F | 0x2800..=0x28FF | 0x25A0..=0x25FF)
}

/// Snaps `grid` to a palette of `colors` (8 or 16).
fn to_palette(grid: &mut Grid, colors: u8) {
    let bright = colors > 8;
    let orig_bg: Vec<Rgb> = grid.cells.iter().map(|c| c.bg).collect();
    let mut bg_cache: std::collections::HashMap<Rgb, u8> = std::collections::HashMap::new();
    for cell in grid.cells.iter_mut() {
        let (obg, ofg) = (cell.bg, cell.fg);
        let bg = *bg_cache.entry(obg).or_insert_with(|| bg_index(obg, bright));
        let drawn =
            cell.ch != ' ' || cell.attrs & (attr::UNDERLINE | attr::STRIKE | attr::CURLY) != 0;
        let fg = if !drawn {
            bg
        } else if is_graphic(cell.ch) {
            // Block characters paint with the foreground over the background: they must differ.
            let mut f = fg_index(ofg, bg, colors, 40);
            if f == bg && ofg != obg {
                f = fg_index(ofg, bg, colors, 1);
            }
            f
        } else {
            fg_index(ofg, bg, colors, 100)
        };
        cell.bg = REF[bg as usize];
        cell.fg = REF[fg as usize];
        // Eight colors have no gray: a muted gray is the silver, dimmed.
        if !bright
            && drawn
            && fg == 7
            && ofg.lum() < 170
            && ofg.lum() > 40
            && ofg.0.abs_diff(ofg.2) < 40
        {
            cell.attrs |= attr::DIM;
        }
        cell.ul = None;
        // A color is in the palette now: the curly underline has no color of its own to draw.
        if cell.attrs & attr::CURLY != 0 {
            cell.attrs = (cell.attrs & !attr::CURLY) | attr::UNDERLINE;
        }
    }
    underline_fields(grid, &orig_bg, colors);
}

/// A one-row field is a slightly darker (or lighter) bar on the surface; with sixteen colors it would not show at
/// all, so a run of such cells gets a line under it, the way a form on a character terminal marks an input.
fn underline_fields(grid: &mut Grid, orig_bg: &[Rgb], colors: u8) {
    let (cols, rows) = (grid.cols, grid.rows);
    let mut counts: std::collections::HashMap<Rgb, usize> = std::collections::HashMap::new();
    for c in orig_bg {
        *counts.entry(*c).or_default() += 1;
    }
    let Some((base, _)) = counts.into_iter().max_by_key(|(c, n)| (*n, c.0 as u32)) else {
        return;
    };
    // The color the surface became: a field that became the same one is not told from it.
    let Some(surface) = orig_bg
        .iter()
        .position(|c| *c == base)
        .map(|i| grid.cells[i].bg)
    else {
        return;
    };
    let same: Vec<bool> = grid.cells.iter().map(|c| c.bg == surface).collect();
    let sunk = |c: usize, r: usize| {
        let o = orig_bg[r * cols + c];
        o != base && (o.lum() as i32 - base.lum() as i32).abs() >= 4 && same[r * cols + c]
    };
    for r in 0..rows {
        let mut c = 0;
        while c < cols {
            if !sunk(c, r) {
                c += 1;
                continue;
            }
            let color = orig_bg[r * cols + c];
            let mut e = c;
            while e < cols && orig_bg[r * cols + e] == color {
                e += 1;
            }
            let tall = (c..e).any(|k| {
                (r > 0 && orig_bg[(r - 1) * cols + k] == color)
                    || (r + 1 < rows && orig_bg[(r + 1) * cols + k] == color)
            });
            if e - c >= 4 && !tall {
                for k in c..e {
                    let cell = &mut grid.cells[r * cols + k];
                    cell.attrs |= attr::UNDERLINE;
                    if cell.ch == ' ' {
                        // The line: gray, or what reads on the background where there is no gray.
                        cell.fg = if colors > 8 {
                            REF[8]
                        } else if cell.bg.lum() < 128 {
                            REF[7]
                        } else {
                            REF[0]
                        };
                    }
                }
            }
            c = e;
        }
    }
}

/// No colors at all: the usual surface stays as the terminal's own, what stands out from it is shown in reverse
/// video, what is faint is dim.  The two colors written are the ones the encoder turns into that.
fn to_mono(grid: &mut Grid) {
    // The surface is the background that covers most of the screen.
    let mut counts: std::collections::HashMap<Rgb, usize> = std::collections::HashMap::new();
    for c in &grid.cells {
        *counts.entry(c.bg).or_default() += 1;
    }
    let Some((base, _)) = counts.into_iter().max_by_key(|(c, n)| (*n, c.0 as u32)) else {
        return;
    };
    let bl = base.lum() as i32;
    // On a dark surface what is raised is lighter, on a light one it is darker: a raised face (a button, the bar of
    // the menu) is shown reversed, a sunken one (a field) gets its line below.
    let up = if bl < 128 { 1 } else { -1 };
    let orig_bg: Vec<Rgb> = grid.cells.iter().map(|c| c.bg).collect();
    for cell in grid.cells.iter_mut() {
        let d = (cell.bg.lum() as i32 - bl) * up;
        let far = d >= 10 || d <= -45 || (cell.bg != base && dist(cell.bg, base) > 9000);
        let was_reversed = cell.attrs & attr::REVERSE != 0;
        let inverse = far != was_reversed;
        cell.attrs &= !attr::REVERSE;
        // Faint foregrounds (disabled, hints) are dim, unless the cell is reversed already.
        let contrast = (cell.fg.lum() as i32 - cell.bg.lum() as i32).abs();
        if cell.ch != ' ' && !is_graphic(cell.ch) && contrast < 90 && !far {
            cell.attrs |= attr::DIM;
        }
        // The encoder shows a dark background in reverse video.
        if inverse {
            cell.bg = Rgb(0, 0, 0);
            cell.fg = Rgb(255, 255, 255);
        } else {
            cell.bg = Rgb(255, 255, 255);
            cell.fg = Rgb(0, 0, 0);
        }
        cell.ul = None;
        if cell.attrs & attr::CURLY != 0 {
            cell.attrs = (cell.attrs & !attr::CURLY) | attr::UNDERLINE;
        }
    }
    underline_fields(grid, &orig_bg, 2);
}

/// Adapts the finished frame to what the terminal can show (see the module).  Truecolor and 256 colors only fold
/// glyphs; nothing changes on a terminal that has both.
pub fn adapt(grid: &mut Grid, depth: ColorDepth, glyphs: Glyphs) {
    if glyphs != Glyphs::Full {
        fold_grid(grid, glyphs);
    }
    match depth {
        ColorDepth::True | ColorDepth::Ansi256 => {}
        ColorDepth::Ansi16 => to_palette(grid, 16),
        ColorDepth::Ansi8 => to_palette(grid, 8),
        ColorDepth::Mono => to_mono(grid),
    }
}

/// Whether `adapt` has anything to do for a terminal of this depth and glyph set.
pub fn needed(depth: ColorDepth, glyphs: Glyphs) -> bool {
    glyphs != Glyphs::Full
        || matches!(
            depth,
            ColorDepth::Ansi16 | ColorDepth::Ansi8 | ColorDepth::Mono
        )
}
