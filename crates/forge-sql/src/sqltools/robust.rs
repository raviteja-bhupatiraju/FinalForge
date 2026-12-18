//! Robustness: no input, however broken or cut off, may panic any of the tools.

use super::complete::complete;
use super::dialect::Dialect;
use super::dialect_corpus::VALID;
use super::format::{FormatOptions, format};
use super::highlight::semantic;
use super::inspect::inspect;
use super::resolve::Catalog;
use super::resolve::testing::shop;
use super::usages::find_usages;

const CORPUS: &[&str] = &[
    "SELECT c.name, count(*) AS n FROM customers c LEFT JOIN orders o ON o.customer_id = c.id WHERE o.total > 5 AND c.name LIKE 'é%' GROUP BY c.name HAVING count(*) > 1 ORDER BY n DESC LIMIT 10 OFFSET 2",
    "WITH RECURSIVE t(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM t WHERE n < 5) SELECT * FROM t -- Überschrift\n; /* ¶ */ INSERT INTO orders (customer_id, total) VALUES (1, 2.5), (2, 3) RETURNING id",
    "CREATE TABLE IF NOT EXISTS \"Ünï\" (id integer PRIMARY KEY, \"nämé\" varchar(40) NOT NULL DEFAULT 'ö', ref integer REFERENCES customers (id) ON DELETE CASCADE, CHECK (id > 0)); CREATE UNIQUE INDEX ix ON t (a, b DESC)",
    "UPDATE orders SET total = (SELECT max(total) FROM orders o2 WHERE o2.customer_id = orders.customer_id) FROM customers c WHERE c.id = orders.customer_id; DELETE FROM orders USING customers WHERE customers.id = orders.customer_id",
    "SELECT CASE WHEN a BETWEEN 1 AND 2 THEN x::int ELSE NULL END, sum(x) OVER (PARTITION BY a ORDER BY b ROWS BETWEEN 1 PRECEDING AND CURRENT ROW), $1, :n, ?, @p, [1, 2], {'a': 1} FROM `t` AS [u] WHERE EXISTS (SELECT 1) AND y IN (1, 2) AND z IS NOT DISTINCT FROM 3",
    "DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; SELECT 'ä;'; END//\nDELIMITER ;\nSELECT $$ö;$$, $tag$x$tag$, E'a\\'b'",
];

/// Every statement of both corpora (CORPUS under each dialect, VALID under its own), cut at every
/// character, goes through every tool without a panic.
#[test]
fn every_prefix_of_every_statement_is_handled() {
    let schema = shop();
    let dialects = [
        Dialect::Generic,
        Dialect::Sqlite,
        Dialect::Postgres,
        Dialect::MySql,
        Dialect::DuckDb,
    ];
    let generic = dialects
        .into_iter()
        .flat_map(|d| CORPUS.iter().map(move |sql| (d, *sql)));
    let tagged = VALID.iter().map(|(d, sql)| (*d, *sql));
    for (d, sql) in generic.chain(tagged) {
        let cat = Catalog::new(&schema, d);
        for end in (0..=sql.len()).filter(|e| sql.is_char_boundary(*e)) {
            let prefix = &sql[..end];
            let _ = super::parser::parse_script(prefix, d);
            let _ = inspect(prefix, &cat);
            let _ = complete(prefix, end, &cat);
            let _ = format(prefix, d, &FormatOptions::default());
            let _ = semantic(prefix, &cat);
            let _ = find_usages(prefix, &cat, end.saturating_sub(1));
            // The caret in the middle, too.
            let mid = prefix
                .char_indices()
                .map(|(i, _)| i)
                .nth(prefix.chars().count() / 2)
                .unwrap_or(0);
            let _ = complete(prefix, mid, &cat);
        }
    }
}

#[test]
fn garbage_does_not_panic() {
    let schema = shop();
    let cat = Catalog::new(&schema, Dialect::Generic);
    // A deterministic scramble of SQL pieces and odd characters.
    let pieces = [
        "SELECT", "FROM", "(", ")", ",", ".", ";", "'", "\"", "`", "[", "]", "--", "/*", "*/",
        "$$", "::", "*", "=", "é", "∑", "JOIN", "ON", "WITH", "AS", "1", "x", "?", "$1", ":a",
        "CASE", "END", "BEGIN", "\n", " ",
    ];
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    for _ in 0..400 {
        let mut sql = String::new();
        for _ in 0..30 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            sql.push_str(pieces[(seed % pieces.len() as u64) as usize]);
            sql.push(' ');
        }
        let _ = super::parser::parse_script(&sql, Dialect::Postgres);
        let _ = inspect(&sql, &cat);
        let _ = complete(&sql, sql.len() / 2, &cat);
        let once = format(&sql, Dialect::Generic, &FormatOptions::default());
        let _ = format(&once, Dialect::Generic, &FormatOptions::default());
    }
}

#[test]
fn a_very_long_flat_condition_does_not_overflow_a_small_stack() {
    // SQL-31: a chain of 5,000 terms, on a thread with the stack of Windows' main thread.
    let sql = format!(
        "SELECT * FROM orders WHERE {}",
        (0..5_000)
            .map(|i| format!("id = {i}"))
            .collect::<Vec<_>>()
            .join(" OR ")
    );
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let schema = shop();
            let cat = Catalog::new(&schema, Dialect::Postgres);
            let parsed = super::parser::parse_script(&sql, Dialect::Postgres);
            let _ = inspect(&sql, &cat);
            let _ = format(&sql, Dialect::Postgres, &FormatOptions::default());
            let _ = semantic(&sql, &cat);
            let _ = complete(&sql, sql.len(), &cat);
            drop(parsed);
        })
        .expect("a thread")
        .join()
        .expect("the tools survive a long flat chain");
}
