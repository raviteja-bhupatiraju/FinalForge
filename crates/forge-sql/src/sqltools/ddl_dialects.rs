//! The designer's DDL: column order, renames with a rebuild, index options per dialect.

use super::ddl::{self, Change, ColumnDef, IndexDef, Match, TableDef};
use super::dialect::Dialect;

fn people() -> TableDef {
    let mut t = TableDef::new("people");
    for (n, ty) in [
        ("id", "integer"),
        ("name", "text"),
        ("email", "text"),
        ("born", "integer"),
    ] {
        let mut c = ColumnDef::new(n, ty);
        c.original = Some(n.to_string());
        t.columns.push(c);
    }
    t.primary_key = vec!["id".into()];
    t
}

#[test]
fn reordering_columns_is_a_change_per_dialect() {
    let old = people();
    let mut new = old.clone();
    let born = new.columns.remove(3);
    new.columns.insert(1, born);
    let changes = ddl::diff_table(&old, &new, Match::ByOriginal);
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert!(
        matches!(&changes[0], Change::ReorderColumns { to, .. } if to == &["id", "born", "name", "email"])
    );
    assert_eq!(
        changes[0].describe(),
        "Reorder the columns: id, born, name, email"
    );
    // Back again with the inverse.
    let mut back = new.clone();
    ddl::apply(&mut back, &changes[0].inverse());
    assert_eq!(
        back.columns
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["id", "name", "email", "born"]
    );
    // SQLite and DuckDB rebuild the table, keeping the rows.
    for d in [Dialect::Sqlite, Dialect::DuckDb] {
        let s = ddl::script(d, std::slice::from_ref(&old), &changes);
        let text = s.text();
        assert!(
            text.contains("INSERT INTO")
                && text.contains("DROP TABLE")
                && text.contains("RENAME TO"),
            "{d:?}: {text}"
        );
        assert!(
            text.find("born integer").unwrap() < text.find("name text").unwrap(),
            "{text}"
        );
    }
    // MySQL moves the column with MODIFY ... AFTER.
    let s = ddl::script(Dialect::MySql, std::slice::from_ref(&old), &changes);
    assert_eq!(s.statements.len(), 1, "{:?}", s.statements);
    assert!(
        s.statements[0].contains("MODIFY COLUMN born integer AFTER id"),
        "{:?}",
        s.statements
    );
    // PostgreSQL cannot: no statement, and the script says so.
    let s = ddl::script(Dialect::Postgres, &[old], &changes);
    assert!(s.statements.is_empty());
    assert!(
        s.risks
            .iter()
            .any(|r| r.text.contains("cannot move the columns")),
        "{:?}",
        s.risks
    );
}

#[test]
fn a_renamed_table_that_is_rebuilt_is_renamed_first() {
    let old = people();
    let mut new = old.clone();
    new.name = "persons".into();
    new.columns.retain(|c| c.name != "email");
    let changes = ddl::diff_table(&old, &new, Match::ByOriginal);
    let s = ddl::script(Dialect::Sqlite, &[old], &changes);
    let first = &s.statements[0];
    let rename_at = s
        .statements
        .iter()
        .position(|x| x == "ALTER TABLE people RENAME TO persons")
        .unwrap_or(usize::MAX);
    let create_at = s
        .statements
        .iter()
        .position(|x| x.starts_with("CREATE TABLE persons__new"))
        .unwrap_or(usize::MAX);
    assert!(rename_at < create_at, "{:?}", s.statements);
    // The rebuild works under the new name.
    assert!(
        s.statements.iter().any(|x| x == "DROP TABLE persons"),
        "{:?} {first}",
        s.statements
    );
    assert!(
        !s.statements.iter().any(|x| x.contains("FROM people")),
        "{:?}",
        s.statements
    );
}

#[test]
fn index_options_are_written_by_dialect() {
    let mut i = IndexDef {
        name: "ix".into(),
        columns: vec!["name".into(), "lower(email)".into()],
        column_options: vec!["DESC".into()],
        method: "btree".into(),
        include: vec!["born".into()],
        where_clause: Some("born > 18".into()),
        ..Default::default()
    };
    let t = {
        let mut t = people();
        t.indexes = vec![i.clone()];
        t
    };
    let pg = ddl::create_table(Dialect::Postgres, &t);
    assert!(pg.iter().any(|s| s == "CREATE INDEX ix ON people (name DESC, lower(email)) INCLUDE (born) WHERE born > 18"), "{pg:?}");
    i.method = "gin".into();
    let t2 = TableDef {
        indexes: vec![i],
        ..t.clone()
    };
    let pg = ddl::create_table(Dialect::Postgres, &t2);
    assert!(
        pg.iter()
            .any(|s| s.starts_with("CREATE INDEX ix ON people USING gin (")),
        "{pg:?}"
    );
    let lite = ddl::create_table(Dialect::Sqlite, &t);
    assert!(
        lite.iter()
            .any(|s| s == "CREATE INDEX ix ON people (name DESC, lower(email)) WHERE born > 18"),
        "{lite:?}"
    );
    // A changed option is a changed index.
    let mut changed = t.clone();
    changed.indexes[0].column_options = vec![];
    let ch = ddl::diff_table(&t, &changed, Match::ByName);
    assert!(
        ch.iter().any(|c| matches!(c, Change::DropIndex { .. }))
            && ch.iter().any(|c| matches!(c, Change::AddIndex { .. })),
        "{ch:?}"
    );
}
