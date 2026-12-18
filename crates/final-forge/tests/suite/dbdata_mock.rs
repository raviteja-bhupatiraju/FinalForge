//! Mock data: plans guessed from column names, seeds, uniqueness and constraint-respecting fills.

use crate::support_ff_ide_a_d_dbdata::{cells, customer_def, dir, one, open};
use final_forge::dbdata::Db;
use final_forge::dbdata::mock::{Gen, Generator, fill_table, infer_plans};
use final_forge::dbdata::{CANCELLED, Progress, mock, no_report};
use final_forge::sqltools::ddl::ColumnDef;

#[test]
fn mock_plans_are_inferred_from_column_names() {
    final_forge::register_languages();
    let def = customer_def();
    let plans = infer_plans(&def, &[]);
    let how = |n: &str| plans.iter().find(|p| p.name == n).unwrap().how.clone();
    assert_eq!(how("id"), Gen::Sequence { start: 1, step: 1 });
    assert_eq!(how("first_name"), Gen::FirstName);
    assert_eq!(how("email"), Gen::Email);
    assert!(matches!(how("created"), Gen::Date { .. }));
    assert_eq!(how("qty"), Gen::Int { min: 1, max: 100 });
    assert!(
        matches!(how("price"), Gen::Decimal { min, max, scale: 2 } if min == 1.0 && max == 1000.0)
    );
    assert_eq!(how("active"), Gen::Bool);
    assert_eq!(how("country"), Gen::Country);
    assert!(plans.iter().find(|p| p.name == "email").unwrap().unique);
}

#[test]
fn mock_rows_repeat_for_the_same_seed_and_chunking_and_keep_unique_columns_unique() {
    final_forge::register_languages();
    let plans = infer_plans(&customer_def(), &[]);
    let a = Generator::new(plans.clone(), 42).next_rows(50);
    let b = Generator::new(plans.clone(), 42).next_rows(50);
    let c = Generator::new(plans.clone(), 43).next_rows(50);
    assert_eq!(a, b, "the same seed, the same rows");
    assert_ne!(a, c);
    // In chunks or at once: the same.
    let mut g = Generator::new(plans.clone(), 42);
    let mut chunks = g.next_rows(20);
    chunks.extend(g.next_rows(30));
    assert_eq!(chunks, a);
    let emails: std::collections::HashSet<_> = a.iter().map(|r| r[2].text.clone()).collect();
    assert_eq!(emails.len(), 50, "unique emails");
}

#[test]
fn civil_date_conversion_round_trips() {
    // A generated day is a real date.
    assert_eq!(
        mock::civil_from_days(mock::days_from_civil(2024, 2, 29)),
        (2024, 2, 29)
    );
    assert_eq!(mock::days_from_civil(1970, 1, 1), 0);
}

#[test]
fn a_table_is_filled_with_rows_that_respect_its_constraints() {
    final_forge::register_languages();
    let d = dir("mock");
    let mut db = open(&d.join("a.db"));
    db.exec("CREATE TABLE mock_parent (id integer PRIMARY KEY)")
        .unwrap();
    db.exec("INSERT INTO mock_parent VALUES (10), (20), (30)")
        .unwrap();
    db.exec("CREATE TABLE mock_people (id integer PRIMARY KEY, first_name text, email varchar(60) NOT NULL UNIQUE, created date, qty integer, price numeric(10,2), active boolean, note varchar(12), country text, parent_id integer REFERENCES mock_parent (id))").unwrap();
    let mut def = customer_def();
    def.columns.push(ColumnDef::new("parent_id", "integer"));
    let parents = mock::parent_values(&mut db, "mock_parent", "id", 100).unwrap();
    assert_eq!(parents.len(), 3);
    let mut plans = infer_plans(&def, &[("parent_id".to_string(), parents)]);
    plans
        .iter_mut()
        .find(|p| p.name == "note")
        .unwrap()
        .null_rate = 0.5;
    let n = fill_table(&mut db, &def, plans.clone(), 1500, 7, &mut no_report()).unwrap();
    assert_eq!(n, 1500);
    assert_eq!(one(&mut db, "SELECT count(*) FROM mock_people"), "1500");
    assert_eq!(
        one(&mut db, "SELECT count(DISTINCT email) FROM mock_people"),
        "1500"
    );
    assert_eq!(
        one(
            &mut db,
            "SELECT count(*) FROM mock_people WHERE parent_id NOT IN (10, 20, 30)"
        ),
        "0"
    );
    assert_eq!(
        one(
            &mut db,
            "SELECT count(*) FROM mock_people WHERE length(note) > 12"
        ),
        "0",
        "varchar(12) is respected"
    );
    let nulls: i64 = one(
        &mut db,
        "SELECT count(*) FROM mock_people WHERE note IS NULL",
    )
    .parse()
    .unwrap();
    assert!(
        (500..1000).contains(&nulls),
        "about half of the notes are NULL: {nulls}"
    );
    assert_eq!(
        one(
            &mut db,
            "SELECT count(*) FROM mock_people WHERE qty < 1 OR qty > 100"
        ),
        "0"
    );
    assert_eq!(
        one(
            &mut db,
            "SELECT count(*) FROM mock_people WHERE created < '2015-01-01' OR created > '2025-12-31'"
        ),
        "0"
    );
    assert_eq!(
        one(&mut db, "SELECT min(id) || '-' || max(id) FROM mock_people"),
        "1-1500"
    );
    // The same seed into another database gives the same rows.
    let mut other = open(&d.join("b.db"));
    other
        .exec("CREATE TABLE mock_parent (id integer PRIMARY KEY)")
        .unwrap();
    other
        .exec("INSERT INTO mock_parent VALUES (10), (20), (30)")
        .unwrap();
    other.exec("CREATE TABLE mock_people (id integer PRIMARY KEY, first_name text, email varchar(60) NOT NULL UNIQUE, created date, qty integer, price numeric(10,2), active boolean, note varchar(12), country text, parent_id integer REFERENCES mock_parent (id))").unwrap();
    fill_table(&mut other, &def, plans, 1500, 7, &mut no_report()).unwrap();
    assert_eq!(
        cells(&mut db, "SELECT * FROM mock_people ORDER BY id"),
        cells(&mut other, "SELECT * FROM mock_people ORDER BY id")
    );
    // A canceled fill leaves nothing.
    let mut db3 = open(&d.join("c.db"));
    db3.exec("CREATE TABLE mock_people (id integer PRIMARY KEY, first_name text, email varchar(60) UNIQUE, created date, qty integer, price numeric(10,2), active boolean, note varchar(12), country text)").unwrap();
    let mut def3 = customer_def();
    def3.columns.truncate(9);
    let err = fill_table(
        &mut db3,
        &def3,
        infer_plans(&def3, &[]),
        5000,
        1,
        &mut |_: &Progress| false,
    )
    .unwrap_err();
    assert_eq!(err, CANCELLED);
    assert_eq!(one(&mut db3, "SELECT count(*) FROM mock_people"), "0");
    let _ = std::fs::remove_dir_all(d);
}
