//! DDL generation on SQLite databases (a designed change keeps the rows, a new table with a
//! foreign key) and as text for PostgreSQL and MySQL (no servers here).

use crate::support_ff_ide_a_d_sqltools::{SHOP, app, count, customers, db, schema};
use final_forge::designer::ide::features::dbdesigner::script;
use final_forge::designer::ide::features::dbdesigner::table::DesignerModel;
use final_forge::sqltools::ddl;
use final_forge::sqltools::ddl::{ColumnDef, Match, TableDef};
use final_forge::sqltools::dialect::Dialect;

#[test]
fn a_designed_change_keeps_the_rows() {
    final_forge::register_languages();
    let (spec, dir) = db("alter", SHOP);
    let mut app = app();
    let s = schema(&mut app, &spec);
    let others: Vec<TableDef> = ddl::defs_of(&s)
        .into_iter()
        .filter(|t| t.name != "customers")
        .collect();
    let mut m = DesignerModel::new(Dialect::Sqlite, "Shop", Some(customers(&s)), others);
    assert!(m.script().statements.is_empty(), "no edits, no script");
    // Rename name, widen it, drop email, add a column and a unique index.
    let name = m
        .work
        .columns
        .iter()
        .position(|c| c.name == "name")
        .unwrap();
    m.set_column_text(name, 0, "full_name");
    m.set_column_text(name, 1, "varchar(120)");
    let email = m
        .work
        .columns
        .iter()
        .position(|c| c.name == "email")
        .unwrap();
    m.delete_column(email);
    m.add_column();
    let added = m.work.columns.len() - 1;
    m.set_column_text(added, 0, "born");
    m.set_column_text(added, 1, "date");
    m.add_index();
    m.set_index(0, 1, "full_name", false);
    m.set_index(0, 2, "", true);
    assert!(m.problems().is_empty(), "{:?}", m.problems());
    let sc = m.script();
    assert_eq!(
        sc.statements[0], "PRAGMA foreign_keys=OFF",
        "{:?}",
        sc.statements
    );
    assert!(
        sc.statements
            .iter()
            .any(|s| s.starts_with("INSERT INTO customers__new")),
        "the rows are copied: {:?}",
        sc.statements
    );
    assert!(sc.dangerous(), "dropping email loses data");
    let r = script::run(&mut app, &spec, Dialect::Sqlite, &sc).unwrap();
    assert!(r.done, "{}", script::report_text(&r));
    let after = schema(&mut app, &spec);
    let t = after.table("customers").unwrap();
    assert_eq!(
        t.columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["id", "full_name", "born"]
    );
    assert_eq!(t.primary_key, ["id"]);
    assert!(
        t.indexes
            .iter()
            .any(|i| i.unique && i.columns == ["full_name"])
    );
    assert_eq!(
        count(&mut app, &spec, "UPDATE customers SET id = id"),
        2,
        "the rows came along"
    );
    assert_eq!(
        count(
            &mut app,
            &spec,
            "UPDATE customers SET id = id WHERE full_name = 'Ada Lovelace'"
        ),
        1
    );
    // The foreign key of orders still refers to the table.
    assert_eq!(after.table("orders").unwrap().foreign_keys.len(), 1);
    // Undo steps back through the edits.
    while m.undo() {}
    assert!(m.script().statements.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_new_table_with_a_foreign_key() {
    final_forge::register_languages();
    let (spec, dir) = db("create", SHOP);
    let mut app = app();
    let s = schema(&mut app, &spec);
    let mut m = DesignerModel::new(Dialect::Sqlite, "Shop", None, ddl::defs_of(&s));
    m.set_name("invoices");
    m.work.columns.clear();
    m.add_column();
    m.set_column_text(0, 0, "id");
    m.set_column_text(0, 1, "integer");
    m.set_column_flag(0, 3, true);
    m.set_column_flag(0, 4, true);
    m.add_column();
    m.set_column_text(1, 0, "customer_id");
    m.set_column_text(1, 1, "integer");
    m.set_column_flag(1, 2, true);
    m.add_foreign_key();
    m.set_foreign_key(0, 1, "customer_id");
    m.set_foreign_key(0, 2, "customers");
    m.set_foreign_key(0, 3, "id");
    m.set_foreign_key(0, 4, "CASCADE");
    assert!(m.problems().is_empty(), "{:?}", m.problems());
    let sc = m.script();
    assert!(
        sc.statements[0].contains("id INTEGER PRIMARY KEY AUTOINCREMENT"),
        "{:?}",
        sc.statements
    );
    assert!(
        sc.statements[0]
            .contains("FOREIGN KEY (customer_id) REFERENCES customers (id) ON DELETE CASCADE")
    );
    assert!(!sc.dangerous());
    let r = script::run(&mut app, &spec, Dialect::Sqlite, &sc).unwrap();
    assert!(r.done, "{}", script::report_text(&r));
    let after = schema(&mut app, &spec);
    let t = after.table("invoices").unwrap();
    assert_eq!(t.foreign_keys[0].ref_table, "customers");
    assert!(t.columns[0].auto_increment);
    // The problems say what is wrong.
    m.set_foreign_key(0, 3, "nope");
    assert!(
        m.problems()
            .iter()
            .any(|p| p.contains("has no column nope")),
        "{:?}",
        m.problems()
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn postgres_and_mysql_ddl_use_identity_auto_increment_and_modify_column() {
    final_forge::register_languages();
    let mut t = TableDef::new("orders");
    let mut id = ColumnDef::new("id", "integer");
    id.nullable = false;
    id.auto_increment = true;
    t.columns = vec![id, ColumnDef::new("note", "text")];
    t.primary_key = vec!["id".into()];
    let pg = ddl::create_table(Dialect::Postgres, &t);
    assert!(pg[0].contains("GENERATED BY DEFAULT AS IDENTITY"), "{pg:?}");
    let my = ddl::create_table(Dialect::MySql, &t);
    assert!(my[0].contains("AUTO_INCREMENT"), "{my:?}");
    let mut changed = t.clone().settled();
    changed.columns[1].data_type = "varchar(80)".into();
    let old = t.clone().settled();
    let ch = ddl::diff_table(&old, &changed, Match::ByOriginal);
    assert_eq!(
        ddl::script(Dialect::MySql, std::slice::from_ref(&old), &ch).statements,
        ["ALTER TABLE orders MODIFY COLUMN note varchar(80)"]
    );
    assert_eq!(
        ddl::script(Dialect::Postgres, &[old], &ch).statements,
        ["ALTER TABLE orders ALTER COLUMN note TYPE varchar(80) USING note::varchar(80)"]
    );
}
