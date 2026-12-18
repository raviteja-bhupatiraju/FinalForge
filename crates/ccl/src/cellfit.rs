//! Makes a form designed in pixels (for proportional text) work on a character grid: text is wider there, so a
//! caption can be longer than its control.  Captions that do not fit grow their control, what sat to the right
//! of it moves along, and a row that is then wider than its parent gives the excess back from its text boxes.
//! Controls that did not move or grow are left alone.

use crate::ComponentId;
use crate::app::App;
use crate::types::{Align, Point, Rect, Size};

/// A child placed by its own bounds: where it will be, and what it may do.
struct Item {
    id: ComponentId,
    old: (i32, i32, i32, i32),
    l: i32,
    w: i32,
    shrinks: bool,
}

const TEXT: &[&str] = &[
    "Label",
    "Button",
    "BitBtn",
    "CheckBox",
    "RadioButton",
    "ToggleBox",
    "StaticText",
];
const BOXES: &[&str] = &["Edit", "ComboBox", "SearchBox", "MaskEdit"];

fn rows(top: i32, height: i32, cell: Size) -> (i32, i32) {
    let r0 = (top + cell.cy / 2).div_euclid(cell.cy);
    (
        r0,
        ((top + height + cell.cy / 2).div_euclid(cell.cy)).max(r0 + 1),
    )
}

fn cells_up(n: i32, cell: Size) -> i32 {
    (n + cell.cx - 1).div_euclid(cell.cx) * cell.cx
}

/// Fits `form` and everything on it to the character grid of `cell` (see the module documentation).
pub fn fit_form(app: &mut App, form: ComponentId, cell: Size) {
    grow_form(app, form, cell);
    fit_all(app, form, cell);
    scroll_overflow(app, form, cell);
    clamp_text(app, form, cell);
}

/// A caption that reaches past its parent's right edge is cut to it; a label too long for the width left wraps
/// (up to three rows), so that its text stays on the screen.
fn clamp_text(app: &mut App, parent: ComponentId, cell: Size) {
    let Some(pw) = app.control(parent).map(|c| c.client_width()) else {
        return;
    };
    let kids: Vec<ComponentId> = app
        .control(parent)
        .map_or_else(Vec::new, |c| c.ctl().children().to_vec());
    for id in kids {
        let Some(c) = app.control(id) else { continue };
        let ctl = c.ctl();
        if ctl.visible()
            && ctl.align() == Align::None
            && ["Label", "CheckBox", "RadioButton", "StaticText"].contains(&c.class_name())
            && ctl.left() + ctl.width() > pw
        {
            let (l, t, h) = (ctl.left(), ctl.top(), ctl.height());
            let w = ((pw - l).max(4 * cell.cx) / cell.cx) * cell.cx;
            let (text, _) = crate::menus::split_accel(ctl.caption());
            let rows = (app.metrics().text_width(&text, ctl.font()) + w - 1) / w.max(1);
            let wrap = c.class_name() == "Label" && h < cell.cy * 3 / 2 && rows > 1;
            if let Some(c) = app.control_mut(id) {
                c.ctl_mut()
                    .set_bounds(l, t, w, if wrap { cell.cy * rows.min(3) } else { h });
            }
            if wrap && let Some(l) = app.get_mut::<crate::stdctrls::Label>(id) {
                l.set_word_wrap(true);
            }
        }
        clamp_text(app, id, cell);
    }
}

/// A form too short for what it holds (placed by bounds, the screen made it shorter): everything above its lowest
/// row of buttons goes into a scroll box, so that the buttons stay in reach.
fn scroll_overflow(app: &mut App, form: ComponentId, cell: Size) {
    let Some(height) = app.control(form).map(|c| c.client_height()) else {
        return;
    };
    let placed: Vec<(ComponentId, Rect, bool)> = app
        .control(form)
        .map_or_else(Vec::new, |c| c.ctl().children().to_vec())
        .into_iter()
        .filter_map(|id| {
            let c = app.control(id)?;
            let ctl = c.ctl();
            // (Hidden controls go along: what shows later must not land outside the scroll box.)
            (ctl.align() == Align::None).then(|| {
                (
                    id,
                    ctl.bounds(),
                    ["Button", "BitBtn"].contains(&c.class_name()),
                )
            })
        })
        .collect();
    if placed.iter().all(|(_, r, _)| r.bottom <= height) {
        return;
    }
    let foot_top = placed.iter().filter(|p| p.2).map(|p| p.1.top).max();
    let Some(foot_top) = foot_top.map(|t| (t / cell.cy) * cell.cy) else {
        return;
    };
    let foot = |p: &&(ComponentId, Rect, bool)| p.2 && p.1.top >= foot_top;
    let shift = height
        - placed
            .iter()
            .filter(foot)
            .map(|p| p.1.bottom)
            .max()
            .unwrap_or(0);
    let Some(width) = app.control(form).map(|c| c.client_width()) else {
        return;
    };
    let sb = app.create_control::<crate::forms::ScrollBox>(Some(form), form);
    if let Some(s) = app.get_mut::<crate::forms::ScrollBox>(sb) {
        s.ctl.set_border_style(crate::types::BorderStyle::None);
        s.ctl
            .set_bounds(0, 0, width, (foot_top + shift).max(cell.cy));
    }
    for p in &placed {
        if foot(&p) {
            if let Some(c) = app.control_mut(p.0) {
                c.ctl_mut()
                    .set_bounds(p.1.left, p.1.top + shift, p.1.width(), p.1.height());
            }
        } else {
            app.set_parent(p.0, Some(sb.id()));
        }
    }
}

/// A form too narrow for its widest row grows, as far as the screen allows.
fn grow_form(app: &mut App, form: ComponentId, cell: Size) {
    let Some(width) = app.control(form).map(|c| c.client_width()) else {
        return;
    };
    let need = plan(app, form, cell, width).1;
    let Some(max) = app.widgetset().max_modal_size(app) else {
        return;
    };
    if let Some(c) = app.control_mut(form) {
        let w = c.ctl().width();
        if need > width {
            let to = (w + need - width).min(max.cx.max(w));
            let h = c.ctl().height();
            c.ctl_mut().set_size(to, h);
        }
    }
}

fn fit_all(app: &mut App, form: ComponentId, cell: Size) {
    let kids: Vec<ComponentId> = app
        .control(form)
        .map_or_else(Vec::new, |c| c.ctl().children().to_vec());
    if let Some(width) = app.control(form).map(|c| c.client_width()) {
        for it in plan(app, form, cell, width)
            .0
            .iter()
            .filter(|i| (i.l, i.w) != (i.old.0, i.old.2))
        {
            if let Some(c) = app.control_mut(it.id) {
                c.ctl_mut().set_bounds(it.l, it.old.1, it.w, it.old.3);
            }
        }
    }
    for k in kids {
        fit_all(app, k, cell);
    }
}

/// Where the children of `parent` (placed by their own bounds) go in a client area `width` wide, and how wide the
/// area has to be for them to keep their captions.
fn plan(app: &App, parent: ComponentId, cell: Size, width: i32) -> (Vec<Item>, i32) {
    let mut items: Vec<Item> = app
        .control(parent)
        .map_or_else(Vec::new, |c| c.ctl().children().to_vec())
        .into_iter()
        .filter_map(|id| {
            let c = app.control(id)?;
            let ctl = c.ctl();
            if !ctl.visible() || ctl.align() != Align::None {
                return None;
            }
            let (l, t, w, h) = (ctl.left(), ctl.top(), ctl.width(), ctl.height());
            let grows = TEXT.contains(&c.class_name());
            let need = if !grows {
                0
            } else if c.class_name() == "Label" && h < cell.cy * 3 / 2 {
                // A one-line label shows its text whole, unless that is a long text meant to be cut or wrapped.
                let (text, _) = crate::menus::split_accel(ctl.caption());
                let n = cells_up(app.metrics().text_width(&text, ctl.font()), cell);
                if n <= w + (w / 2).max(6 * cell.cx) {
                    n
                } else {
                    0
                }
            } else {
                c.preferred_size(app.metrics())
                    .map_or(0, |s| cells_up(s.cx, cell))
            };
            Some(Item {
                id,
                old: (l, t, w, h),
                l,
                w: w.max(need),
                shrinks: BOXES.contains(&c.class_name()),
            })
        })
        .collect();
    let margin = items
        .iter()
        .map(|i| i.old.0 + i.old.2)
        .max()
        .map_or(0, |r| (width - r).clamp(0, 2 * cell.cx));
    items.sort_by_key(|i| i.old.0);
    let band = |a: &Item, b: &Item| {
        let (x, y) = (rows(a.old.1, a.old.3, cell), rows(b.old.1, b.old.3, cell));
        x.0 < y.1 && y.0 < x.1
    };
    // What was to the right of a control that grew or moved goes along, keeping its gap (at most two cells).
    for i in 0..items.len() {
        for j in i + 1..items.len() {
            let (a, b) = (&items[i], &items[j]);
            let (gap, reach) = (b.old.0 - a.old.0 - a.old.2, a.l + a.w);
            if band(a, b) && gap >= -cell.cx / 2 && (a.l, a.w) != (a.old.0, a.old.2) {
                items[j].l = items[j]
                    .l
                    .max(reach + (gap.max(0) / cell.cx * cell.cx).min(2 * cell.cx));
            }
        }
    }
    let moved = items.iter().any(|i| (i.l, i.w) != (i.old.0, i.old.2));
    let need = if moved {
        items.iter().map(|i| i.l + i.w).max().unwrap_or(0) + margin
    } else {
        0
    };
    // A row wider than its parent: its text boxes give the excess back.
    for i in 0..items.len() {
        let over = items[i].l + items[i].w - width;
        if over <= 0 || (items[i].l, items[i].w) == (items[i].old.0, items[i].old.2) {
            continue;
        }
        let pick = (0..items.len())
            .filter(|&k| {
                items[k].shrinks
                    && items[k].l <= items[i].l
                    && band(&items[k], &items[i])
                    && items[k].w - over >= 5 * cell.cx
            })
            .max_by_key(|&k| items[k].w);
        match pick {
            Some(k) => {
                items[k].w -= over;
                let from = items[k].l;
                for j in 0..items.len() {
                    if j != k && items[j].l > from && band(&items[k], &items[j]) {
                        items[j].l -= over;
                    }
                }
            }
            None => items[i].w = (width - items[i].l).max(4 * cell.cx),
        }
    }
    (items, need)
}

/// Parents whose children are placed by the parent itself (or scroll): they are left as they are.
const OWN_LAYOUT: &[&str] = &[
    "ScrollBox",
    "ToolBar",
    "ButtonGroup",
    "StatusBar",
    "ControlList",
];

/// Puts the edges of the controls placed by their own bounds on the lines of the grid, measured from the form (so
/// that two controls a few pixels apart land on the same row, or on rows that do not touch, as the pixels say, and
/// not by the luck of where their parents start).  Run once the form is shown (its parents are placed then).
pub fn snap_form(app: &mut App, form: ComponentId, cell: Size) {
    let Some(parent) = app.control(form) else {
        return;
    };
    let (own, kids) = (parent.class_name(), parent.ctl().children().to_vec());
    if !OWN_LAYOUT.contains(&own) {
        let origin = app.client_to_form(form, Point::new(0, 0));
        // A group box shows its frame a cell thick only once painted.
        let origin = if own == "GroupBox" {
            Point::new(
                origin.x - parent.client_origin().x + cell.cx,
                origin.y - parent.client_origin().y + cell.cy,
            )
        } else {
            origin
        };
        let mut placed: Vec<(ComponentId, Rect)> = kids
            .iter()
            .filter_map(|&id| {
                let ctl = app.control(id)?.ctl();
                (ctl.visible() && ctl.align() == Align::None).then(|| (id, ctl.bounds()))
            })
            .collect();
        placed.sort_by_key(|(_, b)| b.top);
        // Single-line controls whose centers are less than half a row apart (a label and its text box) share a row.
        let mut rows: Vec<(i32, i32)> = Vec::new();
        let mut snapped = Vec::new();
        for (id, b) in placed {
            let round = |v: i32, o: i32, n: i32| ((v + o + n / 2).div_euclid(n)) * n - o;
            let (l, r) = (
                round(b.left, origin.x, cell.cx),
                round(b.right, origin.x, cell.cx),
            );
            let center = b.top + b.height() / 2;
            let (t, h) = if b.height() < cell.cy * 3 / 2 {
                let at = rows
                    .iter()
                    .find(|(c, _)| (c - center).abs() < cell.cy / 2)
                    .map(|r| r.1);
                let t = at.unwrap_or_else(|| {
                    (center + origin.y).div_euclid(cell.cy) * cell.cy - origin.y
                });
                if at.is_none() {
                    rows.push((center, t));
                }
                (t, cell.cy)
            } else {
                let (t, z) = (
                    round(b.top, origin.y, cell.cy),
                    round(b.bottom, origin.y, cell.cy),
                );
                (t, (z - t).max(cell.cy))
            };
            snapped.push((id, b, (l, t, (r - l).max(cell.cx), h)));
        }
        // A tab page's frame is a line on the page's first row: what would start there goes a row down.
        let first = (origin.y + cell.cy / 2).div_euclid(cell.cy) * cell.cy;
        let down = own == "TabSheet"
            && snapped
                .iter()
                .any(|(_, _, n)| n.1 + origin.y < first + cell.cy);
        for (id, b, (l, t, w, h)) in snapped {
            let t = t + if down { cell.cy } else { 0 };
            if (l, t, w, h) != (b.left, b.top, b.width(), b.height())
                && let Some(c) = app.control_mut(id)
            {
                c.ctl_mut().set_bounds(l, t, w, h);
            }
        }
    }
    for id in kids {
        snap_form(app, id, cell);
    }
}
