use super::*;

fn branch(dialect: Dialect, descending: bool) -> Query {
    let mut q = Query::new(dialect);
    let t = q.add_table("numbers", 0, 0);
    let mut field = QField::column(t, "n");
    field.sort = if descending { Sort::Desc } else { Sort::Asc };
    q.fields.push(field);
    q.limit = Some(1);
    q.offset = Some(1);
    q
}

#[test]
fn compound_branches_keep_their_own_sort_and_page_in_sqlite() {
    let mut q = branch(Dialect::Sqlite, false);
    q.unions.push(Union {
        op: SetOp::UnionAll,
        query: Box::new(branch(Dialect::Sqlite, true)),
    });
    let mut params = vec![
        ("connection".into(), "qbe_compound_pages".into()),
        ("database".into(), ":memory:".into()),
    ];
    ccl::db::engine::execute(
        "sqlite",
        &params,
        "CREATE TABLE numbers(n INTEGER); INSERT INTO numbers VALUES (1), (2), (3), (4)",
    )
    .unwrap();
    let sql = q.to_sql();
    params.push(("sql".into(), sql.clone()));
    let result = ccl::db::engine::open("sqlite", &params).unwrap().load();
    let (_, rows) = result.unwrap_or_else(|e| panic!("{e}\n{sql}"));
    let values: Vec<_> = rows.iter().map(|r| r.values[0].display()).collect();
    assert_eq!(values, ["2", "3"]);
    ccl::db::engine::release("sqlite", "qbe_compound_pages");
}

#[test]
fn paged_compound_branches_parse_for_each_dialect() {
    for (dialect, sql_server) in [
        (Dialect::Sqlite, false),
        (Dialect::Postgres, false),
        (Dialect::MySql, false),
        (Dialect::Generic, false),
        (Dialect::Generic, true),
    ] {
        for (limit, offset) in [
            (Some(1), Some(1)),
            (Some(1), None),
            (None, Some(1)),
            (None, None),
        ] {
            let mut q = branch(dialect, false);
            q.sql_server = sql_server;
            q.limit = limit;
            q.offset = offset;
            let mut other = branch(dialect, true);
            other.limit = limit;
            other.offset = offset;
            q.unions.push(Union {
                op: SetOp::UnionAll,
                query: Box::new(other),
            });
            let sql = q.to_sql();
            let parsed = super::super::parser::parse_statement(&sql, dialect);
            assert!(
                parsed.errors.is_empty(),
                "{dialect:?}: {:?}\n{sql}",
                parsed.errors
            );
        }
    }
}

#[test]
fn nested_set_operations_keep_their_grouping_in_sqlite() {
    let mut a = branch(Dialect::Sqlite, false);
    a.limit = None;
    a.offset = None;
    a.fields[0].sort = Sort::None;
    let mut rhs = a.clone();
    rhs.unions.push(Union {
        op: SetOp::Except,
        query: Box::new(a.clone()),
    });
    a.unions.push(Union {
        op: SetOp::UnionAll,
        query: Box::new(rhs),
    });
    let mut params = vec![
        ("connection".into(), "qbe_compound_nested".into()),
        ("database".into(), ":memory:".into()),
    ];
    ccl::db::engine::execute(
        "sqlite",
        &params,
        "CREATE TABLE numbers(n INTEGER); INSERT INTO numbers VALUES (7)",
    )
    .unwrap();
    params.push(("sql".into(), a.to_sql()));
    let (_, rows) = ccl::db::engine::open("sqlite", &params)
        .unwrap()
        .load()
        .unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| r.values[0].display())
            .collect::<Vec<_>>(),
        ["7"]
    );
    ccl::db::engine::release("sqlite", "qbe_compound_nested");
}
