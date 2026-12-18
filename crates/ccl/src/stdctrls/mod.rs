//! Standard controls: `Label`, `Button`, `Edit`, `Memo`, `CheckBox`,
//! `RadioButton`, `ListBox`.
//!
//! Each control is a struct embedding a [`ControlBase`]; its behavior is
//! the set of `Control` hooks it overrides.  Every control also implements
//! `paint`, so a custom-drawn widgetset (such as the text one) can render
//! it; a native widgetset uses `native_kind` instead.

use crate::app::App;
use crate::component::{Component, ComponentId};
use crate::controls::*;
use crate::event::Event;
use crate::graphics::{Canvas, PenStyle, TextMetrics};
use crate::messages::*;
use crate::strings::Strings;
use crate::types::*;

// One file per class (or family); everything is re-exported here, and
// `ccl::stdctrls::X` is the path to name a type by (the class registry gives
// that path, see `component::FLATTENED_MODULES`).
pub mod button;
pub mod checkbox;
pub mod combobox;
pub mod edit;
pub mod label;
pub mod listbox;
pub mod memo;
pub mod scrollbar;
pub mod statictext;

pub use button::*;
pub use checkbox::*;
pub use combobox::*;
pub use edit::*;
pub use label::*;
pub use listbox::*;
pub use memo::*;
pub use scrollbar::*;
pub use statictext::*;

fn bevel(c: &mut dyn Canvas, r: Rect, raised: bool) {
    c.frame_3d(r, raised, 1);
}

/// The content rectangle of a framed control on this canvas.
fn framed_inner(c: &dyn Canvas, r: Rect) -> Rect {
    let t = c.frame_thickness();
    let dy = if r.height() >= 3 * t.cy { t.cy } else { 0 };
    r.inflate(-t.cx, -dy)
}

/// Greedy word wrap using the canvas metrics.
pub fn wrap_text(text: &str, width: i32, m: &dyn TextMetrics, font: &Font) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split(' ') {
            let candidate = if line.is_empty() {
                word.to_string()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && m.text_width(&candidate, font) > width {
                out.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = candidate;
            }
            // A word wider than the line (a long path) breaks after the
            // last separator that fits, else between characters.
            while width > 0 && m.text_width(&line, font) > width && line.chars().count() > 1 {
                // Prefix widths grow with length: a binary search finds the
                // prefixes that fit in O(log n) measurements.
                let ends: Vec<usize> = line.char_indices().map(|(i, _)| i).skip(1).collect();
                let fits =
                    &ends[..ends.partition_point(|i| m.text_width(&line[..*i], font) <= width)];
                let Some(&last) = fits.last() else { break };
                let at = fits
                    .iter()
                    .rev()
                    .find(|i| line[..**i].ends_with(['\\', '/', '-', '_', '.']))
                    .copied()
                    .unwrap_or(last);
                out.push(line[..at].to_string());
                line = line[at..].to_string();
            }
        }
        out.push(line);
    }
    out
}

/// The editing shortcuts a focused text box keeps for itself instead of
/// letting them reach menu shortcuts: Ctrl+A/C/V/X/Z/Y, Ctrl+Insert,
/// Shift+Insert and Shift+Delete.
pub fn is_text_editing_key(key: VirtualKey, shift: ShiftState) -> bool {
    let ctrl = shift.contains(ShiftKey::Ctrl) && !shift.contains(ShiftKey::Alt);
    match key.0 {
        k if ctrl && b"ACVXZY".iter().any(|c| *c as u16 == k) => true,
        0x2D => ctrl || shift.contains(ShiftKey::Shift),
        0x2E => shift.contains(ShiftKey::Shift),
        _ => false,
    }
}
