//! Schema compare: a migration made from two schemas (tables, indexes, views, triggers) makes
//! them equal, and the CREATE script of a database builds an equal one.

use crate::support_ff_ide_a_d_sqltools::{BASE, app, count, db, schema, target};
use final_forge::designer::ide::features::dbdesigner::script;
use final_forge::sqltools::dialect::Dialect;
use final_forge::sqltools::schemadiff;

#[test]
fn a_table_schema_diff_migrates_up_and_back_down_keeping_rows() {
    final_forge::register_languages();
    let (target, d1) = db(
        "diff-target",
        "CREATE TABLE people (id integer PRIMARY KEY, name text); CREATE TABLE gone (id integer PRIMARY KEY); INSERT INTO people VALUES (1, 'Ada');",
    );
    let (source, d2) = db(
        "diff-source",
        "CREATE TABLE people (id integer PRIMARY KEY, name varchar(80) NOT NULL, email text); CREATE UNIQUE INDEX people_email ON people (email); CREATE TABLE pets (id integer PRIMARY KEY, owner integer REFERENCES people (id));",
    );
    let mut app = app();
    let (st, ss) = (schema(&mut app, &target), schema(&mut app, &source));
    let d = schemadiff::diff(&st, Dialect::Sqlite, &ss, Dialect::Sqlite);
    assert!(!d.is_empty());
    let text: Vec<String> = d.entries.iter().map(|e| e.text()).collect();
    assert!(
        text.iter().any(|t| t.starts_with("Create table pets")),
        "{text:?}"
    );
    assert!(text.iter().any(|t| t == "Drop table gone"));
    let m = schemadiff::full_migration(Dialect::Sqlite, &d);
    assert!(
        m.up.dangerous()
            && m.down
                .statements
                .iter()
                .any(|s| s.starts_with("CREATE TABLE gone")),
        "{:?}",
        m.down.statements
    );
    let r = script::run(&mut app, &target, Dialect::Sqlite, &m.up).unwrap();
    assert!(r.done, "{}", script::report_text(&r));
    let (st2, ss2) = (schema(&mut app, &target), schema(&mut app, &source));
    let again = schemadiff::diff(&st2, Dialect::Sqlite, &ss2, Dialect::Sqlite);
    assert!(
        again.is_empty(),
        "{:?}",
        again.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
    );
    assert_eq!(
        count(&mut app, &target, "UPDATE people SET id = id"),
        1,
        "the row was kept"
    );
    // The way back restores the old shape (the dropped table comes back empty).
    let back = script::run(&mut app, &target, Dialect::Sqlite, &m.down).unwrap();
    assert!(back.done, "{}", script::report_text(&back));
    let st3 = schema(&mut app, &target);
    assert!(st3.table("gone").is_some() && st3.table("pets").is_none());
    let _ = std::fs::remove_dir_all(d1);
    let _ = std::fs::remove_dir_all(d2);
}

#[test]
fn a_migration_makes_the_views_and_triggers_alike() {
    final_forge::register_languages();
    let (a, da) = db("mig_a", BASE);
    let (b, db_) = db(
        "mig_b",
        "CREATE TABLE people (id integer PRIMARY KEY, name text NOT NULL, email text, born integer);
         CREATE VIEW v_people AS SELECT id, name, email FROM people;
         CREATE VIEW v_adults AS SELECT id FROM people WHERE born < 2000;
         CREATE TABLE log (what text);",
    );
    let mut app = app();
    let (ta, tb) = (target(&mut app, "A", &a), target(&mut app, "B", &b));
    let diff = schemadiff::diff_with_objects(
        &ta.schema,
        Dialect::Sqlite,
        &ta.objects,
        &tb.schema,
        Dialect::Sqlite,
        &tb.objects,
    );
    let text: Vec<String> = diff.entries.iter().map(|e| e.text()).collect();
    assert!(
        text.contains(&"Change the query of view v_people".to_string()),
        "{text:?}"
    );
    assert!(
        text.contains(&"Create view v_adults".to_string()),
        "{text:?}"
    );
    assert!(
        text.contains(&"Drop trigger trg_people on people".to_string()),
        "{text:?}"
    );
    let m = schemadiff::full_migration(Dialect::Sqlite, &diff);
    let r = script::run(&mut app, &a, Dialect::Sqlite, &m.up).unwrap();
    assert!(r.done, "{}", script::report_text(&r));
    let (ta2, tb2) = (target(&mut app, "A", &a), target(&mut app, "B", &b));
    assert!(ta2.objects.triggers.is_empty());
    let again = schemadiff::diff_with_objects(
        &ta2.schema,
        Dialect::Sqlite,
        &ta2.objects,
        &tb2.schema,
        Dialect::Sqlite,
        &tb2.objects,
    );
    assert!(
        again.entries.iter().all(|e| !e.change.is_object()),
        "{:?}",
        again.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
    );
    // The way back restores A's own views and trigger.
    let r = script::run(&mut app, &a, Dialect::Sqlite, &m.down).unwrap();
    assert!(r.done, "{}", script::report_text(&r));
    let back = target(&mut app, "A", &a);
    assert_eq!(back.objects.triggers.len(), 1);
    assert_eq!(back.objects.views.len(), 1);
    assert_eq!(back.objects.views[0].body, "SELECT id, name FROM people");
    for d in [da, db_] {
        let _ = std::fs::remove_dir_all(d);
    }
}

#[test]
fn the_create_script_of_a_database_builds_an_equal_one() {
    final_forge::register_languages();
    let (a, da) = db("dump_a", BASE);
    let (empty, de) = db("dump_b", "CREATE TABLE placeholder (x integer);");
    let mut app = app();
    let ta = target(&mut app, "A", &a);
    let s = schemadiff::dump(Dialect::Sqlite, Dialect::Sqlite, &ta.schema, &ta.objects);
    assert!(
        s.statements
            .iter()
            .any(|x| x.starts_with("CREATE VIEW v_people"))
            && s.statements
                .iter()
                .any(|x| x.starts_with("CREATE TRIGGER trg_people"))
    );
    // Run on the empty database (its placeholder table dropped first).
    count(&mut app, &empty, "DROP TABLE placeholder");
    let r = script::run(&mut app, &empty, Dialect::Sqlite, &s).unwrap();
    assert!(r.done, "{}", script::report_text(&r));
    let tb = target(&mut app, "B", &empty);
    let diff = schemadiff::diff_with_objects(
        &tb.schema,
        Dialect::Sqlite,
        &tb.objects,
        &ta.schema,
        Dialect::Sqlite,
        &ta.objects,
    );
    assert!(
        diff.entries.is_empty(),
        "{:?}",
        diff.entries.iter().map(|e| e.text()).collect::<Vec<_>>()
    );
    for d in [da, de] {
        let _ = std::fs::remove_dir_all(d);
    }
}
