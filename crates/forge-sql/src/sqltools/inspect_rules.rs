//! Inspection rules and script-level resolution: upserts, MERGE, data-modifying CTEs, ALTER TABLE,
//! cartesian products, grouping mistakes and hints.

use super::dialect::Dialect;
use super::inspect::{Diagnostic, apply_edits, inspect};
use super::resolve::Catalog;
use super::resolve::testing::shop;

fn run(d: Dialect, sql: &str) -> Vec<Diagnostic> {
    let schema = shop();
    let cat = Catalog::new(&schema, d);
    inspect(sql, &cat)
}

fn codes(d: &[Diagnostic]) -> Vec<&'static str> {
    d.iter().map(|d| d.code).collect()
}

#[test]
fn upsert_targets_and_excluded_columns_are_checked() {
    let ok = "INSERT INTO customers (id, name) VALUES (1, 'a') ON CONFLICT (id) DO UPDATE SET name = excluded.name WHERE customers.name <> excluded.name";
    assert!(
        run(Dialect::Sqlite, ok).is_empty(),
        "{:?}",
        run(Dialect::Sqlite, ok)
    );
    let d = run(
        Dialect::Postgres,
        "INSERT INTO customers (id, name) VALUES (1, 'a') ON CONFLICT (id) DO UPDATE SET nme = EXCLUDED.name",
    );
    assert_eq!(codes(&d), ["unknown-column"], "{d:?}");
    let d = run(
        Dialect::Postgres,
        "INSERT INTO customers (id, name) VALUES (1, 'a') ON CONFLICT (idd) DO NOTHING",
    );
    assert_eq!(codes(&d), ["unknown-column"], "{d:?}");
    let d = run(
        Dialect::Sqlite,
        "INSERT INTO customers (id, name) VALUES (1, 'a') ON CONFLICT (id) DO UPDATE SET name = excluded.nmee",
    );
    assert_eq!(codes(&d), ["unknown-column"], "{d:?}");
    // MySQL: VALUES(col) and the SET form of INSERT.
    assert!(run(Dialect::MySql, "INSERT INTO customers (id, name) VALUES (1, 'a') ON DUPLICATE KEY UPDATE name = VALUES(name)").is_empty());
    assert!(
        run(
            Dialect::MySql,
            "INSERT INTO customers SET id = 1, name = 'a'"
        )
        .is_empty()
    );
    assert_eq!(
        codes(&run(
            Dialect::MySql,
            "INSERT INTO customers SET id = 1, nme = 'a'"
        )),
        ["unknown-column"]
    );
}

#[test]
fn merge_names_are_checked() {
    let ok = "MERGE INTO customers c USING (SELECT 1 AS id, 'x' AS name) s ON c.id = s.id WHEN MATCHED THEN UPDATE SET name = s.name WHEN NOT MATCHED THEN INSERT (id, name) VALUES (s.id, s.name)";
    assert!(
        run(Dialect::Postgres, ok).is_empty(),
        "{:?}",
        run(Dialect::Postgres, ok)
    );
    let d = run(
        Dialect::Postgres,
        "MERGE INTO customers c USING orders o ON c.id = o.customer_id WHEN MATCHED THEN UPDATE SET nme = 'x'",
    );
    assert_eq!(codes(&d), ["unknown-column"], "{d:?}");
    let d = run(
        Dialect::Postgres,
        "MERGE INTO customerz c USING orders o ON c.id = o.customer_id WHEN MATCHED THEN DELETE",
    );
    assert!(codes(&d).contains(&"unknown-table"), "{d:?}");
}

#[test]
fn data_modifying_ctes_are_read() {
    let sql = "WITH moved AS (DELETE FROM orders WHERE total < 1 RETURNING *) INSERT INTO products (id, title) SELECT id, 'x' FROM moved";
    let d = run(Dialect::Postgres, sql);
    assert!(d.is_empty(), "{d:?}");
    let d = run(
        Dialect::Postgres,
        "WITH moved AS (DELETE FROM ordrs WHERE total < 1 RETURNING *) SELECT * FROM moved",
    );
    assert_eq!(codes(&d), ["unknown-table"], "{d:?}");
}

#[test]
fn alter_table_changes_what_later_statements_see() {
    assert!(
        run(
            Dialect::Generic,
            "ALTER TABLE customers ADD COLUMN phone TEXT; SELECT phone FROM customers"
        )
        .is_empty()
    );
    let d = run(
        Dialect::Generic,
        "ALTER TABLE customers DROP COLUMN email; SELECT email FROM customers",
    );
    assert_eq!(codes(&d), ["unknown-column"], "{d:?}");
    assert!(
        run(
            Dialect::Generic,
            "ALTER TABLE customers RENAME COLUMN email TO mail; SELECT mail FROM customers"
        )
        .is_empty()
    );
    let d = run(
        Dialect::Generic,
        "ALTER TABLE customers RENAME COLUMN email TO mail; SELECT email FROM customers",
    );
    assert_eq!(codes(&d), ["unknown-column"], "{d:?}");
    assert!(
        run(
            Dialect::Generic,
            "ALTER TABLE customers RENAME TO clients; SELECT name FROM clients"
        )
        .is_empty()
    );
    let d = run(
        Dialect::Generic,
        "ALTER TABLE customers RENAME TO clients; SELECT name FROM customers",
    );
    assert_eq!(codes(&d), ["unknown-table"], "{d:?}");
    // The statement itself: an unknown column to drop, an unknown table.
    assert_eq!(
        codes(&run(
            Dialect::Generic,
            "ALTER TABLE customers DROP COLUMN nope"
        )),
        ["unknown-column"]
    );
    assert_eq!(
        codes(&run(
            Dialect::Generic,
            "ALTER TABLE nowhere ADD COLUMN a INT"
        )),
        ["unknown-table"]
    );
    // MySQL forms.
    assert!(run(Dialect::MySql, "ALTER TABLE customers MODIFY COLUMN name VARCHAR(80) NOT NULL, CHANGE email mail VARCHAR(80); SELECT mail FROM customers").is_empty());
}

#[test]
fn a_comma_join_nothing_connects_is_a_cartesian_product() {
    let d = run(
        Dialect::Generic,
        "SELECT * FROM customers c, orders o WHERE c.name = 'a'",
    );
    assert_eq!(codes(&d), ["cartesian-product"], "{d:?}");
    let d = run(Dialect::Generic, "SELECT * FROM customers c, orders o");
    assert_eq!(codes(&d), ["cartesian-product"], "{d:?}");
    assert!(
        run(
            Dialect::Generic,
            "SELECT * FROM customers c, orders o WHERE o.customer_id = c.id AND o.total > 3"
        )
        .is_empty()
    );
    assert!(run(Dialect::Generic, "SELECT * FROM customers c, orders o, order_items i WHERE o.customer_id = c.id AND i.order_id = o.id").is_empty());
    let d = run(
        Dialect::Generic,
        "SELECT * FROM customers c, orders o, order_items i WHERE o.customer_id = c.id",
    );
    assert_eq!(codes(&d), ["cartesian-product"], "{d:?}");
}

#[test]
fn grouping_mistakes_are_found() {
    let d = run(
        Dialect::Postgres,
        "SELECT c.name, c.email, count(*) FROM customers c GROUP BY c.name",
    );
    assert_eq!(codes(&d), ["group-by-missing"], "{d:?}");
    assert_eq!(
        apply_edits(
            "SELECT c.name, c.email, count(*) FROM customers c GROUP BY c.name",
            &d[0].fixes[0].edits
        ),
        "SELECT c.name, c.email, count(*) FROM customers c GROUP BY c.name, c.email"
    );
    // Grouped by the primary key, by an alias or an ordinal, or SQLite's leniency: fine.
    assert!(
        run(
            Dialect::Postgres,
            "SELECT c.name, c.email, count(*) FROM customers c GROUP BY c.id"
        )
        .is_empty()
    );
    assert!(
        run(
            Dialect::Postgres,
            "SELECT lower(c.name) AS n, count(*) FROM customers c GROUP BY n"
        )
        .is_empty()
    );
    assert!(
        run(
            Dialect::Postgres,
            "SELECT c.name, count(*) FROM customers c GROUP BY 1"
        )
        .is_empty()
    );
    assert!(
        run(
            Dialect::Sqlite,
            "SELECT c.name, c.email, count(*) FROM customers c GROUP BY c.name"
        )
        .is_empty()
    );
    // An aggregate beside a bare column with no GROUP BY at all.
    assert_eq!(
        codes(&run(
            Dialect::Generic,
            "SELECT name, count(*) FROM customers"
        )),
        ["group-by-missing"]
    );
    // Aggregates are not allowed in WHERE.
    let d = run(
        Dialect::Generic,
        "SELECT customer_id FROM orders WHERE sum(total) > 3 GROUP BY customer_id",
    );
    assert!(codes(&d).contains(&"aggregate-in-where"), "{d:?}");
    assert!(
        run(
            Dialect::Generic,
            "SELECT customer_id FROM orders GROUP BY customer_id HAVING sum(total) > 3"
        )
        .is_empty()
    );
}

#[test]
fn unused_tables_conversions_and_repeated_names_are_hints() {
    let d = run(
        Dialect::Generic,
        "SELECT c.name FROM customers c JOIN orders o ON 1 = 1",
    );
    assert!(codes(&d).contains(&"unused-table"), "{d:?}");
    assert!(
        run(
            Dialect::Generic,
            "SELECT c.name FROM customers c JOIN orders o ON o.customer_id = c.id"
        )
        .is_empty()
    );
    assert!(
        run(
            Dialect::Generic,
            "SELECT * FROM customers c JOIN orders o ON 1 = 1"
        )
        .iter()
        .all(|d| d.code != "unused-table")
    );
    let d = run(
        Dialect::Generic,
        "SELECT 1 FROM customers c JOIN orders o ON o.customer_id = c.name",
    );
    assert!(codes(&d).contains(&"implicit-conversion"), "{d:?}");
    let d = run(
        Dialect::Generic,
        "SELECT 1 FROM orders WHERE created = 20240101",
    );
    assert!(codes(&d).contains(&"implicit-conversion"), "{d:?}");
    let d = run(
        Dialect::Generic,
        "SELECT name AS a, email AS a FROM customers",
    );
    assert_eq!(codes(&d), ["duplicate-output-name"], "{d:?}");
}
