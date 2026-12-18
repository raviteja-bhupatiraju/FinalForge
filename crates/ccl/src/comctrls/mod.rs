//! Common controls: `PageControl` / `TabSheet`, `TreeView`, `ToolBar` /
//! `ToolButton`, `StatusBar`, `TrackBar`, `UpDown`, `TabControl` and
//! `ListView`.
//!
//! Delphi wraps the Windows common controls (`comctl32`) here.  CCL draws
//! them itself, so they look and behave the same on every widgetset and can
//! be driven headlessly in tests.  The object model follows the VCL: tab
//! sheets and tool buttons are child controls, tree nodes live in the
//! control (`TTreeNodes`), status panels are a collection.

use crate::app::App;
use crate::collection::{Collection, CollectionItem};
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics, fit_text};
use crate::imglist::ImageList;
use crate::messages::*;
use crate::types::*;

// One file per class (or family); everything is re-exported here, and
// `ccl::comctrls::X` is the path to name a type by (the class registry gives
// that path, see `component::FLATTENED_MODULES`).
pub mod cell_icons;
mod cell_kinds;
pub mod listview;
pub mod pages;
pub mod statusbar;
pub mod toolbar;
pub mod trackbar;
pub mod treeview;
pub(crate) mod vscroll;

pub use listview::*;
pub use pages::*;
pub use statusbar::*;
pub use toolbar::*;
pub use trackbar::*;
pub use treeview::*;

/// Light fill of a hot (hovered) item.
pub const HOT_FILL: Color = Color::Rgb(229, 241, 251);
/// Frame of a hot item.
pub const HOT_FRAME: Color = Color::Rgb(153, 209, 255);
/// Fill of a pressed / down item.
pub const DOWN_FILL: Color = Color::Rgb(204, 228, 247);
/// Frame of a pressed / down item.
pub const DOWN_FRAME: Color = Color::Rgb(0, 120, 215);
/// Fill of an inactive tab.
pub const TAB_FILL: Color = Color::Rgb(218, 218, 218);

// The constants above are the light look; drawn controls use these, which
// follow a dark style (`ccl::styles`).
/// [`HOT_FILL`], or its dark counterpart.
pub fn hot_fill() -> Color {
    if let Some(t) = crate::visuals::chrome_tokens() {
        return t.hover;
    }
    crate::graphics::themed_color(HOT_FILL, Color::BTN_FACE, Color::BTN_TEXT, 0.14)
}
/// [`HOT_FRAME`], or its dark counterpart.
pub fn hot_frame() -> Color {
    if crate::visuals::hc() {
        return Color::HIGHLIGHT;
    }
    if let Some(t) = crate::visuals::chrome_tokens() {
        return t.border;
    }
    crate::graphics::themed_color(HOT_FRAME, Color::BTN_FACE, Color::BTN_TEXT, 0.4)
}
/// [`DOWN_FILL`], or its dark counterpart.
pub fn down_fill() -> Color {
    // High contrast: the face stays, the frame shows the state.
    if crate::visuals::hc() {
        return Color::BTN_FACE;
    }
    if let Some(t) = crate::visuals::chrome_tokens() {
        return t.accent_subtle;
    }
    crate::graphics::themed_color(DOWN_FILL, Color::BTN_FACE, Color::HIGHLIGHT, 0.4)
}
/// [`DOWN_FRAME`], or its dark counterpart.
pub fn down_frame() -> Color {
    if crate::visuals::hc() {
        return Color::HIGHLIGHT;
    }
    if let Some(t) = crate::visuals::chrome_tokens() {
        return t.accent;
    }
    crate::graphics::themed_color(
        DOWN_FRAME,
        Color::HIGHLIGHT,
        Color::System(SystemColor::HotLight),
        0.3,
    )
}
/// [`TAB_FILL`], or its dark counterpart.
pub fn tab_fill() -> Color {
    crate::graphics::themed_color(TAB_FILL, Color::BTN_FACE, Color::BTN_TEXT, 0.07)
}

fn image_list(app: &App, id: Option<ComponentId>) -> Option<&ImageList> {
    let i = id?;
    app.get::<ImageList>(i)
}

/// Draws a small "x" (close box) centered in `r`.
fn draw_cross(c: &mut dyn Canvas, r: Rect, color: Color) {
    let cx = r.left + r.width() / 2;
    let cy = r.top + r.height() / 2;
    for d in [-1, 0] {
        c.line(
            Point::new(cx - 3 + d + 1, cy - 3),
            Point::new(cx + 3 + d + 1, cy + 3),
            color,
            PenStyle::Solid,
        );
        c.line(
            Point::new(cx - 3 + d + 1, cy + 3),
            Point::new(cx + 3 + d + 1, cy - 3),
            color,
            PenStyle::Solid,
        );
    }
}

/// What separates an `Items` line (of a [`TreeView`] or [`ListView`]) from
/// the item's attributes: `'Node'#1'ImageIndex=2 Expanded'`.  Lines without
/// it are plain text, as before attributes were stored.
pub const ITEM_ATTRS: char = '\u{1}';

/// The `#1` suffix of `attrs` (`(name, value, default)`) that differ from
/// their defaults: `ImageIndex=2`, or a bare name for a true flag.
fn join_item_attrs(attrs: &[(&str, i32, i32)]) -> String {
    let parts: Vec<String> = attrs
        .iter()
        .filter(|a| a.1 != a.2)
        .map(|(k, v, d)| {
            if *d == 0 && *v == 1 {
                k.to_string()
            } else {
                format!("{k}={v}")
            }
        })
        .collect();
    if parts.is_empty() {
        String::new()
    } else {
        format!("{ITEM_ATTRS}{}", parts.join(" "))
    }
}

/// Splits an `Items` line into its text and `(name, value)` attributes (a
/// bare name is 1).  Unknown or malformed attributes are skipped.
pub fn split_item_attrs(line: &str) -> (&str, Vec<(&str, i32)>) {
    let Some((text, rest)) = line.split_once(ITEM_ATTRS) else {
        return (line, Vec::new());
    };
    let attrs = rest
        .split_whitespace()
        .filter_map(|t| match t.split_once('=') {
            Some((k, v)) => v.parse().ok().map(|v| (k, v)),
            None => Some((t, 1)),
        })
        .collect();
    (text, attrs)
}
