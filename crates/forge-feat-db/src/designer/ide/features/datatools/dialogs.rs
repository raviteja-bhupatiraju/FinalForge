//! Small dialogs of the data viewer: a value looked at (and changed), a row as a list, the
//! columns that are shown, a text found in the grid.

use std::cell::RefCell;
use std::rc::Rc;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::stdctrls::Memo;
use ccl::types::*;

use crate::dbdata::util;
use crate::designer::ide::features::dbdesigner::ui::{self, Col};
use crate::sqlrun::result::ResultSet;

/// A value in a window of its own: JSON and XML can be made readable, hex and text converted,
/// a UUID made.  `editable`: the text it holds when the user chose OK.
pub fn value_dialog(app: &mut App, title: &str, text: &str, editable: bool) -> Option<String> {
    let f = ui::form(app, title, 680, 480);
    let bar = ui::panel(app, f, f, Align::Bottom, 80);
    let memo = ui::memo(app, f, f, Align::Client, text);
    if let Some(m) = app.get_mut::<Memo>(memo) {
        m.set_read_only(!editable);
    }
    let tools: &[(&str, &str, &str, &str)] = &[
        (
            "&Format JSON",
            "braces",
            "format-json",
            "pretty-print the JSON",
        ),
        (
            "&Compact JSON",
            "minimize-2",
            "compact-json",
            "make the JSON one line",
        ),
        (
            "Format &XML",
            "code-xml",
            "format-xml",
            "pretty-print the XML",
        ),
        (
            "&Hex to text",
            "binary",
            "hex-to-text",
            "convert hex digits to text",
        ),
        (
            "&Text to hex",
            "hash",
            "text-to-hex",
            "convert the text to hex digits",
        ),
    ];
    let ibar = {
        use crate::designer::ide::iconbar::{self, SEP, tool};
        let mut items: Vec<iconbar::Item> = tools
            .iter()
            .map(|(cap, icon, name, tip)| tool(name, *icon, *cap, "", *tip))
            .collect();
        items.push(SEP);
        items.push(tool(
            "uuid",
            "dices",
            "New UUID",
            "",
            "replace the text with a new random UUID",
        ));
        iconbar::icon_bar(app, f, bar, "ValueDlg", items)
    };
    ibar.place(app, Rect::bounds(4, 4, ibar.width, 30));
    let ids: Vec<ComponentId> = tools.iter().filter_map(|t| ibar.button(app, t.2)).collect();
    let uuid = ibar.button(app, "uuid").unwrap();
    let status = ui::label(app, f, bar, "", 8, 36, 640);
    let buttons: Vec<(&str, ModalResult, i32)> = if editable {
        vec![
            ("OK", ModalResult::Ok, 80),
            ("Cancel", ModalResult::Cancel, 80),
        ]
    } else {
        vec![
            ("&Copy", ModalResult::None, 80),
            ("Close", ModalResult::Cancel, 80),
        ]
    };
    let dlg = ui::dialog_buttons(app, f, bar, &buttons);
    for (id, (cap, ..)) in ids.iter().copied().zip(tools.iter()) {
        let (memo, status, cap) = (memo, status, *cap);
        ui::on_click(app, id, move |app| {
            let current = app
                .get::<Memo>(memo)
                .map(|m| m.text().to_string())
                .unwrap_or_default();
            let r = match cap {
                "&Format JSON" => util::format_json(&current),
                "&Compact JSON" => util::compact_json(&current),
                "Format &XML" => util::format_xml(&current),
                "&Hex to text" => util::hex_to_text(&current),
                _ => Ok(util::text_to_hex(&current)),
            };
            let (text, note) = match r {
                Ok(t) => (Some(t), String::new()),
                Err(e) => (None, e),
            };
            if let Some(t) = text
                && let Some(m) = app.get_mut::<Memo>(memo)
            {
                // A read-only memo still shows the converted text.
                let ro = m.read_only();
                m.set_read_only(false);
                m.set_text(&t);
                m.set_read_only(ro);
            }
            if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(status) {
                l.set_caption(note);
            }
        });
    }
    ui::on_click(app, uuid, move |app| {
        if let Some(m) = app.get_mut::<Memo>(memo) {
            let ro = m.read_only();
            m.set_read_only(false);
            m.set_text(&util::uuid_v4());
            m.set_read_only(ro);
        }
    });
    if !editable {
        let body = text.to_string();
        ui::on_click(app, dlg[0], move |app| app.set_clipboard_text(&body));
    }
    app.sync();
    let r = app.show_modal(f);
    let out = (editable && r == ModalResult::Ok).then(|| {
        app.get::<Memo>(memo)
            .map(|m| m.text().to_string())
            .unwrap_or_default()
    });
    app.destroy(f);
    out
}

/// One row as `column: value`.
pub fn record_dialog(app: &mut App, title: &str, rs: &ResultSet, row: usize) {
    let f = ui::form(app, title, 560, 520);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    ui::dialog_buttons(app, f, bar, &[("Close", ModalResult::Cancel, 80)]);
    let g = ui::grid(
        app,
        f,
        f,
        &[
            Col::text("Column", 180),
            Col {
                title: "Value",
                width: 340,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
        ],
    );
    if let (Some(grid), Some(values)) = (app.get_mut::<ccl::grids::StringGrid>(g), rs.rows.get(row))
    {
        grid.set_row_count(rs.columns.len() + 1);
        grid.set_fixed_rows(1);
        for (i, c) in rs.columns.iter().enumerate() {
            grid.set_cell(0, i + 1, c.name.clone());
            grid.set_cell(
                1,
                i + 1,
                values
                    .get(i)
                    .map_or(String::new(), |v| v.shown().replace(['\r', '\n'], " ")),
            );
        }
    }
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}

/// The columns to show: `all`, with the `hidden` ones unticked; the key columns cannot be hidden
/// (editing needs them).  The new list of hidden columns.
pub fn columns_dialog(
    app: &mut App,
    all: &[String],
    hidden: &[String],
    key: &[String],
) -> Option<Vec<String>> {
    let f = ui::form(app, "Columns", 420, 520);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    let top = ui::panel(app, f, f, Align::Top, 30);
    ui::label(
        app,
        f,
        top,
        "Tick the columns that are fetched and shown.",
        8,
        6,
        380,
    );
    let ids = ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("Show &all", ModalResult::None, 90),
            ("OK", ModalResult::Ok, 80),
            ("Cancel", ModalResult::Cancel, 80),
        ],
    );
    let g = ui::grid(
        app,
        f,
        f,
        &[
            Col::check("Shown", 60),
            Col {
                title: "Column",
                width: 300,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
        ],
    );
    if let Some(grid) = app.get_mut::<ccl::grids::StringGrid>(g) {
        grid.set_row_count(all.len() + 1);
        grid.set_fixed_rows(1);
        for (i, c) in all.iter().enumerate() {
            let is_key = key.iter().any(|k| k.eq_ignore_ascii_case(c));
            let shown = is_key || !hidden.iter().any(|h| h.eq_ignore_ascii_case(c));
            grid.set_cell(0, i + 1, if shown { "1" } else { "0" });
            grid.set_cell(
                1,
                i + 1,
                if is_key {
                    format!("{c}  (key)")
                } else {
                    c.clone()
                },
            );
        }
    }
    ui::on_click(app, ids[0], move |app| {
        if let Some(grid) = app.get_mut::<ccl::grids::StringGrid>(g) {
            for r in 1..grid.row_count() {
                grid.set_cell(0, r, "1");
            }
        }
    });
    app.sync();
    let r = app.show_modal(f);
    let result = (r == ModalResult::Ok).then(|| {
        let grid = app.get::<ccl::grids::StringGrid>(g);
        all.iter()
            .enumerate()
            .filter(|(i, c)| {
                !key.iter().any(|k| k.eq_ignore_ascii_case(c))
                    && grid.is_some_and(|g| g.cell(0, i + 1) != "1")
            })
            .map(|(_, c)| c.clone())
            .collect()
    });
    app.destroy(f);
    result
}

/// Where `needle` is next in the grid after `(col, row)`, left to right and down, wrapping:
/// `(col, row)` of a data cell (1-based), searching the rows of `rs`.
pub fn find_next(rs: &ResultSet, needle: &str, from: (usize, usize)) -> Option<(usize, usize)> {
    let needle = needle.to_lowercase();
    if needle.is_empty() || rs.rows.is_empty() {
        return None;
    }
    let cols = rs.columns.len();
    let total = cols * rs.rows.len();
    let start = (from.1.saturating_sub(1)) * cols + from.0.saturating_sub(1) + 1;
    (0..total)
        .map(|k| (start + k) % total)
        .find(|&i| {
            rs.rows[i / cols][i % cols]
                .shown()
                .to_lowercase()
                .contains(&needle)
        })
        .map(|i| (i % cols + 1, i / cols + 1))
}

/// Remembers a value between dialog runs (the last find).
pub fn shared<T: Default>() -> Rc<RefCell<T>> {
    Rc::new(RefCell::new(T::default()))
}

#[allow(dead_code)]
fn _unused(_: ComponentId) {}
