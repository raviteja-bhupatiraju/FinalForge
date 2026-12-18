//! One styled tooltip: a title line (semibold), a description and a
//! right-aligned shortcut in a keycap, in the design tokens' colors
//! ([`crate::styles::tokens`]).
//!
//! A control's hint stays a plain string, so every widgetset (and old code)
//! keeps working: `Title (Ctrl+S): description` or `Title\ndescription`.
//! [`Hint::parse`] splits such a string, [`Hint::rich`] builds one, and
//! [`Hint::text`] writes it back.  [`Hint::paint`] draws it on any canvas;
//! the GTK hint window uses it when the program opted into the tokens'
//! chrome ([`crate::styles::tokens::set_chrome`]).

use crate::graphics::{Canvas, TextMetrics};
use crate::styles::tokens::DesignTokens;
use crate::types::*;

/// The widest a tooltip gets before its description wraps (logical px).
pub const MAX_WIDTH: i32 = 360;

/// A tooltip's parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hint {
    pub title: String,
    pub description: String,
    /// `Ctrl+S`, `F9`: shown as a keycap at the title's right.
    pub shortcut: String,
}

/// Whether `s` reads like a keyboard shortcut (`Ctrl+Shift+P`, `F9`, `Alt+Left`, `Ctrl+, Ctrl+K`).
pub fn looks_like_shortcut(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() || s.len() > 40 {
        return false;
    }
    let first = s.split([' ', '+']).next().unwrap_or("");
    let modifier = [
        "Ctrl",
        "Alt",
        "Shift",
        "Cmd",
        "Win",
        "Meta",
        "Super",
        "Esc",
        "Tab",
        "Enter",
        "Del",
        "Delete",
        "Ins",
        "Home",
        "End",
        "PgUp",
        "PgDn",
        "Space",
        "Backspace",
    ]
    .iter()
    .any(|m| m.eq_ignore_ascii_case(first));
    let function_key = first.len() >= 2
        && first.len() <= 3
        && first.starts_with(['F', 'f'])
        && first[1..].chars().all(|c| c.is_ascii_digit());
    modifier || function_key
}

impl Hint {
    /// A hint made of its parts.
    pub fn rich(
        title: impl Into<String>,
        description: impl Into<String>,
        shortcut: impl Into<String>,
    ) -> Hint {
        Hint {
            title: title.into(),
            description: description.into(),
            shortcut: shortcut.into(),
        }
    }

    /// Splits a hint string: the first line is the title (a trailing
    /// `(Shortcut)` becomes the keycap, a `: description` after it the
    /// description); further lines are the description.
    pub fn parse(text: &str) -> Hint {
        let (first, rest) = text.split_once('\n').unwrap_or((text, ""));
        let mut title = first.trim().to_string();
        let mut description = String::new();
        let mut shortcut = String::new();
        if let Some(open) = title.find(" (") {
            let tail = &title[open + 2..];
            if let Some(close) = tail.find(')') {
                let keys = &tail[..close];
                let after = tail[close + 1..].trim_start_matches([':', ';', ' ']).trim();
                if looks_like_shortcut(keys) {
                    shortcut = keys.trim().to_string();
                    description = after.to_string();
                    title.truncate(open);
                }
            }
        }
        if shortcut.is_empty()
            && let Some((t, d)) = title.split_once(": ")
        {
            // `Run: starts the program`: only a short title before the colon is a title.
            if t.chars().count() <= 32 && !d.is_empty() {
                description = d.to_string();
                title = t.to_string();
            }
        }
        let rest = rest.trim();
        if !rest.is_empty() {
            if !description.is_empty() {
                description.push('\n');
            }
            description.push_str(rest);
        }
        Hint {
            title,
            description,
            shortcut,
        }
    }

    /// The plain string form ([`Hint::parse`] reads it back).
    pub fn text(&self) -> String {
        let mut s = self.title.clone();
        if !self.shortcut.is_empty() {
            s.push_str(&format!(" ({})", self.shortcut));
        }
        if !self.description.is_empty() {
            s.push_str(if self.description.contains('\n') {
                "\n"
            } else {
                ": "
            });
            s.push_str(&self.description);
        }
        s
    }

    /// Whether there is anything to show.
    pub fn is_empty(&self) -> bool {
        self.title.is_empty() && self.description.is_empty()
    }

    fn fonts(font: &Font) -> (Font, Font) {
        (font.clone().with_style(FontStyle::Bold), font.clone())
    }

    /// Wraps `text` to `width` px (greedy, on spaces; a long word stays whole).
    fn wrap(m: &dyn TextMetrics, text: &str, font: &Font, width: i32) -> Vec<String> {
        let mut lines = Vec::new();
        for para in text.split('\n') {
            let mut line = String::new();
            for word in para.split(' ') {
                let cand = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && m.text_width(&cand, font) > width {
                    lines.push(std::mem::take(&mut line));
                    line = word.to_string();
                } else {
                    line = cand;
                }
            }
            lines.push(line);
        }
        lines
    }

    /// The tooltip's layout at logical `scale` percent... in canvas pixels: the size and the wrapped lines.
    pub fn layout(&self, m: &dyn TextMetrics, font: &Font, t: &DesignTokens) -> HintLayout {
        let (bold, normal) = Hint::fonts(font);
        let pad_h = t.metrics.padding_h + 4;
        let pad_v = t.metrics.padding_v + 3;
        let max_inner = MAX_WIDTH - 2 * pad_h;
        let key_pad = 4;
        let key_w = if self.shortcut.is_empty() {
            0
        } else {
            m.text_width(&self.shortcut, &normal) + 2 * key_pad
        };
        let gap = if key_w > 0 && !self.title.is_empty() {
            12
        } else {
            0
        };
        let title_w = m.text_width(&self.title, &bold);
        let desc = Hint::wrap(m, &self.description, &normal, max_inner);
        let desc_w = desc
            .iter()
            .map(|l| m.text_width(l, &normal))
            .max()
            .unwrap_or(0);
        let inner = (title_w + gap + key_w)
            .max(desc_w)
            .min(max_inner.max(title_w + gap + key_w));
        let lh = m.text_extent("Ag", &normal).cy.max(12);
        let mut h = 0;
        let title_h = if self.title.is_empty() && key_w == 0 {
            0
        } else {
            lh + 2
        };
        h += title_h;
        if !desc.is_empty() {
            h += desc.len() as i32 * lh + if title_h > 0 { 2 } else { 0 };
        }
        HintLayout {
            size: Size::new(inner + 2 * pad_h, h + 2 * pad_v),
            desc,
            key_w,
            lh,
            title_h,
            pad_h,
            pad_v,
        }
    }

    /// Draws the tooltip filling `r` (the surface, a 1 px border, the title, the keycap, the description).
    pub fn paint(
        &self,
        c: &mut dyn Canvas,
        r: Rect,
        font: &Font,
        t: &DesignTokens,
        lay: &HintLayout,
    ) {
        let (bold, normal) = Hint::fonts(font);
        c.fill_rect(r, t.surface);
        c.frame_rect(r, t.border);
        let x = r.left + lay.pad_h;
        let mut y = r.top + lay.pad_v;
        if lay.title_h > 0 {
            c.text_out(Point::new(x, y + 1), &self.title, &bold, t.text);
            if lay.key_w > 0 {
                let kr = Rect::new(
                    r.right - lay.pad_h - lay.key_w,
                    y,
                    r.right - lay.pad_h,
                    y + lay.lh + 2,
                );
                c.fill_rect(kr, t.face);
                c.frame_rect(kr, t.border);
                c.text_out(
                    Point::new(kr.left + 4, y + 1),
                    &self.shortcut,
                    &normal,
                    t.text_muted,
                );
            }
            y += lay.title_h + 2;
        }
        for l in &lay.desc {
            c.text_out(
                Point::new(x, y),
                l,
                &normal,
                if lay.title_h > 0 {
                    t.text_muted
                } else {
                    t.text
                },
            );
            y += lay.lh;
        }
    }
}

/// The measured tooltip ([`Hint::layout`]).
#[derive(Clone, Debug)]
pub struct HintLayout {
    pub size: Size,
    desc: Vec<String>,
    key_w: i32,
    lh: i32,
    title_h: i32,
    pad_h: i32,
    pad_v: i32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_shortcut_and_the_description() {
        let h = Hint::parse("Run (F9): builds and starts the program");
        assert_eq!(
            (
                h.title.as_str(),
                h.shortcut.as_str(),
                h.description.as_str()
            ),
            ("Run", "F9", "builds and starts the program")
        );
        let h = Hint::parse("Save All (Ctrl+Shift+S)");
        assert_eq!(
            (
                h.title.as_str(),
                h.shortcut.as_str(),
                h.description.as_str()
            ),
            ("Save All", "Ctrl+Shift+S", "")
        );
    }

    #[test]
    fn an_ordinary_parenthesis_stays_in_the_title() {
        let h = Hint::parse("Build (release)");
        assert_eq!(h.title, "Build (release)");
        assert!(h.shortcut.is_empty());
    }

    #[test]
    fn lines_and_round_trip() {
        let h = Hint::parse("Close\nCloses the tab.");
        assert_eq!(
            (h.title.as_str(), h.description.as_str()),
            ("Close", "Closes the tab.")
        );
        let r = Hint::rich("Run", "Starts it", "F9");
        assert_eq!(Hint::parse(&r.text()), r);
    }
}
