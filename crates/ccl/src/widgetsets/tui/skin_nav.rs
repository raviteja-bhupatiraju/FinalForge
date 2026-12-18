//! Containers and navigation as terminal cells: the navigation pane's header and page buttons, the caption panel's
//! title bar, category panel headers, short group boxes (a caption rule) and the dock host's overflow glyph.  They are
//! drawn after the control painted itself (see `skin.rs`), from its own properties.

use super::canvas::{CELL, CellCanvas, snap_cells};
use super::cell::*;
use super::skin::*;
use super::skin_dash::{fit, pal};
use crate::app::App;
use crate::component::ComponentId;
use crate::types::Rect;

type Cells = (i32, i32, i32, i32);

pub(super) fn skin(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
    class: &str,
) {
    if cells.2 - cells.0 < 2 || cells.3 - cells.1 < 1 {
        return;
    }
    match class {
        #[cfg(feature = "navpane")]
        "NavigationPane" => nav_pane(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "captionpanel")]
        "CaptionPanel" => caption_panel(cv, sk, app, id, cells),
        #[cfg(feature = "categorypanel")]
        "CategoryPanel" => category_header(cv, sk, app, id, cells),
        "GroupBox" => group_compact(cv, app, id, cells),
        "Card" | "Page" | "SplitView" => deck_ring(cv, cells),
        "ButtonPanel" => wizard_footer(cv, app, id, cells),
        "PairSplitter" => pair_grip(cv, sk, app, id, bounds, cells),
        #[cfg(feature = "wizard")]
        "Wizard" => wizard_chrome(cv, app, id, bounds, cells),
        #[cfg(feature = "dock-host")]
        "DockHost" => dock_overflow(cv, cells),
        _ => {}
    }
}

fn fill_row(cv: &mut CellCanvas<'_>, c0: i32, c1: i32, row: i32, bg: Rgb) {
    for c in c0..c1 {
        cv.k_set(c, row, ' ', k_text(), bg, 0);
    }
}

#[cfg(feature = "navpane")]
fn nav_pane(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    bounds: Rect,
    cells: Cells,
) {
    use crate::navpane::{NavPanePage, NavigationPane};
    let Some(n) = app.get::<NavigationPane>(id) else {
        return;
    };
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0 + 1, r0 + 1);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let pointer = if sk.under == Some(id) {
        sk.pointer
    } else {
        None
    };
    // The header: the active page's caption and the fold chevron.
    let band = parent.mix(p.text, 0.10);
    fill_row(cv, c0, c1, r0, band);
    if let Some(page) = n.active_page().and_then(|a| app.get::<NavPanePage>(a))
        && !n.collapsed
    {
        let room = (c1 - c0 - 4).max(1);
        cv.k_text(
            c0 + 1,
            r0,
            &fit(page.caption(), room),
            if enabled { p.text } else { p.muted },
            attr::BOLD,
            room,
        );
    }
    let over_chev = pointer.is_some_and(|(pc, pr)| pr == r0 && pc >= c1 - 3);
    cv.k_set(
        c1 - 2,
        r0,
        if n.collapsed { '›' } else { '‹' },
        if over_chev { p.acc } else { p.muted },
        band,
        attr::BOLD,
    );
    // The page buttons: bars along the bottom, the active one with an accent edge.
    let pages = n.pages(app);
    for (i, r) in n.button_rects().into_iter().enumerate() {
        let Some(page) = pages.get(i).and_then(|pg| app.get::<NavPanePage>(*pg)) else {
            continue;
        };
        let (a, row0, z, row1) = snap_cells(r.offset(bounds.left, bounds.top));
        let active = n.active_page() == pages.get(i).copied();
        let over = pointer.is_some_and(|(pc, pr)| pc >= a && pc < z && pr >= row0 && pr < row1);
        let mut bg = if active {
            parent.mix(p.acc, 0.22)
        } else {
            parent.mix(p.text, 0.05)
        };
        if over {
            bg = hot(bg);
        }
        for rr in row0..row1.min(r1) {
            fill_row(cv, a, z, rr, bg);
        }
        let mid = (row0 + row1 - 1) / 2;
        if active {
            for rr in row0..row1.min(r1) {
                cv.k_set(a, rr, '▍', p.acc, bg, 0);
            }
        }
        let room = z - a - 3;
        let caption = if room >= 3 {
            fit(page.caption(), room)
        } else {
            page.caption().chars().take(1).collect()
        };
        let at = if room >= 3 { a + 2 } else { a + (z - a) / 2 };
        cv.k_text(
            at,
            mid,
            &caption,
            if !enabled {
                p.muted
            } else if active {
                p.text
            } else {
                p.muted.mix(p.text, 0.5)
            },
            if active { attr::BOLD } else { 0 },
            (z - at).max(1),
        );
    }
}

#[cfg(feature = "captionpanel")]
fn caption_panel(cv: &mut CellCanvas<'_>, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
    let (c0, r0, c1, r1) = cells;
    if k_prop_str(app, id, "CaptionPosition").contains(['L', 'R', 'B'])
        && !k_prop_str(app, id, "CaptionPosition").contains("Top")
    {
        return;
    }
    let parent = cv.k_bg(c0 + 1, r0 + 2.min(r1 - r0 - 1));
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let rows = (((k_prop_int(app, id, "CaptionHeight").unwrap_or(24) as i32) + CELL.cy / 2)
        / CELL.cy)
        .max(1);
    let own = k_prop_str(app, id, "CaptionColor");
    let bar = if matches!(own.as_str(), "" | "clDefault" | "clNone") {
        p.acc
    } else {
        cv.k_bg(c0 + 1, r0)
    };
    let bar = if enabled {
        bar
    } else {
        parent.mix(p.text, 0.18)
    };
    let caption = k_prop_str(app, id, "Caption");
    let closable = k_prop_str(app, id, "Buttons").contains("Close");
    for r in r0..(r0 + rows).min(r1) {
        fill_row(cv, c0, c1, r, bar);
    }
    let mid = r0 + (rows - 1) / 2;
    let room = (c1 - c0 - if closable { 6 } else { 3 }).max(1);
    cv.k_text(
        c0 + 1,
        mid,
        &fit(&caption, room),
        readable(bar),
        attr::BOLD,
        room,
    );
    if closable {
        let over =
            sk.under == Some(id) && sk.pointer.is_some_and(|(pc, pr)| pr == mid && pc >= c1 - 4);
        cv.k_set(
            c1 - 3,
            mid,
            '×',
            if over {
                Rgb(255, 255, 255)
            } else {
                readable(bar)
            },
            if over {
                bar.mix(Rgb(0, 0, 0), 0.25)
            } else {
                bar
            },
            attr::BOLD,
        );
    }
}

#[cfg(feature = "categorypanel")]
fn category_header(cv: &mut CellCanvas<'_>, _sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
    let (c0, r0, c1, r1) = cells;
    let parent = cv.k_bg(c0 + 1, (r0 + 2).min(r1 - 1));
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    // Keep the control's own header; its chevron character becomes a triangle in the accent.
    for c in c0..c1 {
        let Some(cell) = cv.grid.get(c, r0).copied() else {
            continue;
        };
        let plain = |x: Option<&Cell>| x.is_none_or(|x| !x.ch.is_alphanumeric());
        if matches!(cell.ch, 'v' | '^' | '>')
            && (c < c0 + 3 || c >= c1 - 3)
            && plain(cv.grid.get(c - 1, r0))
            && plain(cv.grid.get(c + 1, r0))
        {
            let g = match cell.ch {
                'v' => '▾',
                '^' => '▴',
                _ => '▸',
            };
            cv.k_set(
                c,
                r0,
                g,
                if enabled { p.acc } else { p.muted },
                cell.bg,
                attr::BOLD,
            );
        }
    }
}

/// The page of a deck (a card, a notebook page) and a split view are a card: a quiet frame on the blank cells of their
/// edge, so what the author put there (a fill, a control) is kept and the page still has an edge of its own.
fn deck_ring(cv: &mut CellCanvas<'_>, (c0, r0, c1, r1): Cells) {
    if c1 - c0 < 6 || r1 - r0 < 3 {
        return;
    }
    let inside = cv.k_bg(c0 + 1, r0 + 1);
    let line = super::stdskin::outline(inside);
    let style = cv.style;
    let g = |m| super::canvas::box_glyph(m, style);
    let (u, d, l, r) = (1u8, 2u8, 4u8, 8u8);
    let mut marks: Vec<(i32, i32, char)> = Vec::new();
    for c in c0 + 1..c1 - 1 {
        marks.push((c, r0, g(l | r)));
        marks.push((c, r1 - 1, g(l | r)));
    }
    for row in r0 + 1..r1 - 1 {
        marks.push((c0, row, g(u | d)));
        marks.push((c1 - 1, row, g(u | d)));
    }
    marks.push((c0, r0, g(d | r)));
    marks.push((c1 - 1, r0, g(d | l)));
    marks.push((c0, r1 - 1, g(u | r)));
    marks.push((c1 - 1, r1 - 1, g(u | l)));
    for (c, row, ch) in marks {
        if cv.grid.get(c, row).is_some_and(|x| x.ch == ' ') {
            let bg = cv.k_bg(c, row);
            cv.k_set(c, row, ch, line, bg, 0);
        }
    }
}

/// The bar of a pair splitter is a dotted rule across its length, in the accent while it is dragged or under the
/// pointer: something to take hold of.
fn pair_grip(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    _bounds: Rect,
    (c0, r0, c1, r1): Cells,
) {
    let horizontal = !k_prop_str(app, id, "SplitterType").contains("Vertical");
    let pos = k_prop_int(app, id, "Position").unwrap_or(90) as i32;
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let over = sk.under == Some(id)
        && sk
            .pointer
            .is_some_and(|(pc, pr)| pc >= c0 && pc < c1 && pr >= r0 && pr < r1);
    let held = sk.pressed == Some(id);
    let fg = if held || over {
        p.acc
    } else {
        p.muted.mix(parent, 0.35)
    };
    // (The bar is 5 pixels wide: the cell its middle falls in.)
    if horizontal {
        let col = c0 + (pos + 2).div_euclid(CELL.cx);
        if col < c0 || col >= c1 {
            return;
        }
        for row in r0..r1 {
            if cv.grid.get(col, row).is_some_and(|x| x.ch == ' ') {
                let bg = cv.k_bg(col, row);
                cv.k_set(col, row, '┆', fg, bg, 0);
            }
        }
    } else {
        let row = r0 + (pos + 2).div_euclid(CELL.cy);
        if row < r0 || row >= r1 {
            return;
        }
        for col in c0..c1 {
            if cv.grid.get(col, row).is_some_and(|x| x.ch == ' ') {
                let bg = cv.k_bg(col, row);
                cv.k_set(col, row, '┄', fg, bg, 0);
            }
        }
    }
}

/// A wizard: the title of its header in the accent, the page's subtitle quiet, and the row of buttons on a footer band.
#[cfg(feature = "wizard")]
fn wizard_chrome(
    cv: &mut CellCanvas<'_>,
    app: &App,
    id: ComponentId,
    _bounds: Rect,
    (c0, r0, c1, r1): Cells,
) {
    let Some(w) = app.get::<crate::wizard::Wizard>(id) else {
        return;
    };
    if c1 - c0 < 8 || r1 - r0 < 4 {
        return;
    }
    let body = cv.k_bg(c0 + 1, r1 - 3);
    let p = pal(body);
    if w.show_header() {
        let rows = ((w.header_height() + CELL.cy - 1) / CELL.cy).max(1);
        let band = cv.k_bg(c0 + 1, r0);
        for row in r0..(r0 + rows).min(r1) {
            for c in c0..c1 {
                let Some(cell) = cv.grid.get(c, row).copied() else {
                    continue;
                };
                if cell.bg == band
                    && cell.ch != ' '
                    && cell.attrs & attr::BOLD != 0
                    && box_glyph_free(cell.ch)
                {
                    cv.k_set(
                        c,
                        row,
                        cell.ch,
                        readable_accent(p.acc, p.text, band),
                        cell.bg,
                        cell.attrs,
                    );
                }
            }
        }
    }
}

/// The button bar of a wizard is a footer, a step above the page.
fn wizard_footer(cv: &mut CellCanvas<'_>, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
    let in_wizard = app
        .control(id)
        .and_then(|c| c.ctl().parent())
        .and_then(|p| app.control(p))
        .is_some_and(|p| p.class_name() == "Wizard");
    if !in_wizard {
        return;
    }
    let body = cv.k_bg(c0, r0);
    let foot = body.mix(k_text(), 0.06);
    for row in r0..r1 {
        for c in c0..c1 {
            if cv.k_bg(c, row) == body {
                let cell = *cv.grid.at(c as usize, row as usize);
                cv.k_set(c, row, cell.ch, cell.fg, foot, cell.attrs);
            }
        }
    }
}

/// The accent, lightened toward the text until it reads on `bg` at 4.5:1 (a plain accent blue is dim on a dark page).
fn readable_accent(acc: Rgb, text: Rgb, bg: Rgb) -> Rgb {
    let ratio = |a: Rgb| {
        let lin = |v: u8| {
            let s = v as f32 / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        let l = |c: Rgb| 0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2);
        let (x, y) = (l(a), l(bg));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    };
    (0..=20)
        .map(|k| acc.mix(text, k as f32 * 0.05))
        .find(|c| ratio(*c) >= 4.5)
        .unwrap_or(text)
}

fn box_glyph_free(ch: char) -> bool {
    super::canvas::box_mask(ch) == 0
}

/// A group box under three rows has no room for a box: its caption sits on a rule (the bottom too when it has two
/// rows), so the group still reads as a group.
fn group_compact(cv: &mut CellCanvas<'_>, app: &App, id: ComponentId, cells: Cells) {
    let (c0, r0, c1, r1) = cells;
    if r1 - r0 >= 3 || c1 - c0 < 6 {
        return;
    }
    let parent = cv.k_bg(c0, r0);
    let p = pal(parent);
    let enabled = app.is_enabled(id);
    let line = parent.mix(p.text, 0.30);
    let caption = k_prop_str(app, id, "Caption").replace('&', "");
    let rows: Vec<i32> = if r1 - r0 >= 2 {
        vec![r0, r1 - 1]
    } else {
        vec![r0]
    };
    for r in rows {
        for c in c0..c1 {
            cv.k_set(c, r, '─', line, parent, 0);
        }
    }
    if !caption.is_empty() {
        let room = (c1 - c0 - 6).max(1);
        let text = fit(&caption, room);
        let w = text_width(&text) as i32;
        for c in c0 + 1..c0 + 3 + w + 1 {
            cv.k_set(c, r0, ' ', p.text, parent, 0);
        }
        cv.k_text(
            c0 + 2,
            r0,
            &text,
            if enabled { p.text } else { p.muted },
            0,
            w,
        );
    }
}

#[cfg(feature = "dock-host")]
fn dock_overflow(cv: &mut CellCanvas<'_>, (c0, r0, c1, _r1): Cells) {
    // The tab strip's list button is a `v`: a small triangle.
    for c in (c0..c1).rev().take(8) {
        if cv.grid.get(c, r0).is_some_and(|x| x.ch == 'v')
            && cv.grid.get(c - 1, r0).is_none_or(|x| x.ch == ' ')
        {
            let cell = *cv.grid.at(c as usize, r0 as usize);
            cv.k_set(c, r0, '▾', cell.fg, cell.bg, cell.attrs | attr::BOLD);
        }
    }
}
