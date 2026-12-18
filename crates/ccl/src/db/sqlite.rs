//! SQLite: `SQLiteConnection` opens a database (a file, or one in
//! memory) that its datasets, statements and transactions share;
//! `SQLiteTable` is a table's rows (changes written back by `rowid`),
//! `SQLiteQuery` a `SELECT`'s (read-only; `:name` parameters, `ExecSQL`
//! for statements).  The engine (`rusqlite`) is the `db-sqlite`
//! feature's.

use super::Backend;
use super::engine;
use super::transaction::ConnectionCore;
use crate::app::App;
use crate::component::ComponentId;

/// `SQLiteConnection`: the database the datasets open.
#[derive(Debug)]
pub struct SQLiteConnection {
    pub(crate) conn: ConnectionCore,
    /// `DatabaseName`: the file (created if missing); empty or
    /// `:memory:` is a database in memory, shared by this connection's
    /// datasets.
    pub database_name: String,
    /// `DatabaseLocation` and `LocationPrompt`: the file at run time (see
    /// [`super::location`]).
    pub(crate) location: super::location::FileLocation,
}

impl Default for SQLiteConnection {
    fn default() -> Self {
        SQLiteConnection {
            conn: ConnectionCore::new("sqlite"),
            database_name: String::new(),
            location: Default::default(),
        }
    }
}

impl SQLiteConnection {
    /// Runs statements that return no rows (`CREATE TABLE`, `INSERT`,
    /// ...), as Delphi's `ExecuteDirect`; the rows they changed.
    pub fn execute(&self, sql: &str) -> Result<usize, String> {
        engine::execute("sqlite", &self.params()?, sql)
    }
    /// `DatabaseName := v` (the open database is closed).
    pub fn set_database_name(&mut self, v: impl Into<String>) {
        self.database_name = v.into();
        engine::release("sqlite", &self.conn.key);
    }
    /// `Params := lines` (the open database is closed: the PRAGMAs apply
    /// when it opens again).
    pub fn set_params(&mut self, lines: Vec<String>) {
        self.conn.params = lines;
        engine::release("sqlite", &self.conn.key);
    }
    /// What the engine needs to reach the database: the file from
    /// `DatabaseName`, `DatabaseLocation`, `ConnectionDefName` and the
    /// prompt (see [`super::location::database_file`]).
    fn params(&self) -> Result<engine::Params, String> {
        let def = super::conndefs::of_connection(&self.conn, "sqlite")?;
        let file = super::location::database_file(
            self.conn.base.name(),
            self.conn.base.is_designing(),
            def.as_ref(),
            &self.database_name,
            &self.location,
        )?;
        let mut p: engine::Params = vec![
            ("connection".into(), self.conn.key.clone()),
            ("database".into(), file),
        ];
        p.extend(self.conn.engine_extras());
        // `Params` lines: PRAGMAs set when the database opens
        // (`journal_mode=WAL`, `foreign_keys=ON`, `busy_timeout=5000`).
        for line in &self.conn.params {
            if let Some((k, v)) = line.split_once('=') {
                p.push((
                    format!("opt:{}", k.trim()),
                    super::location::expand(v.trim())
                        .map_err(|e| format!("{}: {e}", self.conn.base.name()))?,
                ));
            }
        }
        Ok(p)
    }
}

crate::impl_component!(
    SQLiteConnection,
    class = "SQLiteConnection",
    base = conn.base
);
super::transaction::connection_component!(SQLiteConnection, "sqlite", file);

crate::published! {
    impl SQLiteConnection {
        @base conn;
        #[meta(editor = "file", filter = "SQLite databases (*.db;*.sqlite;*.sqlite3)|*.db;*.sqlite;*.sqlite3|All files (*.*)|*.*")] DatabaseName: Str { get(s) s.database_name.clone(); set(s, v) s.set_database_name(v); }
        DatabaseLocation: Str { get(s) s.location.location.clone(); set(s, v) s.set_database_location(v); }
        LocationPrompt: Ident { get(s) s.location.prompt; set(s, v) s.set_location_prompt(v); }
    }
}

/// The connection's database, for the engine, and `extra`.
fn connection_params(
    app: &App,
    connection: Option<ComponentId>,
    extra: Vec<(String, String)>,
) -> Result<engine::Params, String> {
    let mut p = connection
        .and_then(|c| app.get::<SQLiteConnection>(c))
        .ok_or("Connection is not set")?
        .params()?;
    p.extend(extra);
    Ok(p)
}

/// The `rusqlite` engine.
#[cfg(feature = "db-sqlite")]
pub(crate) mod native {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use rusqlite::types::{Value, ValueRef};

    use crate::db::engine::param;
    #[cfg(feature = "db-fetch")]
    use crate::db::fetch::{FetchSpec, OpenedCursor, Position, page_cursor};
    use crate::db::{Backend, Field, FieldKind, FieldValue, Row, ident, params};

    thread_local! {
        /// The open databases, by connection key.
        static OPEN: RefCell<HashMap<String, Rc<rusqlite::Connection>>> = RefCell::new(HashMap::new());
    }

    fn connect_file(name: &str) -> Result<rusqlite::Connection, String> {
        let name = name.trim();
        let r = if name.is_empty() || name == ":memory:" {
            rusqlite::Connection::open_in_memory()
        } else {
            rusqlite::Connection::open(name)
        };
        r.map_err(|e| format!("{name}: {e}"))
    }

    /// The database of `params`, set up: `cmd_timeout` is how long a
    /// statement waits for a locked database, `opt:NAME` lines are
    /// PRAGMAs (`journal_mode=WAL`).
    fn connect_with(params: &[(String, String)]) -> Result<rusqlite::Connection, String> {
        let conn = connect_file(param(params, "database"))?;
        if let Ok(ms) = param(params, "cmd_timeout").parse::<u64>() {
            conn.busy_timeout(std::time::Duration::from_millis(ms))
                .map_err(|e| e.to_string())?;
        }
        for (k, v) in params {
            let Some(name) = k.strip_prefix("opt:") else {
                continue;
            };
            let plain = |s: &str| {
                !s.is_empty()
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
            };
            if !plain(name) || !plain(v) {
                return Err(format!(
                    "Params: '{name}={v}' is not a PRAGMA (a name and a plain value: journal_mode=WAL)"
                ));
            }
            conn.execute_batch(&format!("PRAGMA {name} = {v}"))
                .map_err(|e| format!("PRAGMA {name} = {v}: {e}"))?;
        }
        Ok(conn)
    }

    /// The database of `connection` (opened the first time), or a
    /// connection of its own without a key.
    fn connect(params: &[(String, String)]) -> Result<Rc<rusqlite::Connection>, String> {
        let key = param(params, "connection");
        if key.is_empty() {
            return connect_with(params).map(Rc::new);
        }
        if let Some(c) = OPEN.with(|open| open.borrow().get(key).cloned()) {
            return Ok(c);
        }
        // Outside the map's borrow: a pooled connect can wait for a free
        // connection.
        let c = Rc::new(open_keyed(params)?);
        OPEN.with(|open| open.borrow_mut().insert(key.to_string(), c.clone()));
        Ok(c)
    }

    /// A new connection for a keyed connection component: the pool's when
    /// it is pooled (`db-pool`), else a new one.
    fn open_keyed(params: &[(String, String)]) -> Result<rusqlite::Connection, String> {
        #[cfg(feature = "db-pool")]
        return crate::db::pool::acquire(
            "sqlite",
            params,
            |_: &mut rusqlite::Connection| true,
            || connect_with(params),
        );
        #[cfg(not(feature = "db-pool"))]
        connect_with(params)
    }

    /// Closes the database of connection `key` (datasets still open keep
    /// it until they close).  A pooled connection goes back to its pool:
    /// its open transaction is rolled back.
    pub fn release(key: &str) {
        let gone = OPEN.with(|open| open.borrow_mut().remove(key));
        #[cfg(feature = "db-pool")]
        if let Some(c) = gone {
            crate::db::pool::give_back(key, c, Rc::try_unwrap, |c: &mut rusqlite::Connection| {
                c.is_autocommit() || c.execute_batch("ROLLBACK").is_ok()
            });
        }
        #[cfg(not(feature = "db-pool"))]
        drop(gone);
    }

    /// Whether a worker thread can run commands on this database: a file
    /// can (the worker opens it again); an in-memory database lives in
    /// the one connection of the UI thread.
    #[cfg(feature = "db-async")]
    pub fn async_check(params: &[(String, String)]) -> Result<(), String> {
        let name = param(params, "database").trim();
        if name.is_empty() || name == ":memory:" {
            return Err(
                "an in-memory SQLite database lives in one connection: its commands block".into(),
            );
        }
        Ok(())
    }

    /// On the worker thread: its connection to the database, and how to
    /// interrupt what it runs (`sqlite3_interrupt`).
    #[cfg(feature = "db-async")]
    pub fn async_accept(
        params: &[(String, String)],
    ) -> Result<Option<crate::db::engine::CancelFn>, String> {
        let handle = connect(params)?.get_interrupt_handle();
        Ok(Some(std::sync::Arc::new(move || handle.interrupt())))
    }

    /// A connection of its own, for the UI thread to take over.
    #[cfg(feature = "db-async")]
    pub fn async_detach(
        params: &[(String, String)],
    ) -> Result<crate::db::engine::Detached, String> {
        Ok(Box::new(connect_with(params)?))
    }

    /// The UI thread takes over the connection a worker opened.
    #[cfg(feature = "db-async")]
    pub fn async_adopt(key: &str, conn: crate::db::engine::Detached) -> Result<(), String> {
        let conn = conn
            .downcast::<rusqlite::Connection>()
            .map_err(|_| "not a SQLite connection".to_string())?;
        OPEN.with(|open| open.borrow_mut().insert(key.to_string(), Rc::new(*conn)));
        Ok(())
    }

    /// A table (`kind` `table`, `database`, `table`) or a query (`sql`,
    /// `param:NAME` values).
    pub fn open(params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
        let conn = connect(params)?;
        Ok(match param(params, "kind") {
            "table" => Box::new(SqliteTable {
                conn,
                table: param(params, "table").to_string(),
                writable: true,
            }),
            _ => {
                let (sql, args) = params::bind(param(params, "sql"), params);
                Box::new(SqliteQuery { conn, sql, args })
            }
        })
    }

    /// Statements (a batch); one statement with `param:NAME` values.
    pub fn execute(params: &[(String, String)], sql: &str) -> Result<usize, String> {
        let conn = connect(params)?;
        let before = conn.total_changes();
        if sql.trim().is_empty() {
            return Ok(0);
        }
        if params::has_params(params) {
            // One statement: the rows it changed itself.  `total_changes` would
            // add the rows a trigger changed (an update that a trigger follows
            // with another would look like two records).
            let (sql, args) = params::bind(sql, params);
            return conn
                .execute(&sql, rusqlite::params_from_iter(args.iter().map(to_sql)))
                .map_err(|e| e.to_string());
        }
        conn.execute_batch(sql).map_err(|e| e.to_string())?;
        Ok((conn.total_changes() - before) as usize)
    }

    /// One statement for many rows (`db-array-dml`): prepared once, in a
    /// savepoint, so the rows go in all or none.
    #[cfg(feature = "db-array-dml")]
    pub fn execute_many(
        params: &[(String, String)],
        sql: &str,
        names: &[String],
        rows: &[Vec<FieldValue>],
    ) -> Result<usize, String> {
        let conn = connect(params)?;
        let (sql, order) = params::bind_order(sql, names, |_| "?".into());
        conn.execute_batch("SAVEPOINT ccl_array")
            .map_err(|e| e.to_string())?;
        let run = || -> Result<usize, String> {
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let mut n = 0;
            for row in rows {
                n += stmt
                    .execute(rusqlite::params_from_iter(
                        params::ordered(&order, row).iter().map(to_sql),
                    ))
                    .map_err(|e| e.to_string())?;
            }
            Ok(n)
        };
        match run() {
            Ok(n) => conn
                .execute_batch("RELEASE ccl_array")
                .map(|_| n)
                .map_err(|e| e.to_string()),
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK TO ccl_array; RELEASE ccl_array");
                Err(e)
            }
        }
    }

    /// The decimals a declared `DECIMAL(10,2)` has.
    #[cfg(feature = "db-decimal")]
    fn declared_scale(decl: &str) -> Option<u8> {
        let inner = decl.split_once('(')?.1.split_once(')')?.0;
        inner
            .split(',')
            .nth(1)?
            .trim()
            .parse()
            .ok()
            .filter(|s| *s <= 38)
    }

    fn kind_of(decl: &str) -> FieldKind {
        // SQLite's type affinity rules.
        let d = decl.to_ascii_uppercase();
        #[cfg(feature = "db-datetime")]
        {
            let first = d
                .split(|c: char| c == '(' || c.is_whitespace())
                .next()
                .unwrap_or("");
            if first == "TIMESTAMPTZ"
                || (first == "TIMESTAMP" && d.contains("WITH TIME ZONE"))
                || first == "DATETIMEOFFSET"
            {
                return FieldKind::Timestamp;
            }
            match first {
                "DATETIME" | "TIMESTAMP" | "DATETIME2" => return FieldKind::DateTime,
                "DATE" => return FieldKind::Date,
                "TIME" => return FieldKind::Time,
                "GUID" | "UUID" | "UNIQUEIDENTIFIER" => return FieldKind::Guid,
                _ => {}
            }
        }
        #[cfg(feature = "db-decimal")]
        {
            if d.contains("MONEY") || d.contains("CURRENCY") {
                return FieldKind::Currency;
            }
            if d.contains("DECIMAL") || d.contains("NUMERIC") || d.starts_with("NUMBER") {
                return FieldKind::Decimal;
            }
        }
        if d.contains("INT") {
            FieldKind::Integer
        } else if d.contains("CHAR") || d.contains("CLOB") || d.contains("TEXT") {
            FieldKind::Text
        } else if d.contains("BLOB") {
            FieldKind::Blob
        } else if d.contains("REAL")
            || d.contains("FLOA")
            || d.contains("DOUB")
            || d.contains("NUMERIC")
            || d.contains("DECIMAL")
        {
            FieldKind::Float
        } else if d.contains("BOOL") {
            FieldKind::Boolean
        } else {
            FieldKind::Text
        }
    }

    /// A date or moment stored as a number: a Unix time (integer seconds)
    /// or a Julian day (a float), SQLite's own conventions.
    #[cfg(feature = "db-datetime")]
    fn moment_of(v: &ValueRef<'_>) -> Option<i64> {
        match v {
            ValueRef::Integer(secs) => secs.checked_mul(1_000_000),
            ValueRef::Real(jd) if jd.is_finite() => {
                Some(((jd - 2_440_587.5) * 86_400_000_000.0).round() as i64)
            }
            _ => None,
        }
    }

    fn value_of(v: ValueRef<'_>, kind: FieldKind) -> FieldValue {
        #[cfg(feature = "db-datetime")]
        {
            use crate::db::temporal::{Date, DateTime, Guid, Time, Timestamp};
            let text = |t: &[u8]| String::from_utf8_lossy(t).into_owned();
            let typed = match (&v, kind) {
                (ValueRef::Text(t), FieldKind::Date) => {
                    Date::parse(&text(t)).ok().map(FieldValue::Date)
                }
                (ValueRef::Text(t), FieldKind::Time) => {
                    Time::parse(&text(t)).ok().map(FieldValue::Time)
                }
                (ValueRef::Text(t), FieldKind::DateTime) => {
                    DateTime::parse(&text(t)).ok().map(FieldValue::DateTime)
                }
                (ValueRef::Text(t), FieldKind::Timestamp) => {
                    Timestamp::parse(&text(t)).ok().map(FieldValue::Timestamp)
                }
                (ValueRef::Text(t), FieldKind::Guid) => {
                    Guid::parse(&text(t)).ok().map(FieldValue::Guid)
                }
                (ValueRef::Blob(b), FieldKind::Guid) => Guid::from_bytes(b).map(FieldValue::Guid),
                (_, FieldKind::Date) => moment_of(&v)
                    .map(|m| FieldValue::Date(Date(m.div_euclid(86_400_000_000) as i32))),
                (_, FieldKind::DateTime) => {
                    moment_of(&v).map(|m| FieldValue::DateTime(DateTime(m)))
                }
                (_, FieldKind::Timestamp) => {
                    moment_of(&v).map(|m| FieldValue::Timestamp(Timestamp::new(m, 0)))
                }
                _ => None,
            };
            if let Some(t) = typed {
                return t;
            }
        }
        #[cfg(feature = "db-decimal")]
        {
            use crate::db::Decimal;
            if matches!(kind, FieldKind::Decimal | FieldKind::Currency) {
                let d = match &v {
                    ValueRef::Integer(i) => Some(Decimal::from_i64(*i)),
                    ValueRef::Real(f) => Decimal::from_f64(*f),
                    ValueRef::Text(t) => Decimal::parse(&String::from_utf8_lossy(t)).ok(),
                    _ => None,
                };
                if let Some(d) = d {
                    return FieldValue::Decimal(if kind == FieldKind::Currency {
                        d.to_currency()
                    } else {
                        d
                    });
                }
            }
        }
        match (v, kind) {
            (ValueRef::Null, _) => FieldValue::Null,
            (ValueRef::Integer(i), FieldKind::Boolean) => FieldValue::Boolean(i != 0),
            (ValueRef::Integer(i), FieldKind::Float) => FieldValue::Float(i as f64),
            (ValueRef::Integer(i), _) => FieldValue::Integer(i),
            (ValueRef::Real(f), _) => FieldValue::Float(f),
            (ValueRef::Text(t), _) => FieldValue::Text(String::from_utf8_lossy(t).into_owned()),
            (ValueRef::Blob(b), _) => FieldValue::Blob(b.to_vec()),
        }
    }

    fn to_sql(v: &FieldValue) -> Value {
        match v {
            FieldValue::Null => Value::Null,
            FieldValue::Integer(i) => Value::Integer(*i),
            FieldValue::Float(f) => Value::Real(*f),
            FieldValue::Text(s) => Value::Text(s.clone()),
            FieldValue::Boolean(b) => Value::Integer(i64::from(*b)),
            FieldValue::Blob(b) => Value::Blob(b.clone()),
            // Exact text: a NUMERIC column keeps what a float keeps of it, a
            // TEXT column every digit; dates are SQLite's own ISO text.
            #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
            other => Value::Text(other.display()),
        }
    }

    /// The rows of `sql` with `args`; with `keyed`, its first column is
    /// the `rowid`.
    fn select(
        conn: &rusqlite::Connection,
        sql: &str,
        args: &[FieldValue],
        keyed: bool,
        kinds: &[(String, FieldKind)],
    ) -> Result<(Vec<Field>, Vec<Row>), String> {
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let skip = usize::from(keyed);
        let names: Vec<String> = stmt.column_names().skip(skip).map(str::to_string).collect();
        let declared: Vec<Option<FieldKind>> = stmt
            .columns()
            .skip(skip)
            .take(names.len())
            .map(|c| c.decl_type().map(kind_of))
            .collect();
        // The decimals a `DECIMAL(10,2)` column says it has.
        #[cfg(feature = "db-decimal")]
        let scales: Vec<Option<u8>> = stmt
            .columns()
            .skip(skip)
            .take(names.len())
            .map(|c| c.decl_type().and_then(declared_scale))
            .collect();
        let mut rows = Vec::new();
        let mut seen: Vec<Option<FieldKind>> = declared.clone();
        let mut q = stmt
            .query(rusqlite::params_from_iter(args.iter().map(to_sql)))
            .map_err(|e| e.to_string())?;
        let mut raw: Vec<(Option<i64>, Vec<Value>)> = Vec::new();
        while let Some(r) = q.next().map_err(|e| e.to_string())? {
            let key = if keyed { r.get::<_, i64>(0).ok() } else { None };
            let values: Vec<Value> = (skip..skip + names.len())
                .map(|i| r.get::<_, Value>(i).unwrap_or(Value::Null))
                .collect();
            // Columns of expressions have no declared type: their values decide.
            for (k, v) in seen.iter_mut().zip(&values) {
                if k.is_none() {
                    *k = match v {
                        Value::Integer(_) => Some(FieldKind::Integer),
                        Value::Real(_) => Some(FieldKind::Float),
                        Value::Text(_) => Some(FieldKind::Text),
                        Value::Blob(_) => Some(FieldKind::Blob),
                        Value::Null => None,
                    };
                }
            }
            raw.push((key, values));
        }
        let fields: Vec<Field> = names
            .iter()
            .zip(&seen)
            .map(|(n, k)| {
                Field::new(
                    n.clone(),
                    kinds
                        .iter()
                        .find(|(name, _)| name.eq_ignore_ascii_case(n))
                        .map(|(_, k)| *k)
                        .or(*k)
                        .unwrap_or(FieldKind::Text),
                )
            })
            .collect();
        for (key, values) in raw {
            #[cfg(feature = "db-decimal")]
            let values = values
                .iter()
                .zip(&fields)
                .enumerate()
                .map(|(i, (v, f))| {
                    match (
                        value_of(ValueRef::from(v), f.kind),
                        scales.get(i).copied().flatten(),
                    ) {
                        (FieldValue::Decimal(d), Some(s)) if f.kind == FieldKind::Decimal => {
                            FieldValue::Decimal(d.rescale(s).unwrap_or(d))
                        }
                        (other, _) => other,
                    }
                })
                .collect();
            #[cfg(not(feature = "db-decimal"))]
            let values = values
                .iter()
                .zip(&fields)
                .map(|(v, f)| value_of(ValueRef::from(v), f.kind))
                .collect();
            rows.push(Row { key, values });
        }
        Ok((fields, rows))
    }

    /// The tables and views of the database, their columns, keys and
    /// indexes (the `PRAGMA`s).
    pub fn schema(params: &[(String, String)]) -> Result<crate::db::schema::Schema, String> {
        use crate::db::schema::{ColumnInfo, ForeignKey, IndexInfo, Schema, TableInfo, TableKind};
        let conn = connect(params)?;
        let rows = |sql: &str| -> Result<Vec<Vec<Option<String>>>, String> {
            let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
            let n = stmt.column_count();
            let mut q = stmt.query([]).map_err(|e| e.to_string())?;
            let mut out = Vec::new();
            while let Some(r) = q.next().map_err(|e| e.to_string())? {
                out.push(
                    (0..n)
                        .map(|i| match r.get::<_, Value>(i).ok()? {
                            Value::Null | Value::Blob(_) => None,
                            Value::Integer(n) => Some(n.to_string()),
                            Value::Real(f) => Some(f.to_string()),
                            Value::Text(t) => Some(t),
                        })
                        .collect(),
                );
            }
            Ok(out)
        };
        let mut out = Schema::default();
        for r in rows(
            "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite!_%' ESCAPE '!' ORDER BY name",
        )? {
            let kind = if r[1].as_deref() == Some("view") {
                TableKind::View
            } else {
                TableKind::Table
            };
            out.tables.push(TableInfo {
                name: r[0].clone().unwrap_or_default(),
                kind,
                ..Default::default()
            });
        }
        for t in &mut out.tables {
            let q = ident(&t.name);
            let mut pk: Vec<(i64, String)> = Vec::new();
            for r in rows(&format!("PRAGMA table_info({q})"))? {
                let name = r[1].clone().unwrap_or_default();
                let decl = r[2].clone().unwrap_or_default();
                let key = r[5]
                    .as_deref()
                    .and_then(|k| k.parse::<i64>().ok())
                    .unwrap_or(0);
                if key > 0 {
                    pk.push((key, name.clone()));
                }
                t.columns.push(ColumnInfo {
                    name,
                    kind: kind_of(&decl),
                    data_type: decl,
                    nullable: r[3].as_deref() != Some("1") && key == 0,
                    default: r[4].clone(),
                    auto_increment: false,
                });
            }
            pk.sort();
            t.primary_key = pk.into_iter().map(|(_, n)| n).collect();
            // An `INTEGER PRIMARY KEY` is the rowid: SQLite counts it up.
            if let [k] = &t.primary_key[..]
                && let Some(c) = t.columns.iter_mut().find(|c| &c.name == k)
                && c.data_type.eq_ignore_ascii_case("integer")
            {
                c.auto_increment = true;
            }
            for r in rows(&format!("PRAGMA foreign_key_list({q})"))? {
                let id = r[0].clone().unwrap_or_default();
                let name = format!("fk_{}_{id}", t.name);
                let i = match t.foreign_keys.iter().position(|f| f.name == name) {
                    Some(i) => i,
                    None => {
                        t.foreign_keys.push(ForeignKey {
                            name,
                            ref_table: r[2].clone().unwrap_or_default(),
                            on_update: r[5].clone().unwrap_or_default(),
                            on_delete: r[6].clone().unwrap_or_default(),
                            ..Default::default()
                        });
                        t.foreign_keys.len() - 1
                    }
                };
                t.foreign_keys[i]
                    .columns
                    .push(r[3].clone().unwrap_or_default());
                t.foreign_keys[i]
                    .ref_columns
                    .push(r[4].clone().unwrap_or_default());
            }
            for r in rows(&format!("PRAGMA index_list({q})"))? {
                let name = r[1].clone().unwrap_or_default();
                let columns = rows(&format!("PRAGMA index_info({})", ident(&name)))?
                    .into_iter()
                    .filter_map(|c| c[2].clone())
                    .collect();
                t.indexes.push(IndexInfo {
                    name,
                    columns,
                    unique: r[2].as_deref() == Some("1"),
                    primary: r[3].as_deref() == Some("pk"),
                });
            }
        }
        // A key that names no columns refers to the parent's primary key.
        let pks: Vec<(String, Vec<String>)> = out
            .tables
            .iter()
            .map(|t| (t.name.clone(), t.primary_key.clone()))
            .collect();
        for t in &mut out.tables {
            for fk in &mut t.foreign_keys {
                if fk.ref_columns.iter().all(String::is_empty)
                    && let Some((_, pk)) = pks
                        .iter()
                        .find(|(n, _)| n.eq_ignore_ascii_case(&fk.ref_table))
                {
                    fk.ref_columns = pk.clone();
                }
            }
        }
        Ok(out)
    }

    /// A table of an SQLite database.
    pub struct SqliteTable {
        pub conn: Rc<rusqlite::Connection>,
        pub table: String,
        pub writable: bool,
    }

    impl SqliteTable {
        /// The columns' kinds (booleans are integers to SQLite; the
        /// declared type tells them apart).
        fn kinds(&self) -> Result<Vec<(String, FieldKind)>, String> {
            let mut kinds = Vec::new();
            let mut info = self
                .conn
                .prepare(&format!("PRAGMA table_info({})", ident(&self.table)))
                .map_err(|e| e.to_string())?;
            let mut q = info.query([]).map_err(|e| e.to_string())?;
            while let Some(r) = q.next().map_err(|e| e.to_string())? {
                let (name, decl): (String, String) =
                    (r.get(1).unwrap_or_default(), r.get(2).unwrap_or_default());
                kinds.push((name, kind_of(&decl)));
            }
            if kinds.is_empty() {
                return Err(format!("there is no table {}", self.table));
            }
            Ok(kinds)
        }
    }

    impl Backend for SqliteTable {
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            let kinds = self.kinds()?;
            let keyed = select(
                &self.conn,
                &format!("SELECT rowid, * FROM {}", ident(&self.table)),
                &[],
                true,
                &kinds,
            );
            match keyed {
                Ok(t) => Ok(t),
                // WITHOUT ROWID tables: shown, not written.
                Err(_) => {
                    self.writable = false;
                    select(
                        &self.conn,
                        &format!("SELECT * FROM {}", ident(&self.table)),
                        &[],
                        false,
                        &kinds,
                    )
                }
            }
        }
        fn writable(&self) -> bool {
            self.writable
        }
        /// By `rowid`: each window goes on after the last one read, so a
        /// fetch costs the same however far in the table it is.  BLOB
        /// columns are `NULL` unless asked for.  A `WITHOUT ROWID` table
        /// has no cursor (it is read whole).
        #[cfg(feature = "db-fetch")]
        fn open_cursor(&mut self, spec: &FetchSpec) -> Result<Option<OpenedCursor>, String> {
            let kinds = self.kinds()?;
            let cols = if spec.blobs {
                "*".to_string()
            } else {
                kinds
                    .iter()
                    .map(|(n, k)| {
                        if *k == FieldKind::Blob {
                            format!("NULL AS {}", ident(n))
                        } else {
                            ident(n)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let sql = format!(
                "SELECT rowid, {cols} FROM {} WHERE rowid > ? ORDER BY rowid LIMIT ?",
                ident(&self.table)
            );
            let conn = self.conn.clone();
            let page = move |n: usize, pos: &Position| {
                select(
                    &conn,
                    &sql,
                    &[
                        FieldValue::Integer(pos.after_key.unwrap_or(i64::MIN)),
                        FieldValue::Integer(n as i64),
                    ],
                    true,
                    &kinds,
                )
            };
            Ok(page_cursor(spec.size, page).ok())
        }
        /// A BLOB of one record, by its `rowid`.
        #[cfg(feature = "db-fetch")]
        fn fetch_blob(
            &mut self,
            fields: &[Field],
            row: &Row,
            field: usize,
        ) -> Result<FieldValue, String> {
            let key = row.key.ok_or("the record has no rowid")?;
            let name = &fields.get(field).ok_or("no such field")?.name;
            let v: Value = self
                .conn
                .query_row(
                    &format!(
                        "SELECT {} FROM {} WHERE rowid = ?",
                        ident(name),
                        ident(&self.table)
                    ),
                    [key],
                    |r| r.get(0),
                )
                .map_err(|e| e.to_string())?;
            Ok(value_of(ValueRef::from(&v), FieldKind::Blob))
        }
        fn update(
            &mut self,
            fields: &[Field],
            old: &Row,
            new: &[FieldValue],
        ) -> Result<(), String> {
            let key = old.key.ok_or("the record has no rowid")?;
            let changed: Vec<usize> = (0..fields.len())
                .filter(|&i| old.values.get(i) != new.get(i))
                .collect();
            if changed.is_empty() {
                return Ok(());
            }
            let set = changed
                .iter()
                .map(|&i| format!("{} = ?", ident(&fields[i].name)))
                .collect::<Vec<_>>()
                .join(", ");
            let mut params: Vec<Value> = changed.iter().map(|&i| to_sql(&new[i])).collect();
            params.push(Value::Integer(key));
            let n = self
                .conn
                .execute(
                    &format!("UPDATE {} SET {set} WHERE rowid = ?", ident(&self.table)),
                    rusqlite::params_from_iter(params),
                )
                .map_err(|e| e.to_string())?;
            one_changed(n, "update")
        }
        fn insert(&mut self, fields: &[Field], new: &[FieldValue]) -> Result<Option<i64>, String> {
            let given: Vec<usize> = (0..fields.len()).filter(|&i| !new[i].is_null()).collect();
            let sql = if given.is_empty() {
                format!("INSERT INTO {} DEFAULT VALUES", ident(&self.table))
            } else {
                let cols = given
                    .iter()
                    .map(|&i| ident(&fields[i].name))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "INSERT INTO {} ({cols}) VALUES ({})",
                    ident(&self.table),
                    vec!["?"; given.len()].join(", ")
                )
            };
            self.conn
                .execute(
                    &sql,
                    rusqlite::params_from_iter(given.iter().map(|&i| to_sql(&new[i]))),
                )
                .map_err(|e| e.to_string())?;
            Ok(Some(self.conn.last_insert_rowid()))
        }
        /// Inserts, then reads the record back: its key and what the
        /// database filled in (defaults, an `INTEGER PRIMARY KEY`).
        fn insert_returning(
            &mut self,
            fields: &[Field],
            new: &[FieldValue],
        ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
            let key = self.insert(fields, new)?;
            let kinds: Vec<(String, FieldKind)> =
                fields.iter().map(|f| (f.name.clone(), f.kind)).collect();
            let back = match key {
                Some(k) => select(
                    &self.conn,
                    &format!("SELECT * FROM {} WHERE rowid = ?", ident(&self.table)),
                    &[FieldValue::Integer(k)],
                    false,
                    &kinds,
                )
                .ok()
                .and_then(|(_, rows)| rows.into_iter().next())
                .map(|r| r.values),
                None => None,
            };
            Ok((key, back))
        }
        fn delete(&mut self, _fields: &[Field], row: &Row) -> Result<(), String> {
            let key = row.key.ok_or("the record has no rowid")?;
            let n = self
                .conn
                .execute(
                    &format!("DELETE FROM {} WHERE rowid = ?", ident(&self.table)),
                    [key],
                )
                .map_err(|e| e.to_string())?;
            one_changed(n, "delete")
        }
    }

    /// DB-19: the statement for one record changed `n` of them: none means another connection
    /// changed or deleted it.
    fn one_changed(n: usize, what: &str) -> Result<(), String> {
        match n {
            1 => Ok(()),
            0 => Err(format!(
                "the record to {what} was not found: another user changed or deleted it"
            )),
            n => Err(format!(
                "{n} records matched the key of the record to {what}"
            )),
        }
    }

    /// The rows of a query (read-only).
    pub struct SqliteQuery {
        pub conn: Rc<rusqlite::Connection>,
        pub sql: String,
        pub args: Vec<FieldValue>,
    }

    impl Backend for SqliteQuery {
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            select(&self.conn, &self.sql, &self.args, false, &[])
        }
        fn writable(&self) -> bool {
            false
        }
        /// `LIMIT`/`OFFSET` windows of the query (its own `ORDER BY` keeps
        /// them in step; the types are those of the first window).
        #[cfg(feature = "db-fetch")]
        fn open_cursor(&mut self, spec: &FetchSpec) -> Result<Option<OpenedCursor>, String> {
            // DB-17: a statement that cannot be a derived table has no cursor (it is loaded).
            if params::limit_sql("sqlite", &self.sql, 1, 0).is_none() {
                return Ok(None);
            }
            let (conn, sql, args) = (self.conn.clone(), self.sql.clone(), self.args.clone());
            let mut kinds: Vec<(String, FieldKind)> = Vec::new();
            let page = move |n: usize, pos: &Position| {
                let sql =
                    params::limit_sql("sqlite", &sql, n, pos.offset).unwrap_or_else(|| sql.clone());
                let r = select(&conn, &sql, &args, false, &kinds)?;
                if kinds.is_empty() {
                    kinds = r.0.iter().map(|f| (f.name.clone(), f.kind)).collect();
                }
                Ok(r)
            };
            page_cursor(spec.size, page).map(Some)
        }
    }

    #[cfg(test)]
    mod db19_tests {
        use super::*;

        // Ticket DB19.
        #[test]
        fn a_failed_update_names_the_failure() {
            assert!(one_changed(1, "update").is_ok());
            assert!(
                one_changed(0, "update")
                    .unwrap_err()
                    .contains("was not found")
            );
            assert!(
                one_changed(2, "delete")
                    .unwrap_err()
                    .contains("2 records matched")
            );
        }
    }

    #[cfg(all(test, any(feature = "db-decimal", feature = "db-datetime")))]
    mod typed_tests {
        use super::*;

        #[cfg(feature = "db-decimal")]
        #[test]
        fn declared_decimals_and_money_are_exact_kinds() {
            assert_eq!(kind_of("DECIMAL(10,2)"), FieldKind::Decimal);
            assert_eq!(kind_of("numeric"), FieldKind::Decimal);
            assert_eq!(
                kind_of("DECIMAL TEXT"),
                FieldKind::Decimal,
                "a TEXT-affinity column keeps every digit"
            );
            assert_eq!(kind_of("money"), FieldKind::Currency);
            assert_eq!(kind_of("DOUBLE PRECISION"), FieldKind::Float);
            assert_eq!(kind_of("INTEGER"), FieldKind::Integer);
            assert_eq!(declared_scale("DECIMAL(10,2)"), Some(2));
            assert_eq!(declared_scale("NUMERIC(38, 10)"), Some(10));
            assert_eq!(declared_scale("DECIMAL(5)"), None);
            assert_eq!(declared_scale("NUMERIC"), None);
            let dec = |v: ValueRef<'_>, k| value_of(v, k).display();
            assert_eq!(dec(ValueRef::Integer(7), FieldKind::Decimal), "7");
            assert_eq!(dec(ValueRef::Real(0.1), FieldKind::Decimal), "0.1");
            assert_eq!(
                dec(
                    ValueRef::Text(b"12345678901234567890.123456789"),
                    FieldKind::Decimal
                ),
                "12345678901234567890.123456789"
            );
            assert_eq!(dec(ValueRef::Real(3.1), FieldKind::Currency), "3.10");
            assert!(
                matches!(
                    value_of(ValueRef::Text(b"n/a"), FieldKind::Decimal),
                    FieldValue::Text(_)
                ),
                "text that is no number stays text"
            );
            assert!(value_of(ValueRef::Null, FieldKind::Decimal).is_null());
            assert!(
                matches!(to_sql(&FieldValue::Decimal("12.50".parse().unwrap())), Value::Text(t) if t == "12.50")
            );
        }

        #[cfg(feature = "db-datetime")]
        #[test]
        fn declared_dates_and_guids_are_typed_kinds() {
            for (decl, kind) in [
                ("DATE", FieldKind::Date),
                ("TIME", FieldKind::Time),
                ("DATETIME", FieldKind::DateTime),
                ("TIMESTAMP", FieldKind::DateTime),
                ("timestamp(6)", FieldKind::DateTime),
                ("TIMESTAMPTZ", FieldKind::Timestamp),
                ("TIMESTAMP WITH TIME ZONE", FieldKind::Timestamp),
                ("DATETIMEOFFSET", FieldKind::Timestamp),
                ("GUID", FieldKind::Guid),
                ("UUID", FieldKind::Guid),
                ("VARCHAR(36)", FieldKind::Text),
                ("UPDATED", FieldKind::Text),
            ] {
                assert_eq!(kind_of(decl), kind, "{decl}");
            }
            let show = |v: ValueRef<'_>, k| value_of(v, k).display();
            assert_eq!(
                show(ValueRef::Text(b"2024-02-29"), FieldKind::Date),
                "2024-02-29"
            );
            assert_eq!(
                show(ValueRef::Integer(1_709_214_330), FieldKind::DateTime),
                "2024-02-29 13:45:30",
                "a Unix time"
            );
            assert_eq!(
                show(ValueRef::Real(2_460_370.5), FieldKind::Timestamp),
                "2024-03-01 00:00:00+00:00",
                "a Julian day"
            );
            assert_eq!(
                show(ValueRef::Integer(1_709_214_330), FieldKind::Date),
                "2024-02-29"
            );
            assert_eq!(
                show(
                    ValueRef::Text(b"2024-02-29 13:45:30-05:30"),
                    FieldKind::Timestamp
                ),
                "2024-02-29 13:45:30-05:30"
            );
            assert_eq!(
                show(ValueRef::Blob(&[0u8; 16]), FieldKind::Guid),
                "00000000-0000-0000-0000-000000000000"
            );
            assert!(matches!(
                value_of(ValueRef::Text(b"not a date"), FieldKind::Date),
                FieldValue::Text(_)
            ));
        }
    }
}

super::data_set_component! {
    /// `SQLiteTable`: a table's rows.
    SQLiteTable, "SQLiteTable" {
        connection: Option<ComponentId> = None,
        /// `UpdateTransaction`: the `SQLTransaction` its writes go in.
        update_transaction: Option<ComponentId> = None,
        /// `TableName`.
        table_name: String = String::new(),
    }
    published {
        Connection: Ref { get(s) s.connection; set(s, v) s.connection = v; }
        TableName: Str { get(s) s.table_name.clone(); set(s, v) s.table_name = v; }
        UpdateTransaction: Ref { get(s) s.update_transaction; set(s, v) s.update_transaction = v; }
    }
}

impl super::DataSet for SQLiteTable {
    fn update_transaction(&self) -> Option<ComponentId> {
        self.update_transaction
    }
    fn core(&self) -> &super::DataSetCore {
        &self.core
    }
    fn core_mut(&mut self) -> &mut super::DataSetCore {
        &mut self.core
    }
    fn make_backend(&self, app: &App) -> Result<Box<dyn Backend>, String> {
        if self.table_name.trim().is_empty() {
            return Err("TableName is empty".into());
        }
        let p = connection_params(
            app,
            self.connection,
            vec![
                ("kind".into(), "table".into()),
                ("table".into(), self.table_name.trim().to_string()),
            ],
        )?;
        let inner = engine::open("sqlite", &p)?;
        Ok(super::writer::wrap(app, self, "sqlite", &p, inner))
    }
}

super::querycomp::query_component! {
    /// `SQLiteQuery`: the rows of `SQL` (read-only); `ExecSQL` runs it as
    /// a statement.
    SQLiteQuery, "SQLiteQuery", "sqlite", connection_params
}
