//! `UniformGrid` (feature `uniform-grid`; WPF's `UniformGrid`): a panel
//! that places its children in equal cells, row by row.
//!
//! `Columns` and `Rows` fix the grid (0: chosen from the number of
//! visible children, as WPF does: a square-ish grid when both are 0).
//! `FirstColumn` leaves cells empty at the start of the first row.  A
//! child's `BorderSpacing` is its margin inside its cell.

use crate::app::App;
use crate::component::{ClassRegistry, Component, ComponentId};
use crate::controls::{Control, Dirty, PaintInfo};
use crate::extctrls::Panel;
use crate::graphics::Canvas;
use crate::types::*;

/// `UniformGrid`.
#[derive(Debug)]
pub struct UniformGrid {
    pub(crate) panel: Panel,
    rows: i32,
    columns: i32,
    first_column: i32,
}

impl Default for UniformGrid {
    fn default() -> Self {
        let mut panel = Panel::default();
        panel.ctl.set_size(185, 105);
        UniformGrid {
            panel,
            rows: 0,
            columns: 0,
            first_column: 0,
        }
    }
}

impl UniformGrid {
    /// `Rows`: the number of rows (0: as many as the children need).
    pub fn rows(&self) -> i32 {
        self.rows
    }
    pub fn set_rows(&mut self, v: i32) {
        self.rows = v.max(0);
        self.panel.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// `Columns`: the number of columns (0: chosen from the children).
    pub fn columns(&self) -> i32 {
        self.columns
    }
    pub fn set_columns(&mut self, v: i32) {
        self.columns = v.max(0);
        self.panel.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// `FirstColumn`: empty cells before the first child (first row only).
    pub fn first_column(&self) -> i32 {
        self.first_column
    }
    pub fn set_first_column(&mut self, v: i32) {
        self.first_column = v.max(0);
        self.panel.ctl.mark_dirty(Dirty::LAYOUT | Dirty::PAINT);
    }
    /// The columns and rows used for `n` children.
    pub fn grid_size(&self, n: usize) -> (usize, usize) {
        let n = n.max(1);
        let first = if self.columns > 0 {
            (self.first_column as usize).min(self.columns as usize - 1)
        } else {
            0
        };
        let total = n + first;
        let (cols, rows) = match (self.columns.max(0) as usize, self.rows.max(0) as usize) {
            (0, 0) => {
                let c = (total as f64).sqrt().ceil() as usize;
                (c, total.div_ceil(c))
            }
            (0, r) => (total.div_ceil(r), r),
            (c, 0) => (c, total.div_ceil(c)),
            (c, r) => (c, r),
        };
        (cols.max(1), rows.max(1))
    }
}

/// The bounds of `n` children in a `cols` x `rows` grid filling `client`,
/// starting at cell `first`; `margins` are each child's (inset amounts).
fn uniform_cells(
    client: Rect,
    cols: usize,
    rows: usize,
    first: usize,
    margins: &[Rect],
) -> Vec<Rect> {
    let (w, h) = (client.width().max(0), client.height().max(0));
    let edge = |i: usize, count: usize, len: i32| (len as i64 * i as i64 / count as i64) as i32;
    margins
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let k = i + first;
            let (c, r) = (k % cols, k / cols);
            if r >= rows {
                // More children than cells: hidden in an empty rectangle.
                return Rect::bounds(client.left, client.top, 0, 0);
            }
            let (x0, x1) = (
                client.left + edge(c, cols, w),
                client.left + edge(c + 1, cols, w),
            );
            let (y0, y1) = (
                client.top + edge(r, rows, h),
                client.top + edge(r + 1, rows, h),
            );
            Rect::new(
                x0 + m.left,
                y0 + m.top,
                (x1 - m.right).max(x0 + m.left),
                (y1 - m.bottom).max(y0 + m.top),
            )
        })
        .collect()
}

crate::impl_component!(UniformGrid, class = "UniformGrid", control = panel.ctl);

impl Component for UniformGrid {}

impl Control for UniformGrid {
    fn layout_children(
        &self,
        client: Rect,
        children: &[(ComponentId, Size, Rect)],
    ) -> Option<Vec<Rect>> {
        let (cols, rows) = self.grid_size(children.len());
        let first = if self.columns > 0 {
            (self.first_column as usize).min(cols - 1)
        } else {
            0
        };
        let margins: Vec<Rect> = children.iter().map(|(_, _, m)| *m).collect();
        Some(uniform_cells(
            client.inflate(-self.panel.border_width, -self.panel.border_width),
            cols,
            rows,
            first,
            &margins,
        ))
    }
    fn paint_with_app(&self, app: &App, c: &mut dyn Canvas, info: &PaintInfo) {
        self.panel.paint_with_app(app, c, info);
    }
    fn client_insets(&self) -> Rect {
        self.panel.client_insets()
    }
}

crate::published! {
    impl UniformGrid {
        @base panel;
        Rows: Int { get(s) s.rows; set(s, v) s.set_rows(v); }
        Columns: Int { get(s) s.columns; set(s, v) s.set_columns(v); }
        FirstColumn: Int { get(s) s.first_column; set(s, v) s.set_first_column(v); }
    }
}

pub(crate) fn register_classes(classes: &mut ClassRegistry) {
    classes.register::<UniformGrid>();
}
