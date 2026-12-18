//! What the navigator lists beyond tables and views (sequences, procedures and functions,
//! triggers), the definition of a view, and the server-level questions (sessions, locks,
//! variables, users): catalog queries per engine, each run on a connection of its own that is
//! closed after.  A catalog an engine does not have is an empty list, never an error.

use ccl::app::App;

use crate::designer::conndefs::ConnectionDef;
use crate::designer::dbmodule::DbEngine;
use crate::sqlrun::result::ResultSet;
use crate::sqlrun::run::{self as srun, Outcome};
use crate::sqltools::dialect::Dialect;

/// The objects of a database that are not tables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    pub sequences: Vec<String>,
    /// `(name, kind)`: `FUNCTION`, `PROCEDURE`, `MACRO`...
    pub routines: Vec<(String, String)>,
    /// `(name, table)`.
    pub triggers: Vec<(String, String)>,
    /// Materialized views (`schema.name`; PostgreSQL), which the schema reader lists among the views.
    pub matviews: Vec<String>,
}

impl Catalog {
    pub fn is_empty(&self) -> bool {
        self.sequences.is_empty()
            && self.routines.is_empty()
            && self.triggers.is_empty()
            && self.matviews.is_empty()
    }
}

/// The three catalog queries of an engine: sequences (one column), routines (name, kind) and
/// triggers (name, table).  An empty string: the engine has none.
pub fn catalog_queries(e: DbEngine) -> [&'static str; 3] {
    match e {
        DbEngine::Sqlite => [
            "",
            "",
            "SELECT name, tbl_name FROM sqlite_master WHERE type = 'trigger' ORDER BY name",
        ],
        DbEngine::Postgres => [
            "SELECT sequence_schema || '.' || sequence_name FROM information_schema.sequences ORDER BY 1",
            "SELECT routine_schema || '.' || routine_name, routine_type FROM information_schema.routines WHERE routine_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY 1",
            // pg_trigger sees every user trigger (information_schema.triggers only those of tables the role owns).
            "SELECT DISTINCT t.tgname, c.relname FROM pg_catalog.pg_trigger t JOIN pg_catalog.pg_class c ON c.oid = t.tgrelid JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace WHERE NOT t.tgisinternal AND n.nspname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1",
        ],
        DbEngine::MySql => [
            "SELECT table_name FROM information_schema.tables WHERE table_schema = DATABASE() AND table_type = 'SEQUENCE' ORDER BY 1",
            "SELECT routine_name, routine_type FROM information_schema.routines WHERE routine_schema = DATABASE() ORDER BY 1",
            "SELECT trigger_name, event_object_table FROM information_schema.triggers WHERE trigger_schema = DATABASE() ORDER BY 1",
        ],
        DbEngine::Odbc => ["", "", ""],
    }
}

/// The statement that lists the materialized views (one column, `schema.name`); empty: the engine has none.
pub fn matview_query(e: DbEngine) -> &'static str {
    match e {
        DbEngine::Postgres => {
            "SELECT schemaname || '.' || matviewname FROM pg_catalog.pg_matviews WHERE schemaname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1"
        }
        _ => "",
    }
}

/// The text rows of `sql` on the open connection `conn`.
pub fn rows(
    app: &mut App,
    conn: ccl::component::ComponentId,
    e: DbEngine,
    sql: &str,
) -> Result<Vec<Vec<String>>, String> {
    match srun::run_statement(app, conn, e, sql, 5000, 0)? {
        Outcome::Rows(r) => Ok(r
            .rows
            .into_iter()
            .map(|row| row.into_iter().map(|c| c.text).collect())
            .collect()),
        Outcome::Done { .. } => Ok(Vec::new()),
    }
}

/// Runs `f` with a connection for `def` (opened, then closed): its error when it could not open.
pub fn with_connection<T>(
    app: &mut App,
    def: &ConnectionDef,
    f: impl FnOnce(&mut App, ccl::component::ComponentId, DbEngine) -> T,
) -> Result<T, String> {
    let spec = def
        .spec()
        .ok_or_else(|| format!("{} has an unknown engine ({})", def.name, def.engine))?;
    let e = spec.engine;
    let conn = srun::connect(app, &spec, false).map_err(|err| {
        let t = crate::designer::sshtunnel::last_error();
        if t.is_empty() || def.ssh_host.trim().is_empty() {
            err
        } else {
            format!("{err} ({t})")
        }
    })?;
    let out = f(app, conn, e);
    srun::disconnect(app, conn);
    Ok(out)
}

/// Reads the catalog of `def`'s database (empty when it cannot).
pub fn read(app: &mut App, def: &ConnectionDef) -> Catalog {
    with_connection(app, def, |app, conn, e| {
        let [seq, rou, trg] = catalog_queries(e);
        let one = |app: &mut App, sql: &str| {
            if sql.is_empty() {
                Vec::new()
            } else {
                rows(app, conn, e, sql).unwrap_or_default()
            }
        };
        let sequences = one(app, seq)
            .into_iter()
            .filter_map(|mut r| (!r.is_empty()).then(|| r.remove(0)))
            .collect();
        let pair = |r: Vec<String>| {
            (
                r.first().cloned().unwrap_or_default(),
                r.get(1).cloned().unwrap_or_default(),
            )
        };
        let routines = one(app, rou).into_iter().map(pair).collect();
        let triggers = one(app, trg).into_iter().map(pair).collect();
        let matviews = one(app, matview_query(e))
            .into_iter()
            .filter_map(|mut r| (!r.is_empty()).then(|| r.remove(0)))
            .collect();
        Catalog {
            sequences,
            routines,
            triggers,
            matviews,
        }
    })
    .unwrap_or_default()
}

/// The statement that returns a view's definition on `e` (one row, one column), `name` unquoted
/// (`schema.name` where there is a schema).
pub fn view_definition_sql(e: DbEngine, name: &str) -> String {
    let (schema, table) = ccl::db::schema::split_table_name(name);
    let lit = |s: &str| e.string_literal(s);
    match e {
        DbEngine::Sqlite => format!(
            "SELECT sql FROM sqlite_master WHERE type = 'view' AND name = {}",
            lit(&table)
        ),
        DbEngine::Postgres => format!(
            "SELECT 'CREATE OR REPLACE VIEW ' || {} || ' AS' || chr(10) || pg_get_viewdef({}::regclass, true)",
            lit(name),
            lit(&regclass_name(&schema, &table))
        ),
        DbEngine::MySql => format!(
            "SELECT CONCAT('CREATE VIEW ', {}, ' AS ', view_definition) FROM information_schema.views WHERE table_schema = DATABASE() AND table_name = {}",
            lit(&table),
            lit(&table)
        ),
        DbEngine::Odbc => format!(
            "SELECT view_definition FROM information_schema.views WHERE table_name = {}",
            lit(&table)
        ),
    }
}

/// A PostgreSQL relation as `::regclass` reads it: each part quoted, so the case stays.
fn regclass_name(schema: &str, table: &str) -> String {
    let q = |s: &str| Dialect::Postgres.quote_ident(s, true);
    if schema.is_empty() {
        q(table)
    } else {
        format!("{}.{}", q(schema), q(table))
    }
}

/// A view's definition (empty when the database does not give it).
pub fn view_definition(app: &mut App, def: &ConnectionDef, name: &str) -> String {
    with_connection(app, def, |app, conn, e| {
        rows(app, conn, e, &view_definition_sql(e, name))
            .ok()
            .and_then(|r| r.into_iter().next())
            .and_then(|r| r.into_iter().next())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

/// A server-level question the explorer can ask: its caption and the statement, per engine.
pub fn server_queries(e: DbEngine) -> Vec<(&'static str, &'static str)> {
    match e {
        DbEngine::Postgres => vec![
            (
                "Sessions",
                "SELECT pid, usename AS user, datname AS database, state, wait_event_type, now() - query_start AS running, left(query, 120) AS query FROM pg_stat_activity WHERE pid <> pg_backend_pid() ORDER BY query_start NULLS LAST",
            ),
            (
                "Locks",
                "SELECT l.pid, l.locktype, l.mode, l.granted, c.relname AS relation, a.usename AS user, left(a.query, 100) AS query FROM pg_locks l LEFT JOIN pg_class c ON c.oid = l.relation LEFT JOIN pg_stat_activity a ON a.pid = l.pid ORDER BY l.granted, l.pid",
            ),
            (
                "Variables",
                "SELECT name, setting, unit, short_desc AS description FROM pg_settings ORDER BY name",
            ),
            (
                "Status",
                "SELECT datname AS database, numbackends AS connections, xact_commit AS commits, xact_rollback AS rollbacks, blks_read, blks_hit, tup_returned, tup_fetched FROM pg_stat_database ORDER BY datname",
            ),
            (
                "Users and roles",
                "SELECT rolname AS role, rolsuper AS superuser, rolcreatedb AS create_db, rolcreaterole AS create_role, rolcanlogin AS can_login, rolconnlimit AS connection_limit FROM pg_roles ORDER BY rolname",
            ),
        ],
        DbEngine::MySql => vec![
            ("Sessions", "SHOW FULL PROCESSLIST"),
            ("Locks", "SELECT * FROM information_schema.innodb_trx"),
            ("Variables", "SHOW VARIABLES"),
            ("Status", "SHOW GLOBAL STATUS"),
            (
                "Users and roles",
                "SELECT user, host, account_locked, password_expired FROM mysql.user ORDER BY user, host",
            ),
        ],
        DbEngine::Sqlite => vec![
            ("Variables", "SELECT * FROM pragma_compile_options"),
            (
                "Status",
                "SELECT 'page_count' AS name, page_count AS value FROM pragma_page_count UNION ALL SELECT 'page_size', page_size FROM pragma_page_size UNION ALL SELECT 'journal_mode', journal_mode FROM pragma_journal_mode UNION ALL SELECT 'foreign_keys', foreign_keys FROM pragma_foreign_keys UNION ALL SELECT 'user_version', user_version FROM pragma_user_version UNION ALL SELECT 'encoding', encoding FROM pragma_encoding",
            ),
            ("Attached databases", "SELECT * FROM pragma_database_list"),
        ],
        DbEngine::Odbc => Vec::new(),
    }
}

/// How many rows a table has and what it takes on disk, where the engine says: `(rows, size text)`.
pub fn statistics(app: &mut App, def: &ConnectionDef, table: &str) -> (Option<u64>, String) {
    with_connection(app, def, |app, conn, e| {
        let quoted = e.quote_table(table);
        let count = rows(app, conn, e, &format!("SELECT COUNT(*) FROM {quoted}")).ok().and_then(|r| r.first().and_then(|x| x.first()).and_then(|v| v.trim().parse::<u64>().ok()));
        let (schema, name) = ccl::db::schema::split_table_name(table);
        let lit = |s: &str| e.string_literal(s);
        let size_sql = match e {
            DbEngine::Postgres => Some(format!("SELECT pg_size_pretty(pg_total_relation_size({}::regclass))", lit(&regclass_name(&schema, &name)))),
            DbEngine::MySql => Some(format!("SELECT CONCAT(ROUND((data_length + index_length) / 1024), ' KB') FROM information_schema.tables WHERE table_schema = DATABASE() AND table_name = {}", lit(&name))),
            _ => None,
        };
        let size = size_sql.and_then(|s| rows(app, conn, e, &s).ok()).and_then(|r| r.into_iter().next()).and_then(|r| r.into_iter().next()).unwrap_or_default();
        (count, size)
    })
    .unwrap_or((None, String::new()))
}

/// A one-line summary of a result (for the status bar).
pub fn summary(r: &ResultSet) -> String {
    format!("{} row(s)", r.rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_engine_answers_the_catalog_and_server_questions_it_can() {
        assert!(
            catalog_queries(DbEngine::Sqlite)[2].contains("sqlite_master")
                && catalog_queries(DbEngine::Sqlite)[0].is_empty()
        );
        assert!(
            catalog_queries(DbEngine::Postgres)[..2]
                .iter()
                .all(|q| q.contains("information_schema"))
        );
        assert!(
            catalog_queries(DbEngine::Postgres)[2].contains("pg_trigger"),
            "PostgreSQL's triggers come from pg_catalog"
        );
        assert!(
            matview_query(DbEngine::Postgres).contains("pg_matviews")
                && matview_query(DbEngine::Sqlite).is_empty()
        );
        assert!(catalog_queries(DbEngine::MySql)[2].contains("information_schema.triggers"));
        assert!(catalog_queries(DbEngine::Odbc).iter().all(|q| q.is_empty()));
        assert!(
            server_queries(DbEngine::Postgres)
                .iter()
                .any(|(c, s)| *c == "Sessions" && s.contains("pg_stat_activity"))
        );
        assert!(
            server_queries(DbEngine::MySql)
                .iter()
                .any(|(c, s)| *c == "Sessions" && s.contains("PROCESSLIST"))
        );
        assert!(
            server_queries(DbEngine::Sqlite)
                .iter()
                .all(|(c, _)| *c != "Sessions"),
            "SQLite has no sessions"
        );
        assert!(server_queries(DbEngine::Odbc).is_empty());
    }

    #[test]
    fn a_views_definition_is_asked_by_its_name_with_quotes_doubled() {
        assert_eq!(
            view_definition_sql(DbEngine::Sqlite, "order totals"),
            "SELECT sql FROM sqlite_master WHERE type = 'view' AND name = 'order totals'"
        );
        assert!(view_definition_sql(DbEngine::Sqlite, "o'brien").contains("'o''brien'"));
        let pg = view_definition_sql(DbEngine::Postgres, "public.sales");
        assert!(
            pg.contains("pg_get_viewdef('\"public\".\"sales\"'::regclass, true)"),
            "{pg}"
        );
        assert!(view_definition_sql(DbEngine::MySql, "v").contains("information_schema.views"));
        // MySQL's strings take backslash escapes: a name ending in one must not end the string early.
        assert!(view_definition_sql(DbEngine::MySql, r"v\").ends_with(r"table_name = 'v\\'"));
        assert!(view_definition_sql(DbEngine::Sqlite, r"v\").ends_with(r"name = 'v\'"));
        assert!(view_definition_sql(DbEngine::Postgres, r"a\b").contains(r#"'"a\b"'::regclass"#));
    }
}
