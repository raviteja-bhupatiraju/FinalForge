//! Named icons for the controls that show one (the empty state's picture,
//! the command palette's items, a chip's leading icon), without CCL
//! carrying an icon set: a program, or an icon package, installs a
//! provider ([`set_icon_provider`]) that draws an icon by name; without
//! one, the bundled icon set (feature `icons`, the icons the program
//! registered) draws it, else a few simple built-in shapes
//! ([`draw_fallback`]), else nothing.

use std::cell::Cell;

use crate::graphics::{Canvas, FillRule, PointF};
use crate::types::{Color, Rect};

/// Draws icon `name` into `r` (logical pixels) in `color`; whether it
/// knew the name.
pub type IconProvider = fn(c: &mut dyn Canvas, name: &str, r: Rect, color: Color) -> bool;

thread_local! {
    static PROVIDER: Cell<Option<IconProvider>> = const { Cell::new(None) };
}

/// Installs the icon provider (`None`: the built-in shapes only).
pub fn set_icon_provider(p: Option<IconProvider>) {
    PROVIDER.with(|c| c.set(p));
}

/// The provider installed.
pub fn icon_provider() -> Option<IconProvider> {
    PROVIDER.with(Cell::get)
}

/// Draws icon `name` into `r`: the provider's, else a built-in shape;
/// whether anything was drawn.  An empty name draws nothing.  A color
/// after a bar (`inbox|clAccent`, `star|#E0A000`) overrides `color`.
pub fn draw_icon(c: &mut dyn Canvas, name: &str, r: Rect, color: Color) -> bool {
    if let Some(kind) = crate::filekind::from_reference(name) {
        if c.character_cell().is_some() {
            crate::comctrls::cell_icons::draw(c, r, kind.glyph(), color);
            return true;
        }
        return draw_icon(c, &kind.icon_spec(), r, color);
    }
    let (name, color) = match name.split_once('|') {
        Some((n, spec)) => (n.trim(), spec_color(spec.trim()).unwrap_or(color)),
        None => (name, color),
    };
    if name.is_empty() || r.width() <= 0 || r.height() <= 0 {
        return false;
    }
    if c.character_cell().is_some() {
        return crate::comctrls::cell_icons::glyph(name).is_some_and(|g| {
            crate::comctrls::cell_icons::draw(c, r, g, color);
            true
        });
    }
    if let Some(p) = icon_provider()
        && p(c, name, r, color)
    {
        return true;
    }
    // The bundled icon set, for the icons the program registered.
    #[cfg(feature = "icons")]
    if crate::icons::draw_named(c, r, name, color, true) {
        return true;
    }
    draw_fallback(c, name, r, color)
}

/// `#RRGGBB` or an `.rfm` color (`clRed`, `clAccent`, `$00BBGGRR`).
fn spec_color(s: &str) -> Option<Color> {
    if let Some(hex) = s.strip_prefix('#') {
        let v = u32::from_str_radix(hex, 16)
            .ok()
            .filter(|_| hex.len() == 6)?;
        return Some(Color::Rgb((v >> 16) as u8, (v >> 8) as u8, v as u8));
    }
    Color::from_rfm(s)
}

/// The names [`draw_fallback`] knows.
pub const FALLBACK_ICONS: &[&str] = &[
    "inbox", "search", "folder", "document", "command", "star", "check", "close", "info",
    "warning", "user", "image", "play",
];

/// Simple outline shapes for a few names (antialiased, scaled to `r`).
pub fn draw_fallback(c: &mut dyn Canvas, name: &str, r: Rect, color: Color) -> bool {
    let s = f64::from(r.width().min(r.height()));
    let (ox, oy) = (
        f64::from(r.left) + (f64::from(r.width()) - s) / 2.0,
        f64::from(r.top) + (f64::from(r.height()) - s) / 2.0,
    );
    // Points in a 24-unit box.
    let p = |x: f64, y: f64| (ox + x * s / 24.0, oy + y * s / 24.0);
    let w = (s / 12.0).max(1.0);
    let stroke = |c: &mut dyn Canvas, pts: Vec<PointF>, closed: bool| {
        let pen = crate::graphics::Pen {
            color,
            width: w.round().max(1.0) as i32,
            ..Default::default()
        };
        let outline = crate::graphics::stroke_outline(&pts, closed, &pen);
        c.fill_path(&outline, color, FillRule::NonZero);
    };
    let old = c.set_antialias(true);
    let known = match name {
        "inbox" => {
            stroke(
                c,
                vec![
                    p(3.0, 13.0),
                    p(6.0, 5.0),
                    p(18.0, 5.0),
                    p(21.0, 13.0),
                    p(21.0, 19.0),
                    p(3.0, 19.0),
                ],
                true,
            );
            stroke(
                c,
                vec![
                    p(3.0, 13.0),
                    p(8.0, 13.0),
                    p(9.5, 15.5),
                    p(14.5, 15.5),
                    p(16.0, 13.0),
                    p(21.0, 13.0),
                ],
                false,
            );
            true
        }
        "search" => {
            stroke(
                c,
                crate::graphics::ellipse_path(
                    ox + 4.0 * s / 24.0,
                    oy + 4.0 * s / 24.0,
                    ox + 16.0 * s / 24.0,
                    oy + 16.0 * s / 24.0,
                ),
                true,
            );
            stroke(c, vec![p(14.5, 14.5), p(20.0, 20.0)], false);
            true
        }
        "folder" => {
            stroke(
                c,
                vec![
                    p(3.0, 6.0),
                    p(9.0, 6.0),
                    p(11.0, 8.0),
                    p(21.0, 8.0),
                    p(21.0, 19.0),
                    p(3.0, 19.0),
                ],
                true,
            );
            true
        }
        "document" | "image" => {
            stroke(
                c,
                vec![
                    p(6.0, 3.0),
                    p(14.0, 3.0),
                    p(19.0, 8.0),
                    p(19.0, 21.0),
                    p(6.0, 21.0),
                ],
                true,
            );
            if name == "image" {
                stroke(
                    c,
                    vec![
                        p(8.0, 18.0),
                        p(11.0, 13.0),
                        p(13.5, 16.0),
                        p(15.0, 14.5),
                        p(17.0, 18.0),
                    ],
                    false,
                );
            } else {
                stroke(c, vec![p(9.0, 12.0), p(16.0, 12.0)], false);
                stroke(c, vec![p(9.0, 16.0), p(16.0, 16.0)], false);
            }
            true
        }
        "command" => {
            stroke(c, vec![p(5.0, 7.0), p(10.0, 12.0), p(5.0, 17.0)], false);
            stroke(c, vec![p(12.0, 17.0), p(19.0, 17.0)], false);
            true
        }
        "star" => {
            let pts: Vec<PointF> = (0..10)
                .map(|i| {
                    let a = std::f64::consts::PI * f64::from(i) / 5.0 - std::f64::consts::FRAC_PI_2;
                    let rad = if i % 2 == 0 { 9.5 } else { 4.0 };
                    p(12.0 + rad * a.cos(), 12.5 + rad * a.sin())
                })
                .collect();
            stroke(c, pts, true);
            true
        }
        "check" => {
            stroke(c, vec![p(5.0, 12.5), p(10.0, 17.5), p(19.0, 7.0)], false);
            true
        }
        "close" => {
            stroke(c, vec![p(6.0, 6.0), p(18.0, 18.0)], false);
            stroke(c, vec![p(18.0, 6.0), p(6.0, 18.0)], false);
            true
        }
        "info" | "warning" => {
            if name == "info" {
                stroke(
                    c,
                    crate::graphics::ellipse_path(
                        ox + 3.0 * s / 24.0,
                        oy + 3.0 * s / 24.0,
                        ox + 21.0 * s / 24.0,
                        oy + 21.0 * s / 24.0,
                    ),
                    true,
                );
            } else {
                stroke(c, vec![p(12.0, 3.5), p(21.5, 20.0), p(2.5, 20.0)], true);
            }
            stroke(c, vec![p(12.0, 10.5), p(12.0, 15.0)], false);
            c.fill_path(
                &[crate::graphics::ellipse_path(
                    ox + 11.0 * s / 24.0,
                    oy + 16.6 * s / 24.0,
                    ox + 13.0 * s / 24.0,
                    oy + 18.6 * s / 24.0,
                )],
                color,
                FillRule::NonZero,
            );
            true
        }
        "user" => {
            stroke(
                c,
                crate::graphics::ellipse_path(
                    ox + 8.0 * s / 24.0,
                    oy + 3.5 * s / 24.0,
                    ox + 16.0 * s / 24.0,
                    oy + 11.5 * s / 24.0,
                ),
                true,
            );
            stroke(
                c,
                vec![
                    p(4.5, 20.5),
                    p(6.0, 16.0),
                    p(9.0, 14.0),
                    p(15.0, 14.0),
                    p(18.0, 16.0),
                    p(19.5, 20.5),
                ],
                false,
            );
            true
        }
        "play" => {
            c.fill_path(
                &[vec![p(8.0, 5.0), p(19.0, 12.0), p(8.0, 19.0)]],
                color,
                FillRule::NonZero,
            );
            true
        }
        _ => false,
    };
    c.set_antialias(old);
    known
}
