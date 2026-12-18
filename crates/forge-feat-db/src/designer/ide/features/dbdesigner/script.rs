//! A script shown before it runs, and run: the one place the designer, the schema compare and
//! the diagram editor write to a database.  Nothing is ever executed without this dialog's
//! "Apply", and a script that loses data asks a second time.

use std::collections::HashMap;

use ccl::app::App;
use ccl::component::ComponentId;
use ccl::db::transaction;
use ccl::types::*;
use ccl::types::{MsgDlgBtn, MsgDlgButtons, MsgDlgType};

use super::ui;
use crate::designer::dbmodule::{ConnectionSpec, DbEngine};
use crate::sqlrun::run::{Outcome, run_statement};
use crate::sqltools::ddl::{self, RiskLevel, Script};
use crate::sqltools::dialect::Dialect;

/// The SQL dialect of an engine.
pub fn dialect_of(e: DbEngine) -> Dialect {
    match e {
        DbEngine::Sqlite => Dialect::Sqlite,
        DbEngine::Postgres => Dialect::Postgres,
        DbEngine::MySql => Dialect::MySql,
        DbEngine::Odbc => Dialect::Generic,
    }
}

/// What the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Apply,
    Cancel,
}

/// The risks of a script as lines of text.
pub fn risk_lines(s: &Script) -> Vec<String> {
    s.risks
        .iter()
        .map(|r| {
            let tag = match r.level {
                RiskLevel::Danger => "DANGER",
                RiskLevel::Warning => "Warning",
                RiskLevel::Info => "Note",
            };
            format!("{tag}: {}", r.text)
        })
        .collect()
}

/// Shows `script` with its risks.  `apply_to` names the database it would change (`None`: the
/// script can only be copied or saved).  A script with a danger asks again before it is
/// accepted.
pub fn preview(app: &mut App, title: &str, apply_to: Option<&str>, script: &Script) -> Choice {
    let f = ui::form(app, title, 760, 560);
    let top = ui::panel(app, f, f, Align::Top, 22);
    let heading = match apply_to {
        Some(db) => format!("This script changes {db}. Read it, then choose Apply."),
        None => "This script was not applied.".to_string(),
    };
    ui::label(app, f, top, &heading, 10, 4, 700);
    let bar = ui::panel(app, f, f, Align::Bottom, 44);
    let risks = risk_lines(script);
    let risk_h = if risks.is_empty() {
        0
    } else {
        (risks.len().min(5) as i32) * 16 + 12
    };
    if risk_h > 0 {
        let rp = ui::panel(app, f, f, Align::Bottom, risk_h);
        let m = ui::memo(app, f, rp, Align::Client, &risks.join("\n"));
        if let Some(c) = app.control_mut(m) {
            c.ctl_mut().set_color(Color::Rgb(255, 248, 225));
            c.ctl_mut().parent_color = false;
        }
    }
    let body = if script.statements.is_empty() {
        "-- Nothing to do.".to_string()
    } else {
        script.text()
    };
    let text = ui::memo(app, f, f, Align::Client, &body);
    if let Some(c) = app.control_mut(text) {
        c.ctl_mut().set_font(Font {
            name: "Consolas".into(),
            size: 10,
            ..Font::default()
        });
    }
    let mut buttons: Vec<(&str, ModalResult, i32)> = Vec::new();
    if apply_to.is_some() && !script.statements.is_empty() {
        buttons.push(("&Apply", ModalResult::None, 90));
    }
    buttons.push(("&Copy", ModalResult::None, 80));
    buttons.push(("&Save As...", ModalResult::None, 100));
    buttons.push((
        if apply_to.is_some() {
            "Cancel"
        } else {
            "Close"
        },
        ModalResult::Cancel,
        90,
    ));
    let ids = ui::dialog_buttons(app, f, bar, &buttons);
    let dangerous = script.dangerous();
    let body_text = script.text();
    for (id, (caption, _, _)) in ids.iter().zip(buttons.iter()) {
        let id = *id;
        let form = f;
        let body_text = body_text.clone();
        let caption = caption.to_string();
        ui::on_click(app, id, move |app| match caption.as_str() {
            "&Apply" => {
                let go = !dangerous
                    || app.message_dlg(
                        "Final Forge",
                        "This script deletes data (see the DANGER lines). It cannot be undone once it is committed.\n\nRun it?",
                        MsgDlgType::Warning,
                        MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                    ) == ModalResult::Yes;
                if go && let Some(frm) = app.get_mut::<ccl::forms::Form>(form) {
                    frm.form.set_modal_result(ModalResult::Ok);
                }
            }
            "&Copy" => app.set_clipboard_text(&body_text),
            "&Save As..." => save_as(app, &body_text),
            // Cancel and Close only carry their modal result: the dialog closes without a Save dialog.
            _ => {}
        });
    }
    app.sync();
    let r = app.show_modal(f);
    app.destroy(f);
    if r == ModalResult::Ok {
        Choice::Apply
    } else {
        Choice::Cancel
    }
}

fn save_as(app: &mut App, text: &str) {
    let mut name = "script.sql".to_string();
    if ccl::dialogs::prompt_for_file_name(
        app,
        &mut name,
        "SQL script (*.sql)|*.sql|All files (*.*)|*.*",
        "sql",
        "Save Script",
        "",
        true,
    ) && let Err(e) = std::fs::write(&name, text)
    {
        app.show_message(&format!("{name} could not be written: {e}"));
    }
}

/// How a run ended.
#[derive(Clone, Debug, PartialEq)]
pub struct RunReport {
    pub executed: usize,
    /// The script ran through (and was committed).
    pub done: bool,
    /// The statement that failed and what the database said.
    pub failed: Option<(String, String)>,
    /// A failed script was rolled back: nothing it did is left.
    pub rolled_back: bool,
    /// The statements ran in one transaction (the database's DDL is transactional).
    pub transactional: bool,
}

/// Runs `script` on a new connection of `spec`.  Transactional DDL (SQLite, PostgreSQL,
/// DuckDB) runs in one transaction that a failure rolls back; the others commit statement by
/// statement and the report says so.  SQLite's `PRAGMA foreign_keys` run outside it: a script
/// that turns the keys off (a table rebuild) is checked for rows it orphaned before it is
/// committed, and the setting is then put back to what it was.
pub fn run(
    app: &mut App,
    spec: &ConnectionSpec,
    d: Dialect,
    script: &Script,
) -> Result<RunReport, String> {
    let conn = spec.make(app)?;
    let r = run_on(app, conn, d, script);
    let _ = transaction::disconnect(app, conn);
    app.destroy(conn);
    r
}

/// [`run`] on a connection that exists.
pub fn run_on(
    app: &mut App,
    conn: ComponentId,
    d: Dialect,
    script: &Script,
) -> Result<RunReport, String> {
    transaction::connect(app, conn)?;
    let tx = ddl::transactional_ddl(d);
    let mut report = RunReport {
        executed: 0,
        done: false,
        failed: None,
        rolled_back: false,
        transactional: tx,
    };
    let (before, body): (Vec<&String>, Vec<&String>) = script
        .statements
        .iter()
        .partition(|s| ddl::is_pragma(s) && s.to_ascii_uppercase().contains("=OFF"));
    let keys = if before.iter().any(|s| is_key_pragma(s)) {
        Some(KeyCheck::before(app, conn)?)
    } else {
        None
    };
    for s in &before {
        transaction::exec_sql(app, conn, s)?;
    }
    if tx && let Err(e) = transaction::start_transaction(app, conn) {
        if let Some(k) = &keys {
            k.restore(app, conn);
        }
        return Err(e);
    }
    let mut after: Vec<&String> = Vec::new();
    for s in &body {
        if ddl::is_pragma(s) {
            after.push(s);
            continue;
        }
        match transaction::exec_sql(app, conn, s) {
            Ok(_) => report.executed += 1,
            Err(e) => {
                report.failed = Some(((*s).clone(), e));
                if tx {
                    report.rolled_back = transaction::rollback(app, conn, false).is_ok();
                }
                break;
            }
        }
    }
    if report.failed.is_none() && tx {
        let end = match keys.as_ref().map_or(Ok(()), |k| k.check(app, conn)) {
            Ok(()) => transaction::commit(app, conn, false).map_err(|e| ("COMMIT".to_string(), e)),
            Err(e) => Err((KEY_CHECK.to_string(), e)),
        };
        if let Err(failed) = end {
            report.failed = Some(failed);
            report.rolled_back = transaction::rollback(app, conn, false).is_ok();
        }
    }
    report.done = report.failed.is_none();
    if report.done {
        for s in after.iter().filter(|s| keys.is_none() || !is_key_pragma(s)) {
            let _ = transaction::exec_sql(app, conn, s);
        }
    }
    if let Some(k) = &keys {
        k.restore(app, conn);
    }
    Ok(report)
}

const KEY_CHECK: &str = "PRAGMA foreign_key_check";

fn is_key_pragma(stmt: &str) -> bool {
    ddl::is_pragma(stmt) && stmt.to_ascii_uppercase().contains("FOREIGN_KEYS")
}

/// A SQLite connection's foreign keys as they were before a script turned them off.
struct KeyCheck {
    on: bool,
    /// The rows without their parent, or why they could not be listed.
    orphans: Result<Vec<Orphan>, String>,
}

/// A row of `PRAGMA foreign_key_check`.
struct Orphan {
    table: String,
    /// Empty in a table without row ids.
    row: String,
    parent: String,
}

impl KeyCheck {
    fn before(app: &mut App, conn: ComponentId) -> Result<KeyCheck, String> {
        let on = pragma_rows(app, conn, "PRAGMA foreign_keys")?;
        Ok(KeyCheck {
            on: on.first().and_then(|r| r.first()).is_some_and(|v| v == "1"),
            orphans: orphans(app, conn),
        })
    }

    /// Fails when a table refers to missing rows of a parent more often than before the script,
    /// naming those rows.
    fn check(&self, app: &mut App, conn: ComponentId) -> Result<(), String> {
        const SHOWN: usize = 20;
        let now = match orphans(app, conn) {
            Ok(now) => now,
            // The keys could not be checked before either (a parent without a unique key).
            Err(_) if self.orphans.is_err() => return Ok(()),
            Err(e) => return Err(e),
        };
        let before = self.orphans.as_deref().unwrap_or_default();
        let count = |list: &[Orphan], o: &Orphan| {
            list.iter()
                .filter(|x| x.table == o.table && x.parent == o.parent)
                .count()
        };
        let mut grown: HashMap<(&str, &str), bool> = HashMap::new();
        let new: Vec<&Orphan> = now
            .iter()
            .filter(|o| {
                *grown
                    .entry((&o.table, &o.parent))
                    .or_insert_with(|| count(&now, o) > count(before, o))
            })
            .collect();
        if new.is_empty() {
            return Ok(());
        }
        let mut text = "rows would refer to rows that are not there:".to_string();
        for o in new.iter().take(SHOWN) {
            let row = if o.row.is_empty() { "?" } else { &o.row };
            text.push_str(&format!(
                "\n  {}, row {row}: no such row in {}",
                o.table, o.parent
            ));
        }
        if new.len() > SHOWN {
            text.push_str(&format!("\n  and {} more", new.len() - SHOWN));
        }
        Err(text)
    }

    fn restore(&self, app: &mut App, conn: ComponentId) {
        let on = if self.on { "ON" } else { "OFF" };
        let _ = transaction::exec_sql(app, conn, &format!("PRAGMA foreign_keys={on}"));
    }
}

fn orphans(app: &mut App, conn: ComponentId) -> Result<Vec<Orphan>, String> {
    let rows = pragma_rows(app, conn, KEY_CHECK)?;
    Ok(rows
        .into_iter()
        .filter_map(|r| {
            let mut r = r.into_iter();
            Some(Orphan {
                table: r.next()?,
                row: r.next()?,
                parent: r.next()?,
            })
        })
        .collect())
}

fn pragma_rows(app: &mut App, conn: ComponentId, sql: &str) -> Result<Vec<Vec<String>>, String> {
    let all = usize::MAX / 4;
    match run_statement(app, conn, DbEngine::Sqlite, sql, all, 0)? {
        Outcome::Rows(rs) => Ok(rs
            .rows
            .into_iter()
            .map(|r| r.into_iter().map(|c| c.text).collect())
            .collect()),
        Outcome::Done { .. } => Ok(Vec::new()),
    }
}

/// What to tell the user about a run.
pub fn report_text(r: &RunReport) -> String {
    match &r.failed {
        None if r.transactional => format!(
            "Done: {} statement(s) ran in one transaction and were committed.",
            r.executed
        ),
        None => format!(
            "Done: {} statement(s) ran, each committed as it ran (this database cannot roll DDL back).",
            r.executed
        ),
        Some((stmt, e)) => {
            let first = stmt.lines().next().unwrap_or(stmt);
            format!(
                "Statement {} failed: {e}\n\n{first}\n\n{}",
                r.executed + 1,
                if r.rolled_back {
                    "Everything the script did was rolled back."
                } else {
                    "The statements before it were already committed."
                }
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A connection to a new SQLite file made with `setup`.
    fn open(tag: &str, setup: &[&str]) -> (App, ComponentId, std::path::PathBuf) {
        let dir =
            std::env::temp_dir().join(format!("forge_script_run_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let spec = ConnectionSpec {
            engine: DbEngine::Sqlite,
            database: dir.join("t.db").display().to_string(),
            ..Default::default()
        };
        let mut app = App::headless();
        let conn = crate::sqlrun::run::connect(&mut app, &spec, false).expect("connects");
        for s in setup {
            transaction::exec_sql(&mut app, conn, s).unwrap_or_else(|e| panic!("{s}: {e}"));
        }
        (app, conn, dir)
    }

    fn one(app: &mut App, conn: ComponentId, sql: &str) -> String {
        match run_statement(app, conn, DbEngine::Sqlite, sql, 10, 0).unwrap() {
            Outcome::Rows(r) => r.rows[0][0].text.clone(),
            other => panic!("{other:?}"),
        }
    }

    const SHOP: [&str; 4] = [
        "CREATE TABLE parts (code text PRIMARY KEY)",
        "CREATE TABLE lines (id integer PRIMARY KEY, part text REFERENCES parts (code))",
        "INSERT INTO parts VALUES ('01'), ('2')",
        "INSERT INTO lines VALUES (10, '01'), (11, '2'), (12, NULL)",
    ];

    /// `parts` rebuilt with its codes read through `expr`.
    fn rebuild_parts(expr: &str) -> Script {
        Script {
            statements: vec![
                "PRAGMA foreign_keys=OFF".into(),
                "CREATE TABLE parts__new (code text PRIMARY KEY)".into(),
                format!("INSERT INTO parts__new (code) SELECT {expr} FROM parts"),
                "DROP TABLE parts".into(),
                "ALTER TABLE parts__new RENAME TO parts".into(),
                "PRAGMA foreign_keys=ON".into(),
            ],
            risks: vec![],
        }
    }

    #[test]
    fn a_rebuild_that_orphans_rows_is_rolled_back_and_names_them() {
        let (mut app, conn, dir) = open("orphans", &SHOP);
        transaction::exec_sql(&mut app, conn, "PRAGMA foreign_keys=ON").unwrap();
        let sc = rebuild_parts("CAST(code AS integer)");
        let r = run_on(&mut app, conn, Dialect::Sqlite, &sc).unwrap();
        assert!(!r.done && r.rolled_back, "{r:?}");
        let text = report_text(&r);
        assert!(
            text.contains("lines, row 10: no such row in parts"),
            "{text}"
        );
        assert!(
            !text.contains("row 11") && !text.contains("row 12"),
            "{text}"
        );
        assert_eq!(
            one(
                &mut app,
                conn,
                "SELECT count(*) FROM parts WHERE code = '01'"
            ),
            "1",
            "the table is as it was"
        );
        assert_eq!(one(&mut app, conn, "PRAGMA foreign_keys"), "1");
        // One that keeps the codes goes through.
        let r = run_on(&mut app, conn, Dialect::Sqlite, &rebuild_parts("code")).unwrap();
        assert!(r.done, "{}", report_text(&r));
        assert_eq!(one(&mut app, conn, "PRAGMA foreign_keys"), "1");
        crate::sqlrun::run::disconnect(&mut app, conn);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn keys_that_were_off_stay_off_and_orphans_from_before_do_not_count() {
        let (mut app, conn, dir) = open("keys_off", &[]);
        transaction::exec_sql(&mut app, conn, "PRAGMA foreign_keys=OFF").unwrap();
        for s in SHOP {
            transaction::exec_sql(&mut app, conn, s).unwrap();
        }
        transaction::exec_sql(&mut app, conn, "INSERT INTO lines VALUES (13, 'gone')").unwrap();
        let r = run_on(&mut app, conn, Dialect::Sqlite, &rebuild_parts("code")).unwrap();
        assert!(r.done, "{}", report_text(&r));
        assert_eq!(one(&mut app, conn, "PRAGMA foreign_keys"), "0");
        // A failed script leaves the setting alone too.
        let r = run_on(&mut app, conn, Dialect::Sqlite, &rebuild_parts("nope")).unwrap();
        assert!(!r.done && r.rolled_back, "{r:?}");
        assert_eq!(one(&mut app, conn, "PRAGMA foreign_keys"), "0");
        crate::sqlrun::run::disconnect(&mut app, conn);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_script_whose_commit_fails_is_rolled_back() {
        let (mut app, conn, dir) = open("commit", &SHOP);
        transaction::exec_sql(&mut app, conn, "PRAGMA foreign_keys=ON").unwrap();
        let sc = Script {
            statements: vec![
                "CREATE TABLE late (p text REFERENCES parts (code) DEFERRABLE INITIALLY DEFERRED)"
                    .into(),
                "INSERT INTO late VALUES ('gone')".into(),
            ],
            risks: vec![],
        };
        let r = run_on(&mut app, conn, Dialect::Sqlite, &sc).expect("a report");
        assert!(!r.done && r.rolled_back, "{r:?}");
        assert!(report_text(&r).contains("FOREIGN KEY"), "{r:?}");
        assert_eq!(transaction::transaction_depth(&app, conn), 0);
        crate::sqlrun::run::disconnect(&mut app, conn);
        let _ = std::fs::remove_dir_all(dir);
    }
}
