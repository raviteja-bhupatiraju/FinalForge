//! The small windows of the explorer's tools: a read-only table of rows (search results, object
//! lists, statistics) and a text view, both modal.

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::grids::{GridOption, StringGrid};
use ccl::types::*;

use crate::designer::ide::features::dbdesigner::ui::{self, Col};

/// A read-only grid in `parent` with `columns` and `rows`, the first row being the titles.
pub fn fill_grid(
    app: &mut App,
    f: ComponentId,
    parent: ComponentId,
    columns: &[(&'static str, i32)],
    rows: &[Vec<String>],
) -> ComponentId {
    let cols: Vec<Col> = columns.iter().map(|(t, w)| Col::text(t, *w)).collect();
    let g = ui::grid(app, f, parent, &cols);
    if let Some(gr) = app.get_mut::<StringGrid>(g) {
        let mut o = gr.options();
        o.exclude(GridOption::Editing);
        o.include(GridOption::RowSelect);
        gr.set_options(o);
        gr.set_row_count(rows.len() + 1);
        gr.set_fixed_rows(1);
        for (r, row) in rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate().take(columns.len()) {
                gr.set_cell(c, r + 1, v.clone());
            }
        }
    }
    g
}

/// The row (0-based) selected in grid `g`, if any.
pub fn selected_row(app: &App, g: ComponentId, rows: usize) -> Option<usize> {
    let r = app.get::<StringGrid>(g).map(|g| g.row())?;
    (r >= 1 && r <= rows).then_some(r - 1)
}

/// Shows `rows` in a dialog with `columns`.  With `pick` it has an Open button and returns the
/// row chosen; without, only Close.
pub fn table_dialog(
    app: &mut App,
    title: &str,
    hint: &str,
    columns: &[(&'static str, i32)],
    rows: &[Vec<String>],
    pick: Option<&str>,
) -> Option<usize> {
    let w = columns.iter().map(|c| c.1).sum::<i32>() + 60;
    let f = ui::form(app, title, w.clamp(480, 1100), 460);
    let top = ui::panel(app, f, f, Align::Top, 26);
    ui::label(app, f, top, hint, 10, 5, 900);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    match pick {
        Some(open) => ui::dialog_buttons(
            app,
            f,
            bar,
            &[
                (open, ModalResult::Ok, 110),
                ("Close", ModalResult::Cancel, 90),
            ],
        ),
        None => ui::dialog_buttons(app, f, bar, &[("Close", ModalResult::Cancel, 90)]),
    };
    let g = fill_grid(app, f, f, columns, rows);
    let chosen = if app.show_modal(f) == ModalResult::Ok && pick.is_some() {
        selected_row(app, g, rows.len())
    } else {
        None
    };
    app.destroy(f);
    chosen
}

/// Shows `text` (monospace) in a dialog.
pub fn text_dialog(app: &mut App, title: &str, hint: &str, text: &str) {
    let f = ui::form(app, title, 760, 520);
    let top = ui::panel(app, f, f, Align::Top, 26);
    ui::label(app, f, top, hint, 10, 5, 700);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    ui::dialog_buttons(app, f, bar, &[("Close", ModalResult::Cancel, 90)]);
    ui::memo(app, f, f, Align::Client, text);
    app.show_modal(f);
    app.destroy(f);
}
