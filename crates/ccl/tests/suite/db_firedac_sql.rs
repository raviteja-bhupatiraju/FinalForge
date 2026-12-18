//! FireDAC-style SQL features: macros and escape sequences
//! (`db-macros`), `RecsMax`/`RecsSkip`, array DML (`db-array-dml`),
//! `MetaInfoQuery` (`db-metainfo`), `StoredProc` (`db-storedproc`) and
//! `EventAlerter` (`db-events`).  SQLite always; the stored
//! procedures and events against PostgreSQL when `CCL_TEST_PG` names a
//! server (`host=... port=... dbname=... user=... password=...`).
#![cfg(all(
    feature = "db-sqlite",
    feature = "db-macros",
    feature = "db-storedproc",
    feature = "db-array-dml",
    feature = "db-metainfo",
    feature = "db-events"
))]

use std::cell::RefCell;
use std::rc::Rc;

use ccl::db::events::EventAlerter;
use ccl::db::metainfo::{MetaInfoKind, MetaInfoQuery};
use ccl::db::sqlite::{SQLiteConnection, SQLiteQuery};
use ccl::db::storedproc::StoredProc;
use ccl::db::{self, FieldValue, MacroDataType, ParamType, transaction};
use ccl::prelude::*;

/// The values of `field` in dataset `ds`, as text.
fn column(app: &App, ds: ComponentId, field: &str) -> Vec<String> {
    let core = db::data_set(app, ds).unwrap();
    let i = core
        .field_index(field)
        .unwrap_or_else(|| panic!("no field {field}: {:?}", core.fields()));
    core.records().map(|r| r.values[i].display()).collect()
}

/// Closes dataset `ds` (`Active := False`).
fn close(app: &mut App, ds: ComponentId) {
    db::with_data_set(app, ds, |_, d| {
        d.core_mut().close();
        Ok(())
    })
    .unwrap();
}

fn sqlite(app: &mut App) -> ComponentId {
    let c = app.create::<SQLiteConnection>(None).id();
    transaction::exec_sql(
        app,
        c,
        "CREATE TABLE people (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, city TEXT);
         CREATE TABLE orders (id INTEGER PRIMARY KEY, person INTEGER REFERENCES people(id), total REAL);
         CREATE INDEX orders_person ON orders(person);
         INSERT INTO people (name, city) VALUES ('ada', 'London'), ('grace', 'Arlington'), ('linus', 'Helsinki'), ('barbara', 'Boston');",
    )
    .unwrap();
    c
}

#[test]
fn macros_escapes_and_a_page_of_rows_on_sqlite() {
    let mut app = App::headless();
    let c = sqlite(&mut app);
    let q = app.create::<SQLiteQuery>(None);
    app[q].connection = Some(c);
    app[q].set_sql(vec!["select {fn UCASE(name)} as n, {fn CONCAT(city, '!')} as c from &tab where !cond {IF sqlite}order by id{FI}{IF postgres}order by nothing{FI}".into()]);
    // MacroCheck made the macros; ParamCheck saw no parameters.
    assert_eq!(
        app[q]
            .macros
            .iter()
            .map(|m| m.name.as_str())
            .collect::<Vec<_>>(),
        ["tab", "cond"]
    );
    assert!(app[q].params.is_empty());
    app[q].macro_by_name("tab").set_identifier("people");
    app[q].macro_by_name("cond").set_raw("id > 1");
    assert_eq!(
        app[q].expanded_sql().unwrap(),
        "select UPPER(name) as n, (city || '!') as c from \"people\" where id > 1 order by id"
    );
    app.open_data_set(q.id()).unwrap();
    assert_eq!(column(&app, q.id(), "n"), ["GRACE", "LINUS", "BARBARA"]);
    assert_eq!(column(&app, q.id(), "c")[0], "Arlington!");
    // RecsMax/RecsSkip: the second page of two.
    close(&mut app, q.id());
    app[q].set_page(2, 1);
    app.open_data_set(q.id()).unwrap();
    assert_eq!(column(&app, q.id(), "n"), ["LINUS", "BARBARA"]);
    // A typed macro (`&tab`) that does not parse is an error, not SQL.  (`!cond` is
    // always put in as written, whatever its type.)
    close(&mut app, q.id());
    app[q].set_page(0, 0);
    app[q].macro_by_name("tab").data_type = MacroDataType::Integer;
    assert!(
        app.open_data_set(q.id())
            .unwrap_err()
            .contains("not an integer")
    );
}

#[test]
fn execute_array_writes_many_rows_with_one_prepared_statement() {
    let mut app = App::headless();
    let c = sqlite(&mut app);
    let q = app.create::<SQLiteQuery>(None);
    app[q].connection = Some(c);
    app[q].set_sql(vec![
        "insert into orders (id, person, total) values (:id, :person, :total)".into(),
    ]);
    let rows: Vec<Vec<FieldValue>> = (1..=500)
        .map(|i| {
            vec![
                FieldValue::Integer(i),
                FieldValue::Integer(i % 4 + 1),
                FieldValue::Float(i as f64 * 1.5),
            ]
        })
        .collect();
    let n = app
        .with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.execute_array(app, &rows))
        .unwrap();
    assert_eq!(n, Ok(500));
    let count = app.create::<SQLiteQuery>(None);
    app[count].connection = Some(c);
    app[count].set_sql(vec![
        "select count(*) as n, sum(total) as t from orders".into(),
    ]);
    app.open_data_set(count.id()).unwrap();
    assert_eq!(column(&app, count.id(), "n"), ["500"]);
    // A failing row: none of the batch goes in (a savepoint).
    let bad = vec![
        vec![
            FieldValue::Integer(1000),
            FieldValue::Integer(1),
            FieldValue::Float(1.0),
        ],
        vec![
            FieldValue::Integer(1),
            FieldValue::Integer(1),
            FieldValue::Float(1.0),
        ],
    ];
    assert!(
        app.with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.execute_array(app, &bad))
            .unwrap()
            .is_err()
    );
    close(&mut app, count.id());
    app.open_data_set(count.id()).unwrap();
    assert_eq!(column(&app, count.id(), "n"), ["500"], "all or none");
    // A row of the wrong length.
    let short = vec![vec![FieldValue::Integer(2000)]];
    assert!(
        app.with_taken_as::<SQLiteQuery, _>(q.id(), |app, q| q.execute_array(app, &short))
            .unwrap()
            .unwrap_err()
            .contains("1 values for 3 parameters")
    );
}

#[test]
fn meta_info_query_lists_tables_fields_keys_indexes_and_sequences() {
    let mut app = App::headless();
    let c = sqlite(&mut app);
    let m = app.create::<MetaInfoQuery>(None);
    app[m].connection = Some(c);
    app.open_data_set(m.id()).unwrap();
    assert_eq!(column(&app, m.id(), "TABLE_NAME"), ["orders", "people"]);
    let reopen = |app: &mut App, kind: MetaInfoKind, object: &str| {
        close(app, m.id());
        app[m].meta_info_kind = kind;
        app[m].object_name = object.into();
        app.open_data_set(m.id()).unwrap();
    };
    reopen(&mut app, MetaInfoKind::TableFields, "people");
    assert_eq!(column(&app, m.id(), "COLUMN_NAME"), ["id", "name", "city"]);
    assert_eq!(
        column(&app, m.id(), "IS_NULLABLE"),
        ["False", "False", "True"]
    );
    assert_eq!(column(&app, m.id(), "IN_PKEY"), ["True", "False", "False"]);
    reopen(&mut app, MetaInfoKind::ForeignKeyFields, "orders");
    assert_eq!(
        (
            column(&app, m.id(), "COLUMN_NAME"),
            column(&app, m.id(), "PKEY_COLUMN_NAME")
        ),
        (vec!["person".to_string()], vec!["id".to_string()])
    );
    reopen(&mut app, MetaInfoKind::IndexFields, "orders");
    assert!(column(&app, m.id(), "INDEX_NAME").contains(&"orders_person".to_string()));
    reopen(&mut app, MetaInfoKind::Generators, "");
    assert_eq!(
        column(&app, m.id(), "GENERATOR_NAME"),
        ["people"],
        "AUTOINCREMENT's sqlite_sequence"
    );
    // A wildcard.
    close(&mut app, m.id());
    app[m].meta_info_kind = MetaInfoKind::Tables;
    app[m].wildcard = "peo%".into();
    app.open_data_set(m.id()).unwrap();
    assert_eq!(column(&app, m.id(), "TABLE_NAME"), ["people"]);
}

#[test]
fn stored_procs_and_alerters_say_what_the_embedded_engines_lack() {
    let mut app = App::headless();
    let c = sqlite(&mut app);
    let p = app.create::<StoredProc>(None);
    app[p].connection = Some(c);
    app[p].stored_proc_name = "anything".into();
    let e = app
        .with_taken_as::<StoredProc, _>(p.id(), |app, p| p.exec_proc(app))
        .unwrap()
        .unwrap_err();
    assert!(e.contains("no stored procedures"), "{e}");
    let a = app.create::<EventAlerter>(None);
    app[a].connection = Some(c);
    app[a].names = vec!["orders".into()];
    let e = app
        .with_taken_as::<EventAlerter, _>(a.id(), |app, a| a.register(app))
        .unwrap()
        .unwrap_err();
    assert!(e.contains("no events"), "{e}");
}

/// A PostgreSQL connection from `CCL_TEST_PG`.
fn postgres(app: &mut App, env: &str) -> ComponentId {
    let get = |k: &str| {
        env.split_whitespace()
            .find_map(|kv| {
                kv.split_once('=')
                    .filter(|(n, _)| *n == k)
                    .map(|(_, v)| v.to_string())
            })
            .unwrap_or_default()
    };
    let mut c = app.classes.construct("PostgreSQLConnection").unwrap();
    c.set_prop("HostName", Value::Str(get("host"))).unwrap();
    c.set_prop("Port", Value::Int(get("port").parse().unwrap_or(0)))
        .unwrap();
    c.set_prop("DatabaseName", Value::Str(get("dbname")))
        .unwrap();
    c.set_prop("UserName", Value::Str(get("user"))).unwrap();
    c.set_prop("Password", Value::Str(get("password"))).unwrap();
    c.set_prop("SslMode", Value::Ident("smDisable".into()))
        .unwrap();
    app.insert_boxed(c, None)
}

#[test]
#[ignore = "needs CCL_TEST_PG"]
fn postgresql_stored_procedures_and_events() {
    let env = std::env::var("CCL_TEST_PG").expect("CCL_TEST_PG is not set");
    let mut app = App::headless();
    let c = postgres(&mut app, &env);
    transaction::connect(&mut app, c).unwrap();
    let pid = std::process::id();
    let (f, pr, ch) = (
        format!("ccl_tax_{pid}"),
        format!("ccl_split_{pid}"),
        format!("ccl_ch_{pid}"),
    );
    transaction::exec_sql(&mut app, c, &format!("CREATE OR REPLACE FUNCTION {f}(amount numeric) RETURNS numeric AS $$ SELECT amount * 0.2 $$ LANGUAGE sql")).unwrap();
    transaction::exec_sql(&mut app, c, &format!("CREATE OR REPLACE PROCEDURE {pr}(IN total integer, OUT half integer, INOUT n integer) AS $$ BEGIN half := total / 2; n := n + 1; END $$ LANGUAGE plpgsql")).unwrap();

    // A function: Prepare reads its parameters; ExecProc fills Result.
    let fp = app.create::<StoredProc>(None);
    app[fp].connection = Some(c);
    app[fp].stored_proc_name = f.clone();
    app.with_taken_as::<StoredProc, _>(fp.id(), |app, p| p.prepare(app))
        .unwrap()
        .unwrap();
    assert_eq!(
        app[fp]
            .params
            .iter()
            .map(|p| (p.name.as_str(), p.param_type))
            .collect::<Vec<_>>(),
        [("amount", ParamType::Input), ("Result", ParamType::Result)]
    );
    app[fp].param_by_name("amount").set_value(50i64);
    app.with_taken_as::<StoredProc, _>(fp.id(), |app, p| p.exec_proc(app))
        .unwrap()
        .unwrap();
    // `numeric` is a float, or an exact decimal with `db-decimal` (10.0 either way).
    let result = app[fp].find_param("Result").unwrap().value.clone();
    let ten = match &result {
        FieldValue::Float(x) => (x - 10.0).abs() < 1e-9,
        other => other
            .display()
            .parse::<f64>()
            .is_ok_and(|x| (x - 10.0).abs() < 1e-9),
    };
    assert!(ten, "{result:?}");

    // A procedure with OUT and INOUT parameters.
    let pp = app.create::<StoredProc>(None);
    app[pp].connection = Some(c);
    app[pp].stored_proc_name = pr.clone();
    app.with_taken_as::<StoredProc, _>(pp.id(), |app, p| p.prepare(app))
        .unwrap()
        .unwrap();
    app[pp].param_by_name("total").set_value(9i64);
    app[pp].param_by_name("n").set_value(41i64);
    app.with_taken_as::<StoredProc, _>(pp.id(), |app, p| p.exec_proc(app))
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            app[pp].find_param("half").unwrap().value.display(),
            app[pp].find_param("n").unwrap().value.display()
        ),
        ("4".to_string(), "42".to_string())
    );

    // MetaInfoQuery sees them.
    let m = app.create::<MetaInfoQuery>(None);
    app[m].connection = Some(c);
    app[m].meta_info_kind = MetaInfoKind::Procs;
    app[m].wildcard = format!("ccl_%_{pid}");
    app.open_data_set(m.id()).unwrap();
    let mut procs = column(&app, m.id(), "PROC_NAME");
    procs.sort();
    assert_eq!(procs, [pr.clone(), f.clone()]);

    // LISTEN/NOTIFY: an alert arrives on the next poll.
    let got = Rc::new(RefCell::new(Vec::new()));
    let a = app.create::<EventAlerter>(None);
    app[a].connection = Some(c);
    app[a].names = vec![ch.clone()];
    let g = got.clone();
    app[a]
        .on_alert
        .set(move |_, _, e: &mut ccl::db::events::EventAlertArgs| {
            g.borrow_mut().push((e.name.clone(), e.payload.clone()))
        });
    app.with_taken_as::<EventAlerter, _>(a.id(), |app, a| a.register(app))
        .unwrap()
        .unwrap();
    app.with_taken_as::<EventAlerter, _>(a.id(), |app, a| a.signal(app, &ch, "order 7 shipped"))
        .unwrap()
        .unwrap();
    let t = std::time::Instant::now();
    while got.borrow().is_empty() && t.elapsed() < std::time::Duration::from_secs(5) {
        app.with_taken_as::<EventAlerter, _>(a.id(), |app, a| a.poll(app))
            .unwrap()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(*got.borrow(), [(ch.clone(), "order 7 shipped".to_string())]);
    app.with_taken_as::<EventAlerter, _>(a.id(), |app, a| a.unregister(app));
    transaction::exec_sql(
        &mut app,
        c,
        &format!("DROP FUNCTION {f}(numeric); DROP PROCEDURE {pr}(integer, integer, integer)"),
    )
    .unwrap();
}
