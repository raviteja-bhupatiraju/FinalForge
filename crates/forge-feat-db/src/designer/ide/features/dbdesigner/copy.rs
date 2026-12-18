//! Two tools that read a whole database and write it somewhere else: the CREATE script of a
//! database in the dialect of your choice, and a copy of one table (its structure and its rows)
//! into another connection of the Database Explorer, with a progress window and a Cancel button.

use std::cell::Cell;
use std::rc::Rc;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::stdctrls::{ComboBox, Edit, Label};
use ccl::types::*;

use super::script;
use super::ui;
use super::{DbDesignerFeature, Target};
use crate::designer::dbmodule::DbEngine;
use crate::designer::ide::features::with_feature;
use crate::sqlrun::result::ColKind;
use crate::sqlrun::run::{self, Outcome};
use crate::sqltools::copyrows::{self, Kind};
use crate::sqltools::ddl::{self, Change, TableDef};
use crate::sqltools::dialect::Dialect;
use crate::sqltools::{objects, schemadiff};

/// Rows read from the source and written to the target at a time.
const PAGE: usize = 500;
/// Rows to an INSERT statement.
const BATCH: usize = 100;

const DIALECTS: &[(&str, Dialect)] = &[
    ("SQLite", Dialect::Sqlite),
    ("PostgreSQL", Dialect::Postgres),
    ("MySQL", Dialect::MySql),
    ("DuckDB", Dialect::DuckDb),
    ("SQL (any database)", Dialect::Generic),
];

/// An OK and a Cancel button at the right of `parent`, `y` from its top.
fn ok_cancel(app: &mut App, form: ComponentId, parent: ComponentId, y: i32, ok: &str) {
    let w = app.control(form).map_or(420, |c| c.ctl().width());
    for (caption, result, x) in [
        (ok, ModalResult::Ok, w - 220),
        ("Cancel", ModalResult::Cancel, w - 120),
    ] {
        let b = ui::button(app, form, parent, caption, x, y, 90);
        if let Some(btn) = app.get_mut::<ccl::stdctrls::Button>(b) {
            btn.modal_result = result;
            btn.default = result == ModalResult::Ok;
            btn.cancel = result == ModalResult::Cancel;
        }
    }
}

/// Asks which dialect the script is written in; `None`: canceled.
fn ask_dialect(app: &mut App, current: Dialect) -> Option<Dialect> {
    let f = ui::form(app, "Create Script", 420, 170);
    let top = ui::panel(app, f, f, Align::Client, 0);
    ui::label(app, f, top, "Write the script for:", 14, 18, 360);
    let names: Vec<&str> = DIALECTS.iter().map(|(n, _)| *n).collect();
    let default = DIALECTS
        .iter()
        .find(|(_, d)| *d == current)
        .map_or(names[0], |(n, _)| *n);
    let combo = ui::combo(app, f, top, &names, default, 14, 44, 380, true);
    ok_cancel(app, f, top, 94, "OK");
    app.sync();
    let r = app.show_modal(f);
    let text = app
        .get::<ComboBox>(combo)
        .map(|c| c.text().to_string())
        .unwrap_or_default();
    app.destroy(f);
    if r != ModalResult::Ok {
        return None;
    }
    DIALECTS.iter().find(|(n, _)| *n == text).map(|(_, d)| *d)
}

impl DbDesignerFeature {
    /// The CREATE script of the whole database `conn`, opened in the editor.
    pub(super) fn script_database(
        &mut self,
        ide: &mut crate::designer::ide::Ide,
        app: &mut App,
        conn: &str,
    ) {
        let t = match self.target(ide, app, conn) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, e);
                return;
            }
        };
        let me = ide.component_id();
        app.defer_until_back(me, move |app| {
            let source = script::dialect_of(t.spec.engine);
            let Some(target) = ask_dialect(app, source) else { return };
            let s = schemadiff::dump(target, source, &t.schema, &t.objects);
            let mut text = format!("-- The schema of {} ({}) as {} statements, made by Final Forge.\n", t.name, source.name(), target.name());
            for r in script::risk_lines(&s) {
                text.push_str(&format!("-- {r}\n"));
            }
            text.push('\n');
            text.push_str(&s.text());
            text.push('\n');
            let dir = super::out_dir();
            let path = dir.join(format!("{}.{}.sql", t.name.replace(['/', '\\', ' '], "_"), target.name().to_ascii_lowercase().replace(' ', "_")));
            let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, text));
            with_feature::<DbDesignerFeature, _>(app, me, |_, ide, app| match written {
                Ok(()) => {
                    ide.open_file(app, &path, None);
                    ide.set_status(app, format!("The CREATE script of {} for {}: {} statement(s); File > Save As puts it elsewhere.", t.name, target.name(), s.statements.len()));
                }
                Err(e) => ide.set_status(app, format!("The script could not be written: {e}")),
            });
        });
    }

    /// Copies table `table` of connection `conn` into another connection, with its rows.
    pub(super) fn copy_table(
        &mut self,
        ide: &mut crate::designer::ide::Ide,
        app: &mut App,
        conn: &str,
        table: &str,
    ) {
        let t = match self.target(ide, app, conn) {
            Ok(t) => t,
            Err(e) => {
                ide.set_status(app, e);
                return;
            }
        };
        let names: Vec<String> = ide
            .with_feature::<super::DbExplorerFeature, _>(app, |f, _, _| {
                f.definitions().into_iter().map(|(d, _)| d.name).collect()
            })
            .unwrap_or_default();
        let me = ide.component_id();
        let (conn, table) = (conn.to_string(), table.to_string());
        app.defer_until_back(me, move |app| {
            let Some((to_name, new_name)) = ask_copy(app, &names, &conn, &table) else {
                return;
            };
            let result = with_feature::<DbDesignerFeature, _>(app, me, |f, ide, app| {
                let dest = if to_name == conn {
                    Ok(t.clone())
                } else {
                    f.target(ide, app, &to_name)
                };
                dest.map(|dest| (dest, ide.component_id()))
            })
            .unwrap_or_else(|| Err("The IDE is busy.".into()));
            let msg = match result {
                Err(e) => format!("{to_name}: {e}"),
                Ok((dest, _)) if dest.read_only => {
                    super::super::dbexplorer::guard::read_only_text(&dest.name, "Copy Table")
                }
                Ok((dest, _)) => match copy_now(app, &t, &table, &dest, &new_name) {
                    Ok(n) => format!(
                        "{table} was copied to {} as {new_name}: {n} row(s).",
                        dest.name
                    ),
                    Err(e) => format!("The copy failed: {e}"),
                },
            };
            with_feature::<DbDesignerFeature, _>(app, me, |f, ide, app| {
                f.reload(ide, app, &to_name);
                ide.set_status(app, msg);
            });
        });
    }
}

/// Asks for the target connection and the new table's name.
fn ask_copy(app: &mut App, names: &[String], from: &str, table: &str) -> Option<(String, String)> {
    let f = ui::form(app, "Copy Table", 460, 210);
    let top = ui::panel(app, f, f, Align::Client, 0);
    ui::label(
        app,
        f,
        top,
        &format!("Copy {table} of {from} to the connection:"),
        14,
        14,
        420,
    );
    let items: Vec<&str> = names.iter().map(String::as_str).collect();
    let target = ui::combo(
        app,
        f,
        top,
        &items,
        names.first().map_or("", |n| n.as_str()),
        14,
        38,
        420,
        true,
    );
    ui::label(app, f, top, "As the table named:", 14, 76, 420);
    let default = if names.iter().any(|n| n != from) {
        table.to_string()
    } else {
        format!("{table}_copy")
    };
    let name = ui::edit(app, f, top, &default, 14, 100, 420);
    ok_cancel(app, f, top, 138, "&Copy");
    app.sync();
    let r = app.show_modal(f);
    let to = app
        .get::<ComboBox>(target)
        .map(|c| c.text().to_string())
        .unwrap_or_default();
    let new_name = app
        .get::<Edit>(name)
        .map(|e| e.text().trim().to_string())
        .unwrap_or_default();
    app.destroy(f);
    if r != ModalResult::Ok || to.is_empty() || new_name.is_empty() {
        return None;
    }
    Some((to, new_name))
}

fn kind_of(k: ColKind) -> Kind {
    match k {
        ColKind::Number => Kind::Number,
        ColKind::Text => Kind::Text,
        ColKind::Bool => Kind::Bool,
        ColKind::Blob => Kind::Blob,
        ColKind::Other => Kind::Other,
    }
}

/// Creates the copy of `table` (of `from`) in `dest` and fills it.  Returns the rows copied.
pub fn copy_now(
    app: &mut App,
    from: &Target,
    table: &str,
    dest: &Target,
    new_name: &str,
) -> Result<usize, String> {
    let (sd, dd) = (
        script::dialect_of(from.spec.engine),
        script::dialect_of(dest.spec.engine),
    );
    let mut defs = ddl::defs_of(&from.schema);
    objects::apply_index_options(&mut defs, &from.objects);
    let source: &TableDef = defs
        .iter()
        .find(|d| d.name.eq_ignore_ascii_case(table) || d.qualified().eq_ignore_ascii_case(table))
        .ok_or_else(|| format!("{table} is not a table of {}", from.name))?;
    if dest
        .schema
        .tables
        .iter()
        .any(|t| t.name.eq_ignore_ascii_case(new_name))
    {
        return Err(format!(
            "{} has a table named {new_name} already.",
            dest.name
        ));
    }
    let copy = copyrows::copied_table(sd, dd, source, new_name);
    let create = ddl::script(dd, &[], &[Change::CreateTable(copy.clone())]);
    // The progress window: a line and a Cancel button; the UI is kept alive between pages.
    let win = ui::form(app, "Copying", 440, 130);
    let body = ui::panel(app, win, win, Align::Client, 0);
    let line = ui::label(
        app,
        win,
        body,
        &format!("Creating {new_name}..."),
        14,
        16,
        400,
    );
    let cancel = ui::button(app, win, body, "Cancel", 330, 56, 90);
    let stop = Rc::new(Cell::new(false));
    {
        let stop = stop.clone();
        ui::on_click(app, cancel, move |_| stop.set(true));
    }
    app.sync();
    if let Some(f) = app.get_mut::<ccl::forms::Form>(win) {
        f.form.ctl.set_visible(true);
    }
    app.process_messages();
    let result = copy_rows(app, from, source, dest, &copy, &create, &line, &stop);
    app.destroy(win);
    result
}

fn say(app: &mut App, line: ComponentId, text: &str) {
    if let Some(l) = app.get_mut::<Label>(line) {
        l.set_caption(text);
    }
    app.process_messages();
}

#[allow(clippy::too_many_arguments)]
fn copy_rows(
    app: &mut App,
    from: &Target,
    source: &TableDef,
    dest: &Target,
    copy: &TableDef,
    create: &ddl::Script,
    line: &ComponentId,
    stop: &Rc<Cell<bool>>,
) -> Result<usize, String> {
    let dd = script::dialect_of(dest.spec.engine);
    let report = script::run(app, &dest.spec, dd, create)?;
    if report.failed.is_some() {
        return Err(script::report_text(&report));
    }
    let src = run::connect(app, &from.spec, false)?;
    let dst = match run::connect(app, &dest.spec, true) {
        Ok(c) => c,
        Err(e) => {
            run::disconnect(app, src);
            return Err(e);
        }
    };
    let sd = script::dialect_of(from.spec.engine);
    // DB-05: the pages come from one snapshot of the source where the engine has them.
    let snapshot = match sd {
        Dialect::Postgres => Some("BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ"),
        Dialect::MySql => Some("START TRANSACTION WITH CONSISTENT SNAPSHOT"),
        Dialect::Sqlite | Dialect::DuckDb => Some("BEGIN"),
        Dialect::Generic => None,
    }
    .is_some_and(|b| ccl::db::transaction::exec_sql(app, src, b).is_ok());
    let qsource = qualified(sd, source);
    // Binary columns are read as hex where the dialect can say so: a result holds only their
    // size (SQL-01).
    let hex_cols: Vec<bool> = source
        .columns
        .iter()
        .map(|c| {
            crate::dbdata::kind_of_decl(&c.data_type) == crate::sqlrun::result::ColKind::Blob
                && crate::dbdata::hex_expr(sd, "x").is_some()
        })
        .collect();
    let select_list = if hex_cols.iter().any(|&b| b) {
        source
            .columns
            .iter()
            .zip(&hex_cols)
            .map(|(c, &hex)| {
                let q = sd.quote_ident(&c.name, false);
                match (hex, hex.then(|| crate::dbdata::hex_expr(sd, &q)).flatten()) {
                    (true, Some(e)) => format!("{e} AS {q}"),
                    _ => q,
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        "*".to_string()
    };
    let qcopy = qualified(dd, copy);
    let engine: DbEngine = from.spec.engine;
    let select = format!(
        "SELECT {select_list} FROM {qsource} ORDER BY {}",
        page_order(script::dialect_of(from.spec.engine), source)
    );
    let mut total = 0usize;
    let mut offset = 0usize;
    let outcome = (|| -> Result<(), String> {
        loop {
            if stop.get() {
                return Err(format!(
                    "canceled; no rows were copied (the empty table {} stays)",
                    copy.name
                ));
            }
            let page = match run::run_statement(app, src, engine, &select, PAGE, offset)? {
                Outcome::Rows(rs) => rs,
                Outcome::Done { .. } => return Ok(()),
            };
            if page.rows.is_empty() {
                return Ok(());
            }
            let columns: Vec<String> = page.columns.iter().map(|c| c.name.clone()).collect();
            let kinds: Vec<Kind> = page.columns.iter().map(|c| kind_of(c.kind)).collect();
            let rows: Vec<Vec<Option<String>>> = page
                .rows
                .iter()
                .map(|r| {
                    r.iter()
                        .enumerate()
                        .map(|(i, c)| {
                            if c.null {
                                None
                            } else if hex_cols.get(i).copied().unwrap_or(false) {
                                Some(format!("0x{}", c.text.trim()))
                            } else {
                                Some(c.text.clone())
                            }
                        })
                        .collect()
                })
                .collect();
            for sql in copyrows::insert_statements(dd, &qcopy, &columns, &kinds, &rows, BATCH) {
                ccl::db::transaction::exec_sql(app, dst, &sql)?;
            }
            total += rows.len();
            offset += rows.len();
            say(app, *line, &format!("{total} row(s) copied..."));
            if !page.more {
                return Ok(());
            }
        }
    })();
    let finished = match outcome {
        Ok(()) => run::commit(app, dst),
        Err(e) => {
            let _ = run::rollback(app, dst);
            Err(e)
        }
    };
    if snapshot {
        let _ = ccl::db::transaction::exec_sql(app, src, "COMMIT");
    }
    run::disconnect(app, src);
    run::disconnect(app, dst);
    finished.map(|()| total)
}

/// DB-05: the `ORDER BY` columns that make the pages of a copy fit: the primary key, else every
/// column that is not a blob (every column when there is nothing else).
fn page_order(d: Dialect, t: &TableDef) -> String {
    let cols: Vec<&str> = if t.primary_key.is_empty() {
        let plain: Vec<&str> = t
            .columns
            .iter()
            .filter(|c| crate::dbdata::kind_of_decl(&c.data_type) != ColKind::Blob)
            .map(|c| c.name.as_str())
            .collect();
        if plain.is_empty() {
            t.columns.iter().map(|c| c.name.as_str()).collect()
        } else {
            plain
        }
    } else {
        t.primary_key.iter().map(String::as_str).collect()
    };
    if cols.is_empty() {
        return "1".into();
    }
    cols.iter()
        .map(|c| d.quote_ident(c, false))
        .collect::<Vec<_>>()
        .join(", ")
}

fn qualified(d: Dialect, t: &TableDef) -> String {
    let (s, n) = (&t.schema, &t.name);
    if s.is_empty() {
        d.quote_ident(n, false)
    } else {
        format!("{}.{}", d.quote_ident(s, false), d.quote_ident(n, false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sqltools::ddl::ColumnDef;

    #[test]
    // DB-05
    fn copy_pages_are_ordered_by_the_key_or_the_plain_columns() {
        let col = |n: &str, t: &str| ColumnDef {
            name: n.into(),
            data_type: t.into(),
            ..Default::default()
        };
        let mut t = TableDef::new("t");
        t.columns = vec![
            col("id", "integer"),
            col("img", "blob"),
            col("name", "text"),
        ];
        assert_eq!(page_order(Dialect::Sqlite, &t), "id, name");
        t.primary_key = vec!["id".into()];
        assert_eq!(page_order(Dialect::Sqlite, &t), "id");
    }
}
