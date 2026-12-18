//! Helpers shared by the database tests that came out of the old `ide_*` files.

use final_forge::dbdata::Db;
use final_forge::dbdata::formats::{ExportOptions, export_query};
use final_forge::dbdata::import::{ImportPlan, Mode, Table};
use final_forge::dbdata::{RunnerDb, no_report};
use final_forge::sqltools::ddl;
use final_forge::sqltools::ddl::{ColumnDef, TableDef};
use std::path::{Path, PathBuf};

pub fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rs_dbdata_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

pub fn open(path: &Path) -> RunnerDb {
    RunnerDb::open(
        "sqlite",
        &[("database".to_string(), path.display().to_string())],
    )
    .expect("the SQLite engine")
}

pub fn cells(db: &mut RunnerDb, sql: &str) -> Vec<Vec<String>> {
    db.query(sql)
        .unwrap_or_else(|e| panic!("{sql}: {e}"))
        .rows
        .iter()
        .map(|r| {
            r.iter()
                .map(|c| {
                    if c.null {
                        "NULL".to_string()
                    } else {
                        c.text.clone()
                    }
                })
                .collect()
        })
        .collect()
}

pub fn one(db: &mut RunnerDb, sql: &str) -> String {
    cells(db, sql)[0][0].clone()
}

pub fn big(db: &mut RunnerDb) {
    db.exec("CREATE TABLE big (id integer PRIMARY KEY, grp text, v integer)")
        .unwrap();
    db.exec("WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 10000) INSERT INTO big SELECT x, 'g' || (x % 7), x * 2 FROM c").unwrap();
}

pub const PEOPLE: &str = "
CREATE TABLE people (id integer PRIMARY KEY, name text NOT NULL, note text, score real, active integer);
INSERT INTO people VALUES (1, 'Ada Lovelace', 'first, \"quoted\"', 9.5, 1);
INSERT INTO people VALUES (2, 'Alan Turing', NULL, 8, 0);
INSERT INTO people VALUES (3, 'Zo\u{eb} M\u{fc}ller', 'two' || char(10) || 'lines', NULL, 1);
";

pub fn people(path: &Path) -> RunnerDb {
    let mut db = open(path);
    for s in PEOPLE.split(";\n").filter(|s| !s.trim().is_empty()) {
        db.exec(s).unwrap();
    }
    db
}

// ---- export -------------------------------------------------------------------------------
pub fn export(db: &mut RunnerDb, opts: &ExportOptions) -> String {
    let mut out = Vec::new();
    export_query(
        db,
        "SELECT * FROM people ORDER BY id",
        opts,
        &mut out,
        &mut no_report(),
    )
    .unwrap();
    String::from_utf8(out).unwrap()
}

// ---- import --------------------------------------------------------------------------------
pub fn table(rows: &[(&str, &str)]) -> Table {
    Table {
        columns: vec!["id".into(), "v".into()],
        rows: rows
            .iter()
            .map(|(a, b)| vec![Some(a.to_string()), Some(b.to_string())])
            .collect(),
        ..Table::default()
    }
}

pub fn kv(db: &mut RunnerDb) {
    db.exec("CREATE TABLE t (id integer PRIMARY KEY, v text)")
        .unwrap();
    db.exec("INSERT INTO t VALUES (1, 'a'), (2, 'b')").unwrap();
}

pub fn plan(mode: Mode) -> ImportPlan {
    let mut p = ImportPlan::new("t", vec![(0, "id".into()), (1, "v".into())]);
    p.mode = mode;
    p.key = vec!["id".into()];
    p.target_types = vec!["integer".into(), "text".into()];
    p.batch = 1;
    p
}

// ---- transfer -------------------------------------------------------------------------------
pub const SHOP: &str = "
CREATE TABLE orders (id integer PRIMARY KEY, customer_id integer NOT NULL REFERENCES customers (id), shipped boolean, total numeric(10,2));
CREATE TABLE customers (id integer PRIMARY KEY, name text NOT NULL, boss_id integer REFERENCES customers (id), joined date);
CREATE INDEX orders_customer ON orders (customer_id);
INSERT INTO customers VALUES (1, 'Ada', NULL, '2020-01-02'), (2, 'Alan', 1, '2021-05-06'), (3, 'Grace', 1, NULL);
INSERT INTO orders VALUES (1, 1, 1, 10.5), (2, 3, 0, 99.99), (3, 3, 1, 5);
";

pub fn shop(path: &Path) -> RunnerDb {
    let mut db = open(path);
    for s in SHOP.split(";\n").filter(|s| !s.trim().is_empty()) {
        db.exec(s).unwrap();
    }
    db
}

pub fn defs(path: &Path) -> Vec<TableDef> {
    use ccl::prelude::*;
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(path.display().to_string());
    let schema = ccl::db::schema::of_connection(&mut app, c.id()).expect("the schema");
    ddl::defs_of(&schema)
}

// ---- mock data ----------------------------------------------------------------------------------
pub fn customer_def() -> TableDef {
    let mut t = TableDef::new("mock_people");
    let mut id = ColumnDef::new("id", "integer");
    id.nullable = false;
    let mut email = ColumnDef::new("email", "varchar(60)");
    email.nullable = false;
    let mut note = ColumnDef::new("note", "varchar(12)");
    note.nullable = true;
    t.columns = vec![
        id,
        ColumnDef::new("first_name", "text"),
        email,
        ColumnDef::new("created", "date"),
        ColumnDef::new("qty", "integer"),
        ColumnDef::new("price", "numeric(10,2)"),
        ColumnDef::new("active", "boolean"),
        note,
        ColumnDef::new("country", "text"),
    ];
    t.primary_key = vec!["id".into()];
    t.indexes = vec![ddl::IndexDef {
        name: "mock_email".into(),
        columns: vec!["email".into()],
        unique: true,
        ..Default::default()
    }];
    t
}
