//! Grid extras (feature `grid-extras`): cell text formatting and parsing
//! (`OnGetCellText` / `OnSetCellText`, WinForms `CellFormatting` /
//! `CellParsing`), column styles (`csImage`, `csLink`, `csProgress`), a
//! sort glyph on the header of the column sorted by `ColumnClickSorts`
//! and sorting by column from code.
//!
//! Sorting itself (`SortColRow`, `OnCompareCells`, header click with
//! `ColumnClickSorts`) is part of every grid; this module only adds what
//! costs code in programs that do not use it.

use super::*;
use crate::component::Component;
use crate::graphics::Canvas;

crate::ccl_enum! {
    /// `Style` of a grid column: how its cells draw.
    #[derive(Default)]
    pub enum ColumnStyle {
        /// The cell's text (the default).
        #[default]
        Text => "csText",
        /// The cell's text is an index into the grid's `Images`.
        Image => "csImage",
        /// The text drawn as a link; a click fires `OnLinkClick`.
        Link => "csLink",
        /// The text is a number from 0 to the column's `MaxValue`, drawn
        /// as a progress bar.
        Progress => "csProgress",
    }
}

/// `OnGetCellText` (paint time): `value` is the stored text, `text` the
/// shown one, which the handler sets from `value`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellTextArgs {
    pub col: usize,
    pub row: usize,
    pub value: String,
    pub text: String,
}

/// `OnSetCellText`: `text` is the typed or pasted text, `value` what is
/// stored, which the handler sets from `text`.  (A type of its own: an
/// argument type is either a paint-time event's or not, and its handlers'
/// signatures follow from that.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellParseArgs {
    pub col: usize,
    pub row: usize,
    pub value: String,
    pub text: String,
}

pub(super) fn register_args() {
    crate::event::register_paint_args_type::<CellTextArgs>("ccl::grids::CellTextArgs");
    crate::event::register_args_type::<CellParseArgs>("ccl::grids::CellParseArgs");
}

impl<K: GridKind> CustomGrid<K>
where
    CustomGrid<K>: crate::controls::Control,
{
    /// `Images`: the image list `csImage` columns draw from.
    pub fn images(&self) -> Option<crate::component::ComponentId> {
        self.images
    }
    pub fn set_images(&mut self, v: Option<crate::component::ComponentId>) {
        self.images = v;
        self.ctl.invalidate();
    }
    /// The column the last header click (or [`sort_by_column`]) sorted by,
    /// and whether descending.
    ///
    /// [`sort_by_column`]: CustomGrid::sort_by_column
    pub fn sorted_column(&self) -> Option<(usize, bool)> {
        self.sorted_by
    }
    /// Sorts the rows below the fixed ones by column `col` (through
    /// `OnCompareCells` when assigned) and shows the sort glyph on its
    /// header, as a header click with `ColumnClickSorts` does.
    pub fn sort_by_column(&mut self, app: &mut App, col: usize, descending: bool) {
        if col >= self.col_count || self.row_count <= self.fixed_rows {
            return;
        }
        self.sort_col_row_with(
            app,
            true,
            col,
            self.fixed_rows,
            self.row_count - 1,
            descending,
        );
        self.sorted_by = Some((col, descending));
        self.ctl.invalidate();
    }
    /// The style of grid column `col` (`csText` without `Columns`).
    pub fn column_style(&self, col: usize) -> ColumnStyle {
        self.column(col).map_or(ColumnStyle::Text, |c| c.style)
    }
    pub(super) fn styled_column(&self, col: usize) -> bool {
        self.column(col)
            .is_some_and(|c| c.style != ColumnStyle::Text)
    }
    /// The text cell (`col`, `row`) shows: its stored text through
    /// `OnGetCellText` (when painting with the application).
    pub(super) fn formatted_text(
        &self,
        app: Option<&App>,
        sender: &dyn Component,
        c: &mut dyn Canvas,
        col: usize,
        row: usize,
        value: String,
    ) -> String {
        match app {
            Some(app) if self.on_get_cell_text.is_assigned() => {
                let mut a = CellTextArgs {
                    col,
                    row,
                    text: value.clone(),
                    value,
                };
                self.on_get_cell_text.fire(app, sender, c, &mut a);
                a.text
            }
            _ => value,
        }
    }
    /// Typed or pasted `text` for cell (`col`, `row`) through
    /// `OnSetCellText`: the value to store.
    pub fn parse_cell_text(
        &mut self,
        app: &mut App,
        col: usize,
        row: usize,
        text: String,
    ) -> String {
        if !self.on_set_cell_text.is_assigned() {
            return text;
        }
        let mut a = CellParseArgs {
            col,
            row,
            value: text.clone(),
            text,
        };
        crate::fire!(self.on_set_cell_text, app, self, &mut a);
        a.value
    }
    /// A cell of a styled column, drawn by its style.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_styled_cell(
        &self,
        app: Option<&App>,
        sender: &dyn Component,
        c: &mut dyn Canvas,
        col: usize,
        row: usize,
        cr: Rect,
        font: &Font,
        fg: Color,
    ) {
        let value = self.cell(col, row).to_string();
        let coarse = c.character_cell().is_some();
        match self.column_style(col) {
            ColumnStyle::Image => {
                let index = value.trim().parse::<i32>().unwrap_or(-1);
                let list = app
                    .zip(self.images)
                    .and_then(|(app, id)| app.get::<crate::imglist::ImageList>(id));
                match list {
                    Some(l) if index >= 0 && (index as usize) < l.count() && !coarse => {
                        let at = Point::new(
                            cr.left + (cr.width() - l.width).max(0) / 2,
                            cr.top + (cr.height() - l.height).max(0) / 2,
                        );
                        l.draw(c, at, index, true);
                    }
                    _ => {
                        let text = self.formatted_text(app, sender, c, col, row, value);
                        c.text_rect(
                            cr.inflate(-2, 0),
                            &text,
                            font,
                            fg,
                            Alignment::Center,
                            TextLayout::Center,
                        );
                    }
                }
            }
            ColumnStyle::Link => {
                let text = self.formatted_text(app, sender, c, col, row, value);
                let area = Rect::new(cr.left + 2, cr.top, cr.right - 2, cr.bottom);
                let link = if fg == Color::HIGHLIGHT_TEXT {
                    fg
                } else {
                    crate::graphics::themed_color(
                        Color::Rgb(0, 102, 204),
                        Color::System(SystemColor::HotLight),
                        Color::WINDOW_TEXT,
                        0.0,
                    )
                };
                let f = font.clone().with_style(FontStyle::Underline);
                let text = crate::graphics::fit_text(c, &text, area.width().max(0), &f);
                c.text_rect(
                    area,
                    &text,
                    &f,
                    link,
                    self.col_alignment(col),
                    TextLayout::Center,
                );
            }
            ColumnStyle::Progress => {
                let max = self.column(col).map_or(100, |c| c.max_value).max(1);
                let v = value
                    .trim()
                    .parse::<f64>()
                    .unwrap_or(0.0)
                    .clamp(0.0, max as f64);
                let frac = v / max as f64;
                let text = self.formatted_text(
                    app,
                    sender,
                    c,
                    col,
                    row,
                    format!("{}%", (frac * 100.0).round() as i64),
                );
                if coarse {
                    // A bar of cells: the accent for the value on a quiet track, the percentage on it.
                    let bar = cr.inflate(-2, 0);
                    c.fill_rect(
                        bar,
                        crate::graphics::themed_color(
                            Color::Rgb(220, 220, 220),
                            Color::WINDOW,
                            Color::WINDOW_TEXT,
                            0.14,
                        ),
                    );
                    let filled = Rect::new(
                        bar.left,
                        bar.top,
                        bar.left + (bar.width() as f64 * frac).round() as i32,
                        bar.bottom,
                    );
                    c.fill_rect(filled, Color::HIGHLIGHT);
                    c.text_rect(
                        bar,
                        &text,
                        font,
                        if fg == Color::HIGHLIGHT_TEXT {
                            fg
                        } else {
                            Color::WINDOW_TEXT
                        },
                        Alignment::Center,
                        TextLayout::Center,
                    );
                } else {
                    let bar = cr.inflate(-3, -3);
                    c.fill_rect(
                        bar,
                        crate::graphics::themed_color(
                            Color::Rgb(230, 230, 230),
                            Color::WINDOW,
                            Color::WINDOW_TEXT,
                            0.12,
                        ),
                    );
                    let filled = Rect::new(
                        bar.left,
                        bar.top,
                        bar.left + (bar.width() as f64 * frac).round() as i32,
                        bar.bottom,
                    );
                    c.fill_rect(filled, Color::Rgb(6, 176, 37));
                    c.frame_rect(
                        bar,
                        crate::graphics::themed_color(
                            Color::Rgb(188, 188, 188),
                            Color::WINDOW,
                            Color::WINDOW_TEXT,
                            0.3,
                        ),
                    );
                    c.text_rect(
                        bar,
                        &text,
                        font,
                        Color::WINDOW_TEXT,
                        Alignment::Center,
                        TextLayout::Center,
                    );
                }
            }
            ColumnStyle::Text => {}
        }
    }
    /// The sort glyph on the header of the sorted column.
    pub(super) fn paint_sort_glyph(&self, c: &mut dyn Canvas, col: usize, cr: Rect) {
        let Some((sorted, desc)) = self.sorted_by.filter(|(s, _)| *s == col) else {
            return;
        };
        let _ = sorted;
        if c.character_cell().is_some() || cr.width() < 24 {
            return;
        }
        let (cx, cy) = (cr.right - 10, cr.top + cr.height() / 2);
        let pts = if desc {
            [
                Point::new(cx - 4, cy - 2),
                Point::new(cx + 4, cy - 2),
                Point::new(cx, cy + 2),
            ]
        } else {
            [
                Point::new(cx - 4, cy + 2),
                Point::new(cx + 4, cy + 2),
                Point::new(cx, cy - 2),
            ]
        };
        c.fill_polygon(&pts, Color::GRAY_TEXT);
    }
    /// A click on cell (`col`, `row`): `OnLinkClick` for a link column.
    pub(super) fn cell_clicked(&mut self, app: &mut App, col: usize, row: usize) {
        if self.column_style(col) == ColumnStyle::Link && row >= self.fixed_rows {
            let mut a = GridCellArgs { col, row };
            crate::fire!(self.on_link_click, app, self, &mut a);
        }
    }
}
