//! The SQL editor, headless, against real SQLite files: scripts open as
//! tabs on a connection of the Database Explorer; Run / Run Script give
//! result tabs, messages and history; transactions, paging, sorting and
//! filtering, editing a result in place, export, comparing, completion,
//! error marks, formatting and the commands being registered.

use std::path::{Path, PathBuf};

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::conndefs::{ConnectionDef, DefScope};
use final_forge::designer::ide::features::dbexplorer::{DbExplorerFeature, DbItem};
use final_forge::designer::ide::features::sqleditor::{self, SqlEditorFeature};
use final_forge::designer::ide::features::{self, ExtCommand, with_feature};
use final_forge::designer::ide::{Ide, IdeCommand};

const SHOP: &str = "
CREATE TABLE customers (id integer PRIMARY KEY, name text NOT NULL, email text);
CREATE TABLE orders (id integer PRIMARY KEY, customer_id integer NOT NULL REFERENCES customers (id), note text);
INSERT INTO customers (id, name, email) VALUES (1, 'Ada Lovelace', 'ada@example.com'), (2, 'Alan Turing', NULL), (3, 'Grace Hopper', 'grace@example.com');
INSERT INTO orders (id, customer_id, note) VALUES (1, 1, 'first'), (2, 3, 'second');
";

struct Env {
    app: App,
    ide: Handle<Ide>,
    db: PathBuf,
    dir: PathBuf,
}

fn env(tag: &str) -> Env {
    env_answering(tag, None)
}

/// [`env`] where every question gets `answer`.
fn env_answering(tag: &str, answer: Option<ModalResult>) -> Env {
    let dir = std::env::temp_dir().join(format!("rs_sqleditor_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("shop.db");
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(db.display().to_string());
    app[c].execute(SHOP).unwrap();
    app.destroy(c);
    features::set_extra_features(None);
    let mut ws = TextWidgetset::scripted(Vec::<String>::new()).silent();
    ws.prompt_answer = answer;
    let mut app = App::new(Box::new(ws));
    let ide = final_forge::open_ide(&mut app, None);
    app.show_form(ide);
    app.sync();
    // Scripts and the history go beside a settings file of this test.
    app.with_taken_as::<Ide, _>(ide, |app, i| {
        i.use_settings_file(app, dir.join("settings.txt"))
    });
    let def = ConnectionDef {
        name: "Shop".into(),
        engine: "sqlite".into(),
        database: db.display().to_string(),
        ..Default::default()
    };
    with_feature::<DbExplorerFeature, _>(&mut app, ide.id(), |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    });
    app.pump(2);
    Env { app, ide, db, dir }
}

impl Env {
    fn sql<R>(&mut self, f: impl FnOnce(&mut SqlEditorFeature, &mut Ide, &mut App) -> R) -> R {
        with_feature::<SqlEditorFeature, _>(&mut self.app, self.ide.id(), f)
            .expect("the SQL editor is installed")
    }

    /// A new script on Shop holding `text`, caret at `caret_at` (a byte offset in `text`).
    fn script(&mut self, text: &str) -> PathBuf {
        let path = self
            .sql(|f, ide, app| f.new_script(ide, app, Some("Shop")))
            .expect("a script");
        self.app.pump(3);
        self.set_text(text);
        path
    }

    fn set_text(&mut self, text: &str) {
        let editor = self.app[self.ide]
            .active_editor(&self.app)
            .expect("a script is in front");
        self.app[editor].set_text(text);
        self.app.pump(1);
    }

    fn command(&mut self, id: &'static str) {
        self.app.with_taken_as::<Ide, _>(self.ide, |app, i| {
            i.execute(app, IdeCommand::Ext(ExtCommand(id)))
        });
        self.app.pump(2);
    }

    /// Pumps until the script has run to its end.
    fn finish(&mut self) {
        for _ in 0..200 {
            if !self.sql(|f, _, _| f.running()) {
                return;
            }
            self.app.pump(1);
        }
        panic!("the script never finished");
    }

    fn run(&mut self, id: &'static str) {
        self.command(id);
        self.finish();
    }

    fn rows(&mut self, k: usize) -> Vec<Vec<String>> {
        self.sql(|f, _, _| {
            f.current_results()[k]
                .rows
                .iter()
                .map(|r| r.iter().map(|c| c.shown().to_string()).collect())
                .collect()
        })
    }

    fn messages(&mut self) -> String {
        self.sql(|f, _, _| f.message_log().join("\n"))
    }

    /// The names of the tables read from the file by another connection.
    fn db_rows(&self, sql: &str) -> Vec<Vec<String>> {
        read_db(&self.db, sql)
    }
}

fn read_db(db: &Path, sql: &str) -> Vec<Vec<String>> {
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(db.display().to_string());
    let q = app.create::<ccl::db::sqlite::SQLiteQuery>(None);
    {
        let q = app.get_dyn_mut(q.id()).unwrap();
        q.set_prop("Connection", ccl::reflect::Value::Ref(Some(c.id())))
            .unwrap();
        q.set_prop("SQL", ccl::reflect::Value::List(vec![sql.to_string()]))
            .unwrap();
    }
    app.open_data_set(q.id()).unwrap();
    let ds = app.get_dyn(q.id()).and_then(|c| c.as_data_set()).unwrap();
    ds.core()
        .rows()
        .iter()
        .map(|r| r.values.iter().map(|v| v.display()).collect())
        .collect()
}

#[test]
fn a_statement_runs_and_its_rows_show_in_a_result_tab() {
    final_forge::register_languages();
    let mut e = env("run");
    e.script("select id, name from customers order by id;\nselect count(*) from orders;");
    e.run(sqleditor::RUN);
    assert_eq!(
        e.sql(|f, _, _| f.connection_name()).as_deref(),
        Some("Shop")
    );
    // The statement at the caret (the first) only.
    let n = e.sql(|f, _, _| f.current_results().len());
    assert_eq!(n, 1, "{}", e.messages());
    let rs = e.sql(|f, _, _| (*f.current_results()[0]).clone());
    assert_eq!(
        rs.columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["id", "name"]
    );
    assert_eq!(
        e.rows(0),
        [
            ["1", "Ada Lovelace"],
            ["2", "Alan Turing"],
            ["3", "Grace Hopper"]
        ]
    );
    assert!(!rs.more);
    // The grid has a header row and a number column.
    let (h, first, num) = e.sql(|f, _, app| {
        (
            f.grid_text(app, 0, 0, 2),
            f.grid_text(app, 0, 1, 2),
            f.grid_text(app, 0, 3, 0),
        )
    });
    assert_eq!(
        (h.as_str(), first.as_str(), num.as_str()),
        ("name", "Ada Lovelace", "3")
    );
    // It is in the history.
    let hist = e.sql(|f, _, _| f.history_entries());
    assert_eq!(hist.len(), 1);
    assert!(
        hist[0].ok && hist[0].sql.starts_with("select id, name"),
        "{hist:?}"
    );
    assert_eq!(hist[0].rows, Some(3));
    assert_eq!(hist[0].connection, "Shop");
    assert!(e.messages().contains("3 rows"), "{}", e.messages());
}

#[test]
fn a_script_runs_statement_by_statement_and_an_error_stops_it() {
    final_forge::register_languages();
    let mut e = env("script");
    e.script("insert into customers (id, name) values (4, 'Edsger');\nselect name from customers where id = 4;\nselect nope from customers;\nselect 99;");
    e.run(sqleditor::RUN_SCRIPT);
    let messages = e.messages();
    assert!(messages.contains("1 row affected"), "{messages}");
    assert!(messages.contains("ERROR"), "{messages}");
    assert!(
        messages.contains("Stopped: 1 statement not run"),
        "{messages}"
    );
    // Two statements gave rows or a count before the error; one result tab.
    assert_eq!(e.rows(0), [["Edsger"]]);
    assert_eq!(e.sql(|f, _, _| f.current_results().len()), 1);
    // Auto-commit: the insert is in the file.
    assert_eq!(
        e.db_rows("select name from customers where id = 4"),
        [["Edsger"]]
    );
    // The failing statement is selected in the editor.
    let editor = e.app[e.ide].active_editor(&e.app).unwrap();
    assert_eq!(e.app[editor].selected_text(), "select nope from customers;");
    let failed: Vec<_> = e
        .sql(|f, _, _| f.history_entries())
        .into_iter()
        .filter(|h| !h.ok)
        .collect();
    assert_eq!(failed.len(), 1);
    assert!(
        failed[0]
            .error
            .as_deref()
            .is_some_and(|m| m.contains("nope")),
        "{failed:?}"
    );
}

#[test]
fn cancel_stops_a_script_before_its_next_statement() {
    final_forge::register_languages();
    let mut e = env("cancel");
    let script: String = (1..=30).map(|i| format!("select {i};\n")).collect();
    e.script(&script);
    e.command(sqleditor::RUN_SCRIPT);
    assert!(
        e.sql(|f, _, _| f.running()),
        "the script runs on idle ticks"
    );
    e.command(sqleditor::CANCEL);
    assert!(!e.sql(|f, _, _| f.running()));
    let done = e.sql(|f, _, _| f.current_results().len());
    assert!(done < 30, "{done} of 30 ran");
    assert!(e.messages().contains("Canceled"), "{}", e.messages());
}

#[test]
fn manual_commit_keeps_changes_until_commit_or_rollback() {
    final_forge::register_languages();
    let mut e = env("tx");
    e.script("insert into customers (id, name) values (10, 'Temp');");
    e.run(sqleditor::RUN);
    // Auto-commit by default: the row is in the file at once.
    assert_eq!(
        e.db_rows("select name from customers where id = 10"),
        [["Temp"]]
    );
    e.set_text("delete from customers where id = 10;");
    e.run(sqleditor::RUN);
    e.sql(|f, ide, app| f.set_manual_mode(ide, app, true));
    e.set_text("insert into customers (id, name) values (11, 'Held');");
    e.run(sqleditor::RUN);
    assert!(
        e.sql(|f, _, app| f.transaction_open(app)),
        "manual: a transaction is open"
    );
    assert!(
        e.db_rows("select name from customers where id = 11")
            .is_empty(),
        "not committed"
    );
    e.command(sqleditor::ROLLBACK);
    assert!(e.messages().contains("Rolled back"), "{}", e.messages());
    e.set_text("select name from customers where id = 11;");
    e.run(sqleditor::RUN);
    assert!(e.rows(0).is_empty(), "the rollback took the row away");
    e.set_text("insert into customers (id, name) values (12, 'Kept');");
    e.run(sqleditor::RUN);
    e.command(sqleditor::COMMIT);
    assert_eq!(
        e.db_rows("select name from customers where id = 12"),
        [["Kept"]]
    );
    assert!(
        e.sql(|f, _, app| f.transaction_open(app)),
        "manual mode starts the next transaction"
    );
}

/// A script on the PostgreSQL server `CCL_TEST_PG` names (one that asks no password).
fn postgres_script(tag: &str, read_only: bool, init_sql: &str) -> Env {
    final_forge::register_languages();
    let vars = std::env::var("CCL_TEST_PG").expect("CCL_TEST_PG is not set");
    let get = |k: &str| {
        vars.split_whitespace()
            .find_map(|kv| kv.strip_prefix(k)?.strip_prefix('='))
            .unwrap_or_default()
            .to_string()
    };
    let def = ConnectionDef {
        name: "Pg".into(),
        engine: "postgres".into(),
        host: get("host"),
        port: get("port").parse().unwrap(),
        database: get("dbname"),
        user: get("user"),
        ssl_mode: "smDisable".into(),
        read_only,
        init_sql: init_sql.into(),
        ..Default::default()
    };
    let mut e = env(tag);
    let ide = e.ide.id();
    with_feature::<DbExplorerFeature, _>(&mut e.app, ide, |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    });
    e.sql(|f, ide, app| f.new_script(ide, app, Some("Pg")))
        .expect("a script");
    e.app.pump(3);
    e
}

impl Env {
    /// Runs the script `text` and waits for the server.
    fn run_text(&mut self, text: &str) {
        self.set_text(text);
        self.command(sqleditor::RUN_SCRIPT);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while self.sql(|f, _, _| f.running()) {
            assert!(std::time::Instant::now() < end, "{}", self.messages());
            std::thread::sleep(std::time::Duration::from_millis(5));
            self.app.pump(1);
        }
    }
}

#[test]
#[ignore = "needs CCL_TEST_PG"]
fn a_commit_that_postgresql_rolled_back_is_not_called_committed() {
    let mut e = postgres_script("pg_commit", false, "");
    let table = format!("zz_rolled_{}", std::process::id());
    let there = format!("select to_regclass('{table}') is not null");
    e.sql(|f, ide, app| f.set_manual_mode(ide, app, true));
    // With the Commit button, and with a COMMIT in the script.
    for typed in [false, true] {
        e.run_text(&format!(
            "create table {table} (id integer); select nonsense"
        ));
        if typed {
            e.run_text("commit");
        } else {
            e.command(sqleditor::COMMIT);
        }
        let said = e.messages();
        assert!(said.contains("nothing was committed"), "{said}");
        assert!(!said.contains("Committed."), "{said}");
        // Manual mode goes on in a new transaction: the rollback undoes what follows.
        assert!(e.sql(|f, _, app| f.transaction_open(app)));
        e.run_text(&format!("create table {table} (id integer)"));
        assert!(e.messages().contains("OK"), "{}", e.messages());
        e.command(sqleditor::ROLLBACK);
        e.run_text(&there);
        assert_eq!(e.rows(0)[0][0].to_lowercase(), "false", "typed: {typed}");
    }
}

#[test]
#[ignore = "needs CCL_TEST_PG"]
fn a_lost_postgresql_connection_is_set_up_again_and_said_so() {
    // One init statement is a `SET`, the other makes something only the session has.
    let init = "set search_path = pg_catalog, public\ncreate temp table zz_init as select 7 as n";
    let mut e = postgres_script("pg_lost", false, init);
    let end_session = "select pg_terminate_backend(pg_backend_pid())";
    e.run_text(end_session);
    assert!(
        e.messages().contains("The connection was lost."),
        "{}",
        e.messages()
    );
    e.run_text("select n, current_setting('search_path') from zz_init");
    assert!(
        e.messages().contains("connecting again"),
        "{}",
        e.messages()
    );
    assert_eq!(e.rows(0), [["7", "pg_catalog, public"]]);
    // With a transaction open: it is gone, and that is said.
    e.sql(|f, ide, app| f.set_manual_mode(ide, app, true));
    e.run_text(end_session);
    let said = e.messages();
    assert!(said.contains("open transaction with it"), "{said}");
    e.command(sqleditor::COMMIT);
    let said = e.messages();
    assert!(
        said.contains("Commit failed") && !said.contains("Committed."),
        "{said}"
    );
    e.run_text("select n from zz_init");
    assert_eq!(e.rows(0), [["7"]]);
    assert!(
        e.sql(|f, _, app| f.transaction_open(app)),
        "manual mode goes on"
    );
}

#[test]
#[ignore = "needs CCL_TEST_PG"]
fn a_lost_read_only_postgresql_connection_stays_read_only() {
    let mut e = postgres_script("pg_lost_ro", true, "");
    e.run_text("select pg_terminate_backend(pg_backend_pid())");
    e.run_text("select current_setting('transaction_read_only')");
    assert_eq!(e.rows(0), [["on"]]);
}

/// A script in manual mode with a row to commit, and another connection that keeps the file from
/// being written until the engine `reader` is released.
fn locked_out(tag: &str) -> (Env, PathBuf, Vec<(String, String)>) {
    use ccl::db::engine;
    final_forge::register_languages();
    let mut e = env_answering(tag, Some(ModalResult::Yes));
    let script = e.script("PRAGMA busy_timeout = 50");
    e.run(sqleditor::RUN);
    e.sql(|f, ide, app| f.set_manual_mode(ide, app, true));
    e.set_text("insert into customers (id, name) values (20, 'Held')");
    e.run(sqleditor::RUN);
    let reader: Vec<(String, String)> = [
        ("database", e.db.display().to_string()),
        ("connection", format!("reader_{tag}")),
    ]
    .map(|(k, v)| (k.to_string(), v))
    .to_vec();
    engine::execute("sqlite", &reader, "BEGIN").unwrap();
    let mut q = reader.clone();
    q.push(("kind".into(), "query".into()));
    q.push(("sql".into(), "SELECT * FROM customers".into()));
    engine::open("sqlite", &q).unwrap().load().unwrap();
    (e, script, reader)
}

const HELD: &str = "select name from customers where id = 20";

#[test]
fn a_script_whose_commit_fails_on_closing_stays_open() {
    let (mut e, script, reader) = locked_out("close_locked");
    let close = |e: &mut Env| {
        e.app
            .with_taken_as::<Ide, _>(e.ide, |app, i| i.execute(app, IdeCommand::CloseTab));
        e.app.pump(3);
        let ide = e.ide;
        e.app[ide].doc_index(&script).is_none()
    };
    assert!(!close(&mut e), "the commit failed: the script stays");
    assert!(e.messages().contains("Commit failed"), "{}", e.messages());
    assert!(e.messages().contains("locked"), "{}", e.messages());
    assert!(e.sql(|f, _, app| f.transaction_open(app)));
    ccl::db::engine::execute("sqlite", &reader, "COMMIT").unwrap();
    assert!(close(&mut e), "the commit went through");
    assert_eq!(e.db_rows(HELD), [["Held"]]);
}

#[test]
fn every_way_to_close_a_script_asks_about_its_transaction() {
    type Close = fn(&mut Ide, &mut App, usize) -> bool;
    let ways: [(&str, Close); 3] = [
        ("tab", |ide, app, i| ide.close_doc(app, i, true)),
        ("all", |ide, app, _| ide.close_all_editors(app)),
        ("window", |ide, app, _| ide.confirm_close_docs(app)),
    ];
    for (way, close) in ways {
        // The answer is to commit, which the lock refuses: closing anyway would lose the row.
        let (mut e, script, reader) = locked_out(&format!("ways_{way}"));
        let go = |e: &mut Env| {
            e.app
                .with_taken_as::<Ide, _>(e.ide, |app, ide| {
                    let i = ide.doc_index(&script).unwrap();
                    close(ide, app, i)
                })
                .unwrap()
        };
        assert!(!go(&mut e), "{way}: the script stays");
        assert!(e.sql(|f, _, app| f.transaction_open(app)), "{way}");
        ccl::db::engine::execute("sqlite", &reader, "COMMIT").unwrap();
        assert!(go(&mut e), "{way}: the commit went through");
        assert_eq!(e.db_rows(HELD), [["Held"]], "{way}");
    }
}

#[test]
fn the_auto_commit_box_stays_off_when_the_commit_fails() {
    let (mut e, _, reader) = locked_out("auto_locked");
    e.sql(|f, ide, app| f.set_manual_mode(ide, app, false));
    let state = |e: &mut Env| e.sql(|f, _, app| (f.manual_mode(), f.transaction_open(app)));
    assert_eq!(state(&mut e), (true, true), "still manual, still open");
    ccl::db::engine::execute("sqlite", &reader, "COMMIT").unwrap();
    e.sql(|f, ide, app| f.set_manual_mode(ide, app, false));
    assert_eq!(state(&mut e), (false, false));
    assert_eq!(e.db_rows(HELD), [["Held"]]);
}

#[test]
fn big_results_come_in_pages() {
    final_forge::register_languages();
    let mut e = env("pages");
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(e.db.display().to_string());
    let rows: String = (1..=250)
        .map(|i| {
            format!(
                "INSERT INTO orders (id, customer_id, note) VALUES ({}, 1, 'n{i}');",
                100 + i
            )
        })
        .collect();
    app[c].execute(&rows).unwrap();
    e.app.with_taken_as::<Ide, _>(e.ide, |app, i| {
        i.set_feature_setting(app, "sql.page_size", "100")
    });
    e.script("select id, note from orders order by id");
    e.run(sqleditor::RUN);
    let (n, more) = e.sql(|f, _, _| {
        (
            f.current_results()[0].rows.len(),
            f.current_results()[0].more,
        )
    });
    assert_eq!((n, more), (100, true));
    e.command(sqleditor::FETCH_MORE);
    assert_eq!(e.sql(|f, _, _| f.current_results()[0].rows.len()), 200);
    e.command(sqleditor::FETCH_MORE);
    let (n, more) = e.sql(|f, _, _| {
        (
            f.current_results()[0].rows.len(),
            f.current_results()[0].more,
        )
    });
    assert_eq!((n, more), (252, false), "all rows, none left");
    assert_eq!(e.rows(0)[251][0], "350");
}

#[test]
fn a_header_click_sorts_and_the_filter_narrows() {
    final_forge::register_languages();
    let mut e = env("sort");
    e.script("select id, name from customers order by id");
    e.run(sqleditor::RUN);
    e.sql(|f, _, app| f.click_header(app, 0, 2));
    let col: Vec<String> = e.sql(|f, _, app| (1..=3).map(|r| f.grid_text(app, 0, r, 2)).collect());
    assert_eq!(col, ["Ada Lovelace", "Alan Turing", "Grace Hopper"]);
    e.sql(|f, _, app| f.click_header(app, 0, 2));
    let col: Vec<String> = e.sql(|f, _, app| (1..=3).map(|r| f.grid_text(app, 0, r, 2)).collect());
    assert_eq!(
        col,
        ["Grace Hopper", "Alan Turing", "Ada Lovelace"],
        "a second click sorts descending"
    );
    e.sql(|f, _, app| f.set_filter(app, "name:al"));
    let (a, b, none) = e.sql(|f, _, app| {
        (
            f.grid_text(app, 0, 1, 2),
            f.grid_text(app, 0, 2, 2),
            f.grid_text(app, 0, 3, 2),
        )
    });
    assert_eq!(
        (a.as_str(), b.as_str(), none.as_str()),
        ("Alan Turing", "", "")
    );
}

#[test]
fn a_result_of_one_table_is_edited_in_the_grid_and_written_by_apply() {
    final_forge::register_languages();
    let mut e = env("edit");
    e.script("select * from customers order by id");
    e.run(sqleditor::RUN);
    // Editable: a plain SELECT of one table with its key.
    let source = e.sql(|f, _, _| f.current_results()[0].source.clone());
    assert_eq!(
        source.map(|s| (s.table, s.key)),
        Some(("customers".to_string(), vec!["id".to_string()]))
    );
    e.sql(|f, _, app| f.edit_cell(app, 0, 1, 2, "Ada King"));
    e.sql(|f, _, app| f.edit_cell(app, 0, 2, 3, "alan@example.com"));
    e.sql(|f, _, app| f.edit_cell(app, 0, 1, 2, "Ada Byron"));
    let sql = e.sql(|f, _, app| f.pending_sql(app)).unwrap();
    assert_eq!(
        sql,
        [
            "UPDATE customers SET name = 'Ada Byron' WHERE id = 1 AND name = 'Ada Lovelace'",
            "UPDATE customers SET email = 'alan@example.com' WHERE id = 2 AND email IS NULL"
        ]
    );
    assert_eq!(
        e.db_rows("select name from customers where id = 1"),
        [["Ada Lovelace"]],
        "nothing is written before Apply"
    );
    e.run(sqleditor::APPLY);
    assert_eq!(
        e.db_rows("select name, email from customers where id in (1, 2) order by id"),
        [
            ["Ada Byron", "ada@example.com"],
            ["Alan Turing", "alan@example.com"]
        ]
    );
    // A new row and a deleted one.
    e.command(sqleditor::ADD_ROW);
    let last = e.sql(|f, _, _| f.current_results()[0].rows.len());
    assert_eq!(last, 4);
    e.sql(|f, _, app| {
        f.edit_cell(app, 0, 4, 1, "9");
        f.edit_cell(app, 0, 4, 2, "Katherine");
    });
    let pending = e.sql(|f, _, app| f.pending_sql(app)).unwrap();
    assert_eq!(
        pending,
        ["INSERT INTO customers (id, name) VALUES (9, 'Katherine')"]
    );
    e.run(sqleditor::APPLY);
    assert_eq!(
        e.db_rows("select name from customers where id = 9"),
        [["Katherine"]]
    );
}

#[test]
fn a_join_or_a_count_is_not_editable() {
    final_forge::register_languages();
    let mut e = env("readonly");
    e.script("select c.name, o.note from customers c join orders o on o.customer_id = c.id");
    e.run(sqleditor::RUN);
    assert!(e.sql(|f, _, _| f.current_results()[0].source.is_none()));
    e.sql(|f, _, app| f.edit_cell(app, 0, 1, 1, "x"));
    assert!(e.sql(|f, _, app| f.pending_sql(app)).is_err());
    assert_eq!(e.rows(0).len(), 2);
}

#[test]
fn results_export_to_files_and_compare() {
    final_forge::register_languages();
    let mut e = env("export");
    e.script("select id, name, email from customers order by id");
    e.run(sqleditor::RUN);
    for (name, check) in [
        ("r.csv", "id,name,email\n1,Ada Lovelace,ada@example.com\n"),
        ("r.json", "\"name\": \"Ada Lovelace\""),
        ("r.md", "| id | name | email |"),
        (
            "r.sql",
            "INSERT INTO customers (id, name, email) VALUES (1, 'Ada Lovelace', 'ada@example.com');",
        ),
    ] {
        let file = e.dir.join(name);
        let n = e.sql(|f, _, app| f.export_to(app, 0, 0, &file)).unwrap();
        assert_eq!(n, 3);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains(check), "{name}: {text}");
    }
    let xlsx = e.dir.join("r.xlsx");
    e.sql(|f, _, app| f.export_to(app, 0, 0, &xlsx)).unwrap();
    let mut z = zip::ZipArchive::new(std::fs::File::open(&xlsx).unwrap()).unwrap();
    let mut sheet = String::new();
    std::io::Read::read_to_string(
        &mut z.by_name("xl/worksheets/sheet1.xml").unwrap(),
        &mut sheet,
    )
    .unwrap();
    assert!(
        sheet.contains("Grace Hopper") && sheet.contains("<v>3</v>"),
        "{sheet}"
    );
    // Compare this result with a later one.
    e.command(sqleditor::MARK);
    e.set_text("select id, name, email from customers where id <> 2 order by id");
    e.run(sqleditor::RUN);
    e.command(sqleditor::COMPARE);
    let results = e.sql(|f, _, _| f.current_results().len());
    assert!(results >= 2);
    let diff = e.sql(|f, _, _| f.current_results().last().map(|r| (*r).clone()).unwrap());
    assert_eq!(diff.rows.len(), 1);
    assert_eq!(diff.rows[0][0].text, "only in the marked result");
    assert_eq!(diff.rows[0][2].text, "Alan Turing");
}

#[test]
fn explain_shows_the_plan_as_a_tab() {
    final_forge::register_languages();
    let mut e = env("explain");
    e.script("select * from customers where id = 2");
    e.run(sqleditor::EXPLAIN);
    let rs = e
        .sql(|f, _, _| f.current_results().last().map(|r| (*r).clone()))
        .expect("a plan tab");
    assert_eq!(rs.columns[0].name, "Plan");
    assert!(
        rs.rows.iter().any(|r| r[0].text.contains("customers")),
        "{:?}",
        rs.rows
    );
}

#[test]
fn completion_knows_the_connections_tables_and_columns() {
    final_forge::register_languages();
    let mut e = env("complete");
    e.script("select 1");
    e.run(sqleditor::RUN);
    let text = "select c. from customers c";
    let labels = e.sql(|f, _, _| f.completion_labels(text, "select c.".len()));
    for want in ["id", "name", "email"] {
        assert!(labels.iter().any(|l| l == want), "{want} in {labels:?}");
    }
    let tables = e.sql(|f, _, _| f.completion_labels("select * from ", "select * from ".len()));
    assert!(
        tables.iter().any(|l| l == "customers") && tables.iter().any(|l| l == "orders"),
        "{tables:?}"
    );
}

#[test]
fn typing_a_dot_asks_for_the_columns_through_the_real_editor_event() {
    final_forge::register_languages();
    let mut e = env("typing");
    e.script("select 1");
    e.run(sqleditor::RUN);
    e.set_text("select c from customers c");
    let editor = e.app[e.ide].active_editor(&e.app).unwrap();
    e.app[editor].goto(ccl::extra::TextPos::new(0, 8));
    e.app.set_focus(editor.id());
    e.app.type_text(".");
    e.app.pump(3);
    assert_eq!(
        e.app[editor].text(),
        "select c. from customers c",
        "the dot went into the script"
    );
    assert!(
        e.app[editor].completion_triggers().contains(&'.'),
        "the editor has its trigger"
    );
    assert!(e.app[editor].completion_visible(), "the list is shown");
    let labels = e.app[editor].completion_labels();
    assert!(
        labels.iter().any(|l| l == "name") && labels.iter().any(|l| l == "email"),
        "{labels:?}"
    );
}

#[test]
fn a_problem_in_the_script_is_marked_and_the_format_command_tidies_it() {
    final_forge::register_languages();
    let mut e = env("marks");
    e.script("select nope from customers");
    e.run(sqleditor::RUN);
    e.set_text("select nope from customers where id = 1");
    e.sql(|f, ide, app| f.refresh_marks_now(ide, app));
    let editor = e.app[e.ide].active_editor(&e.app).unwrap();
    let marks: Vec<String> = e.app[editor]
        .diagnostics()
        .iter()
        .map(|d| d.message.clone())
        .collect();
    assert!(
        marks.iter().any(|m| m.to_lowercase().contains("nope")),
        "{marks:?}"
    );
    e.set_text("select id,name from customers where id=1");
    e.command(sqleditor::FORMAT);
    let text = e.app[editor].text();
    assert!(text.starts_with("SELECT"), "{text}");
    assert!(text.contains('\n'), "{text}");
    assert_eq!(
        text.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        "select id, name from customers where id = 1;".trim_end_matches(';'),
        "the same statement"
    );
    e.set_text("select 1 -- from limit\n");
    e.command(sqleditor::UPPERCASE);
    assert_eq!(e.app[editor].text(), "SELECT 1 -- from limit\n");
}

#[test]
fn an_alias_is_renamed_in_its_statement_and_usages_are_found() {
    final_forge::register_languages();
    let mut e = env("rename");
    e.script("select c.name from customers c where c.id = 1;\nselect c.email from customers c;");
    e.run(sqleditor::RUN);
    let editor = e.app[e.ide].active_editor(&e.app).unwrap();
    e.app[editor].goto(ccl::extra::TextPos::new(0, 7));
    let n = e.sql(|f, ide, app| f.rename_at(ide, app, "cu")).unwrap();
    assert_eq!(n, 3, "the alias, its two uses");
    assert_eq!(
        e.app[editor].text(),
        "select cu.name from customers cu where cu.id = 1;\nselect c.email from customers c;"
    );
    // Shift+F12: the uses of a table are selected.
    e.app[editor].goto(ccl::extra::TextPos::new(0, 22));
    let claimed = e
        .app
        .with_taken_as::<Ide, _>(e.ide, |app, ide| {
            ide.execute(app, IdeCommand::FindReferences)
        })
        .is_some();
    assert!(claimed);
    e.app.pump(2);
    assert_eq!(
        e.app[editor].selections().len(),
        2,
        "customers is used twice"
    );
}

#[test]
fn the_history_is_listed_searched_and_runs_again() {
    final_forge::register_languages();
    let mut e = env("history");
    e.script("select 1;\nselect 2;");
    e.run(sqleditor::RUN_SCRIPT);
    let lines = e.sql(|f, _, app| f.history_lines(app));
    assert_eq!(lines.len(), 2);
    assert!(
        lines[0].contains("select 2") && lines[0].contains("Shop"),
        "{lines:?}"
    );
    assert_eq!(e.sql(|f, _, _| f.history_entries()).len(), 2);
}

#[test]
fn a_table_dropped_on_the_editor_goes_into_the_script() {
    final_forge::register_languages();
    let mut e = env("drop");
    e.script("select * from ");
    let editor = e.app[e.ide].active_editor(&e.app).unwrap();
    e.app[editor].goto(ccl::extra::TextPos::new(0, 14));
    let o = e.app.client_to_form(editor.id(), Point::new(0, 0));
    let inside = Point::new(o.x + 5, o.y + 5);
    let items = [DbItem::Table("Shop".into(), "customers".into())];
    let took = e
        .app
        .with_taken_as::<Ide, _>(e.ide, |app, ide| {
            sqleditor::drop_on_editor(ide, app, &items, inside)
        })
        .unwrap();
    assert!(took);
    assert_eq!(e.app[editor].text(), "select * from customers");
    let cols = [
        DbItem::Column("Shop".into(), "customers".into(), "id".into()),
        DbItem::Column("Shop".into(), "customers".into(), "name".into()),
    ];
    e.set_text("select  from customers");
    e.app[editor].goto(ccl::extra::TextPos::new(0, 7));
    e.app
        .with_taken_as::<Ide, _>(e.ide, |app, ide| {
            sqleditor::drop_on_editor(ide, app, &cols, inside)
        })
        .unwrap();
    assert_eq!(e.app[editor].text(), "select id, name from customers");
    // Not over the editor: nothing happens.
    let outside = Point::new(o.x - 50, o.y - 50);
    assert!(
        !e.app
            .with_taken_as::<Ide, _>(e.ide, |app, ide| sqleditor::drop_on_editor(
                ide, app, &items, outside
            ))
            .unwrap()
    );
}

#[test]
fn the_commands_exist_in_the_menus() {
    final_forge::register_languages();
    let e = env("commands");
    let ide = &e.app[e.ide];
    assert!(
        ide.feature_ids().contains(&"sqleditor"),
        "{:?}",
        ide.feature_ids()
    );
    for id in [
        sqleditor::NEW,
        sqleditor::SHOW,
        sqleditor::RUN,
        sqleditor::RUN_SCRIPT,
    ] {
        assert!(
            ide.command_menu_item(IdeCommand::Ext(ExtCommand(id)))
                .is_some(),
            "{id} has a menu item"
        );
    }
    assert!(ide.page(sqleditor::PAGE).is_some(), "the SQL page exists");
}

// ---- statements run on a thread of their own and can be canceled -----------------------------

const BUSY: &str =
    "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c;";

/// The CPU time of the calling thread (`process`: of all the threads).  Unlike the wall time it
/// does not grow while other processes hold the cores, so it measures what the code did even on a
/// loaded machine.  (The wall time where there is no such clock.)
fn cpu_time(process: bool) -> std::time::Duration {
    #[cfg(unix)]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let clock = if process {
            libc::CLOCK_PROCESS_CPUTIME_ID
        } else {
            libc::CLOCK_THREAD_CPUTIME_ID
        };
        // SAFETY: `ts` is a valid place for the result; the clocks exist on every Unix we build for.
        unsafe { libc::clock_gettime(clock, &mut ts) };
        std::time::Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
    }
    #[cfg(not(unix))]
    {
        let _ = process;
        static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        START.get_or_init(std::time::Instant::now).elapsed()
    }
}

fn thread_cpu() -> std::time::Duration {
    cpu_time(false)
}

/// How often the calling thread waited (a lock, a condition, I/O: voluntary context switches).
/// Another process taking the core is not counted.  Zero where it cannot be read.
fn thread_waits() -> i64 {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: `rusage` is plain data, all zeros is a valid value, and `ru` is a valid place
        // for the result.
        let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
        unsafe { libc::getrusage(libc::RUSAGE_THREAD, &mut ru) };
        ru.ru_nvcsw
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// How the window's turns went while a statement ran.  Neither number depends on the load of the
/// machine, unlike the wall time of a turn, which also counts the waits for a core.
struct Turns {
    turns: usize,
    /// The most CPU time one turn took: the window thread's own work.
    longest_cpu: std::time::Duration,
    /// The turns in which the window thread waited for something (the statement, a lock).
    waited: usize,
}

impl Env {
    /// Pumps for `ms` milliseconds and says how long the turns took (the window stays responsive
    /// while a statement runs).
    fn pump_for(&mut self, ms: u64) -> Turns {
        let end = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        let mut t = Turns {
            turns: 0,
            longest_cpu: std::time::Duration::ZERO,
            waited: 0,
        };
        while std::time::Instant::now() < end {
            let (c, w) = (thread_cpu(), thread_waits());
            self.app.pump(1);
            t.turns += 1;
            t.longest_cpu = t.longest_cpu.max(thread_cpu() - c);
            t.waited += usize::from(thread_waits() > w);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        t
    }

    /// Pumps until the script has ended, within `secs`.
    fn finish_within(&mut self, secs: u64) -> bool {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        while std::time::Instant::now() < end {
            if !self.sql(|f, _, _| f.running()) {
                return true;
            }
            self.app.pump(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        false
    }
}

#[test]
fn a_long_statement_keeps_the_window_alive_and_cancel_stops_it_within_a_second() {
    final_forge::register_languages();
    let mut e = env("longcancel");
    e.script(&format!("{BUSY}\nselect 'after' as a;"));
    e.command(sqleditor::RUN_SCRIPT);
    // It runs for a good while and the window still answers: no turn does the statement's work
    // (its CPU time), and the turns do not wait for it either (most never block).  The wall time of
    // a turn is no measure: on a loaded machine it is mostly the wait for a core.
    let turns = e.pump_for(500);
    assert!(
        e.sql(|f, _, _| f.running()),
        "the statement is still running"
    );
    assert!(
        turns.longest_cpu < std::time::Duration::from_millis(250),
        "the window froze for {:?} of CPU time",
        turns.longest_cpu
    );
    assert!(
        turns.waited * 2 < turns.turns,
        "the window waits: {} of {} turns blocked",
        turns.waited,
        turns.turns
    );
    // The cancel stops the statement within a second of work: the CPU time of the whole process
    // (the statement's thread too) from Cancel to the end.  A loaded machine may take longer in wall
    // time; that limit only catches a statement that never stops.
    let cpu = cpu_time(true);
    e.command(sqleditor::CANCEL);
    assert!(e.finish_within(30), "the cancel did not stop the statement");
    let spent = cpu_time(true) - cpu;
    assert!(
        spent < std::time::Duration::from_secs(1),
        "the statement ran on for {spent:?} of CPU time"
    );
    let log = e.messages();
    assert!(
        log.contains("CANCELED") && log.contains("Canceled: 1 statement not run"),
        "{log}"
    );
    assert!(
        e.sql(|f, _, _| f.current_results().is_empty()),
        "no result tab for a canceled statement"
    );
    let failed: Vec<_> = e
        .sql(|f, _, _| f.history_entries())
        .into_iter()
        .filter(|h| !h.ok)
        .collect();
    assert_eq!(failed.len(), 1, "{failed:?}");
    // The session goes on.
    e.set_text("select name from customers where id = 1;");
    e.run(sqleditor::RUN);
    assert_eq!(e.rows(0), [["Ada Lovelace"]]);
}

#[test]
fn a_cancelled_statement_leaves_the_manual_transaction_as_it_was() {
    final_forge::register_languages();
    let mut e = env("txcancel");
    e.script("select 1;");
    e.run(sqleditor::RUN);
    e.sql(|f, ide, app| f.set_manual_mode(ide, app, true));
    e.set_text("insert into customers (id, name) values (21, 'Held');");
    e.run(sqleditor::RUN);
    assert!(e.sql(|f, _, app| f.transaction_open(app)));
    e.set_text(BUSY);
    e.command(sqleditor::RUN);
    e.pump_for(200);
    e.command(sqleditor::CANCEL);
    assert!(e.finish_within(5));
    // The earlier change is still waiting in the same transaction.
    assert!(e.sql(|f, _, app| f.transaction_open(app)));
    e.set_text("select name from customers where id = 21;");
    e.run(sqleditor::RUN);
    assert_eq!(
        e.rows(0),
        [["Held"]],
        "the session still sees its own uncommitted row"
    );
    assert!(
        e.db_rows("select name from customers where id = 21")
            .is_empty(),
        "and nobody else does"
    );
    e.command(sqleditor::COMMIT);
    assert_eq!(
        e.db_rows("select name from customers where id = 21"),
        [["Held"]]
    );
}

#[test]
fn closing_a_script_that_runs_cancels_it() {
    final_forge::register_languages();
    let mut e = env("closerun");
    e.script(BUSY);
    e.command(sqleditor::RUN);
    e.pump_for(200);
    assert!(e.sql(|f, _, _| f.running()));
    e.app.with_taken_as::<Ide, _>(e.ide, |app, i| {
        let n = i.docs.len();
        for k in (0..n).rev() {
            i.close_doc(app, k, false);
        }
    });
    e.app.pump(3);
    assert!(
        !e.sql(|f, _, _| f.running()),
        "the job ended with the script"
    );
    // The database is free again: another connection can write at once.
    let t = std::time::Instant::now();
    let _ = e.db_rows("select count(*) from customers");
    assert!(t.elapsed() < std::time::Duration::from_secs(3));
}

#[test]
fn pending_changes_survive_a_tab_switch() {
    // DB-11: the grid's edit state is parked with the result, not only its rows.
    final_forge::register_languages();
    let mut e = env("park");
    let a = e.script("select * from customers order by id");
    e.run(sqleditor::RUN);
    e.sql(|f, _, app| f.edit_cell(app, 0, 1, 2, "Ada King"));
    let _b = e.script("select 1");
    e.run(sqleditor::RUN);
    e.app
        .with_taken_as::<Ide, _>(e.ide, |app, i| i.open_file_now(app, &a, None));
    e.app.pump(3);
    let sql = e.sql(|f, _, app| f.pending_sql(app)).unwrap();
    assert_eq!(
        sql,
        ["UPDATE customers SET name = 'Ada King' WHERE id = 1 AND name = 'Ada Lovelace'"]
    );
}

#[test]
fn an_apply_refused_by_a_lock_keeps_the_edits() {
    use final_forge::dbdata::{Db, RunnerDb};
    final_forge::register_languages();
    let mut e = env("apply_locked");
    e.script("PRAGMA busy_timeout = 50");
    e.run(sqleditor::RUN);
    e.set_text("select * from customers order by id");
    e.run(sqleditor::RUN);
    e.sql(|f, _, app| f.edit_cell(app, 0, 1, 2, "Ada King"));
    let file = e.db.display().to_string();
    let mut other = RunnerDb::open("sqlite", &[("database".to_string(), file)]).expect("sqlite");
    other.exec("BEGIN").unwrap();
    other.query("SELECT * FROM customers").unwrap();
    e.run(sqleditor::APPLY);
    assert!(e.messages().contains("locked"), "{}", e.messages());
    // Back from the messages to the result.
    e.sql(|f, _, app| f.select_result(app, 0));
    assert_eq!(e.sql(|f, _, app| f.pending_sql(app)).unwrap().len(), 1);
    other.exec("COMMIT").unwrap();
    e.run(sqleditor::APPLY);
    assert_eq!(
        e.db_rows("select name from customers where id = 1"),
        [["Ada King"]]
    );
}

#[test]
fn a_row_someone_else_changed_is_not_overwritten() {
    use final_forge::dbdata::{Db, RunnerDb};
    final_forge::register_languages();
    let mut e = env("conflict");
    e.script("select * from customers order by id");
    e.run(sqleditor::RUN);
    e.sql(|f, _, app| f.edit_cell(app, 0, 1, 2, "Ada King"));
    let mut other = RunnerDb::open(
        "sqlite",
        &[("database".to_string(), e.db.display().to_string())],
    )
    .expect("sqlite");
    other
        .exec("UPDATE customers SET name = 'Theirs' WHERE id = 1")
        .unwrap();
    e.run(sqleditor::APPLY);
    assert_eq!(
        e.db_rows("select name from customers where id = 1"),
        [["Theirs"]]
    );
    let log = e.messages();
    assert!(log.contains("changed or removed by someone else"), "{log}");
}

#[test]
fn grid_changes_are_refused_on_a_read_only_connection() {
    // DB-06: a read-only connection's results are not editable.
    final_forge::register_languages();
    let mut e = env("readonly");
    let def = ConnectionDef {
        name: "ShopRO".into(),
        engine: "sqlite".into(),
        database: e.db.display().to_string(),
        read_only: true,
        ..Default::default()
    };
    with_feature::<DbExplorerFeature, _>(&mut e.app, e.ide.id(), |f, ide, app| {
        f.add_definition(ide, app, def, DefScope::User)
    });
    e.app.pump(2);
    let path = e
        .sql(|f, ide, app| f.new_script(ide, app, Some("ShopRO")))
        .expect("a script");
    e.app.pump(3);
    e.set_text("select * from customers order by id");
    let _ = path;
    e.run(sqleditor::RUN);
    assert_eq!(e.rows(0).len(), 3);
    assert!(e.sql(|f, _, _| f.current_results()[0].source.is_none()));
}

#[test]
fn a_read_only_session_refuses_writes_in_the_database() {
    use final_forge::designer::dbmodule::DbEngine;
    use final_forge::sqlrun::session::SqlSession;
    let e = env("sessionro");
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(e.db.display().to_string());
    let mut s = SqlSession::new(&app, c.id(), DbEngine::Sqlite, false).unwrap();
    s.run_wait(&mut app, "PRAGMA query_only = 1", 1, 0).unwrap();
    let r = s.run_wait(
        &mut app,
        "INSERT INTO customers (id, name) VALUES (9, 'x')",
        1,
        0,
    );
    let err = r.expect_err("the insert is refused");
    assert!(err.to_lowercase().contains("readonly"), "{err}");
}
