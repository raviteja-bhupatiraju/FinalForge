//! The Material controls (`Md*`) as terminal cells: pill buttons with half-block edges, rounded frames, a switch
//! pill, a slider, an outlined text field, cards and bars.  They paint pixels only, so these forms are drawn from
//! their properties (the colors are the active style's: the accent is the primary color).

use super::canvas::CellCanvas;
use super::cell::*;
use super::skin::*;
use crate::app::App;
use crate::component::ComponentId;

type Cells = (i32, i32, i32, i32);

pub(super) fn skin(
    cv: &mut CellCanvas<'_>,
    sk: &Skin,
    app: &App,
    id: ComponentId,
    cells: Cells,
    class: &str,
) {
    let (c0, r0, c1, r1) = cells;
    if c1 - c0 < 1 || r1 - r0 < 1 {
        return;
    }
    let parent = cv.k_bg(c0, r0);
    let enabled = app.is_enabled(id);
    let over = sk.under == Some(id) && enabled;
    let down = sk.pressed == Some(id) && over;
    // The pointer cell while it is over this control (its own cells only: a hover touches a few of them).
    let ptr = sk.pointer.filter(|_| over);
    let lift = |bg: Rgb, t: f32| {
        if down {
            bg.mix(k_accent(), t + 0.16)
        } else {
            bg.mix(k_accent(), t)
        }
    };
    let acc = k_accent();
    let txt = k_text();
    let caption = k_prop_str(app, id, "Caption");
    let mid = (r0 + r1 - 1) / 2;
    let quiet = |c: Rgb| if enabled { c } else { c.mix(parent, 0.55) };
    match class {
        "MdButton" | "MdFab" => {
            let kind = if class == "MdFab" {
                "mbkFilled".to_string()
            } else {
                k_prop_str(app, id, "Kind")
            };
            let (fill, fg, edge): (Rgb, Rgb, Option<Rgb>) = if kind.contains("Tonal") {
                (acc.mix(parent, 0.78), txt, None)
            } else if kind.contains("Outlined") {
                (parent, acc, Some(txt.mix(parent, 0.6)))
            } else if kind.contains("Text") {
                (parent, acc, None)
            } else if kind.contains("Elevated") {
                (parent.mix(txt, 0.07), acc, None)
            } else {
                (acc, super::skin::readable(acc), None)
            };
            let fill = if down {
                fill.mix(txt, 0.18)
            } else if over {
                hot(fill)
            } else {
                fill
            };
            let fill = if enabled { fill } else { parent.mix(txt, 0.12) };
            let fg = if enabled { fg } else { parent.mix(txt, 0.45) };
            cv.k_wipe(cells, parent);
            for r in r0..r1 {
                for c in c0..c1 {
                    cv.k_set(c, r, ' ', fg, fill, 0);
                }
                if kind.contains("Text") || edge.is_some() {
                    // Without a fill the edges are thin lines.
                    if let Some(e) = edge {
                        cv.k_set(c0, r, '▏', e, parent, 0);
                        cv.k_set(c1 - 1, r, '▕', e, parent, 0);
                    }
                } else {
                    cv.k_set(c0, r, '▐', fill, parent, 0);
                    cv.k_set(c1 - 1, r, '▌', fill, parent, 0);
                }
            }
            let fab_icon = if class == "MdFab" && caption.is_empty() {
                Some(if k_prop_str(app, id, "Icon") == "plus" {
                    "+".to_string()
                } else {
                    k_prop_str(app, id, "Icon").chars().take(1).collect()
                })
            } else {
                None
            };
            let caption = fab_icon.unwrap_or(caption);
            let w = text_width(&caption) as i32;
            let at = c0 + ((c1 - c0 - w) / 2).max(1);
            cv.k_text(at, mid, &caption, fg, attr::BOLD, (c1 - c0 - 2).max(0));
            if over && matches!(kind.as_str(), t if t.contains("Text") || t.contains("Outlined")) {
                for c in c0 + 1..c1 - 1 {
                    cv.k_set(c, mid, ' ', fg, hot(parent).mix(acc, 0.10), 0);
                }
                cv.k_text(at, mid, &caption, fg, attr::BOLD, (c1 - c0 - 2).max(0));
            }
        }
        "MdSwitch" => {
            let on = k_prop_bool(app, id, "On");
            cv.k_wipe(cells, parent);
            let track = if !enabled {
                parent.mix(txt, 0.15)
            } else if on {
                if over {
                    acc.mix(Rgb(255, 255, 255), 0.12)
                } else {
                    acc
                }
            } else {
                parent.mix(txt, if over { 0.42 } else { 0.34 })
            };
            let knob = if on { 3 } else { 1 };
            cv.k_pill(
                c0,
                mid,
                5,
                track,
                parent,
                Some((
                    knob,
                    if down {
                        Rgb(215, 215, 215)
                    } else {
                        Rgb(255, 255, 255)
                    },
                )),
            );
            cv.k_text(c0 + 7, mid, &caption, quiet(txt), 0, c1 - c0 - 7);
        }
        "MdCheck" | "MdRadio" => {
            let checked = k_prop_bool(app, id, "Checked");
            cv.k_wipe(cells, parent);
            let (glyph, fg) = match (class, checked) {
                ("MdCheck", true) => ('☑', acc),
                ("MdCheck", false) => ('☐', txt.mix(parent, 0.25)),
                (_, true) => ('◉', acc),
                _ => ('○', txt.mix(parent, 0.25)),
            };
            let fg = if over && !checked {
                acc
            } else if over {
                acc.mix(Rgb(255, 255, 255), 0.25)
            } else {
                fg
            };
            if over {
                // A halo behind the box or the dot.
                cv.k_set(c0, mid, glyph, quiet(fg), lift(parent, 0.16), attr::BOLD);
            } else {
                cv.k_mark(c0, mid, glyph, quiet(fg), attr::BOLD);
            }
            cv.k_text(c0 + 2, mid, &caption, quiet(txt), 0, c1 - c0 - 2);
        }
        "MdSlider" => {
            let (min, max, v) = (
                k_prop_float(app, id, "Min").unwrap_or(0.0),
                k_prop_float(app, id, "Max").unwrap_or(1.0),
                k_prop_float(app, id, "Value").unwrap_or(0.0),
            );
            cv.k_wipe(cells, parent);
            let len = c1 - c0;
            let frac = if max > min {
                ((v - min) / (max - min)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let knob = ((len - 1).max(0) as f64 * frac).round() as i32;
            cv.k_slider(sk, id, enabled, cells, len, knob, parent);
        }
        "MdProgress" => {
            let circular = k_prop_str(app, id, "Kind").contains("ircular");
            let v = k_prop_float(app, id, "Value").unwrap_or(0.0);
            cv.k_wipe(cells, parent);
            if circular {
                // A braille spinner: the circular form of a progress indicator.
                cv.k_mark(
                    c0,
                    mid,
                    SPINNER[(sk.tick % SPINNER.len() as u64) as usize],
                    acc,
                    attr::BOLD,
                );
                return;
            }
            let len = c1 - c0;
            let track = parent.mix(txt, 0.24);
            // (A negative value is indeterminate: a short segment runs along the track.)
            let (from, to) = if v < 0.0 {
                let w = (len / 4).max(2);
                let x = (sk.tick as i32 % len.max(1)).min(len);
                (x, (x + w).min(len))
            } else {
                (0, ((len as f64) * v.clamp(0.0, 1.0)).round() as i32)
            };
            for i in 0..len {
                cv.k_mark(
                    c0 + i,
                    mid,
                    '━',
                    if i >= from && i < to { acc } else { track },
                    0,
                );
            }
        }
        "MdDivider" => {
            for c in c0..c1 {
                cv.k_mark(c, mid, '─', parent.mix(txt, 0.25), 0);
            }
        }
        "MdTextField" => {
            let label = k_prop_str(app, id, "Label");
            let error = k_prop_bool(app, id, "Error");
            let focused = sk.focused.is_some_and(|f| {
                f == id || app.control(f).is_some_and(|c| c.ctl().parent() == Some(id))
            });
            let inside = sk.under.is_some_and(|u| {
                u == id || app.control(u).is_some_and(|c| c.ctl().parent() == Some(id))
            });
            let line = if error {
                Rgb(214, 48, 49)
            } else if focused {
                acc
            } else if inside && enabled {
                txt.mix(parent, 0.3)
            } else {
                txt.mix(parent, 0.55)
            };
            if r1 - r0 >= 3 {
                let supporting = k_prop_str(app, id, "Supporting");
                let frame_rows = if !supporting.is_empty() && r1 - r0 >= 4 {
                    r1 - 1
                } else {
                    r1
                };
                cv.k_frame(
                    (c0, r0, c1, frame_rows),
                    line,
                    &label,
                    if focused { acc } else { line },
                );
                if frame_rows < r1 {
                    cv.k_text(
                        c0 + 2,
                        r1 - 1,
                        &supporting,
                        if error { line } else { txt.mix(parent, 0.5) },
                        0,
                        c1 - c0 - 3,
                    );
                }
            } else {
                // Two rows or fewer: the label, and a rule under the field.
                cv.k_wipe(cells, parent);
                if !label.is_empty() {
                    cv.k_text(c0, r0, &label, line, 0, c1 - c0);
                }
                for c in c0..c1 {
                    cv.k_mark(c, r1 - 1, '▁', line, 0);
                }
            }
        }
        "MdCard" => {
            let kind = k_prop_str(app, id, "Kind");
            let fill = if kind.contains("utlined") {
                parent
            } else {
                parent.mix(acc, 0.06)
            };
            cv.k_wipe(cells, fill);
            let edge = if kind.contains("utlined") {
                txt.mix(parent, 0.55)
            } else {
                txt.mix(fill, 0.22)
            };
            if r1 - r0 >= 3 {
                cv.k_frame(cells, edge, "", edge);
            }
        }
        "MdAppBar" => {
            let bar = parent.mix(acc, 0.10);
            cv.k_wipe(cells, bar);
            let row = mid;
            let hover_at = |lo: i32, hi: i32| ptr.is_some_and(|(c, _)| c >= lo && c <= hi);
            if hover_at(c0, c0 + 2) {
                for r in r0..r1 {
                    for c in c0..c0 + 3 {
                        cv.k_set(c, r, ' ', txt, lift(bar, 0.12), 0);
                    }
                }
            }
            cv.k_text(c0 + 1, row, "≡", txt, attr::BOLD, 1);
            if k_prop_bool(app, id, "Centered") {
                let w = text_width(&caption) as i32;
                cv.k_text(
                    c0 + ((c1 - c0 - w) / 2).max(3),
                    row,
                    &caption,
                    txt,
                    attr::BOLD,
                    c1 - c0 - 6,
                );
            } else {
                cv.k_text(c0 + 4, row, &caption, txt, attr::BOLD, c1 - c0 - 8);
            }
            let actions = k_prop_str(app, id, "Actions");
            let n = actions.split('|').filter(|a| !a.is_empty()).count() as i32;
            for i in 0..n {
                let at = c1 - 2 - i * 2;
                if hover_at(at, at + 1) {
                    for r in r0..r1 {
                        for c in at..at + 2 {
                            cv.k_set(c, r, ' ', txt, lift(bar, 0.12), 0);
                        }
                    }
                }
                cv.k_text(at, row, "⋮", txt, 0, 1);
            }
        }
        "MdNavBar" => {
            let bar = parent.mix(acc, 0.08);
            cv.k_wipe(cells, bar);
            let items: Vec<(String, String)> = k_prop_str(app, id, "Items")
                .split('|')
                .filter(|p| !p.is_empty())
                .map(|p| {
                    p.split_once(':')
                        .map_or((String::new(), p.to_string()), |(i, l)| {
                            (i.to_string(), l.to_string())
                        })
                })
                .collect();
            let selected = k_prop_int(app, id, "Selected").unwrap_or(0).max(0) as usize;
            let n = items.len() as i32;
            if n == 0 {
                return;
            }
            let slot = (c1 - c0) / n;
            for (i, (_, label)) in items.iter().enumerate() {
                let x = c0 + i as i32 * slot;
                let on = i == selected;
                let w = (text_width(label) as i32).min(slot - 1);
                let at = x + (slot - w) / 2;
                if ptr
                    .is_some_and(|(c, _)| c >= x && (c < x + slot || (i as i32 == n - 1 && c < c1)))
                {
                    for r in r0..r1 {
                        for c in x..x + slot {
                            cv.k_set(c, r, ' ', txt, lift(bar, if on { 0.30 } else { 0.12 }), 0);
                        }
                    }
                }
                if r1 - r0 >= 2 {
                    cv.k_text(
                        x + slot / 2,
                        r0,
                        if on { "●" } else { "○" },
                        if on { acc } else { txt.mix(bar, 0.4) },
                        attr::BOLD,
                        1,
                    );
                    cv.k_text(
                        at,
                        r1 - 1,
                        label,
                        if on { acc } else { txt.mix(bar, 0.2) },
                        if on { attr::BOLD } else { 0 },
                        w,
                    );
                } else {
                    if on && !ptr.is_some_and(|(c, _)| c >= x && c < x + slot) {
                        for c in x..x + slot {
                            cv.k_set(c, mid, ' ', acc, acc.mix(bar, 0.7), 0);
                        }
                    }
                    cv.k_text(
                        at,
                        mid,
                        label,
                        if on { acc } else { txt.mix(bar, 0.2) },
                        if on { attr::BOLD } else { 0 },
                        w,
                    );
                }
            }
        }
        "MdSegmented" => {
            let items = k_prop_str(app, id, "Items");
            let items: Vec<&str> = items.split('|').filter(|p| !p.is_empty()).collect();
            let selected = k_prop_int(app, id, "Selected").unwrap_or(0).max(0) as usize;
            let n = items.len() as i32;
            if n == 0 {
                return;
            }
            cv.k_wipe(cells, parent);
            let slot = (c1 - c0) / n;
            for (i, label) in items.iter().enumerate() {
                let x = c0 + i as i32 * slot;
                let on = i == selected;
                let hovered = ptr.is_some_and(|(c, _)| {
                    c >= x && (c < x + slot || (i as i32 == n - 1 && c < c1))
                });
                let bg = if on { acc.mix(parent, 0.75) } else { parent };
                let bg = if hovered {
                    lift(bg, if on { 0.10 } else { 0.14 })
                } else {
                    bg
                };
                for c in x..x + slot {
                    cv.k_set(c, mid, ' ', txt, bg, 0);
                }
                let w = (text_width(label) as i32).min(slot - 2);
                cv.k_text(
                    x + (slot - w) / 2,
                    mid,
                    label,
                    txt,
                    if on { attr::BOLD } else { 0 },
                    w,
                );
                if i > 0 {
                    cv.k_mark(x, mid, '│', txt.mix(parent, 0.5), 0);
                }
            }
            cv.k_mark(c0, mid, '▏', txt.mix(parent, 0.5), 0);
            cv.k_mark(c1 - 1, mid, '▕', txt.mix(parent, 0.5), 0);
        }
        _ => {}
    }
}
