//! Dialect-specific statements the parser must read without a syntax error. The corpus is shared
//! with the robustness test in `robust.rs`.

use super::dialect::Dialect;
use super::parser::parse_script;

/// Statements per dialect that are valid SQL there.
pub(super) const VALID: &[(Dialect, &str)] = &[
    // ---- upserts, MERGE, RETURNING
    (
        Dialect::Sqlite,
        "INSERT INTO customers (id, name) VALUES (1, 'a') ON CONFLICT (id) DO UPDATE SET name = excluded.name WHERE customers.name <> excluded.name RETURNING id",
    ),
    (
        Dialect::Sqlite,
        "INSERT INTO customers (id, name) VALUES (1, 'a') ON CONFLICT DO NOTHING",
    ),
    (
        Dialect::Postgres,
        "INSERT INTO customers (id, name) VALUES (1, 'a') ON CONFLICT ON CONSTRAINT customers_pkey DO UPDATE SET name = EXCLUDED.name, email = DEFAULT RETURNING *",
    ),
    (
        Dialect::Postgres,
        "INSERT INTO customers (id, name) SELECT id, name FROM customers ON CONFLICT (id) DO NOTHING",
    ),
    (
        Dialect::MySql,
        "INSERT INTO customers (id, name) VALUES (1, 'a'), (2, 'b') ON DUPLICATE KEY UPDATE name = VALUES(name), email = CONCAT(email, '!')",
    ),
    (
        Dialect::MySql,
        "INSERT INTO customers SET id = 1, name = 'a'",
    ),
    (
        Dialect::Postgres,
        "MERGE INTO customers c USING (SELECT 1 AS id, 'x' AS name) s ON c.id = s.id WHEN MATCHED AND c.name <> s.name THEN UPDATE SET name = s.name WHEN NOT MATCHED THEN INSERT (id, name) VALUES (s.id, s.name)",
    ),
    (
        Dialect::Postgres,
        "MERGE INTO customers c USING orders o ON c.id = o.customer_id WHEN MATCHED THEN DELETE WHEN NOT MATCHED BY TARGET THEN DO NOTHING",
    ),
    (
        Dialect::Generic,
        "MERGE INTO customers AS t USING staging AS s ON (t.id = s.id) WHEN MATCHED THEN UPDATE SET t.name = s.name WHEN NOT MATCHED THEN INSERT VALUES (s.id, s.name)",
    ),
    // ---- PostgreSQL
    (
        Dialect::Postgres,
        "SELECT ARRAY[1, 2, 3] AS a, a[1], arr[1:2], ARRAY(SELECT id FROM customers), '{1,2}'::int[] FROM customers",
    ),
    (
        Dialect::Postgres,
        "SELECT data -> 'a' -> 0 ->> 'b' AS v, data #> '{a,b}' AS p, data #>> '{a,b}' FROM docs WHERE data @> '{\"x\": 1}' AND data ? 'k'",
    ),
    (
        Dialect::Postgres,
        "SELECT id::text::varchar(10), CAST(id AS bigint)::numeric(10, 2), now()::date, '1 day'::interval FROM customers",
    ),
    (
        Dialect::Postgres,
        "SELECT c.id, o.total FROM customers c, LATERAL (SELECT total FROM orders WHERE customer_id = c.id ORDER BY total DESC LIMIT 1) o",
    ),
    (
        Dialect::Postgres,
        "SELECT c.id FROM customers c CROSS JOIN LATERAL generate_series(1, c.id) AS g(n)",
    ),
    (
        Dialect::Postgres,
        "SELECT DISTINCT ON (customer_id) customer_id, total FROM orders ORDER BY customer_id, total DESC",
    ),
    (
        Dialect::Postgres,
        "SELECT sum(total) OVER (PARTITION BY customer_id ORDER BY id ROWS BETWEEN UNBOUNDED PRECEDING AND CURRENT ROW) AS running, rank() OVER w FROM orders WINDOW w AS (ORDER BY total)",
    ),
    (
        Dialect::Postgres,
        "SELECT count(*) FILTER (WHERE total > 5) AS big, string_agg(name, ', ' ORDER BY name) FROM customers GROUP BY ROLLUP (name), CUBE (name), GROUPING SETS ((name), ())",
    ),
    (
        Dialect::Postgres,
        "SELECT * FROM generate_series(1, 10) AS g(n) WHERE n % 2 = 0",
    ),
    (
        Dialect::Postgres,
        "SELECT id FROM customers WHERE name ILIKE '%a%' AND name ~ '^a' AND name !~* 'b' AND id = ANY (ARRAY[1, 2]) AND id <> ALL (SELECT id FROM orders)",
    ),
    (
        Dialect::Postgres,
        "UPDATE orders SET total = total * 2 WHERE id = 1 RETURNING id, total",
    ),
    (
        Dialect::Postgres,
        "DELETE FROM orders WHERE id IN (SELECT id FROM orders LIMIT 5) RETURNING *",
    ),
    (
        Dialect::Postgres,
        "WITH moved AS (DELETE FROM orders WHERE total < 1 RETURNING *) INSERT INTO archive SELECT * FROM moved",
    ),
    (
        Dialect::Postgres,
        "CREATE TABLE t (id serial PRIMARY KEY, tags text[] DEFAULT '{}', data jsonb NOT NULL DEFAULT '{}'::jsonb, at timestamptz DEFAULT now(), EXCLUDE USING gist (at WITH =))",
    ),
    (
        Dialect::Postgres,
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS ix ON t USING gin (data jsonb_path_ops) WHERE id > 1",
    ),
    (
        Dialect::Postgres,
        "CREATE FUNCTION add(a int, b int) RETURNS int AS $$ BEGIN RETURN a + b; END; $$ LANGUAGE plpgsql; SELECT add(1, 2)",
    ),
    (Dialect::Postgres, "SELECT 1 FROM t TABLESAMPLE SYSTEM (10)"),
    (Dialect::Postgres, "SELECT x FROM (VALUES (1), (2)) AS v(x)"),
    (
        Dialect::Postgres,
        "SELECT EXTRACT(year FROM at), date_trunc('day', at), at AT TIME ZONE 'UTC', INTERVAL '1 day', position('a' IN 'abc'), substring('abc' FROM 2 FOR 1) FROM t",
    ),
    // ---- MySQL
    (
        Dialect::MySql,
        "SELECT `a`.`id`, `b`.`name` FROM `customers` `a` STRAIGHT_JOIN `orders` `b` ON `a`.`id` = `b`.`customer_id` LIMIT 5, 10",
    ),
    (
        Dialect::MySql,
        "SELECT SQL_CALC_FOUND_ROWS id FROM customers WHERE name REGEXP '^a' ORDER BY id LIMIT 10 OFFSET 5",
    ),
    (
        Dialect::MySql,
        "SELECT id, IF(id > 1, 'a', 'b'), IFNULL(name, ''), GROUP_CONCAT(name ORDER BY name SEPARATOR ', ') FROM customers GROUP BY id WITH ROLLUP",
    ),
    (
        Dialect::MySql,
        "UPDATE customers c JOIN orders o ON o.customer_id = c.id SET c.name = 'x', o.total = 0 WHERE o.id = 1 ORDER BY o.id LIMIT 3",
    ),
    (
        Dialect::MySql,
        "DELETE c FROM customers c LEFT JOIN orders o ON o.customer_id = c.id WHERE o.id IS NULL",
    ),
    (
        Dialect::MySql,
        "REPLACE INTO customers (id, name) VALUES (1, 'a')",
    ),
    (
        Dialect::MySql,
        "CREATE TABLE t (id INT UNSIGNED NOT NULL AUTO_INCREMENT, name VARCHAR(40) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin DEFAULT NULL COMMENT 'x', PRIMARY KEY (id), KEY ix_name (name), UNIQUE KEY uq (name), CONSTRAINT fk FOREIGN KEY (id) REFERENCES customers (id) ON DELETE CASCADE) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4",
    ),
    (
        Dialect::MySql,
        "DELIMITER //\nCREATE PROCEDURE p(IN x INT) BEGIN DECLARE y INT DEFAULT 0; SELECT x INTO y; IF y > 0 THEN SELECT 1; END IF; END//\nDELIMITER ;",
    ),
    (
        Dialect::MySql,
        "SELECT * FROM customers USE INDEX (ix) WHERE id = 1 FOR UPDATE",
    ),
    (
        Dialect::MySql,
        "SHOW TABLES; DESCRIBE customers; USE shop; SET @x = 1; SELECT @x",
    ),
    // ---- SQLite
    (
        Dialect::Sqlite,
        "CREATE TABLE t (id INTEGER PRIMARY KEY AUTOINCREMENT, a TEXT NOT NULL DEFAULT '', b REAL GENERATED ALWAYS AS (a * 2) STORED) WITHOUT ROWID, STRICT",
    ),
    (
        Dialect::Sqlite,
        "CREATE VIRTUAL TABLE docs USING fts5(title, body, content='raw', tokenize='porter')",
    ),
    (
        Dialect::Sqlite,
        "SELECT title FROM docs WHERE docs MATCH 'a OR b' ORDER BY rank LIMIT 5",
    ),
    (
        Dialect::Sqlite,
        "PRAGMA foreign_keys = ON; PRAGMA table_info(customers); PRAGMA journal_mode = WAL",
    ),
    (
        Dialect::Sqlite,
        "CREATE TRIGGER trg AFTER INSERT ON orders FOR EACH ROW WHEN NEW.total > 0 BEGIN UPDATE customers SET name = name WHERE id = NEW.customer_id; INSERT INTO log VALUES (NEW.id); END",
    ),
    (
        Dialect::Sqlite,
        "INSERT OR REPLACE INTO customers (id, name) VALUES (1, 'a')",
    ),
    (
        Dialect::Sqlite,
        "SELECT json_extract(data, '$.a'), data ->> '$.b', data -> '$.c', printf('%d', 1), datetime('now', 'localtime'), typeof(1), total_changes() FROM docs",
    ),
    (
        Dialect::Sqlite,
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c WHERE x < 10) SELECT x FROM c",
    ),
    (
        Dialect::Sqlite,
        "ATTACH DATABASE 'x.db' AS other; DETACH DATABASE other; VACUUM; ANALYZE; REINDEX",
    ),
    (
        Dialect::Sqlite,
        "SELECT * FROM customers WHERE id IN (SELECT id FROM orders) AND name GLOB 'a*' AND id NOT BETWEEN 1 AND 2 ORDER BY name COLLATE NOCASE",
    ),
    (
        Dialect::Sqlite,
        "SELECT a, b FROM t1 JOIN t2 USING (id) LEFT JOIN t3 ON t3.id = t2.id NATURAL JOIN t4",
    ),
    (
        Dialect::Sqlite,
        "DROP TABLE IF EXISTS t; DROP VIEW IF EXISTS v; DROP INDEX IF EXISTS ix; DROP TRIGGER IF EXISTS trg",
    ),
    (
        Dialect::Sqlite,
        "ALTER TABLE t ADD COLUMN c TEXT DEFAULT 'x'; ALTER TABLE t RENAME TO t2; ALTER TABLE t2 RENAME COLUMN c TO d; ALTER TABLE t2 DROP COLUMN d",
    ),
    // ---- DuckDB
    (
        Dialect::DuckDb,
        "SELECT * EXCLUDE (id), * REPLACE (upper(name) AS name) FROM customers",
    ),
    (
        Dialect::DuckDb,
        "SELECT COLUMNS('n.*'), COLUMNS(* EXCLUDE (id)) FROM customers",
    ),
    (
        Dialect::DuckDb,
        "SELECT [1, 2, 3] AS l, {'a': 1, 'b': 'x'} AS s, l[1], s.a, list_transform(l, x -> x + 1), [x * 2 FOR x IN l IF x > 1] FROM t",
    ),
    (
        Dialect::DuckDb,
        "SELECT * FROM read_csv('x.csv', header = true) WHERE a > 1",
    ),
    (Dialect::DuckDb, "SELECT * FROM 'data.parquet' LIMIT 5"),
    (Dialect::DuckDb, "FROM customers SELECT name WHERE id > 1"),
    (Dialect::DuckDb, "FROM customers"),
    (
        Dialect::DuckDb,
        "SELECT name, row_number() OVER (PARTITION BY region ORDER BY total) AS r FROM sales QUALIFY r = 1",
    ),
    (
        Dialect::DuckDb,
        "PIVOT sales ON year USING sum(total) GROUP BY region",
    ),
    (
        Dialect::DuckDb,
        "UNPIVOT sales ON q1, q2 INTO NAME quarter VALUE amount",
    ),
    (
        Dialect::DuckDb,
        "SELECT * FROM a ASOF JOIN b ON a.t >= b.t AND a.k = b.k",
    ),
    (
        Dialect::DuckDb,
        "SELECT * FROM a SEMI JOIN b USING (id) ANTI JOIN c USING (id) POSITIONAL JOIN d",
    ),
    (
        Dialect::DuckDb,
        "CREATE OR REPLACE TABLE t AS SELECT * FROM range(10) r(i)",
    ),
    (
        Dialect::DuckDb,
        "COPY customers TO 'out.parquet' (FORMAT parquet); INSTALL httpfs; LOAD httpfs; SET threads = 4",
    ),
    (
        Dialect::DuckDb,
        "SELECT 1::INTEGER, '2020-01-01'::DATE, x::STRUCT(a INT), list_sort(l), unnest(l), 5 // 2, 2 ** 3, a ~~ 'x%' FROM t",
    ),
    (Dialect::DuckDb, "SELECT * FROM t USING SAMPLE 10%"),
    (
        Dialect::DuckDb,
        "INSERT INTO t BY NAME SELECT 1 AS a; INSERT OR REPLACE INTO t VALUES (1)",
    ),
    (
        Dialect::DuckDb,
        "CREATE MACRO add(a, b) AS a + b; CREATE SEQUENCE s; CREATE TYPE mood AS ENUM ('sad', 'ok')",
    ),
    // ---- generic / ODBC
    (
        Dialect::Generic,
        "SELECT TOP 10 id FROM customers ORDER BY id",
    ),
    (
        Dialect::Generic,
        "SELECT id FROM customers ORDER BY id OFFSET 5 ROWS FETCH NEXT 10 ROWS ONLY",
    ),
    (
        Dialect::Generic,
        "SELECT c.id, (SELECT COUNT(*) FROM orders o WHERE o.customer_id = c.id) n FROM customers c WHERE NOT EXISTS (SELECT 1 FROM orders)",
    ),
    (
        Dialect::Generic,
        "UPDATE customers SET name = 'x' WHERE id = 1; DELETE FROM customers WHERE id = 1; TRUNCATE TABLE customers",
    ),
    (
        Dialect::Generic,
        "CREATE VIEW v (a, b) AS SELECT id, name FROM customers; DROP VIEW v",
    ),
    (
        Dialect::Generic,
        "ALTER TABLE customers ADD email VARCHAR(80); ALTER TABLE customers ALTER COLUMN email SET NOT NULL; ALTER TABLE customers ADD CONSTRAINT fk FOREIGN KEY (id) REFERENCES orders (id)",
    ),
    (
        Dialect::Generic,
        "BEGIN; SAVEPOINT a; ROLLBACK TO a; COMMIT",
    ),
    (
        Dialect::Generic,
        "SELECT CASE WHEN a THEN 1 END, COALESCE(a, b), NULLIF(a, b), CAST(a AS VARCHAR(10)), a || b, -a, +a, NOT a, a IS NOT NULL FROM t",
    ),
    (
        Dialect::Generic,
        "SELECT a FROM t WHERE a LIKE 'x%' ESCAPE '\\' AND b NOT IN (1, 2) AND (c, d) IN ((1, 2), (3, 4))",
    ),
    // ---- dialect forms (quoting, LIMIT a, b, DuckDB QUALIFY, LATERAL)
    (Dialect::MySql, "SELECT `a`, b FROM `t` LIMIT 5, 10"),
    (Dialect::Sqlite, "SELECT [a b] FROM [t]"),
    (
        Dialect::DuckDb,
        "SELECT * FROM read_csv('x.csv') AS r(a, b) WHERE a > 1 QUALIFY row_number() OVER (ORDER BY a) = 1",
    ),
    (
        Dialect::Postgres,
        "SELECT * FROM a LEFT JOIN LATERAL (SELECT 1) x ON true, generate_series(1, 3) g",
    ),
];

#[test]
fn dialect_statements_parse_without_errors() {
    let mut failures = Vec::new();
    for (d, sql) in VALID {
        let script = parse_script(sql, *d);
        let errors: Vec<String> = script
            .errors()
            .map(|e| format!("{} at {}", e.message, e.span.start))
            .collect();
        if !errors.is_empty() {
            failures.push(format!("{d:?}: {sql}\n    -> {}", errors.join("; ")));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} statements fail:\n{}",
        failures.len(),
        VALID.len(),
        failures.join("\n")
    );
}
