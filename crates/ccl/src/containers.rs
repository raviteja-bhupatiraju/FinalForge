//! What the containers and navigation controls share (always built): the
//! drawing helpers of their headers and chevrons, and the registration of
//! the event argument types of the page controls, splitters and button
//! groups.  The controls themselves are each behind a cargo feature
//! (`cardpanel`, `categorypanel`, `tabbar`, ... or `ext-containers` for
//! all), since every registered class is linked into `App::new` programs.

use crate::graphics::Canvas;
use crate::types::*;

/// The fill of a header bar (category, caption panel, navigation pane).
#[allow(dead_code)]
pub(crate) const HEADER_FILL: Color = Color::Rgb(225, 230, 238);
/// The fill of a hot header.
#[allow(dead_code)]
pub(crate) const HEADER_HOT: Color = Color::Rgb(210, 222, 240);

/// [`HEADER_FILL`], or its dark counterpart (`ccl::styles`).
#[allow(dead_code)]
pub(crate) fn header_fill() -> Color {
    crate::graphics::themed_color(HEADER_FILL, Color::BTN_FACE, Color::BTN_TEXT, 0.1)
}
/// [`HEADER_HOT`], or its dark counterpart.
#[allow(dead_code)]
pub(crate) fn header_hot() -> Color {
    if crate::visuals::hc() {
        return Color::BTN_FACE;
    }
    crate::graphics::themed_color(HEADER_HOT, Color::BTN_FACE, Color::BTN_TEXT, 0.22)
}

/// A chevron (a small triangle) centered in `r`: pointing down when
/// `down`, else up.
#[allow(dead_code)]
pub(crate) fn draw_chevron(c: &mut dyn Canvas, r: Rect, down: bool, color: Color) {
    if c.character_cell().is_some() {
        c.text_rect(
            r,
            if down { "▾" } else { "▴" },
            &Font::default(),
            color,
            Alignment::Center,
            TextLayout::Center,
        );
        return;
    }
    let (cx, cy) = (r.left + r.width() / 2, r.top + r.height() / 2);
    let pts = if down {
        [
            Point::new(cx - 4, cy - 2),
            Point::new(cx + 5, cy - 2),
            Point::new(cx, cy + 3),
        ]
    } else {
        [
            Point::new(cx - 4, cy + 3),
            Point::new(cx + 5, cy + 3),
            Point::new(cx, cy - 2),
        ]
    };
    c.fill_polygon(&pts, color);
}

/// A chevron pointing left (`left`) or right.
#[allow(dead_code)]
pub(crate) fn draw_side_chevron(c: &mut dyn Canvas, r: Rect, left: bool, color: Color) {
    if c.character_cell().is_some() {
        c.text_rect(
            r,
            if left { "<" } else { ">" },
            &Font::default(),
            color,
            Alignment::Center,
            TextLayout::Center,
        );
        return;
    }
    let (cx, cy) = (r.left + r.width() / 2, r.top + r.height() / 2);
    let pts = if left {
        [
            Point::new(cx + 2, cy - 4),
            Point::new(cx + 2, cy + 5),
            Point::new(cx - 3, cy),
        ]
    } else {
        [
            Point::new(cx - 2, cy - 4),
            Point::new(cx - 2, cy + 5),
            Point::new(cx + 3, cy),
        ]
    };
    c.fill_polygon(&pts, color);
}

/// The text color for `enabled`.
#[allow(dead_code)]
pub(crate) fn text_color(enabled: bool) -> Color {
    if enabled {
        Color::BTN_TEXT
    } else {
        Color::GRAY_TEXT
    }
}

/// Registers the argument types of the events package D added to the
/// standard classes (page and tab controls, splitter, radio and check
/// groups).
pub(crate) fn register_classes(_classes: &mut crate::component::ClassRegistry) {
    crate::comctrls::pages::register_tab_args();
    crate::event::register_args_type::<crate::extctrls::CanResizeArgs>(
        "ccl::extctrls::CanResizeArgs",
    );
}
