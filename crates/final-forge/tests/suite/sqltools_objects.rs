//! What the schema reader leaves out: view, trigger and index texts, and index options and
//! columns kept through a table rebuild.

use crate::support_ff_ide_a_d_sqltools::{BASE, app, count, db, target};
use final_forge::designer::ide::features::dbdesigner::script;
use final_forge::designer::ide::features::dbdesigner::table::DesignerModel;
use final_forge::sqltools::dialect::Dialect;
use final_forge::sqltools::{ddl, objects};

#[test]
fn views_triggers_and_index_texts_are_read() {
    final_forge::register_languages();
    let (spec, dir) = db("read", BASE);
    let mut app = app();
    let t = target(&mut app, "A", &spec);
    assert_eq!(
        t.objects
            .views
            .iter()
            .map(|v| v.name.as_str())
            .collect::<Vec<_>>(),
        ["v_people"]
    );
    assert_eq!(t.objects.views[0].body, "SELECT id, name FROM people");
    assert_eq!(t.objects.triggers.len(), 1);
    assert_eq!(t.objects.triggers[0].table, "people");
    assert!(t.objects.indexes.iter().any(|i| i.name == "ix_lower"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_rebuild_keeps_the_expression_and_partial_indexes_and_moves_columns_with_the_rows() {
    final_forge::register_languages();
    let (spec, dir) = db("rebuild", BASE);
    let mut app = app();
    let t = target(&mut app, "A", &spec);
    let mut defs = ddl::defs_of(&t.schema);
    objects::apply_index_options(&mut defs, &t.objects);
    let people = defs.iter().find(|d| d.name == "people").unwrap().clone();
    let lower = people
        .indexes
        .iter()
        .find(|i| i.name == "ix_lower")
        .expect("the expression index the schema reader skips");
    assert_eq!(lower.columns, ["lower(name)"]);
    let mail = people.indexes.iter().find(|i| i.name == "ix_mail").unwrap();
    assert_eq!(mail.column_options, ["DESC"]);
    assert_eq!(mail.where_clause.as_deref(), Some("email IS NOT NULL"));
    // Move "born" to the second place in the designer.
    let others: Vec<_> = defs
        .iter()
        .filter(|d| d.name != "people")
        .cloned()
        .collect();
    let triggers: Vec<_> = t
        .objects
        .triggers
        .iter()
        .filter(|x| x.table == "people")
        .cloned()
        .collect();
    assert_eq!(triggers.len(), 1);
    let mut m =
        DesignerModel::new(Dialect::Sqlite, "A", Some(people), others).with_triggers(triggers);
    let born = m
        .work
        .columns
        .iter()
        .position(|c| c.name == "born")
        .unwrap();
    for _ in 0..(born - 1) {
        let b = m
            .work
            .columns
            .iter()
            .position(|c| c.name == "born")
            .unwrap();
        m.move_column(b, true);
    }
    assert_eq!(
        m.work
            .columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["id", "born", "name", "email"]
    );
    let sc = m.script();
    assert!(
        sc.statements
            .iter()
            .any(|s| s.starts_with("INSERT INTO people__new")),
        "{:?}",
        sc.statements
    );
    assert!(
        sc.statements
            .iter()
            .any(|s| s == "CREATE INDEX ix_lower ON people (lower(name))"),
        "{:?}",
        sc.statements
    );
    assert!(
        sc.statements
            .iter()
            .any(|s| s == "CREATE INDEX ix_mail ON people (email DESC) WHERE email IS NOT NULL"),
        "{:?}",
        sc.statements
    );
    let r = script::run(&mut app, &spec, Dialect::Sqlite, &sc).unwrap();
    assert!(r.done, "{}", script::report_text(&r));
    let after = target(&mut app, "A", &spec);
    let cols: Vec<&str> = after
        .schema
        .table("people")
        .unwrap()
        .columns
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    assert_eq!(cols, ["id", "born", "name", "email"]);
    assert_eq!(
        after.objects.triggers.len(),
        1,
        "the trigger the rebuild dropped is written again"
    );
    assert_eq!(
        after.objects.views.len(),
        1,
        "and the view still reads the table"
    );
    assert_eq!(
        count(&mut app, &spec, "UPDATE people SET id = id"),
        3,
        "the rows came along"
    );
    assert_eq!(
        count(
            &mut app,
            &spec,
            "UPDATE people SET id = id WHERE born = 1912 AND name = 'Alan'"
        ),
        1
    );
    assert!(after.objects.indexes.iter().any(|i| i.name == "ix_lower"));
    let _ = std::fs::remove_dir_all(dir);
}
