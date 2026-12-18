//! Completion: snippets, values by column type and signature help.

use super::complete::{ItemKind, complete, signature_help};
use super::dialect::Dialect;
use super::resolve::Catalog;
use super::resolve::testing::shop;

fn complete_at(d: Dialect, sql: &str) -> super::complete::Completion {
    let schema = shop();
    let cat = Catalog::new(&schema, d);
    let offset = sql.find('|').expect("a caret");
    let text = sql.replacen('|', "", 1);
    complete(&text, offset, &cat)
}

fn labels(c: &super::complete::Completion) -> Vec<&str> {
    c.items.iter().map(|i| i.label.as_str()).collect()
}

#[test]
fn snippets_start_statements_and_joins() {
    let c = complete_at(Dialect::Generic, "sel|");
    let s = c
        .items
        .iter()
        .find(|i| i.label == "sel" && i.kind == ItemKind::Snippet)
        .expect("the sel snippet");
    assert_eq!(s.insert_text, "SELECT * FROM ");
    assert_eq!(s.caret, Some(s.insert_text.len()));
    let c = complete_at(Dialect::Generic, "ins|");
    let s = c.items.iter().find(|i| i.label == "ins").unwrap();
    assert_eq!(s.insert_text, "INSERT INTO  () VALUES ()");
    assert_eq!(s.caret, Some("INSERT INTO ".len()));
    let c = complete_at(Dialect::Generic, "SELECT * FROM customers c |");
    assert!(labels(&c).contains(&"LEFT JOIN ... ON"), "{:?}", labels(&c));
}

#[test]
fn values_are_suggested_by_the_column_type() {
    let c = complete_at(
        Dialect::Postgres,
        "INSERT INTO orders (customer_id, total, created) VALUES (1, 2.5, |)",
    );
    assert!(labels(&c).contains(&"now()"), "{:?}", labels(&c));
    assert!(labels(&c).contains(&"DEFAULT") && labels(&c).contains(&"NULL"));
    let c = complete_at(
        Dialect::Generic,
        "INSERT INTO customers (id, name) VALUES (1, |)",
    );
    let q = c
        .items
        .iter()
        .find(|i| i.label == "''")
        .expect("an empty text");
    assert_eq!(q.caret, Some(1));
    let c = complete_at(
        Dialect::Generic,
        "INSERT INTO orders (customer_id, total) VALUES (|)",
    );
    assert!(labels(&c).contains(&"0"), "{:?}", labels(&c));
    // Without a column list the table's own order is used.
    let c = complete_at(Dialect::Sqlite, "INSERT INTO orders VALUES (1, 2, 3, |)");
    assert!(labels(&c).contains(&"datetime('now')"), "{:?}", labels(&c));
    // A nested call does not move the position.
    let c = complete_at(
        Dialect::Generic,
        "INSERT INTO customers (id, name) VALUES (abs(1, 2), |)",
    );
    assert!(labels(&c).contains(&"''"), "{:?}", labels(&c));
}

#[test]
fn signature_help_names_the_parameter_being_written() {
    let schema = shop();
    let cat = Catalog::new(&schema, Dialect::Generic);
    let at = |sql: &str| {
        let off = sql.find('|').unwrap();
        signature_help(&sql.replacen('|', "", 1), off, &cat)
    };
    let h = at("SELECT round(total, |) FROM orders").expect("round");
    assert_eq!(h.name, "ROUND");
    assert_eq!(h.params, ["x", "digits"]);
    assert_eq!(h.active, 1);
    let h = at("SELECT coalesce(a, (b + 1), |").expect("coalesce");
    assert_eq!(h.active, 2);
    assert_eq!(at("SELECT round(|").unwrap().active, 0);
    // Nested calls: the inner one answers.
    assert_eq!(at("SELECT round(lower(|), 2)").unwrap().name, "LOWER");
    assert_eq!(at("SELECT round(lower(x), |2)").unwrap().name, "ROUND");
    // Not in a call, in a string, or for an unknown function.
    assert!(at("SELECT |").is_none());
    assert!(at("SELECT round('a, |b')").is_none());
    assert!(at("SELECT nosuchfunction(|)").is_none());
    assert!(at("INSERT INTO customers (|)").is_none());
}
