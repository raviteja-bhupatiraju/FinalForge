//! Helpers shared by the database tests that came out of the old `ide_*` files.

use ccl::prelude::*;
use ccl::widgetsets::text::TextWidgetset;
use final_forge::designer::dbmodule::{ConnectionSpec, DbEngine};
use final_forge::designer::ide::features::dbdesigner::{Target, read_objects};
use final_forge::sqltools::ddl::TableDef;

pub const SHOP: &str = "
CREATE TABLE customers (id integer PRIMARY KEY, name text NOT NULL, email text);
CREATE TABLE orders (id integer PRIMARY KEY, customer_id integer NOT NULL REFERENCES customers (id) ON DELETE CASCADE, note text);
INSERT INTO customers (id, name, email) VALUES (1, 'Ada Lovelace', 'ada@example.com'), (2, 'Alan Turing', NULL);
INSERT INTO orders (id, customer_id, note) VALUES (1, 1, 'first');
";

pub fn app() -> App {
    App::new(Box::new(
        TextWidgetset::scripted(Vec::<String>::new()).silent(),
    ))
}

pub fn db(tag: &str, sql: &str) -> (ConnectionSpec, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("rs_dbdesigner_{}_{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("t.db");
    let mut app = App::headless();
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(file.display().to_string());
    app[c].execute(sql).unwrap();
    app.destroy(c);
    (
        ConnectionSpec {
            engine: DbEngine::Sqlite,
            database: file.display().to_string(),
            ..Default::default()
        },
        dir,
    )
}

pub fn schema(app: &mut App, spec: &ConnectionSpec) -> ccl::db::schema::Schema {
    spec.schema(app).expect("the schema is read")
}

/// How many rows `sql` (an UPDATE that changes nothing) touches.
pub fn count(app: &mut App, spec: &ConnectionSpec, sql: &str) -> i64 {
    let c = app.create::<ccl::db::sqlite::SQLiteConnection>(None);
    app[c].set_database_name(spec.database.clone());
    let n = app[c].execute(sql).unwrap() as i64;
    app.destroy(c);
    n
}

pub fn customers(s: &ccl::db::schema::Schema) -> TableDef {
    TableDef::from_info(s.table("customers").unwrap())
}

pub const BASE: &str = "
CREATE TABLE people (id integer PRIMARY KEY, name text NOT NULL, email text, born integer);
INSERT INTO people (id, name, email, born) VALUES (1, 'Ada', 'ada@example.com', 1815), (2, 'Alan', NULL, 1912), (3, 'Grace', 'grace@example.com', 1906);
CREATE VIEW v_people AS SELECT id, name FROM people;
CREATE TABLE log (what text);
CREATE TRIGGER trg_people AFTER INSERT ON people BEGIN INSERT INTO log VALUES ('added'); END;
CREATE INDEX ix_lower ON people (lower(name));
CREATE INDEX ix_mail ON people (email DESC) WHERE email IS NOT NULL;
";

pub fn target(app: &mut App, name: &str, spec: &ConnectionSpec) -> Target {
    let schema = spec.schema(app).expect("the schema is read");
    let objects = read_objects(app, spec);
    Target {
        name: name.into(),
        spec: spec.clone(),
        schema,
        objects,
        read_only: false,
    }
}
