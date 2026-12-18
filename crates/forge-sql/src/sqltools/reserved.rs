//! The words each database refuses, or reads as something else, as a bare name: what
//! [`Dialect::quote_ident`] quotes.  Apart from the keyword lists of completion, highlighting and
//! the parser ([`super::dialect`]), which are the same for every dialect.

use super::dialect::{self, Dialect};

/// Whether `word` (any case) has to be quoted to be a name in dialect `d`.
pub fn needs_quotes(word: &str, d: Dialect) -> bool {
    let w = word.to_ascii_uppercase();
    let has = |list: &[&str]| list.binary_search(&w.as_str()).is_ok();
    // The tools' own parser has to read the name too.
    dialect::is_reserved(&w)
        || match d {
            Dialect::Postgres => has(POSTGRES),
            Dialect::DuckDb => has(POSTGRES) || has(DUCKDB),
            Dialect::MySql => has(MYSQL),
            Dialect::Sqlite => has(SQLITE),
            // Whatever is behind the driver: any engine's word.
            Dialect::Generic => {
                [POSTGRES, DUCKDB, MYSQL, SQLITE, OTHER_SERVERS]
                    .into_iter()
                    .any(has)
                    || dialect::is_keyword(&w)
            }
        }
}

/// PostgreSQL: every keyword that is not "unreserved", which is what its own `quote_ident` quotes.
#[rustfmt::skip]
static POSTGRES: &[&str] = &[
    "ALL", "ANALYSE", "ANALYZE", "AND", "ANY", "ARRAY", "AS", "ASC", "ASYMMETRIC", "AUTHORIZATION",
    "BETWEEN", "BIGINT", "BINARY", "BIT", "BOOLEAN", "BOTH", "CASE", "CAST", "CHAR", "CHARACTER",
    "CHECK", "COALESCE", "COLLATE", "COLLATION", "COLUMN", "CONCURRENTLY", "CONSTRAINT", "CREATE",
    "CROSS", "CURRENT_CATALOG", "CURRENT_DATE", "CURRENT_ROLE", "CURRENT_SCHEMA", "CURRENT_TIME",
    "CURRENT_TIMESTAMP", "CURRENT_USER", "DEC", "DECIMAL", "DEFAULT", "DEFERRABLE", "DESC",
    "DISTINCT", "DO", "ELSE", "END", "EXCEPT", "EXISTS", "EXTRACT", "FALSE", "FETCH", "FLOAT",
    "FOR", "FOREIGN", "FREEZE", "FROM", "FULL", "GRANT", "GREATEST", "GROUP", "GROUPING", "HAVING",
    "ILIKE", "IN", "INITIALLY", "INNER", "INOUT", "INT", "INTEGER", "INTERSECT", "INTERVAL", "INTO",
    "IS", "ISNULL", "JOIN", "JSON", "JSON_ARRAY", "JSON_ARRAYAGG", "JSON_EXISTS", "JSON_OBJECT",
    "JSON_OBJECTAGG", "JSON_QUERY", "JSON_SCALAR", "JSON_SERIALIZE", "JSON_TABLE", "JSON_VALUE",
    "LATERAL", "LEADING", "LEAST", "LEFT", "LIKE", "LIMIT", "LOCALTIME", "LOCALTIMESTAMP",
    "MERGE_ACTION", "NATIONAL", "NATURAL", "NCHAR", "NONE", "NORMALIZE", "NOT", "NOTNULL", "NULL",
    "NULLIF", "NUMERIC", "OFFSET", "ON", "ONLY", "OR", "ORDER", "OUT", "OUTER", "OVERLAPS",
    "OVERLAY", "PLACING", "POSITION", "PRECISION", "PRIMARY", "REAL", "REFERENCES", "RETURNING",
    "RIGHT", "ROW", "SELECT", "SESSION_USER", "SETOF", "SIMILAR", "SMALLINT", "SOME", "SUBSTRING",
    "SYMMETRIC", "SYSTEM_USER", "TABLE", "TABLESAMPLE", "THEN", "TIME", "TIMESTAMP", "TO",
    "TRAILING", "TREAT", "TRIM", "TRUE", "UNION", "UNIQUE", "USER", "USING", "VALUES", "VARCHAR",
    "VARIADIC", "VERBOSE", "WHEN", "WHERE", "WINDOW", "WITH", "XMLATTRIBUTES", "XMLCONCAT",
    "XMLELEMENT", "XMLEXISTS", "XMLFOREST", "XMLNAMESPACES", "XMLPARSE", "XMLPI", "XMLROOT",
    "XMLSERIALIZE", "XMLTABLE",
];

/// DuckDB: the words it has on top of PostgreSQL's.
#[rustfmt::skip]
static DUCKDB: &[&str] = &[
    "ANTI", "ASOF", "AT", "COLUMNS", "DESCRIBE", "GENERATED", "GLOB", "GROUPING_ID", "LAMBDA",
    "MAP", "PIVOT", "PIVOT_LONGER", "PIVOT_WIDER", "POSITIONAL", "QUALIFY", "SEMI", "SHOW",
    "STRUCT", "SUMMARIZE", "TRY_CAST", "UNPACK", "UNPIVOT",
];

/// MySQL (8.0 and later) and MariaDB.
#[rustfmt::skip]
static MYSQL: &[&str] = &[
    "ACCESSIBLE", "ADD", "ALL", "ALTER", "ANALYZE", "AND", "AS", "ASC", "ASENSITIVE", "BEFORE",
    "BETWEEN", "BIGINT", "BINARY", "BLOB", "BOTH", "BY", "CALL", "CASCADE", "CASE", "CHANGE",
    "CHAR", "CHARACTER", "CHECK", "COLLATE", "COLUMN", "CONDITION", "CONSTRAINT", "CONTINUE",
    "CONVERT", "CREATE", "CROSS", "CUBE", "CUME_DIST", "CURRENT_DATE", "CURRENT_ROLE",
    "CURRENT_TIME", "CURRENT_TIMESTAMP", "CURRENT_USER", "CURSOR", "DATABASE", "DATABASES",
    "DAY_HOUR", "DAY_MICROSECOND", "DAY_MINUTE", "DAY_SECOND", "DEC", "DECIMAL", "DECLARE",
    "DEFAULT", "DELAYED", "DELETE", "DELETE_DOMAIN_ID", "DENSE_RANK", "DESC", "DESCRIBE",
    "DETERMINISTIC", "DISTINCT", "DISTINCTROW", "DIV", "DOUBLE", "DO_DOMAIN_IDS", "DROP", "DUAL",
    "EACH", "ELSE", "ELSEIF", "EMPTY", "ENCLOSED", "ESCAPED", "EXCEPT", "EXISTS", "EXIT", "EXPLAIN",
    "FALSE", "FETCH", "FIRST_VALUE", "FLOAT", "FLOAT4", "FLOAT8", "FOR", "FORCE", "FOREIGN", "FROM",
    "FULLTEXT", "FUNCTION", "GENERAL", "GENERATED", "GET", "GRANT", "GROUP", "GROUPING", "GROUPS",
    "HAVING", "HIGH_PRIORITY", "HOUR_MICROSECOND", "HOUR_MINUTE", "HOUR_SECOND", "IF", "IGNORE",
    "IGNORE_DOMAIN_IDS", "IGNORE_SERVER_IDS", "IN", "INDEX", "INFILE", "INNER", "INOUT",
    "INSENSITIVE", "INSERT", "INT", "INT1", "INT2", "INT3", "INT4", "INT8", "INTEGER", "INTERSECT",
    "INTERVAL", "INTO", "IO_AFTER_GTIDS", "IO_BEFORE_GTIDS", "IS", "ITERATE", "JOIN", "JSON_TABLE",
    "KEY", "KEYS", "KILL", "LAG", "LAST_VALUE", "LATERAL", "LEAD", "LEADING", "LEAVE", "LEFT",
    "LIBRARY", "LIKE", "LIMIT", "LINEAR", "LINES", "LOAD", "LOCALTIME", "LOCALTIMESTAMP", "LOCK",
    "LONG", "LONGBLOB", "LONGTEXT", "LOOP", "LOW_PRIORITY", "MANUAL", "MASTER_BIND",
    "MASTER_HEARTBEAT_PERIOD", "MASTER_SSL_VERIFY_SERVER_CERT", "MATCH", "MAXVALUE", "MEDIUMBLOB",
    "MEDIUMINT", "MEDIUMTEXT", "MIDDLEINT", "MINUTE_MICROSECOND", "MINUTE_SECOND", "MOD",
    "MODIFIES", "NATURAL", "NOT", "NO_WRITE_TO_BINLOG", "NTH_VALUE", "NTILE", "NULL", "NUMERIC",
    "OF", "OFFSET", "ON", "OPTIMIZE", "OPTIMIZER_COSTS", "OPTION", "OPTIONALLY", "OR", "ORDER",
    "OUT", "OUTER", "OUTFILE", "OVER", "PAGE_CHECKSUM", "PARALLEL", "PARSE_VCOL_EXPR", "PARTITION",
    "PERCENT_RANK", "PRECISION", "PRIMARY", "PROCEDURE", "PURGE", "QUALIFY", "RANGE", "RANK",
    "READ", "READS", "READ_WRITE", "REAL", "RECURSIVE", "REFERENCES", "REF_SYSTEM_ID", "REGEXP",
    "RELEASE", "RENAME", "REPEAT", "REPLACE", "REQUIRE", "RESIGNAL", "RESTRICT", "RETURN",
    "RETURNING", "REVOKE", "RIGHT", "RLIKE", "ROW", "ROWNUM", "ROWS", "ROW_NUMBER", "SCHEMA",
    "SCHEMAS", "SECOND_MICROSECOND", "SELECT", "SENSITIVE", "SEPARATOR", "SET", "SHOW", "SIGNAL",
    "SLOW", "SMALLINT", "SPATIAL", "SPECIFIC", "SQL", "SQLEXCEPTION", "SQLSTATE", "SQLWARNING",
    "SQL_BIG_RESULT", "SQL_CALC_FOUND_ROWS", "SQL_SMALL_RESULT", "SSL", "STARTING",
    "STATS_AUTO_RECALC", "STATS_PERSISTENT", "STATS_SAMPLE_PAGES", "STORED", "STRAIGHT_JOIN",
    "SYSTEM", "TABLE", "TABLESAMPLE", "TERMINATED", "THEN", "TINYBLOB", "TINYINT", "TINYTEXT", "TO",
    "TRAILING", "TRIGGER", "TRUE", "UNDO", "UNION", "UNIQUE", "UNLOCK", "UNSIGNED", "UPDATE",
    "USAGE", "USE", "USING", "UTC_DATE", "UTC_TIME", "UTC_TIMESTAMP", "VALUES", "VARBINARY",
    "VARCHAR", "VARCHARACTER", "VARYING", "VECTOR", "VIRTUAL", "WHEN", "WHERE", "WHILE", "WINDOW",
    "WITH", "WRITE", "XOR", "YEAR_MONTH", "ZEROFILL",
];

/// SQLite: the keywords its parser does not take as a name everywhere, and the ones that are a
/// value when bare (`CURRENT_DATE`, `TRUE`).
#[rustfmt::skip]
static SQLITE: &[&str] = &[
    "ADD", "ALL", "ALTER", "AND", "AS", "AUTOINCREMENT", "BETWEEN", "CASE", "CAST", "CHECK",
    "COLLATE", "COLUMN", "COMMIT", "CONSTRAINT", "CREATE", "CROSS", "CURRENT_DATE", "CURRENT_TIME",
    "CURRENT_TIMESTAMP", "DEFAULT", "DEFERRABLE", "DELETE", "DISTINCT", "DROP", "ELSE", "ESCAPE",
    "EXCEPT", "EXISTS", "FALSE", "FILTER", "FOREIGN", "FROM", "FULL", "GROUP", "HAVING", "IF", "IN",
    "INDEX", "INDEXED", "INNER", "INSERT", "INTERSECT", "INTO", "IS", "ISNULL", "JOIN", "LEFT",
    "LIMIT", "NATURAL", "NOT", "NOTHING", "NOTNULL", "NULL", "ON", "OR", "ORDER", "OUTER", "OVER",
    "PRIMARY", "RAISE", "REFERENCES", "RETURNING", "RIGHT", "SELECT", "SET", "TABLE", "THEN", "TO",
    "TRANSACTION", "TRUE", "UNION", "UNIQUE", "UPDATE", "USING", "VALUES", "WHEN", "WHERE",
    "WINDOW",
];

/// SQL Server and Oracle: the words the lists above lack.
#[rustfmt::skip]
static OTHER_SERVERS: &[&str] = &[
    "ACCESS", "AUDIT", "BACKUP", "BEGIN", "BREAK", "BROWSE", "BULK", "CHECKPOINT", "CLOSE",
    "CLUSTER", "CLUSTERED", "COMMENT", "COMMIT", "COMPRESS", "COMPUTE", "CONNECT", "CONTAINS",
    "CONTAINSTABLE", "CURRENT", "DATE", "DBCC", "DENY", "DISK", "DISTRIBUTED", "DUMP", "ERRLVL",
    "ESCAPE", "EXCLUSIVE", "EXEC", "EXECUTE", "EXTERNAL", "FILE", "FILLFACTOR", "FREETEXT",
    "FREETEXTTABLE", "GOTO", "HOLDLOCK", "IDENTIFIED", "IDENTITY", "IDENTITYCOL", "IDENTITY_INSERT",
    "IMMEDIATE", "INCREMENT", "INITIAL", "LEVEL", "LINENO", "LOCK", "MAXEXTENTS", "MERGE", "MINUS",
    "MLSLABEL", "MODE", "MODIFY", "NOAUDIT", "NOCHECK", "NOCOMPRESS", "NONCLUSTERED", "NOWAIT",
    "NUMBER", "OFF", "OFFLINE", "OFFSETS", "ONLINE", "OPEN", "OPENDATASOURCE", "OPENQUERY",
    "OPENROWSET", "OPENXML", "OVER", "PCTFREE", "PERCENT", "PLAN", "PRINT", "PRIOR", "PRIVILEGES",
    "PROC", "PUBLIC", "RAISERROR", "RAW", "READTEXT", "RECONFIGURE", "REPLICATION", "RESOURCE",
    "RESTORE", "REVERT", "ROLLBACK", "ROWCOUNT", "ROWGUIDCOL", "ROWID", "RULE", "SAVE",
    "SECURITYAUDIT", "SEMANTICKEYPHRASETABLE", "SEMANTICSIMILARITYDETAILSTABLE",
    "SEMANTICSIMILARITYTABLE", "SESSION", "SETUSER", "SHARE", "SHUTDOWN", "SIZE", "START",
    "STATISTICS", "SUCCESSFUL", "SYNONYM", "SYSDATE", "TEXTSIZE", "TOP", "TRAN", "TRANSACTION",
    "TRUNCATE", "TRY_CONVERT", "TSEQUAL", "UID", "UPDATETEXT", "VALIDATE", "VARCHAR2", "VIEW",
    "WAITFOR", "WHENEVER", "WITHIN", "WRITETEXT",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dbdata::{Db, RunnerDb};

    /// Every keyword of SQLite (`sqlite3_keyword_name`), and the words it reads as values.
    const SQLITE_KEYWORDS: &str = "ABORT ACTION ADD AFTER ALL ALTER ALWAYS ANALYZE AND AS ASC ATTACH \
        AUTOINCREMENT BEFORE BEGIN BETWEEN BY CASCADE CASE CAST CHECK COLLATE COLUMN COMMIT CONFLICT \
        CONSTRAINT CREATE CROSS CURRENT CURRENT_DATE CURRENT_TIME CURRENT_TIMESTAMP DATABASE DEFAULT \
        DEFERRABLE DEFERRED DELETE DESC DETACH DISTINCT DO DROP EACH ELSE END ESCAPE EXCEPT EXCLUDE \
        EXCLUSIVE EXISTS EXPLAIN FAIL FILTER FIRST FOLLOWING FOR FOREIGN FROM FULL GENERATED GLOB \
        GROUP GROUPS HAVING IF IGNORE IMMEDIATE IN INDEX INDEXED INITIALLY INNER INSERT INSTEAD \
        INTERSECT INTO IS ISNULL JOIN KEY LAST LEFT LIKE LIMIT MATCH MATERIALIZED NATURAL NO NOT \
        NOTHING NOTNULL NULL NULLS OF OFFSET ON OR ORDER OTHERS OUTER OVER PARTITION PLAN PRAGMA \
        PRECEDING PRIMARY QUERY RAISE RANGE RECURSIVE REFERENCES REGEXP REINDEX RELEASE RENAME \
        REPLACE RESTRICT RETURNING RIGHT ROLLBACK ROW ROWS SAVEPOINT SELECT SET TABLE TEMP TEMPORARY \
        THEN TIES TO TRANSACTION TRIGGER UNBOUNDED UNION UNIQUE UPDATE USING VACUUM VALUES VIEW \
        VIRTUAL WHEN WHERE WINDOW WITH WITHOUT TRUE FALSE";

    #[test]
    fn word_lists_are_sorted_for_binary_search() {
        for t in [POSTGRES, DUCKDB, MYSQL, SQLITE, OTHER_SERVERS] {
            assert!(t.windows(2).all(|w| w[0] < w[1]), "{:?}", &t[..3]);
        }
    }

    #[test]
    fn words_that_read_as_something_else_are_quoted_and_ordinary_names_are_not() {
        for w in [
            "user",
            "array",
            "current_user",
            "order",
            "both",
            "localtime",
        ] {
            for d in [Dialect::Postgres, Dialect::DuckDb, Dialect::Generic] {
                assert_eq!(d.quote_ident(w, false), format!("\"{w}\""), "{d:?}");
            }
        }
        for w in ["rank", "groups", "system", "key", "condition", "returning"] {
            assert_eq!(Dialect::MySql.quote_ident(w, false), format!("`{w}`"));
        }
        for w in ["id", "name", "customer_id", "status", "title", "email"] {
            for d in [
                Dialect::Generic,
                Dialect::Sqlite,
                Dialect::Postgres,
                Dialect::MySql,
                Dialect::DuckDb,
            ] {
                assert_eq!(d.quote_ident(w, false), w, "{d:?}");
            }
        }
        for w in ["top", "rownum", "proc", "minus", "pivot", "pragma"] {
            assert_ne!(Dialect::Generic.quote_ident(w, false), w);
        }
    }

    #[test]
    fn sqlite_takes_every_keyword_as_a_name_the_way_it_is_written() {
        let dir = std::env::temp_dir().join(format!("forge-sql-words-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("words.db");
        let _ = std::fs::remove_file(&path);
        let params = [("database".to_string(), path.display().to_string())];
        let mut db = RunnerDb::open("sqlite", &params).expect("the SQLite engine");
        for w in SQLITE_KEYWORDS.split_whitespace() {
            let q = Dialect::Sqlite.quote_ident(&w.to_ascii_lowercase(), false);
            for sql in [
                format!("CREATE TABLE {q} (id integer PRIMARY KEY, {q} text)"),
                format!("INSERT INTO {q} (id, {q}) VALUES (1, 'kept')"),
                format!("UPDATE {q} SET {q} = {q} WHERE {q} = 'kept'"),
                format!("ALTER TABLE {q} RENAME COLUMN {q} TO other"),
                format!("ALTER TABLE {q} RENAME COLUMN other TO {q}"),
                format!("CREATE INDEX ix ON {q} ({q})"),
                "DROP INDEX ix".to_string(),
                format!("CREATE TABLE child (p integer, FOREIGN KEY (p) REFERENCES {q} (id))"),
                "DROP TABLE child".to_string(),
                "CREATE TABLE more (id integer)".to_string(),
                format!("ALTER TABLE more ADD COLUMN {q} text"),
                format!("ALTER TABLE more DROP COLUMN {q}"),
                "DROP TABLE more".to_string(),
            ] {
                db.exec(&sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
            }
            let sql = format!("SELECT {q} FROM {q} GROUP BY {q} ORDER BY {q}");
            let rs = db.query(&sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
            assert_eq!(rs.rows[0][0].text, "kept", "{sql}");
            db.exec(&format!("DROP TABLE {q}"))
                .unwrap_or_else(|e| panic!("{q}: {e}"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
