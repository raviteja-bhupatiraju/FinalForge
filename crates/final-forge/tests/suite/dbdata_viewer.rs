//! Database data viewer on SQLite files: paging, filtering, sorting, quick filters, the
//! clipboard text of a selection, edits applied as one unit and keyset paging.

use crate::support_ff_ide_a_d_dbdata::{big, cells, dir, one, open, people};
use final_forge::dbdata::Db;
use final_forge::dbdata::formats::{ExportOptions, Fmt, to_text};
use final_forge::dbdata::viewer::{TableView, apply_changes, rows_from_clipboard};
use final_forge::sqlrun::result::{Cell, ColKind};
use final_forge::sqltools::dialect::Dialect;

// ---- the viewer ---------------------------------------------------------------------------

#[test]
fn a_table_is_browsed_page_by_page_with_a_filter_and_a_sort() {
    final_forge::register_languages();
    let d = dir("view");
    let mut db = open(&d.join("a.db"));
    big(&mut db);
    let cols: Vec<String> = ["id", "grp", "v"].iter().map(|s| s.to_string()).collect();
    let mut view = TableView::new(Dialect::Sqlite, "big", cols, vec!["id".into()]);
    view.page_size = 100;
    view.offset = 200;
    let rs = db.query(&view.select_sql()).unwrap();
    assert_eq!(
        rs.rows.len(),
        101,
        "a page and one more row to know there is a next page"
    );
    assert_eq!(rs.rows[0][0].text, "201");
    assert_eq!(one(&mut db, &view.count_sql()), "10000");
    // The pages together are the table, once.
    let mut seen = 0usize;
    let mut v2 = view.clone();
    v2.page_size = 1000;
    v2.offset = 0;
    v2.order = vec![("id".into(), false)];
    loop {
        let rs = db.query(&v2.select_sql()).unwrap();
        seen += rs.rows.len().min(1000);
        if rs.rows.len() <= 1000 {
            break;
        }
        v2.offset = v2.next_offset();
    }
    assert_eq!(seen, 10_000);
    assert_eq!(view.last_offset(10_000), 9_900);
    // A filter and a sort.
    view.offset = 0;
    view.add_condition("grp = 'g3'");
    view.add_condition("v > 100");
    assert!(view.filter.contains(") AND ("), "{}", view.filter);
    let want = (1..=10_000).filter(|x| x % 7 == 3 && x * 2 > 100).count();
    assert_eq!(one(&mut db, &view.count_sql()), want.to_string());
    view.toggle_sort("v", false);
    view.toggle_sort("v", false);
    assert!(view.select_sql().contains("ORDER BY v DESC"));
    let rs = db.query(&view.select_sql()).unwrap();
    assert_eq!(
        rs.rows[0][2].text, "19998",
        "the largest v first: 9999 % 7 == 3"
    );
    view.toggle_sort("v", false);
    assert!(view.order.is_empty(), "a third click ends the sort");
    // Hidden columns are not fetched, the key is.
    let mut hid = view.clone();
    hid.hidden = vec!["grp".into(), "id".into()];
    let sql = hid.select_sql();
    assert!(sql.starts_with("SELECT id, v FROM big"), "{sql}");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn distinct_values_quick_filters_and_the_clipboard() {
    final_forge::register_languages();
    let d = dir("quick");
    let mut db = open(&d.join("a.db"));
    big(&mut db);
    let view = TableView::new(
        Dialect::Sqlite,
        "big",
        vec!["id".into(), "grp".into(), "v".into()],
        vec!["id".into()],
    );
    let vals = cells(&mut db, &view.distinct_sql("grp", 100));
    assert_eq!(vals.len(), 7);
    use final_forge::dbdata::viewer::QuickFilter;
    let c =
        QuickFilter::Contains.condition(Dialect::Sqlite, "grp", &Cell::text("g1"), ColKind::Text);
    assert_eq!(
        one(&mut db, &format!("SELECT count(*) FROM big WHERE {c}")),
        (1..=10_000).filter(|x| x % 7 == 1).count().to_string()
    );
    let e = QuickFilter::Equals.condition(Dialect::Sqlite, "v", &Cell::text("20"), ColKind::Number);
    assert_eq!(e, "v = 20");
    let like = QuickFilter::StartsWith.condition(
        Dialect::Sqlite,
        "grp",
        &Cell::text("100%"),
        ColKind::Text,
    );
    assert!(
        like.contains("100\\%%") && like.contains("ESCAPE"),
        "{like}"
    );
    assert_eq!(
        QuickFilter::Equals.condition(Dialect::Sqlite, "grp", &Cell::null(), ColKind::Text),
        "grp IS NULL"
    );
    let rows = rows_from_clipboard("1\tx\tNULL\n\n2\t\\N\ty\n");
    assert_eq!(rows.len(), 2);
    assert!(rows[0][2].null && rows[1][1].null && rows[1][2].text == "y");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn changes_are_one_unit_a_failure_rolls_them_all_back() {
    final_forge::register_languages();
    let d = dir("unit");
    let mut db = people(&d.join("a.db"));
    db.exec("CREATE UNIQUE INDEX people_name ON people (name)")
        .unwrap();
    let statements = vec![
        "UPDATE people SET note = 'changed' WHERE id = 1".to_string(),
        "INSERT INTO people (id, name) VALUES (9, 'Alan Turing')".to_string(),
        "DELETE FROM people WHERE id = 2".to_string(),
    ];
    let err = apply_changes(&mut db, &statements).unwrap_err();
    assert_eq!(
        err.0, 1,
        "the second statement is the one that failed: {}",
        err.1
    );
    assert_eq!(
        one(&mut db, "SELECT note FROM people WHERE id = 1"),
        "first, \"quoted\"",
        "the update was rolled back"
    );
    assert_eq!(one(&mut db, "SELECT count(*) FROM people"), "3");
    let ok = vec![
        "UPDATE people SET note = 'changed' WHERE id = 1".to_string(),
        "DELETE FROM people WHERE id = 2".to_string(),
    ];
    assert_eq!(apply_changes(&mut db, &ok).unwrap(), 2);
    assert_eq!(
        one(&mut db, "SELECT note FROM people WHERE id = 1"),
        "changed"
    );
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn the_clipboard_text_of_a_selection() {
    final_forge::register_languages();
    let d = dir("clip");
    let mut db = people(&d.join("a.db"));
    let rs = db.query("SELECT * FROM people ORDER BY id").unwrap();
    let mut o = ExportOptions::new(Fmt::Markdown, Dialect::Sqlite);
    let md = to_text(&rs, Some(&[0, 2]), &o).unwrap();
    assert_eq!(md.lines().count(), 4, "header, rule, two rows: {md}");
    o.fmt = Fmt::Xlsx;
    assert!(to_text(&rs, None, &o).is_err());
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn keyset_paging_reads_every_row_once_in_key_order() {
    final_forge::register_languages();
    let d = dir("keyset");
    let mut db = open(&d.join("k.db"));
    db.exec("CREATE TABLE k (id integer PRIMARY KEY, code text)")
        .unwrap();
    db.exec("BEGIN").unwrap();
    for i in (1..=2500).rev() {
        db.exec(&format!("INSERT INTO k VALUES ({i}, 'c{i}')"))
            .unwrap();
    }
    db.exec("COMMIT").unwrap();
    let mut seen: Vec<i64> = Vec::new();
    let mut pages = 0;
    db.for_each_page_keyed(
        "SELECT \"id\", \"code\" FROM \"k\"",
        &["id".to_string()],
        1000,
        &mut |rs| {
            pages += 1;
            seen.extend(rs.rows.iter().map(|r| r[0].text.parse::<i64>().unwrap()));
            true
        },
    )
    .unwrap();
    assert_eq!(pages, 3);
    assert_eq!(seen, (1..=2500).collect::<Vec<i64>>());
    // A text key pages the same way.
    let mut codes = 0usize;
    db.for_each_page_keyed(
        "SELECT \"id\", \"code\" FROM \"k\"",
        &["code".to_string()],
        700,
        &mut |rs| {
            codes += rs.rows.len();
            true
        },
    )
    .unwrap();
    assert_eq!(codes, 2500);
    let _ = std::fs::remove_dir_all(d);
}
