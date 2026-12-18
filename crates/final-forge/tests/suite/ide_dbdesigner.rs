//! The table designer dialog and the diagram's edits as one script, on SQLite databases.
//! (The DDL, script and schema-compare tests moved to the `sqltools_*` files.)

use crate::support_ff_ide_a_d_sqltools::{SHOP, app, count, customers, db, schema};
use ccl::prelude::*;
use final_forge::designer::ide::features::dbdesigner::script;
use final_forge::designer::ide::features::dbdesigner::table::{Context, TableDesigner};
use final_forge::sqltools::ddl;
use final_forge::sqltools::dialect::Dialect;

#[test]
fn the_dialog_shows_the_table_and_the_ddl() {
    final_forge::register_languages();
    let (spec, dir) = db("dialog", SHOP);
    let mut app = app();
    let s = schema(&mut app, &spec);
    let ctx = Context {
        spec: spec.clone(),
        db_name: "Shop".into(),
        base: Some(customers(&s)),
        others: ddl::defs_of(&s)
            .into_iter()
            .filter(|t| t.name != "customers")
            .collect(),
        types: Vec::new(),
        triggers: Vec::new(),
        read_only: false,
    };
    let d = TableDesigner::new(&mut app, &ctx);
    let cell = |app: &App, grid: ComponentId, c: usize, r: usize| {
        app.get::<ccl::grids::StringGrid>(grid)
            .unwrap()
            .cell(c, r)
            .to_string()
    };
    assert_eq!(cell(&app, d.columns, 0, 1), "id");
    assert_eq!(cell(&app, d.columns, 3, 1), "1", "id is the primary key");
    assert_eq!(cell(&app, d.columns, 2, 2), "1", "name is not null");
    assert_eq!(cell(&app, d.columns, 2, 3), "0", "email may be null");
    assert_eq!(
        cell(&app, d.foreign_keys, 0, 1),
        "",
        "customers has no foreign keys"
    );
    let ddl_text = |app: &App| {
        app.get::<ccl::stdctrls::Memo>(d.ddl)
            .unwrap()
            .text()
            .trim_end()
            .to_string()
    };
    assert_eq!(ddl_text(&app), "-- No changes.");
    d.model.borrow_mut().add_column();
    d.model.borrow_mut().set_column_text(3, 0, "born");
    d.model.borrow_mut().set_column_text(3, 1, "date");
    d.refresh(&mut app);
    assert_eq!(cell(&app, d.columns, 0, 4), "born");
    assert_eq!(
        ddl_text(&app),
        "ALTER TABLE customers ADD COLUMN born date;"
    );
    let status = app
        .get::<ccl::stdctrls::Label>(d.status)
        .unwrap()
        .caption()
        .to_string();
    assert_eq!(status, "1 statement(s) to run.");
    // Typing in a cell goes into the model, and the DDL follows.
    {
        use ccl::controls::Control;
        use ccl::grids::{GridRect, StringGrid};
        use ccl::messages::{KeyArgs, KeyPressArgs};
        app.with_taken_as::<StringGrid, _>(d.columns, |app, g| {
            g.set_selection(GridRect {
                left: 0,
                top: 4,
                right: 0,
                bottom: 4,
            });
            for ch in "birthday".chars() {
                g.key_press(app, &mut KeyPressArgs { ch: Some(ch) });
            }
            let mut k = KeyArgs {
                key: Some(ccl::types::VirtualKey::RETURN),
                shift: Default::default(),
            };
            g.key_down(app, &mut k);
        });
        app.sync();
        assert_eq!(
            d.model.borrow().work.columns[3].name,
            "birthday",
            "the typed name reached the model"
        );
        d.refresh(&mut app);
        assert_eq!(
            ddl_text(&app),
            "ALTER TABLE customers ADD COLUMN birthday date;"
        );
    }
    // A problem is said, not run.
    d.model.borrow_mut().set_column_text(3, 0, "name");
    d.refresh(&mut app);
    assert!(
        ddl_text(&app).starts_with("-- PROBLEM: Column name is there twice."),
        "{}",
        ddl_text(&app)
    );
    assert!(
        app.get::<ccl::stdctrls::Label>(d.status)
            .unwrap()
            .caption()
            .starts_with("1 problem(s)")
    );
    app.destroy(d.form);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_diagram_edits_become_one_script() {
    final_forge::register_languages();
    use final_forge::designer::ide::features::dbdesigner::Target;
    use final_forge::designer::ide::features::dbdesigner::diagram::{
        DiagramDialog, DiagramModel, Subject,
    };
    let (spec, dir) = db("diagram", SHOP);
    let mut app = app();
    let s = schema(&mut app, &spec);
    let mut m = DiagramModel::new(Dialect::Sqlite, ddl::defs_of(&s));
    assert!(m.script().statements.is_empty(), "no edits, no script");
    // A new table, a column, a key drawn from one column to another.
    let pets = m.add_table("pets").unwrap();
    m.add_column(&pets, "owner_id", "integer").unwrap();
    m.add_column(&pets, "name", "text").unwrap();
    m.add_foreign_key(&pets, "owner_id", "customers", "id")
        .unwrap();
    assert!(
        m.add_foreign_key(&pets, "owner_id", "customers", "id")
            .is_err(),
        "twice is refused"
    );
    assert!(m.add_table("pets").is_err());
    // A column added to an old table, one renamed, a table renamed: the key from orders follows.
    m.add_column("customers", "phone", "text").unwrap();
    m.rename_column("customers", "name", "full_name").unwrap();
    m.rename_table("orders", "purchases").unwrap();
    assert!(m.problems().is_empty(), "{:?}", m.problems());
    let text: Vec<String> = m.changes().iter().map(|c| c.describe()).collect();
    assert!(
        text.iter().any(|t| t == "Rename table orders to purchases"),
        "{text:?}"
    );
    assert!(
        !text.iter().any(|t| t.contains("foreign key")),
        "the key of the renamed table is carried: {text:?}"
    );
    let sc = m.script();
    let r = script::run(&mut app, &spec, Dialect::Sqlite, &sc);
    let r = r.unwrap();
    assert!(r.done, "{}\n{:?}", script::report_text(&r), sc.statements);
    let after = schema(&mut app, &spec);
    assert!(after.table("purchases").is_some() && after.table("orders").is_none());
    assert_eq!(
        after.table("pets").unwrap().foreign_keys[0].ref_table,
        "customers"
    );
    assert!(
        after
            .table("customers")
            .unwrap()
            .column("full_name")
            .is_some()
    );
    assert_eq!(
        after.table("purchases").unwrap().foreign_keys[0].ref_table,
        "customers",
        "the rename kept the key"
    );
    assert_eq!(
        count(&mut app, &spec, "UPDATE customers SET id = id"),
        2,
        "no rows were lost"
    );
    // Deleting a table drops it and the keys that point to it.
    let mut m2 = DiagramModel::new(Dialect::Sqlite, ddl::defs_of(&after));
    m2.delete_table("customers");
    let sc2 = m2.script();
    assert!(sc2.dangerous());
    assert!(
        m2.table("pets").unwrap().foreign_keys.is_empty()
            && m2.table("purchases").unwrap().foreign_keys.is_empty()
    );
    // The same diagram, as a script for another kind of database and as a document.
    let fwd = m.forward_script(Dialect::Postgres);
    assert!(
        fwd.statements
            .iter()
            .any(|s| s.contains("GENERATED BY DEFAULT AS IDENTITY")),
        "{:?}",
        fwd.statements
    );
    assert!(
        fwd.statements
            .iter()
            .position(|s| s.starts_with("CREATE TABLE customers"))
            < fwd
                .statements
                .iter()
                .position(|s| s.starts_with("CREATE TABLE pets")),
        "referenced tables come first"
    );
    let md = final_forge::sqltools::schemadoc::markdown(&m.schema(), "Shop");
    assert!(md.contains("### pets") && md.contains("erDiagram"));
    // The dialog draws the boxes and the lines.
    let target = Target {
        name: "Shop".into(),
        spec: spec.clone(),
        schema: after,
        objects: Default::default(),
        read_only: false,
    };
    let ide = app.create::<ccl::db::sqlite::SQLiteConnection>(None).id();
    let d = DiagramDialog::new(&mut app, ide, Subject::of(&target));
    d.redraw(&mut app, true);
    let scene = app
        .get::<final_forge::designer::uml::view::DiagramView>(d.view)
        .unwrap()
        .scene()
        .clone();
    assert_eq!(scene.nodes.len(), 3, "customers, purchases, pets");
    assert!(scene.edges.len() >= 2);
    app.destroy(d.form);
    let _ = std::fs::remove_dir_all(dir);
}
