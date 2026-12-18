//! The wizards of the data tools: export, import, transfer between databases, data compare,
//! mock data and column statistics.  Each is a dialog that gathers the options and then runs
//! the operation of `crate::dbdata` on databases of its own, with a progress window that keeps
//! the program alive and can cancel.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::db::schema::{Schema, TableInfo, TableKind};
use ccl::grids::StringGrid;
use ccl::stdctrls::{ComboBox, Memo};
use ccl::types::*;

use super::common::{
    ProgressWindow, checked, file_name, grouped, runner_for, set_checked, show_text, spec_of,
    text_of,
};
use crate::dbdata::compare::{
    CompareSpec, DataDiff, Direction, SyncOptions, compare_queries, sync_script,
};
use crate::dbdata::formats::{Enc, ExportOptions, Fmt, LineEnd, export_file, export_query};
use crate::dbdata::import::{self, ImportPlan, Mode, OnError, Table};
use crate::dbdata::mock::{self, ColumnPlan, Gen};
use crate::dbdata::profile;
use crate::dbdata::transfer::{self, TableMapping, TransferPlan};
use crate::dbdata::viewer::{TableView, apply_changes};
use crate::dbdata::{CANCELLED, Db, RunnerDb, kind_of_decl, no_report, quote_name};
use crate::designer::conndefs::ConnectionDef;
use crate::designer::dbmodule::ConnectionSpec;
use crate::designer::ide::features::dbdesigner::ui::{self, Col};
use crate::designer::ide::features::dbexplorer::{DbExplorerFeature, guard};
use crate::designer::ide::features::with_feature;
use crate::sqlrun::result::ColKind;
use crate::sqltools::ddl::{self, ColumnDef, TableDef};
use crate::sqltools::dialect::Dialect;

/// A connection of the Database Explorer, as the wizards use it.
#[derive(Clone)]
pub struct Conn {
    pub name: String,
    pub def: ConnectionDef,
    pub spec: ConnectionSpec,
    pub dialect: Dialect,
}

impl Conn {
    pub fn of(def: ConnectionDef) -> Result<Conn, String> {
        let spec = spec_of(&def)?;
        let dialect = Dialect::from_engine(&def.engine);
        Ok(Conn {
            name: def.name.clone(),
            def,
            spec,
            dialect,
        })
    }
}

/// Every connection of the explorer.
pub fn all_connections(app: &mut App, me: ComponentId) -> Vec<Conn> {
    with_feature::<DbExplorerFeature, _>(app, me, |f, _, _| {
        f.definitions()
            .into_iter()
            .filter_map(|(d, _)| Conn::of(d).ok())
            .collect()
    })
    .unwrap_or_default()
}

fn reload_explorer(app: &mut App, me: ComponentId, name: &str) {
    let name = name.to_string();
    with_feature::<DbExplorerFeature, _>(app, me, move |f, ide, app| f.reload(ide, app, &name));
}

fn tables_of(schema: &Schema) -> Vec<&TableInfo> {
    schema
        .tables
        .iter()
        .filter(|t| t.kind == TableKind::Table)
        .collect()
}

fn csv_list(s: &str) -> Vec<String> {
    s.split(',')
        .map(|x| x.trim().to_string())
        .filter(|x| !x.is_empty())
        .collect()
}

fn ext_for(path: &str, fmt: Fmt) -> String {
    let p = Path::new(path);
    if p.extension()
        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(fmt.extension()))
    {
        path.to_string()
    } else {
        p.with_extension(fmt.extension()).display().to_string()
    }
}

fn filter_for_formats() -> String {
    Fmt::ALL
        .iter()
        .map(|f| format!("{} (*.{})|*.{}", f.caption(), f.extension(), f.extension()))
        .collect::<Vec<_>>()
        .join("|")
        + "|All files (*.*)|*.*"
}

// ---- export -----------------------------------------------------------------------------------

/// What to export.
#[derive(Clone)]
pub struct ExportReq {
    pub conn: Conn,
    /// The statement whose rows are written.
    pub sql: String,
    /// The table the rows come from (for `INSERT`s, the XML root and the file's name).
    pub table: String,
    pub def: Option<TableDef>,
    pub title: String,
    /// Binary columns the statement reads as hex digits (`TableView::export_hex_columns`).
    pub hex_columns: Vec<String>,
    /// SQL-10: see `ExportOptions::keyset`.
    pub keyset: Option<(String, Vec<String>)>,
}

/// What the export wants the user to know, after its message (SQL-01, SQL-16, SQL-28).
fn with_notes(msg: String, x: &crate::dbdata::formats::Exported) -> String {
    let mut m = msg;
    if x.guarded_cells > 0 {
        m.push_str(&format!(
            "\n{} cells starting with = + - @ were prefixed with ' (spreadsheet protection).",
            grouped(x.guarded_cells)
        ));
    }
    for w in &x.warnings {
        m.push('\n');
        m.push_str(w);
        m.push('.');
    }
    m
}

/// SQL-16: where the "Protect spreadsheet formulas" choice is remembered (a line in a small file
/// next to the settings file).
fn export_options_file() -> Option<PathBuf> {
    crate::designer::ide::settings::default_settings_file()
        .map(|f| f.with_file_name("export-options.txt"))
}

/// The remembered "Protect spreadsheet formulas" choice (on when nothing was saved).
fn remembered_guard() -> bool {
    export_options_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| !t.lines().any(|l| l.trim() == "guard_formulas=0"))
        .unwrap_or(true)
}

fn remember_guard(on: bool) {
    if let Some(f) = export_options_file() {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = ccl::fsutil::write_atomic(&f, format!("guard_formulas={}\n", u8::from(on)));
    }
}

/// The export dialog: format, options, destination (a file or the clipboard).
pub fn export_dialog(app: &mut App, req: ExportReq) {
    let f = ui::form(app, &req.title, 640, 470);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    let ids = ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("&Export", ModalResult::None, 90),
            ("Close", ModalResult::Cancel, 80),
        ],
    );
    let formats: Vec<&str> = Fmt::ALL.iter().map(|f| f.caption()).collect();
    ui::label(app, f, f, "Rows of:", 14, 14, 70);
    ui::label(
        app,
        f,
        f,
        &format!(
            "{}  on {}",
            if req.table.is_empty() {
                "a query"
            } else {
                &req.table
            },
            req.conn.name
        ),
        90,
        12,
        520,
    );
    let one_line: String = req.sql.split_whitespace().collect::<Vec<_>>().join(" ");
    let one_line = if one_line.chars().count() > 96 {
        format!("{}\u{2026}", one_line.chars().take(95).collect::<String>())
    } else {
        one_line
    };
    ui::label(app, f, f, &one_line, 90, 27, 530);
    ui::label(app, f, f, "Format:", 14, 46, 70);
    let fmt = ui::combo(app, f, f, &formats, formats[0], 90, 42, 300, true);
    ui::label(app, f, f, "Delimiter:", 14, 82, 70);
    let delim = ui::edit(app, f, f, ",", 90, 78, 40);
    ui::label(app, f, f, "Quote:", 150, 82, 50);
    let quote = ui::edit(app, f, f, "\"", 204, 78, 40);
    let header = ui::check(app, f, f, "Header line / column names", 270, 80, 220);
    set_checked(app, header, true);
    ui::label(app, f, f, "NULL as:", 14, 116, 70);
    let null_text = ui::edit(app, f, f, "", 90, 112, 120);
    ui::label(app, f, f, "Line ends:", 230, 116, 70);
    let eol = ui::combo(app, f, f, &["LF", "CRLF"], "LF", 304, 112, 80, true);
    ui::label(app, f, f, "Encoding:", 404, 116, 70);
    let enc_names: Vec<&str> = Enc::ALL.iter().map(|e| e.caption()).collect();
    let enc = ui::combo(app, f, f, &enc_names, enc_names[0], 476, 112, 140, true);
    ui::label(app, f, f, "Rows per INSERT:", 14, 150, 110);
    let batch = ui::edit(app, f, f, "100", 130, 146, 60);
    let ddl_box = ui::check(
        app,
        f,
        f,
        "Put the table's CREATE in front of the INSERTs (SQL format)",
        210,
        148,
        400,
    );
    ui::label(app, f, f, "Rows a page:", 14, 184, 90);
    let page = ui::edit(app, f, f, "2000", 130, 180, 60);
    let clip = ui::check(
        app,
        f,
        f,
        "To the clipboard instead of a file (text formats)",
        210,
        182,
        400,
    );
    ui::label(app, f, f, "File:", 14, 222, 70);
    let default_name = if req.table.is_empty() {
        "export".to_string()
    } else {
        req.table.replace(['.', '/', '\\'], "_")
    };
    let folder = crate::lang::home_dir()
        .map(|h| {
            if h.join("Documents").is_dir() {
                h.join("Documents")
            } else {
                h
            }
        })
        .map(|p| p.join(format!("{default_name}.csv")).display().to_string())
        .unwrap_or_else(|| format!("{default_name}.csv"));
    let dest = ui::edit(app, f, f, &folder, 90, 218, 440);
    let browse = ui::button(app, f, f, "&Browse...", 540, 216, 80);
    let guard_box = ui::check(
        app,
        f,
        f,
        "Protect spreadsheet formulas (prefix ' to cells starting with = + - @)",
        14,
        242,
        600,
    );
    set_checked(app, guard_box, remembered_guard());
    let note = ui::label(app, f, f, "Excel holds 1,048,575 rows.", 14, 270, 600);
    let _ = note;
    let result = ui::label(app, f, f, "", 14, 300, 600);
    {
        let (dest, fmt) = (dest, fmt);
        ui::on_click(app, browse, move |app| {
            let cur = text_of(app, fmt);
            let chosen = Fmt::ALL
                .iter()
                .find(|f| f.caption() == cur)
                .copied()
                .unwrap_or(Fmt::Csv);
            let start = ext_for(&text_of(app, dest), chosen);
            if let Some(n) = file_name(
                app,
                &start,
                &filter_for_formats(),
                chosen.extension(),
                "Export to",
                true,
            ) && let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(dest)
            {
                e.set_text(n);
            }
        });
    }
    let req2 = req.clone();
    let result_label = result;
    ui::on_click(app, ids[0], move |app| {
        let cur = text_of(app, fmt);
        let chosen = Fmt::ALL
            .iter()
            .find(|f| f.caption() == cur)
            .copied()
            .unwrap_or(Fmt::Csv);
        let mut o = ExportOptions::new(chosen, req2.conn.dialect);
        o.delimiter = text_of(app, delim)
            .chars()
            .next()
            .unwrap_or(if chosen == Fmt::Tsv { '\t' } else { ',' });
        if chosen == Fmt::Tsv {
            o.delimiter = '\t';
        }
        o.quote = text_of(app, quote).chars().next().unwrap_or('"');
        o.header = checked(app, header);
        o.null_text = text_of(app, null_text);
        o.line_end = if text_of(app, eol) == "CRLF" {
            LineEnd::CrLf
        } else {
            LineEnd::Lf
        };
        o.encoding = Enc::ALL
            .iter()
            .find(|e| e.caption() == text_of(app, enc))
            .copied()
            .unwrap_or(Enc::Utf8);
        o.batch = text_of(app, batch).trim().parse().unwrap_or(100);
        o.page = text_of(app, page).trim().parse().unwrap_or(2000);
        o.include_ddl = checked(app, ddl_box);
        let to_clip_now = checked(app, clip) && chosen.is_text();
        // SQL-16: text pasted into another program is not an opened spreadsheet file.
        o.guard_formulas = !to_clip_now && checked(app, guard_box);
        remember_guard(checked(app, guard_box));
        o.table = req2.table.clone();
        o.def = req2.def.clone();
        o.hex_columns = req2.hex_columns.clone();
        o.keyset = req2.keyset.clone();
        let to_clip = checked(app, clip) && chosen.is_text();
        let path = text_of(app, dest);
        let say = |app: &mut App, s: String| {
            if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(result_label) {
                l.set_caption(s);
            }
        };
        let mut db = match runner_for(app, &req2.conn.spec) {
            Ok(d) => d,
            Err(e) => return say(app, format!("Could not connect: {e}")),
        };
        let mut pw = ProgressWindow::open(app, "Exporting");
        let r = if to_clip {
            let mut out = Vec::new();
            let r = export_query(&mut db, &req2.sql, &o, &mut out, &mut |p| pw.update(app, p));
            r.map(|x| {
                let text = String::from_utf8_lossy(&out).into_owned();
                app.set_clipboard_text(&text);
                (
                    x.rows,
                    with_notes(
                        format!(
                            "{} row{} copied to the clipboard.",
                            grouped(x.rows),
                            if x.rows == 1 { "" } else { "s" }
                        ),
                        &x,
                    ),
                )
            })
        } else {
            let target = ext_for(&path, chosen);
            let r = export_file(&mut db, &req2.sql, &o, Path::new(&target), &mut |p| {
                pw.update(app, p)
            });
            r.map(|x| {
                (
                    x.rows,
                    with_notes(
                        format!(
                            "{} row{} ({} KB) written to {target}.",
                            grouped(x.rows),
                            if x.rows == 1 { "" } else { "s" },
                            x.bytes.div_ceil(1024)
                        ),
                        &x,
                    ),
                )
            })
        };
        pw.close(app);
        match r {
            Ok((_, msg)) => say(app, msg),
            Err(e) if e == CANCELLED => say(app, "Canceled.".into()),
            Err(e) => say(app, format!("Not exported: {e}")),
        }
    });
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}

// ---- import -----------------------------------------------------------------------------------

/// The state of the import dialog: the file as read.
#[derive(Default)]
struct ImportState {
    path: Option<PathBuf>,
    table: Table,
    kind: Option<import::Source>,
    text: String,
}

/// The import dialog for connection `conn`, whose tables are `tables` (`into`: the one to start with).
pub fn import_dialog(
    app: &mut App,
    me: ComponentId,
    conn: Conn,
    schema: Schema,
    into: Option<String>,
) {
    let f = ui::form(app, &format!("Import Data into {}", conn.name), 860, 700);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    let ids = ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("&Import", ModalResult::None, 90),
            ("Close", ModalResult::Cancel, 80),
        ],
    );
    let top = ui::panel(app, f, f, Align::Top, 214);
    ui::label(app, f, top, "File:", 12, 14, 40);
    let file = ui::edit(app, f, top, "", 56, 10, 560);
    let browse = ui::button(app, f, top, "&Browse...", 624, 8, 80);
    let reread = ui::button(app, f, top, "&Read again", 710, 8, 90);
    let header = ui::check(app, f, top, "First line names the columns", 56, 40, 230);
    set_checked(app, header, true);
    ui::label(app, f, top, "Delimiter:", 300, 44, 70);
    let delim = ui::edit(app, f, top, "", 374, 40, 40);
    ui::label(app, f, top, "(blank: found out)", 420, 44, 130);
    ui::label(app, f, top, "Into:", 12, 78, 40);
    let mut names: Vec<String> = vec!["(a new table)".to_string()];
    names.extend(tables_of(&schema).iter().map(|t| t.qualified_name()));
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let start = into
        .as_deref()
        .and_then(|t| names.iter().find(|n| n.eq_ignore_ascii_case(t)).cloned())
        .unwrap_or_else(|| names[0].clone());
    let target = ui::combo(app, f, top, &name_refs, &start, 56, 74, 300, true);
    ui::label(app, f, top, "New table:", 372, 78, 70);
    let new_name = ui::edit(app, f, top, "imported", 446, 74, 160);
    let load_map = ui::button(app, f, top, "&Map the columns", 620, 72, 130);
    ui::label(app, f, top, "Mode:", 12, 112, 40);
    let mode_names: Vec<&str> = Mode::ALL.iter().map(|m| m.caption()).collect();
    let mode = ui::combo(app, f, top, &mode_names, mode_names[0], 56, 108, 300, true);
    ui::label(app, f, top, "Key columns:", 372, 112, 80);
    let key = ui::edit(app, f, top, "", 456, 108, 150);
    ui::label(app, f, top, "Rows per batch:", 620, 112, 100);
    let batch = ui::edit(app, f, top, "200", 724, 108, 60);
    ui::label(app, f, top, "On an error:", 12, 146, 70);
    let on_error = ui::combo(
        app,
        f,
        top,
        &["Stop and undo everything", "Skip the row and go on"],
        "Stop and undo everything",
        86,
        142,
        200,
        true,
    );
    ui::label(app, f, top, "NULL when:", 302, 146, 70);
    let nulls = ui::edit(app, f, top, "NULL,\\N", 376, 142, 110);
    ui::label(app, f, top, "Dates are:", 500, 146, 70);
    let dates = ui::edit(app, f, top, "", 574, 142, 110);
    ui::label(app, f, top, "(e.g. %d/%m/%Y)", 690, 146, 130);
    let atomic = ui::check(app, f, top, "All in one transaction", 12, 176, 220);
    set_checked(app, atomic, true);
    let info = ui::label(
        app,
        f,
        top,
        "Choose a file: CSV, TSV, JSON, JSON lines, Excel, or SQL script.",
        250,
        178,
        590,
    );
    let preview_panel = ui::panel(app, f, f, Align::Bottom, 170);
    let preview = ui::grid(app, f, preview_panel, &[Col::text("(preview)", 200)]);
    if let Some(g) = app.get_mut::<StringGrid>(preview) {
        let o = g.options().without(ccl::grids::GridOption::Editing);
        g.set_options(o);
    }
    let map = ui::grid(
        app,
        f,
        f,
        &[
            Col::text("File column", 220),
            Col::pick("Table column", 240, &[]),
            Col::text("Type (new table)", 200),
        ],
    );
    let state = Rc::new(RefCell::new(ImportState::default()));
    let existing: Rc<Vec<(String, TableInfo)>> = Rc::new(
        tables_of(&schema)
            .into_iter()
            .map(|t| (t.qualified_name(), t.clone()))
            .collect(),
    );

    // Reads the file and shows it.
    let read = {
        let (state, file, header, delim, info, preview, map, target, new_name, key) = (
            state.clone(),
            file,
            header,
            delim,
            info,
            preview,
            map,
            target,
            new_name,
            key,
        );
        let dialect = conn.dialect;
        let nulls_id = nulls;
        let existing = existing.clone();
        Rc::new(move |app: &mut App| {
            let path = PathBuf::from(text_of(app, file));
            let say = |app: &mut App, s: String| {
                if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(info) {
                    l.set_caption(s);
                }
            };
            let Some(kind) = import::Source::of_path(&path) else {
                return say(app, "This file type is not known: use .csv, .tsv, .json, .jsonl, .xlsx, .sql or .parquet.".into());
            };
            let with_header = checked(app, header);
            let mut st = state.borrow_mut();
            st.path = Some(path.clone());
            st.kind = Some(kind);
            st.text.clear();
            match kind {
                import::Source::SqlScript => match std::fs::read(&path) {
                    Ok(b) => {
                        st.text = import::decode(&b);
                        st.table = Table::default();
                        say(
                            app,
                            format!(
                                "A SQL script of {} statements: Import runs it on {}.",
                                crate::sqlrun::split::split_for(&st.text, dialect).len(),
                                "the connection"
                            ),
                        );
                    }
                    Err(e) => say(app, format!("{}: {e}", path.display())),
                },
                import::Source::Parquet => {
                    st.table = Table::default();
                    say(
                        app,
                        "Parquet files can no longer be read here (the DuckDB engine was removed)."
                            .into(),
                    );
                }
                _ => {
                    let r = match kind {
                        import::Source::Delimited => {
                            std::fs::read(&path).map_err(|e| e.to_string()).map(|b| {
                                let text = import::decode(&b);
                                let d = text_of(app, delim).chars().next().unwrap_or_else(|| {
                                    if path
                                        .extension()
                                        .is_some_and(|e| e.eq_ignore_ascii_case("tsv"))
                                    {
                                        '\t'
                                    } else {
                                        import::detect_delimiter(&text)
                                    }
                                });
                                import::read_delimited(&text, d, '"', with_header)
                            })
                        }
                        import::Source::Json => std::fs::read(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|b| import::read_json(&import::decode(&b))),
                        _ => std::fs::read(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|b| import::read_xlsx(&b, 0, with_header)),
                    };
                    match r {
                        Ok(t) => {
                            say(
                                app,
                                format!(
                                    "{} columns, {} rows.",
                                    t.columns.len(),
                                    grouped(t.rows.len() as u64)
                                ),
                            );
                            st.table = t;
                        }
                        Err(e) => {
                            st.table = Table::default();
                            say(app, format!("Could not read the file: {e}"));
                        }
                    }
                }
            }
            // Preview: the first rows.
            let t = st.table.clone();
            drop(st);
            if let Some(g) = app.get_mut::<StringGrid>(preview) {
                let n = t.columns.len().max(1);
                while g.columns().len() < n {
                    g.add_column("", 120);
                }
                g.set_col_count(n);
                g.set_row_count(t.rows.len().min(8) + 1);
                g.set_fixed_rows(1);
                for (c, name) in t.columns.iter().enumerate() {
                    g.set_cell(c, 0, name.clone());
                    if let Some(col) = g.columns_mut().get_mut(c) {
                        col.title = name.clone();
                    }
                }
                for (r, row) in t.rows.iter().take(8).enumerate() {
                    for (c, v) in row.iter().enumerate() {
                        g.set_cell(c, r + 1, v.clone().unwrap_or_else(|| "[NULL]".into()));
                    }
                }
            }
            // The mapping.
            let chosen = text_of(app, target);
            let into_existing = existing
                .iter()
                .find(|(n, _)| *n == chosen)
                .map(|(_, t)| t.clone());
            let null_tokens = csv_list(&text_of(app, nulls_id));
            let inferred = import::infer_columns(&t, dialect, &null_tokens);
            if let Some(g) = app.get_mut::<StringGrid>(map) {
                g.set_row_count(t.columns.len() + 1);
                g.set_fixed_rows(1);
                let mut pick: Vec<String> = vec!["(skip)".into()];
                if let Some(ti) = &into_existing {
                    pick.extend(ti.columns.iter().map(|c| c.name.clone()));
                }
                if let Some(col) = g.columns_mut().get_mut(1) {
                    col.pick_list = if into_existing.is_some() {
                        pick.clone()
                    } else {
                        Vec::new()
                    };
                }
                for (i, name) in t.columns.iter().enumerate() {
                    g.set_cell(0, i + 1, name.clone());
                    match &into_existing {
                        Some(ti) => {
                            let same = ti
                                .columns
                                .iter()
                                .find(|c| c.name.eq_ignore_ascii_case(name))
                                .map(|c| c.name.clone());
                            g.set_cell(1, i + 1, same.unwrap_or_else(|| "(skip)".into()));
                            g.set_cell(
                                2,
                                i + 1,
                                ti.columns
                                    .iter()
                                    .find(|c| c.name.eq_ignore_ascii_case(name))
                                    .map(|c| c.data_type.clone())
                                    .unwrap_or_default(),
                            );
                        }
                        None => {
                            g.set_cell(1, i + 1, name.clone());
                            g.set_cell(
                                2,
                                i + 1,
                                inferred
                                    .get(i)
                                    .map(|c| c.data_type.clone())
                                    .unwrap_or_default(),
                            );
                        }
                    }
                }
            }
            if let Some(ti) = &into_existing {
                if text_of(app, key).trim().is_empty()
                    && let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(key)
                {
                    e.set_text(ti.primary_key.join(", "));
                }
            } else if let Some(p) = &state.borrow().path
                && let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(new_name)
            {
                let stem = p
                    .file_stem()
                    .map(|s| {
                        s.to_string_lossy()
                            .replace([' ', '-', '.'], "_")
                            .to_lowercase()
                    })
                    .unwrap_or_else(|| "imported".into());
                e.set_text(stem);
            }
        })
    };
    {
        let read = read.clone();
        ui::on_click(app, browse, move |app| {
            if let Some(n) = file_name(
                app,
                "",
                "Data files|*.csv;*.tsv;*.txt;*.json;*.jsonl;*.xlsx;*.sql;*.parquet|All files (*.*)|*.*",
                "csv",
                "Import from",
                false,
            ) {
                if let Some(e) = app.get_mut::<ccl::stdctrls::Edit>(file) {
                    e.set_text(n);
                }
                read(app);
            }
        });
    }
    {
        let read = read.clone();
        ui::on_click(app, reread, move |app| read(app));
    }
    {
        let read = read.clone();
        ui::on_click(app, load_map, move |app| read(app));
    }
    let conn2 = conn.clone();
    ui::on_click(app, ids[0], move |app| {
        let say = |app: &mut App, s: String| {
            if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(info) {
                l.set_caption(s);
            }
        };
        let (path, kind, table, text) = {
            let st = state.borrow();
            (st.path.clone(), st.kind, st.table.clone(), st.text.clone())
        };
        let (Some(path), Some(kind)) = (path, kind) else {
            return say(app, "Choose a file first.".into());
        };
        let chosen = text_of(app, target);
        let new_table = chosen == "(a new table)";
        let table_name = if new_table {
            text_of(app, new_name).trim().to_string()
        } else {
            chosen.clone()
        };
        if table_name.is_empty() {
            return say(app, "Name the new table.".into());
        }
        if let Err(e) = guard::writable(&conn2.def, "Import") {
            return say(app, e);
        }
        let mut db = match runner_for(app, &conn2.spec) {
            Ok(d) => d,
            Err(e) => return say(app, format!("Could not connect: {e}")),
        };
        let on_error = if text_of(app, on_error).starts_with("Skip") {
            OnError::Skip
        } else {
            OnError::Stop
        };
        let atomic_on = checked(app, atomic);
        let mut pw = ProgressWindow::open(app, "Importing");
        let outcome: Result<String, String> = match kind {
            import::Source::SqlScript => {
                import::run_script(&mut db, &text, atomic_on, on_error, &mut |p| {
                    pw.update(app, p)
                })
                .map(|r| {
                    format!(
                        "{} statements run, {} failed.{}",
                        r.written,
                        r.skipped,
                        r.errors
                            .first()
                            .map(|e| format!(" First: {e}"))
                            .unwrap_or_default()
                    )
                })
            }
            import::Source::Parquet => {
                import::import_parquet(&mut db, &path, &table_name, new_table)
                    .map(|n| format!("Parquet read into {table_name} ({n} rows)."))
            }
            _ => {
                // The mapping from the grid.
                let mut mapping: Vec<(usize, String)> = Vec::new();
                let mut types: Vec<String> = Vec::new();
                if let Some(g) = app.get::<StringGrid>(map) {
                    for i in 0..table.columns.len() {
                        let col = g.cell(1, i + 1).trim().to_string();
                        if col.is_empty() || col == "(skip)" {
                            continue;
                        }
                        mapping.push((i, col));
                        types.push(g.cell(2, i + 1).trim().to_string());
                    }
                }
                let mut plan = ImportPlan::new(&table_name, mapping.clone());
                plan.target_types = types.clone();
                let m = text_of(app, mode);
                plan.mode = Mode::ALL
                    .iter()
                    .find(|x| x.caption() == m)
                    .copied()
                    .unwrap_or(Mode::Insert);
                plan.key = csv_list(&text_of(app, key));
                plan.batch = text_of(app, batch).trim().parse().unwrap_or(200);
                plan.on_error = on_error;
                plan.null_tokens = csv_list(&text_of(app, nulls));
                plan.atomic = atomic_on;
                let d = text_of(app, dates);
                plan.date_format = (!d.trim().is_empty()).then(|| d.trim().to_string());
                if new_table {
                    let mut def = TableDef::new(&table_name);
                    for ((_, name), ty) in mapping.iter().zip(&types) {
                        let mut c = ColumnDef::new(name, if ty.is_empty() { "text" } else { ty });
                        c.nullable = true;
                        def.columns.push(c);
                    }
                    plan.create = Some(def);
                }
                import::import_table(&mut db, &table, &plan, &mut |p| pw.update(app, p)).map(|r| {
                    format!(
                        "{} rows written{}.{}",
                        grouped(r.written as u64),
                        if r.skipped > 0 {
                            format!(", {} skipped", r.skipped)
                        } else {
                            String::new()
                        },
                        r.errors
                            .first()
                            .map(|e| format!(" First error: {e}"))
                            .unwrap_or_default()
                    )
                })
            }
        };
        pw.close(app);
        match outcome {
            Ok(msg) => {
                say(app, msg);
                reload_explorer(app, me, &conn2.name);
            }
            Err(e) if e == CANCELLED => say(
                app,
                "Canceled: nothing was kept (in one transaction).".into(),
            ),
            Err(e) => say(app, format!("Not imported: {e}")),
        }
    });
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}

// ---- transfer -----------------------------------------------------------------------------------

/// Copies tables of `source` to another connection.
pub fn transfer_dialog(
    app: &mut App,
    me: ComponentId,
    source: Conn,
    schema: Schema,
    preselected: Option<String>,
) {
    let others: Vec<Conn> = all_connections(app, me)
        .into_iter()
        .filter(|c| c.name != source.name)
        .collect();
    if others.is_empty() {
        app.show_message(
            "There is no other connection in the Database Explorer to copy to: add one first.",
        );
        return;
    }
    let f = ui::form(
        app,
        &format!("Transfer Data from {}", source.name),
        780,
        600,
    );
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    let ids = ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("&Script...", ModalResult::None, 90),
            ("&Transfer", ModalResult::None, 90),
            ("Close", ModalResult::Cancel, 80),
        ],
    );
    let top = ui::panel(app, f, f, Align::Top, 112);
    ui::label(app, f, top, "To connection:", 12, 14, 100);
    let names: Vec<&str> = others.iter().map(|c| c.name.as_str()).collect();
    let dest = ui::combo(app, f, top, &names, names[0], 116, 10, 260, true);
    let create = ui::check(app, f, top, "Create the tables", 12, 44, 160);
    set_checked(app, create, true);
    let truncate = ui::check(app, f, top, "Empty existing tables first", 180, 44, 220);
    let indexes = ui::check(app, f, top, "Indexes", 410, 44, 90);
    set_checked(app, indexes, true);
    let fks = ui::check(app, f, top, "Foreign keys", 500, 44, 120);
    set_checked(app, fks, true);
    ui::label(app, f, top, "Prefix for the new names:", 12, 82, 170);
    let prefix = ui::edit(app, f, top, "", 186, 78, 120);
    ui::label(app, f, top, "Rows per batch:", 330, 82, 100);
    let batch = ui::edit(app, f, top, "200", 434, 78, 60);
    let on_error = ui::check(app, f, top, "Skip rows that fail", 510, 80, 200);
    let status_h = app.create_control::<ccl::stdctrls::Label>(Some(f), f);
    app[status_h].ctl.set_align(Align::Bottom);
    app[status_h].set_caption("");
    let status = status_h.id();
    let tables: Vec<TableDef> = ddl::defs_of(&schema)
        .into_iter()
        .filter(|t| {
            schema
                .table(&t.qualified())
                .is_some_and(|i| i.kind == TableKind::Table)
        })
        .collect();
    let grid = ui::grid(
        app,
        f,
        f,
        &[
            Col::check("Copy", 60),
            Col {
                title: "Table",
                width: 360,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
            Col::text("Name in the target", 300),
        ],
    );
    if let Some(g) = app.get_mut::<StringGrid>(grid) {
        g.set_row_count(tables.len() + 1);
        g.set_fixed_rows(1);
        for (i, t) in tables.iter().enumerate() {
            let on = preselected.as_ref().is_none_or(|p| {
                p.eq_ignore_ascii_case(&t.qualified()) || p.eq_ignore_ascii_case(&t.name)
            });
            g.set_cell(0, i + 1, if on { "1" } else { "0" });
            g.set_cell(1, i + 1, t.qualified());
            g.set_cell(2, i + 1, t.qualified());
        }
    }
    let tables = Rc::new(tables);
    let others = Rc::new(others);
    let source = Rc::new(source);
    let build_plan = {
        let (tables, grid, create, truncate, indexes, fks, prefix, batch, on_error) = (
            tables.clone(),
            grid,
            create,
            truncate,
            indexes,
            fks,
            prefix,
            batch,
            on_error,
        );
        Rc::new(move |app: &App| -> TransferPlan {
            let mut maps = Vec::new();
            if let Some(g) = app.get::<StringGrid>(grid) {
                let pre = text_of(app, prefix);
                for (i, t) in tables.iter().enumerate() {
                    if g.cell(0, i + 1) == "1" {
                        let name = g.cell(2, i + 1).trim().to_string();
                        let name = if name.is_empty() { t.qualified() } else { name };
                        maps.push(TableMapping {
                            source: t.clone(),
                            target: format!("{pre}{name}"),
                        });
                    }
                }
            }
            TransferPlan {
                tables: maps,
                create: checked(app, create),
                truncate: checked(app, truncate),
                with_indexes: checked(app, indexes),
                with_foreign_keys: checked(app, fks),
                batch: text_of(app, batch).trim().parse().unwrap_or(200),
                on_error: if checked(app, on_error) {
                    OnError::Skip
                } else {
                    OnError::Stop
                },
            }
        })
    };
    let target_of = {
        let others = others.clone();
        move |app: &App| -> Option<Conn> {
            let n = text_of(app, dest);
            others.iter().find(|c| c.name == n).cloned()
        }
    };
    {
        let (build_plan, source, target_of) =
            (build_plan.clone(), source.clone(), target_of.clone());
        ui::on_click(app, ids[0], move |app| {
            let plan = build_plan(app);
            let Some(t) = target_of(app) else { return };
            let mut text = String::new();
            let order = transfer::dependency_order(&plan.tables);
            let mut created: Vec<String> = Vec::new();
            for &i in &order {
                let m = &plan.tables[i];
                let def = transfer::target_def(m, source.dialect, t.dialect, &plan, &created);
                for s in ddl::create_table(t.dialect, &def) {
                    text.push_str(&s);
                    text.push_str(";\n");
                }
                text.push('\n');
                created.push(m.source.name.clone());
            }
            if text.is_empty() {
                text = "Nothing is ticked.".into();
            }
            show_text(
                app,
                &format!("The target tables on {}", t.name),
                &text,
                760,
                520,
            );
        });
    }
    let source2 = source.clone();
    ui::on_click(app, ids[1], move |app| {
        let plan = build_plan(app);
        let say = |app: &mut App, s: String| {
            if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(status) {
                l.set_caption(s);
            }
        };
        let Some(t) = target_of(app) else {
            return say(app, "Choose the target connection.".into());
        };
        if plan.tables.is_empty() {
            return say(app, "Tick the tables to copy.".into());
        }
        // DB-07: the target of a transfer is written to.
        if let Err(e) = guard::writable(&t.def, "Transfer") {
            return say(app, e);
        }
        let ask = format!(
            "{}Copy {} table{} from {} to {}{}?",
            guard::production_lead(&t.def),
            plan.tables.len(),
            if plan.tables.len() == 1 { "" } else { "s" },
            source2.name,
            t.name,
            if plan.truncate {
                "\n\nThe existing rows of the target tables are deleted first."
            } else {
                ""
            }
        );
        if app.message_dlg(
            "Transfer",
            &ask,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) != ModalResult::Yes
        {
            return;
        }
        let (mut src, mut dst) = match (runner_for(app, &source2.spec), runner_for(app, &t.spec)) {
            (Ok(a), Ok(b)) => (a, b),
            (Err(e), _) | (_, Err(e)) => return say(app, format!("Could not connect: {e}")),
        };
        let mut pw = ProgressWindow::open(app, "Transferring");
        let r = transfer::transfer(&mut src, &mut dst, &plan, &mut |p| pw.update(app, p));
        pw.close(app);
        match r {
            Ok(rep) => {
                let rows: usize = rep.tables.iter().map(|t| t.1).sum();
                let mut msg = format!(
                    "{} table{}, {} rows copied to {}.",
                    rep.tables.len(),
                    if rep.tables.len() == 1 { "" } else { "s" },
                    grouped(rows as u64),
                    t.name
                );
                if rep.skipped > 0 {
                    msg.push_str(&format!(" {} rows skipped.", rep.skipped));
                }
                if let Some(w) = rep.warnings.first() {
                    msg.push_str(&format!(" {w}"));
                }
                say(app, msg);
                reload_explorer(app, me, &t.name);
            }
            Err(e) if e == CANCELLED => say(
                app,
                "Canceled: the table being copied was rolled back.".into(),
            ),
            Err(e) => say(app, format!("Not transferred: {e}")),
        }
    });
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}

// ---- compare ------------------------------------------------------------------------------------

/// Compares a table with a table of another (or the same) connection.
pub fn compare_dialog(app: &mut App, me: ComponentId, left: Conn, left_table: TableInfo) {
    let conns = all_connections(app, me);
    let f = ui::form(
        app,
        &format!("Compare Data of {}", left_table.qualified_name()),
        860,
        680,
    );
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    let top = ui::panel(app, f, f, Align::Top, 150);
    ui::label(
        app,
        f,
        top,
        &format!("Left:  {}  on  {}", left_table.qualified_name(), left.name),
        12,
        12,
        600,
    );
    ui::label(app, f, top, "Right connection:", 12, 44, 110);
    let names: Vec<&str> = conns.iter().map(|c| c.name.as_str()).collect();
    let rconn = ui::combo(app, f, top, &names, &left.name, 130, 40, 220, true);
    ui::label(app, f, top, "Table:", 366, 44, 50);
    let rtable = ui::combo(
        app,
        f,
        top,
        &[],
        &left_table.qualified_name(),
        420,
        40,
        240,
        false,
    );
    let load = ui::button(app, f, top, "&Tables", 668, 38, 70);
    ui::label(app, f, top, "Key columns:", 12, 80, 100);
    let key = ui::edit(
        app,
        f,
        top,
        &left_table.primary_key.join(", "),
        130,
        76,
        220,
    );
    let dir = ui::combo(
        app,
        f,
        top,
        &[
            "Make the right like the left",
            "Make the left like the right",
        ],
        "Make the right like the left",
        366,
        76,
        240,
        true,
    );
    let ins = ui::check(app, f, top, "Insert missing rows", 12, 112, 180);
    set_checked(app, ins, true);
    let upd = ui::check(app, f, top, "Update differing rows", 200, 112, 190);
    set_checked(app, upd, true);
    let del = ui::check(app, f, top, "Delete extra rows", 400, 112, 170);
    let summary = ui::label(app, f, top, "", 580, 116, 260);
    let script_memo = ui::memo(app, f, f, Align::Bottom, "");
    if let Some(m) = app.get_mut::<Memo>(script_memo) {
        m.ctl.set_height(220);
    }
    let details = ui::memo(
        app,
        f,
        f,
        Align::Client,
        "Choose the other table, the key, and Compare.",
    );
    // The buttons after the memos: a text control made after them would cover them.
    let ids = ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("&Compare", ModalResult::None, 90),
            ("&Apply Script", ModalResult::None, 110),
            ("Co&py Script", ModalResult::None, 100),
            ("&Save Script...", ModalResult::None, 110),
            ("Close", ModalResult::Cancel, 80),
        ],
    );
    let conns = Rc::new(conns);
    let left = Rc::new(left);
    let schemas: Rc<RefCell<Vec<(String, Schema)>>> = Rc::new(RefCell::new(Vec::new()));
    // The last comparison: the diff, the other table's connection and name, the script.
    type Compared = (DataDiff, Conn, String, Vec<String>);
    let last: Rc<RefCell<Option<Compared>>> = Rc::new(RefCell::new(None));
    {
        let (conns, schemas) = (conns.clone(), schemas.clone());
        ui::on_click(app, load, move |app| {
            let n = text_of(app, rconn);
            let Some(c) = conns.iter().find(|c| c.name == n) else {
                return;
            };
            match c.spec.schema(app) {
                Ok(s) => {
                    if let Some(cb) = app.get_mut::<ComboBox>(rtable) {
                        cb.items_mut().clear();
                        for t in tables_of(&s) {
                            cb.items_mut().add(t.qualified_name());
                        }
                    }
                    schemas.borrow_mut().retain(|(x, _)| *x != n);
                    schemas.borrow_mut().push((n, s));
                }
                Err(e) => app.show_message(&format!("{n}: {e}")),
            }
        });
    }
    {
        let (conns, left, left_table, last) = (
            conns.clone(),
            left.clone(),
            left_table.clone(),
            last.clone(),
        );
        ui::on_click(app, ids[0], move |app| {
            let rname = text_of(app, rconn);
            let Some(right) = conns.iter().find(|c| c.name == rname).cloned() else {
                return;
            };
            let rt = text_of(app, rtable).trim().to_string();
            let key_cols = csv_list(&text_of(app, key));
            let set = |app: &mut App, id: ComponentId, s: String| {
                if let Some(m) = app.get_mut::<Memo>(id) {
                    let ro = m.read_only();
                    m.set_read_only(false);
                    m.set_text(&s);
                    m.set_read_only(ro);
                }
            };
            if rt.is_empty() || key_cols.is_empty() {
                return set(
                    app,
                    details,
                    "Name the table on the right and the key columns the rows are matched by."
                        .into(),
                );
            }
            let (mut l, mut r) = match (runner_for(app, &left.spec), runner_for(app, &right.spec)) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(e), _) | (_, Err(e)) => {
                    return set(app, details, format!("Could not connect: {e}"));
                }
            };
            let order = key_cols
                .iter()
                .map(|k| left.dialect.quote_ident(k, false))
                .collect::<Vec<_>>()
                .join(", ");
            let rorder = key_cols
                .iter()
                .map(|k| right.dialect.quote_ident(k, false))
                .collect::<Vec<_>>()
                .join(", ");
            let spec = CompareSpec {
                left_sql: format!(
                    "SELECT * FROM {} ORDER BY {order}",
                    quote_name(left.dialect, &left_table.qualified_name())
                ),
                right_sql: format!(
                    "SELECT * FROM {} ORDER BY {rorder}",
                    quote_name(right.dialect, &rt)
                ),
                key: key_cols.clone(),
            };
            let mut pw = ProgressWindow::open(app, "Comparing");
            let res = compare_queries(&mut l, &mut r, &spec, &mut |p| pw.update(app, p));
            pw.close(app);
            match res {
                Ok(diff) => {
                    if let Some(s) = app.get_mut::<ccl::stdctrls::Label>(summary) {
                        s.set_caption(diff.summary());
                    }
                    let mut text = diff.summary();
                    text.push_str("\n\n");
                    let names: Vec<String> = diff.columns.iter().map(|c| c.name.clone()).collect();
                    let show =
                        |c: &crate::sqlrun::result::Cell| c.shown().replace(['\r', '\n'], " ");
                    for row in diff.only_left.iter().take(100) {
                        text.push_str(&format!(
                            "only left:   {}\n",
                            row.iter().map(show).collect::<Vec<_>>().join(" | ")
                        ));
                    }
                    for row in diff.only_right.iter().take(100) {
                        text.push_str(&format!(
                            "only right:  {}\n",
                            row.iter().map(show).collect::<Vec<_>>().join(" | ")
                        ));
                    }
                    for ch in diff.changed.iter().take(100) {
                        let parts: Vec<String> = ch
                            .columns
                            .iter()
                            .map(|&i| {
                                format!(
                                    "{}: {} \u{2192} {}",
                                    names[i],
                                    show(&ch.left[i]),
                                    show(&ch.right[i])
                                )
                            })
                            .collect();
                        let key_text = diff
                            .key
                            .iter()
                            .map(|&i| show(&ch.left[i]))
                            .collect::<Vec<_>>()
                            .join(", ");
                        text.push_str(&format!("changed [{key_text}]: {}\n", parts.join("; ")));
                    }
                    set(app, details, text);
                    let left_like = text_of(app, dir).starts_with("Make the right");
                    let opts = SyncOptions {
                        direction: if left_like {
                            Direction::RightLikeLeft
                        } else {
                            Direction::LeftLikeRight
                        },
                        insert: checked(app, ins),
                        update: checked(app, upd),
                        delete: checked(app, del),
                    };
                    let (target_conn, target_table) = if left_like {
                        (right.clone(), rt.clone())
                    } else {
                        ((*left).clone(), left_table.qualified_name())
                    };
                    let script = sync_script(&diff, &target_table, target_conn.dialect, &opts);
                    set(
                        app,
                        script_memo,
                        if script.is_empty() {
                            "-- nothing to do".into()
                        } else {
                            script.join(";\n") + ";\n"
                        },
                    );
                    *last.borrow_mut() = Some((diff, target_conn, target_table, script));
                }
                Err(e) if e == CANCELLED => set(app, details, "Canceled.".into()),
                Err(e) => set(app, details, format!("Not compared: {e}")),
            }
        });
    }
    {
        let last = last.clone();
        ui::on_click(app, ids[1], move |app| {
            let Some((_, conn, table, script)) = last.borrow().clone() else {
                return app.show_message("Compare first.");
            };
            if script.is_empty() {
                return app.show_message("There is nothing to apply.");
            }
            let ask = format!(
                "Run {} statement{} on {} ({table})?\n\nThey change data. They are run as one unit and undone together if one fails.",
                script.len(),
                if script.len() == 1 { "" } else { "s" },
                conn.name
            );
            if app.message_dlg(
                "Apply the script",
                &ask,
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            ) != ModalResult::Yes
            {
                return;
            }
            match runner_for(app, &conn.spec) {
                Ok(mut db) => match apply_changes(&mut db, &script) {
                    Ok(n) => app.show_message(&format!(
                        "Done: {n} rows changed on {}. Compare again to check.",
                        conn.name
                    )),
                    Err((i, e)) => app.show_message(&format!(
                        "Statement {} failed and everything was undone:\n{}\n\n{e}",
                        i + 1,
                        script.get(i).cloned().unwrap_or_default()
                    )),
                },
                Err(e) => app.show_message(&format!("Could not connect: {e}")),
            }
        });
    }
    ui::on_click(app, ids[2], move |app| {
        let t = app
            .get::<Memo>(script_memo)
            .map(|m| m.text().to_string())
            .unwrap_or_default();
        app.set_clipboard_text(&t);
    });
    ui::on_click(app, ids[3], move |app| {
        let t = app
            .get::<Memo>(script_memo)
            .map(|m| m.text().to_string())
            .unwrap_or_default();
        if let Some(n) = file_name(
            app,
            "sync.sql",
            "SQL script (*.sql)|*.sql|All files (*.*)|*.*",
            "sql",
            "Save the script",
            true,
        ) && let Err(e) = std::fs::write(&n, t)
        {
            app.show_message(&format!("{n}: {e}"));
        }
    });
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}

// ---- mock data ------------------------------------------------------------------------------------

/// Fills a table with generated rows.
pub fn mock_dialog(app: &mut App, me: ComponentId, conn: Conn, schema: Schema, table: TableInfo) {
    let def = TableDef::from_info(&table);
    // The values of the parent tables for the foreign keys.
    let mut parents: Vec<(String, Vec<crate::sqlrun::result::Cell>)> = Vec::new();
    if let Ok(mut db) = runner_for(app, &conn.spec) {
        for fk in table
            .foreign_keys
            .iter()
            .filter(|fk| fk.columns.len() == 1 && fk.ref_columns.len() == 1)
        {
            let parent = if fk.ref_schema.is_empty() {
                fk.ref_table.clone()
            } else {
                format!("{}.{}", fk.ref_schema, fk.ref_table)
            };
            if let Ok(v) = mock::parent_values(&mut db, &parent, &fk.ref_columns[0], 5000) {
                parents.push((fk.columns[0].clone(), v));
            }
        }
    }
    let _ = &schema;
    let plans = mock::infer_plans(&def, &parents);
    let f = ui::form(
        app,
        &format!("Generate Data for {}", table.qualified_name()),
        800,
        620,
    );
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    let ids = ui::dialog_buttons(
        app,
        f,
        bar,
        &[
            ("&Preview", ModalResult::None, 90),
            ("&Generate", ModalResult::None, 90),
            ("Close", ModalResult::Cancel, 80),
        ],
    );
    let top = ui::panel(app, f, f, Align::Top, 76);
    ui::label(app, f, top, "Rows:", 12, 14, 50);
    let rows = ui::edit(app, f, top, "100", 64, 10, 90);
    ui::label(app, f, top, "Seed:", 170, 14, 50);
    let seed = ui::edit(app, f, top, "1", 222, 10, 90);
    ui::label(
        app,
        f,
        top,
        "The same seed gives the same rows. Pick how each column is made; a column left to the database (identity, default) is not written.",
        12,
        46,
        760,
    );
    let status = ui::label(app, f, top, "", 330, 14, 440);
    let captions: Vec<String> = mock::catalog()
        .iter()
        .map(|g| g.caption().to_string())
        .chain(std::iter::once(Gen::Foreign(vec![]).caption().to_string()))
        .collect();
    let g = ui::grid(
        app,
        f,
        f,
        &[
            Col {
                title: "Column",
                width: 170,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
            Col {
                title: "Type",
                width: 130,
                style: ccl::grids::ColumnButtonStyle::Auto,
                pick: &[],
                read_only: true,
            },
            Col::text("Made as", 200),
            Col::text("NULL %", 70),
            Col::check("Unique", 60),
        ],
    );
    if let Some(grid) = app.get_mut::<StringGrid>(g) {
        grid.set_row_count(plans.len() + 1);
        grid.set_fixed_rows(1);
        if let Some(col) = grid.columns_mut().get_mut(2) {
            col.pick_list = captions.clone();
        }
        for (i, p) in plans.iter().enumerate() {
            grid.set_cell(0, i + 1, p.name.clone());
            grid.set_cell(
                1,
                i + 1,
                def.column(&p.name)
                    .map(|c| c.data_type.clone())
                    .unwrap_or_default(),
            );
            grid.set_cell(2, i + 1, p.how.caption().to_string());
            grid.set_cell(
                3,
                i + 1,
                format!("{}", (p.null_rate * 100.0).round() as i64),
            );
            grid.set_cell(4, i + 1, if p.unique { "1" } else { "0" });
        }
    }
    let plans = Rc::new(plans);
    let collect = {
        let plans = plans.clone();
        Rc::new(move |app: &App| -> Vec<ColumnPlan> {
            let Some(grid) = app.get::<StringGrid>(g) else {
                return plans.to_vec();
            };
            plans
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let mut p = p.clone();
                    p.how = mock::gen_by_caption(grid.cell(2, i + 1), &p.how);
                    p.null_rate = (grid
                        .cell(3, i + 1)
                        .trim()
                        .trim_end_matches('%')
                        .parse::<f64>()
                        .unwrap_or(0.0)
                        / 100.0)
                        .clamp(0.0, 1.0);
                    p.unique = grid.cell(4, i + 1) == "1";
                    p
                })
                .collect()
        })
    };
    {
        let (collect, def, conn) = (collect.clone(), def.clone(), conn.clone());
        ui::on_click(app, ids[0], move |app| {
            let seed_v: u64 = text_of(app, seed).trim().parse().unwrap_or(1);
            let mut generator = mock::Generator::new(collect(app), seed_v);
            let cols: Vec<String> = generator.columns().iter().map(|c| c.name.clone()).collect();
            let rows = generator.next_rows(10);
            let mut text = cols.join(" | ") + "\n";
            for r in rows {
                text.push_str(
                    &r.iter()
                        .map(|c| c.shown().to_string())
                        .collect::<Vec<_>>()
                        .join(" | "),
                );
                text.push('\n');
            }
            let _ = (&def, &conn);
            show_text(app, "The first rows", &text, 780, 360);
        });
    }
    let table_name = table.qualified_name();
    ui::on_click(app, ids[1], move |app| {
        let say = |app: &mut App, s: String| {
            if let Some(l) = app.get_mut::<ccl::stdctrls::Label>(status) {
                l.set_caption(s);
            }
        };
        let n: usize = text_of(app, rows)
            .trim()
            .replace(',', "")
            .parse()
            .unwrap_or(0);
        if n == 0 {
            return say(app, "Say how many rows.".into());
        }
        let seed_v: u64 = text_of(app, seed).trim().parse().unwrap_or(1);
        if let Err(e) = guard::writable(&conn.def, "Generating test data") {
            return say(app, e);
        }
        let ask = format!(
            "{}Insert {} generated rows into {table_name} on {}?",
            guard::production_lead(&conn.def),
            grouped(n as u64),
            conn.name
        );
        if app.message_dlg(
            "Generate data",
            &ask,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) != ModalResult::Yes
        {
            return;
        }
        let mut db = match runner_for(app, &conn.spec) {
            Ok(d) => d,
            Err(e) => return say(app, format!("Could not connect: {e}")),
        };
        let mut pw = ProgressWindow::open(app, "Generating");
        let r = mock::fill_table(&mut db, &def, collect(app), n, seed_v, &mut |p| {
            pw.update(app, p)
        });
        pw.close(app);
        match r {
            Ok(k) => {
                say(app, format!("{} rows inserted.", grouped(k as u64)));
                reload_explorer(app, me, &conn.name);
            }
            Err(e) if e == CANCELLED => say(app, "Canceled: nothing was inserted.".into()),
            Err(e) => say(app, format!("Not generated (nothing was inserted): {e}")),
        }
    });
    app.sync();
    app.show_modal(f);
    app.destroy(f);
}

// ---- statistics ---------------------------------------------------------------------------------

/// The statistics of the columns of a table (`only`: one column).
pub fn profile_dialog(app: &mut App, conn: Conn, table: TableInfo, only: Option<String>) {
    let columns: Vec<(String, ColKind)> = table
        .columns
        .iter()
        .filter(|c| {
            only.as_ref()
                .is_none_or(|o| o.eq_ignore_ascii_case(&c.name))
        })
        .map(|c| (c.name.clone(), kind_of_decl(&c.data_type)))
        .collect();
    let mut db: RunnerDb = match runner_for(app, &conn.spec) {
        Ok(d) => d,
        Err(e) => return app.show_message(&format!("Could not connect: {e}")),
    };
    let rows = match db.query(&format!(
        "SELECT count(*) FROM {}",
        quote_name(conn.dialect, &table.qualified_name())
    )) {
        Ok(r) => r
            .rows
            .first()
            .and_then(|r| r.first())
            .and_then(|c| c.text.trim().parse::<u64>().ok())
            .unwrap_or(0),
        Err(e) => return app.show_message(&e.to_string()),
    };
    // A big table is profiled on its first rows.
    let sample = (rows > 1_000_000).then_some(1_000_000);
    let mut pw = ProgressWindow::open(app, "Column statistics");
    let r = profile::profile_table(
        &mut db,
        &table.qualified_name(),
        &columns,
        sample,
        &mut |p| pw.update(app, p),
    );
    pw.close(app);
    match r {
        Ok(stats) => {
            let mut text = format!(
                "{} on {} \u{2014} {} rows{}\n\n",
                table.qualified_name(),
                conn.name,
                grouped(rows),
                if sample.is_some() {
                    " (statistics of the first million)"
                } else {
                    ""
                }
            );
            for s in stats {
                text.push_str(&s.text());
                text.push('\n');
            }
            show_text(
                app,
                &format!("Statistics of {}", table.name),
                &text,
                760,
                620,
            );
        }
        Err(e) if e == CANCELLED => {}
        Err(e) => app.show_message(&format!("Not profiled: {e}")),
    }
}

/// The view's rows as the statement an export reads.
pub fn export_req_for_view(conn: Conn, view: &TableView, def: Option<TableDef>) -> ExportReq {
    let keyset = def.as_ref().and_then(|d| view.export_keyset(d));
    ExportReq {
        conn,
        sql: view.export_sql(),
        table: view.table.clone(),
        def,
        title: format!("Export {}", view.table),
        hex_columns: view.export_hex_columns(),
        keyset,
    }
}

#[allow(dead_code)]
fn _keep(_: &dyn Db, _: Dialect) {
    let _ = no_report();
}
