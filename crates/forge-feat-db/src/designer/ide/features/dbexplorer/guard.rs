//! What a connection's type and flags allow the SQL editor to run: a read-only connection
//! refuses statements that change data or the schema; one that must confirm (Production, or
//! `IdeConfirm`) asks first.  Pure text rules, so they are tested without a window.

use crate::designer::conndefs::Policy;
use crate::sqltools::dialect::Dialect;
use crate::sqltools::lexer::{TokenKind, tokenize};

/// The words of `sql` as `d` reads it, outside quotes and comments, lower case.
fn words(sql: &str, d: Dialect) -> Vec<String> {
    tokenize(sql, d)
        .iter()
        .flat_map(|t| {
            let text = t.text(sql);
            match t.kind {
                TokenKind::Word => vec![text.to_ascii_lowercase()],
                // `@@transaction_read_only`.
                TokenKind::Param if text.starts_with('@') => {
                    vec![text.trim_start_matches('@').to_ascii_lowercase()]
                }
                // MySQL and MariaDB run what an executable comment (`/*!50000 ... */`) holds.
                TokenKind::BlockComment if d == Dialect::MySql => text
                    .strip_prefix("/*!")
                    .or_else(|| text.strip_prefix("/*M!"))
                    .map_or_else(Vec::new, |inner| {
                        let inner = inner.trim_start_matches(|c: char| c.is_ascii_digit());
                        words(inner.strip_suffix("*/").unwrap_or(inner), d)
                    }),
                _ => Vec::new(),
            }
        })
        .collect()
}

/// Whether running `sql` can change data, the schema or the session's transaction state.  Where
/// a text or a comment ends depends on the engine (`$$`, `#`, `\'`): of one that is not known
/// (ODBC), a statement that does so as any of them reads it counts.
pub fn modifies(sql: &str, dialect: Dialect) -> bool {
    if dialect != Dialect::Generic {
        return modifies_as(sql, dialect);
    }
    [
        Dialect::Postgres,
        Dialect::MySql,
        Dialect::Sqlite,
        Dialect::Generic,
    ]
    .into_iter()
    .any(|d| modifies_as(sql, d))
}

/// [`modifies`] as `d` reads `sql`.
fn modifies_as(sql: &str, d: Dialect) -> bool {
    let w = words(sql, d);
    let Some(first) = w.first() else { return false };
    let has = |names: &[&str]| w.iter().any(|x| names.contains(&x.as_str()));
    let read_write = w.windows(2).any(|p| p[0] == "read" && p[1] == "write");
    // PostgreSQL's function form of `SET`.
    if has(&["set_config"]) && sql.to_ascii_lowercase().contains("read_only") {
        return true;
    }
    match first.as_str() {
        // `SELECT ... INTO` makes a table (or, in MySQL, a file).
        "select" => has(&["into"]),
        "show" | "describe" | "desc" | "values" | "table" | "use" => false,
        // `SET` of the read-only state (or of who runs the session) undoes the session's guard.
        "set" => {
            w.iter().any(|x| x.contains("read_only"))
                || read_write
                || has(&["authorization", "role"])
        }
        // Only `EXPLAIN ANALYZE` runs what it explains.
        "explain" => {
            if !has(&["analyze", "analyse"]) {
                return false;
            }
            const STARTS: [&str; 18] = [
                "select", "with", "values", "table", "insert", "update", "delete", "merge",
                "replace", "call", "do", "create", "alter", "drop", "truncate", "execute",
                "refresh", "copy",
            ];
            match w.iter().find(|x| STARTS.contains(&x.as_str())) {
                Some(s) if ["select", "with", "values", "table"].contains(&s.as_str()) => {
                    has(&["into", "insert", "update", "delete", "merge", "replace"])
                }
                _ => true,
            }
        }
        "pragma" => {
            let l = sql.to_ascii_lowercase();
            (sql.contains('=') || l.contains("query_only")) && !l.contains("pragma optimize")
        }
        "with" => w
            .iter()
            .any(|x| ["insert", "update", "delete", "merge", "replace"].contains(&x.as_str())),
        // `BEGIN READ WRITE` undoes the session's guard for its transaction.
        "begin" | "start" => read_write,
        "commit" | "rollback" | "savepoint" | "release" | "end" => false,
        _ => true,
    }
}

/// The statement that makes a session of `engine` refuse writes (the text guard above cannot
/// judge functions with side effects), when the engine has one.
pub fn read_only_statement(engine: crate::designer::dbmodule::DbEngine) -> Option<&'static str> {
    use crate::designer::dbmodule::DbEngine;
    match engine {
        DbEngine::Postgres => Some("SET default_transaction_read_only = on"),
        DbEngine::MySql => Some("SET SESSION TRANSACTION READ ONLY"),
        DbEngine::Sqlite => Some("PRAGMA query_only = 1"),
        DbEngine::Odbc => None,
    }
}

/// The refusal of `action` on the read-only connection `name`.
pub fn read_only_text(name: &str, action: &str) -> String {
    format!("{name} is read-only (Connection Settings > Read-only): {action} was not started.")
}

/// DB-07: whether the tool `action` may write to the connection `def` (a read-only connection
/// is never the target of an import, transfer, generator, designer script or copy).
pub fn writable(
    def: &crate::designer::conndefs::ConnectionDef,
    action: &str,
) -> Result<(), String> {
    if def.policy().read_only {
        Err(read_only_text(&def.name, action))
    } else {
        Ok(())
    }
}

/// The lead of a confirmation text for a connection that asks first ("" when it does not).
pub fn production_lead(def: &crate::designer::conndefs::ConnectionDef) -> String {
    if def.policy().confirm {
        format!(
            "{} is marked {}.\n\n",
            def.name,
            if def.is_production() {
                "Production"
            } else {
                "as asking first"
            }
        )
    } else {
        String::new()
    }
}

/// Whether an `EXPLAIN` statement may run on a connection with `policy` (`EXPLAIN ANALYZE` of a
/// write is refused on a read-only connection; plain `EXPLAIN` of it is fine).
pub fn explain_items_allowed(policy: Policy, dialect: Dialect, sql: &str) -> bool {
    !matches!(verdict(policy, dialect, sql), Verdict::Refuse(_))
}

/// What to do with a statement on a connection with `policy`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    /// Refuse, with the reason.
    Refuse(String),
    /// Ask first.
    Confirm,
}

pub fn verdict(policy: Policy, dialect: Dialect, sql: &str) -> Verdict {
    if !modifies(sql, dialect) {
        return Verdict::Allow;
    }
    if policy.read_only {
        return Verdict::Refuse(
            "this connection is read-only (Connection Settings > Read-only)".into(),
        );
    }
    if policy.confirm {
        Verdict::Confirm
    } else {
        Verdict::Allow
    }
}

/// The worst verdict over a script's statements.
pub fn script_verdict<'a>(
    policy: Policy,
    dialect: Dialect,
    statements: impl IntoIterator<Item = &'a str>,
) -> Verdict {
    let mut worst = Verdict::Allow;
    for s in statements {
        match verdict(policy, dialect, s) {
            Verdict::Refuse(r) => return Verdict::Refuse(r),
            Verdict::Confirm => worst = Verdict::Confirm,
            Verdict::Allow => {}
        }
    }
    worst
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reading_statements_do_not_change_anything_and_the_rest_do() {
        for q in [
            "SELECT * FROM t",
            "  select 1;",
            "-- c\nSELECT 'delete me' FROM t",
            "SHOW TABLES",
            "EXPLAIN SELECT 1",
            "WITH x AS (SELECT 1) SELECT * FROM x",
            "PRAGMA table_info(t)",
            "SET search_path = x",
            "BEGIN",
            "COMMIT",
            "/* drop */ SELECT 1",
            "select 'into' from t",
            "SET search_path = x",
            "EXPLAIN UPDATE t SET a = 1",
            "EXPLAIN ANALYZE SELECT 1",
            "EXPLAIN (ANALYZE, VERBOSE) SELECT * FROM t",
            "BEGIN READ ONLY",
            "START TRANSACTION READ ONLY",
            "SELECT 'read write'",
            "SELECT set_config('search_path', 'x', false)",
            "SELECT data #> '{a,b}' FROM t",
            "SELECT $1, $2 FROM t",
        ] {
            assert!(!modifies(q, Dialect::Generic), "{q}");
        }
        for q in [
            "INSERT INTO t VALUES (1)",
            "update t set a = 1",
            "DELETE FROM t",
            "DROP TABLE t",
            "CREATE INDEX i ON t(a)",
            "TRUNCATE t",
            "WITH x AS (SELECT 1) INSERT INTO t SELECT * FROM x",
            "PRAGMA foreign_keys = ON",
            "EXPLAIN ANALYZE UPDATE t SET a = 1",
            "VACUUM",
            "/*!50000 DROP TABLE t */",
            "select * into backup from t",
            "SELECT * INTO OUTFILE '/tmp/x' FROM t",
            "set default_transaction_read_only = off",
            "SET SESSION TRANSACTION READ WRITE",
            "BEGIN READ WRITE",
            "BEGIN ISOLATION LEVEL SERIALIZABLE, READ WRITE",
            "START TRANSACTION READ WRITE",
            "start transaction with consistent snapshot, read /* x */ write",
            "SET @@session.transaction_read_only = 0",
            "SET @@transaction_read_only = 0",
            "SELECT set_config('default_transaction_read_only', 'off', false)",
            // A quote inside a dollar quote does not open a text.
            "SELECT $$it's$$ INTO backup FROM t",
            "SELECT $a$ $$ ' $a$ AS x INTO backup FROM t",
            // `#` starts a comment on MySQL: what follows on the next line is the statement.
            "# select\nDELETE FROM t",
            "SELECT 1 # it's\nINTO OUTFILE '/tmp/x'",
            // `\'` does not end a text on MySQL.
            r"SELECT '\'' INTO OUTFILE '/tmp/x'",
            r#"SELECT "\"" INTO OUTFILE '/tmp/x'"#,
            "/*M!100100 DROP TABLE t */",
            "set role admin",
            "PRAGMA query_only(0)",
            "EXPLAIN ANALYZE SELECT * INTO t2 FROM t",
            "EXPLAIN ANALYZE CALL p()",
            "EXPLAIN ANALYZE WITH x AS (DELETE FROM t RETURNING *) SELECT * FROM x",
            "MERGE INTO t USING s ON 1=1 WHEN MATCHED THEN DELETE",
        ] {
            assert!(modifies(q, Dialect::Generic), "{q}");
        }
    }

    #[test]
    fn a_statement_is_read_as_its_engine_reads_it() {
        // `\'` ends a text everywhere but on MySQL, where ` into ` is outside the texts then.
        let path = r"SELECT 'C:\temp\', ' into ' FROM t";
        // A comment on MySQL only.
        let operator = "SELECT a # b\n, c INTO x FROM t";
        for d in [Dialect::Postgres, Dialect::Sqlite, Dialect::DuckDb] {
            assert!(!modifies(path, d), "{d:?}");
            assert!(modifies(operator, d), "{d:?}");
        }
        for d in [Dialect::MySql, Dialect::Generic] {
            assert!(modifies(path, d), "{d:?}");
        }
        assert!(modifies("# select\nDELETE FROM t", Dialect::MySql));
        assert!(modifies(
            "SELECT $$it's$$ INTO backup FROM t",
            Dialect::Postgres
        ));
    }

    #[test]
    // DB-07
    fn writable_refuses_a_read_only_definition_only() {
        let mut def = crate::designer::conndefs::ConnectionDef {
            name: "Shop".into(),
            ..Default::default()
        };
        assert!(writable(&def, "Import").is_ok());
        def.read_only = true;
        let e = writable(&def, "Import").unwrap_err();
        assert!(
            e.contains("Shop is read-only") && e.contains("Import was not started"),
            "{e}"
        );
    }

    #[test]
    // DB-06
    fn explain_analyze_of_a_delete_is_refused_on_a_read_only_connection() {
        let ro = Policy {
            read_only: true,
            ..Default::default()
        };
        assert!(!explain_items_allowed(
            ro,
            Dialect::Postgres,
            "EXPLAIN (ANALYZE, BUFFERS) DELETE FROM orders"
        ));
        assert!(!explain_items_allowed(
            ro,
            Dialect::Postgres,
            "EXPLAIN ANALYZE DELETE FROM orders"
        ));
        assert!(explain_items_allowed(
            ro,
            Dialect::Postgres,
            "EXPLAIN DELETE FROM orders"
        ));
        assert!(explain_items_allowed(
            ro,
            Dialect::Postgres,
            "EXPLAIN ANALYZE SELECT 1"
        ));
        assert!(explain_items_allowed(
            Policy::default(),
            Dialect::Postgres,
            "EXPLAIN ANALYZE DELETE FROM t"
        ));
    }

    #[test]
    fn read_only_refuses_and_production_asks() {
        let ro = Policy {
            read_only: true,
            ..Default::default()
        };
        let ask = Policy {
            confirm: true,
            ..Default::default()
        };
        assert_eq!(verdict(ro, Dialect::Postgres, "SELECT 1"), Verdict::Allow);
        assert!(matches!(
            verdict(ro, Dialect::Postgres, "DELETE FROM t"),
            Verdict::Refuse(_)
        ));
        assert_eq!(
            verdict(ask, Dialect::Postgres, "DELETE FROM t"),
            Verdict::Confirm
        );
        assert_eq!(verdict(ask, Dialect::Postgres, "SELECT 1"), Verdict::Allow);
        assert_eq!(
            verdict(Policy::default(), Dialect::Postgres, "DROP TABLE t"),
            Verdict::Allow
        );
        assert_eq!(
            script_verdict(ask, Dialect::Postgres, ["SELECT 1", "UPDATE t SET a = 1"]),
            Verdict::Confirm
        );
        assert!(matches!(
            script_verdict(ro, Dialect::Postgres, ["SELECT 1", "UPDATE t SET a = 1"]),
            Verdict::Refuse(_)
        ));
    }
}
