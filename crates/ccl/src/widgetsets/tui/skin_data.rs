//! The terminal look of the text, input and data controls: the key caps of the edit boxes (search, number, date, time,
//! calculator, file name), the thumb of the property grid, and the calendar a date edit drops down.
//!
//! It is called after `stdskin.rs` for every control (`skin_data`), so a class that has nothing here costs a `match`.

use super::canvas::{CellCanvas, rgb_of, snap_cells};
use super::skin::{Skin, hot, k_accent, readable};
use crate::app::App;
use crate::component::ComponentId;
use crate::types::{Color, Rect};

type Cells = (i32, i32, i32, i32);

/// The controls that are an `EditBox`: a field with buttons at its right.
pub(super) const EDIT_BOXES: &[&str] = &[
    "SearchBox",
    "NumberBox",
    "DateEdit",
    "TimeEdit",
    "CalcEdit",
    "EditButton",
    "FileNameEdit",
    "DirectoryEdit",
    "ValidateEdit",
    "DateTimePicker",
    "ColorBox",
];

/// The glyphs of the buttons of an edit box.
const BUTTON_GLYPHS: &str = "⌕×⋯▦◷≡▴▾↕?#@=";

impl CellCanvas<'_> {
    pub(super) fn skin_data(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        bounds: Rect,
        cells: Cells,
        class: &str,
    ) {
        if EDIT_BOXES.contains(&class) {
            if matches!(class, "DateTimePicker" | "ColorBox") {
                self.data_field_surface(sk, app, id, cells);
            }
            self.data_key_caps(sk, app, id, cells);
            return;
        }
        match class {
            "UpDown" => self.data_up_down(sk, app, id, cells),
            "SpeedButton" => self.data_edit_button(sk, app, id, cells),
            #[cfg(feature = "code-editor-core")]
            "MarkdownView" => self.data_markdown(sk, app, id, bounds, cells),
            #[cfg(feature = "code-editor-core")]
            "CodeEdit" => self.data_code_edit(sk, app, id, cells),
            #[cfg(feature = "richtext")]
            "RichView" => self.data_rich_view(sk, app, id, cells),
            #[cfg(feature = "property-grid")]
            "PropertyGrid" => self.data_property_grid(sk, app, id, cells),
            "MonthCalendar" => self.data_calendar(sk, app, id, bounds, cells),
            _ => {}
        }
    }

    /// The arrows of a spin or a domain edit are a key cap: a step above the field, the accent under the pointer.
    fn data_up_down(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        if !app.is_enabled(id) || c1 - c0 < 1 {
            return;
        }
        let field = rgb_of(Color::WINDOW);
        let cap = field.mix(readable(field), 0.12);
        let acc = k_accent();
        for row in r0..r1 {
            for col in c0..c1 {
                if !self.in_clip(col, row) {
                    continue;
                }
                let over = sk
                    .pointer
                    .is_some_and(|(pc, pr)| sk.under == Some(id) && pc == col && pr == row);
                let bg = if over && sk.pressed == Some(id) {
                    cap.mix(acc, 0.45)
                } else if over {
                    hot(cap)
                } else {
                    cap
                };
                if let Some(x) = self.grid.get_mut(col, row) {
                    x.bg = bg;
                    if over && x.ch != ' ' {
                        x.fg = acc;
                    }
                }
            }
        }
    }

    /// The `...` button of a file name or directory edit: `⋯` on a key cap.
    fn data_edit_button(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        let Some(parent) = app.control(id).and_then(|c| c.ctl().parent()) else {
            return;
        };
        let owner = app
            .control(parent)
            .map(|p| p.class_name().to_string())
            .unwrap_or_default();
        if !matches!(
            owner.as_str(),
            "EditButton" | "FileNameEdit" | "DirectoryEdit"
        ) || c1 - c0 > 5
            || !app.is_enabled(id)
        {
            return;
        }
        let field = rgb_of(Color::WINDOW);
        let cap = field.mix(readable(field), 0.12);
        let acc = k_accent();
        let row = (r0 + r1 - 1) / 2;
        let over = sk.pointer.is_some_and(|(pc, pr)| {
            sk.under == Some(id) && pc >= c0 && pc < c1 && pr >= r0 && pr < r1
        });
        let bg = if over && sk.pressed == Some(id) {
            cap.mix(acc, 0.45)
        } else if over {
            hot(cap)
        } else {
            cap
        };
        for r in r0..r1 {
            for c in c0..c1 {
                if self.in_clip(c, r)
                    && let Some(x) = self.grid.get_mut(c, r)
                {
                    x.bg = bg;
                    if x.ch == '.' {
                        x.ch = ' ';
                    }
                }
            }
        }
        let mid = (c0 + c1 - 1) / 2;
        if self.in_clip(mid, row) {
            self.grid
                .put(mid, row, '⋯', if over { acc } else { readable(bg) }, 0);
        }
    }

    /// A markdown view scrolls by pixels: its thumb is in rows.
    #[cfg(feature = "code-editor-core")]
    fn data_markdown(&mut self, sk: &Skin, app: &App, id: ComponentId, bounds: Rect, cells: Cells) {
        let Some(v) = app.get::<crate::extra::markdownview::MarkdownView>(id) else {
            return;
        };
        let (top, view, total) = v.scroll_extent();
        let cy = super::canvas::CELL.cy;
        let _ = bounds;
        self.paint_thumb(
            sk,
            id,
            cells,
            cells.1,
            (top / cy) as usize,
            (view / cy) as usize,
            ((total + cy - 1) / cy) as usize,
            sk.focused == Some(id),
        );
    }

    /// A code editor has a frame with its thumb on it (the rows of the text).
    #[cfg(feature = "code-editor-core")]
    fn data_code_edit(&mut self, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
        let Some(e) = app.get::<crate::extra::codeedit::CodeEdit>(id) else {
            return;
        };
        let (top, view, total) = e.scroll_extent();
        self.paint_thumb(
            sk,
            id,
            cells,
            cells.1,
            top,
            view,
            total,
            sk.focused == Some(id),
        );
    }

    /// A rich view scrolls by pixels: its thumb is in rows.
    #[cfg(feature = "richtext")]
    fn data_rich_view(&mut self, sk: &Skin, app: &App, id: ComponentId, cells: Cells) {
        let Some(v) = app.get::<crate::extra::richtext::RichView>(id) else {
            return;
        };
        let (top, view, total) = v.scroll_extent();
        let cy = super::canvas::CELL.cy;
        self.paint_thumb(
            sk,
            id,
            cells,
            cells.1,
            (top / cy) as usize,
            (view / cy) as usize,
            ((total + cy - 1) / cy) as usize,
            sk.focused == Some(id),
        );
    }

    /// A field that painted itself on the form's color is a field: the window color, a tint and a bar while focused.
    fn data_field_surface(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        (c0, r0, c1, r1): Cells,
    ) {
        if !app.is_enabled(id) {
            return;
        }
        let face = rgb_of(Color::BTN_FACE);
        let field = rgb_of(Color::WINDOW);
        if field == face || self.k_bg(c0 + 4, r0) != face {
            return;
        }
        let focused = sk.focused == Some(id);
        let over = sk
            .pointer
            .is_some_and(|(c, r)| sk.under == Some(id) && c >= c0 && c < c1 && r >= r0 && r < r1);
        let acc = k_accent();
        let bg = if focused {
            field.mix(acc, 0.10)
        } else if over {
            hot(field)
        } else {
            field
        };
        for row in r0..r1 {
            // (The key cap of the drop-down arrow keeps its own cell.)
            for col in c0..c1 - 2 {
                if self.in_clip(col, row)
                    && let Some(x) = self.grid.get_mut(col, row)
                    && x.bg == face
                {
                    x.bg = bg;
                }
            }
            if focused
                && self.in_clip(c0, row)
                && self.grid.get(c0, row).is_some_and(|x| x.ch == ' ')
            {
                self.grid.put(c0, row, '▎', acc, 0);
            }
        }
    }

    /// The buttons of an edit box are key caps a step above the field, the accent under the pointer.
    fn data_key_caps(&mut self, sk: &Skin, app: &App, id: ComponentId, (c0, r0, c1, r1): Cells) {
        if !app.is_enabled(id) || c1 - c0 < 6 {
            return;
        }
        let face = rgb_of(Color::BTN_FACE);
        let field = rgb_of(Color::WINDOW);
        if field == face {
            return;
        }
        let cap = field.mix(readable(field), 0.12);
        let acc = k_accent();
        for row in r0..r1 {
            for col in (c1 - 8).max(c0 + 2)..c1 {
                let Some(cell) = self.grid.get(col, row).copied() else {
                    continue;
                };
                if cell.bg != face || !self.in_clip(col, row) {
                    continue;
                }
                let over = sk.pointer.is_some_and(|(pc, pr)| {
                    sk.under == Some(id) && pr == row && (pc - col).abs() <= 1
                });
                let bg = if sk.pressed == Some(id) && over {
                    cap.mix(acc, 0.45)
                } else if over {
                    hot(cap)
                } else {
                    cap
                };
                if let Some(x) = self.grid.get_mut(col, row) {
                    x.bg = bg;
                    if BUTTON_GLYPHS.contains(x.ch) && over {
                        x.fg = acc;
                    }
                }
            }
        }
    }

    /// The property grid draws no scroll bar of its own: a thumb on its right edge.
    #[cfg(feature = "property-grid")]
    fn data_property_grid(
        &mut self,
        sk: &Skin,
        app: &App,
        id: ComponentId,
        (c0, r0, c1, r1): Cells,
    ) {
        let Some(g) = app.get::<crate::propgrid::PropertyGrid>(id) else {
            return;
        };
        let (top, view, total) = g.scroll_state(&*self);
        let _ = c0;
        let first = r0 + i32::from(g.has_toolbar());
        let focused = sk.focused == Some(id);
        // (A thumb is drawn on a frame or on the last column: this control has no frame, so the last column.)
        self.paint_thumb(
            sk,
            id,
            (c0, first, c1, r1),
            first,
            top,
            view,
            total,
            focused,
        );
    }

    /// The calendar a date edit drops down is a card: a surface above the form, a band for the month, a shadow.
    fn data_calendar(&mut self, sk: &Skin, app: &App, id: ComponentId, bounds: Rect, cells: Cells) {
        let (c0, r0, c1, r1) = snap_cells(bounds);
        let _ = (sk, app, id, cells);
        if c1 - c0 < 14 || r1 - r0 < 6 {
            return;
        }
        let base = self.k_bg((c0 + c1) / 2, r0 + 3);
        let card = base.mix(readable(base), 0.05);
        let band = base.mix(readable(base), 0.12);
        for row in r0..r1 {
            for col in c0..c1 {
                if !self.in_clip(col, row) {
                    continue;
                }
                if let Some(x) = self.grid.get_mut(col, row)
                    && x.bg == base
                {
                    x.bg = if row == r0 { band } else { card };
                }
            }
        }
        super::ui::shadow(self.grid, c0, r0, c1 - c0, r1 - r0);
    }
}
