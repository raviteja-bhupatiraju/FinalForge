use super::*;

#[test]
fn a_drop_lands_on_the_canvas_inside_its_edges_only() {
    let origin = Point::new(100, 60);
    assert!(
        point_in(origin, 300, 200, Point::new(100, 60)),
        "the top-left corner is inside"
    );
    assert!(point_in(origin, 300, 200, Point::new(399, 259)));
    assert!(
        !point_in(origin, 300, 200, Point::new(400, 100)),
        "the right edge is outside"
    );
    assert!(
        !point_in(origin, 300, 200, Point::new(150, 260)),
        "the bottom edge is outside"
    );
    assert!(!point_in(origin, 300, 200, Point::new(99, 100)));
    assert!(!point_in(origin, 300, 200, Point::new(150, 59)));
}

#[test]
fn only_odbc_to_sql_server_gets_its_own_dialect_of_limits() {
    let odbc = |cs: &str, dsn: &str| ConnectionDef {
        name: "x".into(),
        engine: "odbc".into(),
        connection_string: cs.into(),
        dsn: dsn.into(),
        ..Default::default()
    };
    assert!(is_sql_server(&odbc(
        "Driver={ODBC Driver 17 for SQL Server};Server=db;",
        ""
    )));
    assert!(is_sql_server(&odbc("", "MSSQL_prod")));
    assert!(!is_sql_server(&odbc("Driver={PostgreSQL Unicode};", "pg")));
    assert!(!is_sql_server(&ConnectionDef {
        name: "x".into(),
        engine: "sqlite".into(),
        database: "sql server notes.db".into(),
        ..Default::default()
    }));
}

#[test]
fn parameters_are_typed_by_what_they_look_like() {
    let Value::Items(items) = param_items(&[
        ("n".into(), "42".into()),
        ("f".into(), "1.5".into()),
        ("t".into(), "it's".into()),
        ("z".into(), "NULL".into()),
    ]) else {
        panic!("items")
    };
    let kind = |k: usize| {
        items[k]
            .iter()
            .find(|(n, _)| n == "DataType")
            .map(|(_, v)| v.clone())
    };
    assert_eq!(kind(0), Some(Value::Ident("ftLargeint".into())));
    assert_eq!(kind(1), Some(Value::Ident("ftFloat".into())));
    assert_eq!(kind(2), Some(Value::Ident("ftString".into())));
    // NULL is an empty value of a number type: the engine binds a NULL.
    assert_eq!(
        items[3]
            .iter()
            .find(|(n, _)| n == "Value")
            .map(|(_, v)| v.clone()),
        Some(Value::Str(String::new()))
    );
    // The text is kept as typed, quote and all: it is a value, not SQL.
    assert_eq!(
        items[2]
            .iter()
            .find(|(n, _)| n == "Value")
            .map(|(_, v)| v.clone()),
        Some(Value::Str("it's".into()))
    );
}
