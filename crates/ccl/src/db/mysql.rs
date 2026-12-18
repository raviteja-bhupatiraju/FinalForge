//! MySQL and MariaDB: `MySQLConnection` reaches a server (`HostName`,
//! `Port`, `DatabaseName`, `UserName`, `Password` / `PasswordEnv`,
//! `SslMode`); `MySQLTable` is a table's rows (written back by primary
//! key), `MySQLQuery` a `SELECT`'s (`:name` parameters, `ExecSQL`).  The
//! engine (the pure-Rust `mysql` crate) is the `db-mysql` feature's; TLS
//! is `db-mysql-tls`'s.
//!
//! Types: `tinyint(1)` and `bit(1)` are Boolean; the other integers and
//! `year` are Integer; `float`, `double`, `decimal` are Float; binary
//! strings and blobs are Blob; the rest is text: `date` (`2024-02-29`),
//! `datetime`/`timestamp` (`2024-02-29 13:45:30.5`), `time`, `json`,
//! `enum`, `set`.

use super::Backend;
use super::engine;
use crate::app::App;
use crate::component::ComponentId;

super::server::server_connection! {
    /// `MySQLConnection`: a MySQL or MariaDB server's database, shared by
    /// its datasets, statements and transactions.
    MySQLConnection, "MySQLConnection", "mysql", 3306
}

fn connection_params(
    app: &App,
    connection: Option<ComponentId>,
    extra: Vec<(String, String)>,
) -> Result<engine::Params, String> {
    super::server::connection_params::<MySQLConnection>(app, connection, extra)
}

super::data_set_component! {
    /// `MySQLTable`: a table's rows (`database.table` or `table`); changes
    /// are written back by primary key (a table without one is
    /// read-only).
    MySQLTable, "MySQLTable" {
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

impl super::DataSet for MySQLTable {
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
        let inner = engine::open("mysql", &p)?;
        Ok(super::writer::wrap(app, self, "mysql", &p, inner))
    }
}

super::querycomp::query_component! {
    /// `MySQLQuery`: the rows of `SQL` (read-only); `ExecSQL` runs it as a
    /// statement.
    MySQLQuery, "MySQLQuery", "mysql", connection_params
}

/// `` `name` ``, quoted as a MySQL identifier.
#[allow(dead_code)]
pub(crate) fn quote(name: &str) -> String {
    super::server::backtick(name)
}

/// The `mysql` crate engine.
#[cfg(feature = "db-mysql")]
pub(crate) mod native {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::time::Duration;

    use mysql::consts::{CapabilityFlags, ColumnFlags, ColumnType};
    use mysql::prelude::{Protocol, Queryable};
    use mysql::{Column, Conn, OptsBuilder, Params, QueryResult, Value};

    use super::quote;
    use crate::db::engine::param;
    #[cfg(feature = "db-fetch")]
    use crate::db::fetch::{FetchSpec, OpenedCursor, Position, page_cursor};
    use crate::db::schema::{
        self, ColumnInfo, ForeignKey, IndexInfo, Schema, TableInfo, TableKind,
    };
    use crate::db::server::{KeyedSql, exact_wide, one_row};
    use crate::db::{Backend, Field, FieldKind, FieldValue, Row, params};

    type Shared = Rc<RefCell<Conn>>;

    thread_local! {
        /// The open connections, by connection key.
        static OPEN: RefCell<HashMap<String, Shared>> = RefCell::new(HashMap::new());
    }

    /// A server error as a message: its code, text and SQLSTATE.
    pub fn error(e: mysql::Error) -> String {
        match e {
            mysql::Error::MySqlError(e) => {
                format!("ERROR {}: {} [SQLSTATE {}]", e.code, e.message, e.state)
            }
            mysql::Error::IoError(e) => e.to_string(),
            mysql::Error::DriverError(e) => e.to_string(),
            e => e.to_string(),
        }
    }

    /// A new connection to the server of `params`.
    fn connect_new(params: &[(String, String)]) -> Result<Conn, String> {
        let mut c = connect_server(params)?;
        limit_statements(&mut c, params)?;
        Ok(c)
    }

    /// The statement that limits a session's statements to `ms` milliseconds on a server of
    /// `version`: MySQL limits `SELECT`s, MariaDB every statement, in seconds.
    pub fn limit_statement(version: &str, ms: u64) -> String {
        if version.to_ascii_lowercase().contains("mariadb") {
            let (s, ms) = (ms / 1000, ms % 1000);
            format!("SET SESSION max_statement_time = {s}.{ms:03}")
        } else {
            format!("SET SESSION max_execution_time = {ms}")
        }
    }

    /// `CmdExecTimeout` of `params` for the session of `c`.
    fn limit_statements(c: &mut Conn, params: &[(String, String)]) -> Result<(), String> {
        let Ok(ms) = param(params, "cmd_timeout").parse::<u64>() else {
            return Ok(());
        };
        let version: Option<String> = c.query_first("SELECT VERSION()").map_err(error)?;
        c.query_drop(limit_statement(&version.unwrap_or_default(), ms))
            .map_err(error)
    }

    fn connect_server(params: &[(String, String)]) -> Result<Conn, String> {
        let host = param(params, "host");
        let host = if host.is_empty() { "localhost" } else { host };
        let port: u16 = param(params, "port").parse().unwrap_or(3306);
        let some = |k: &str| Some(param(params, k).to_string()).filter(|v| !v.is_empty());
        let timeout = param(params, "timeout")
            .parse::<u64>()
            .ok()
            .filter(|t| *t > 0)
            .map(Duration::from_secs);
        // `init` lines of the connection's `Params` run on connecting.
        let init: Vec<String> = params
            .iter()
            .filter(|(k, _)| k == "opt:init")
            .map(|(_, v)| v.clone())
            .collect();
        let opts = OptsBuilder::new()
            .ip_or_hostname(Some(host))
            .tcp_port(port)
            .db_name(some("database"))
            .user(some("user"))
            .pass(some("password"))
            .prefer_socket(false)
            .tcp_connect_timeout(timeout)
            .init(init)
            // `UPDATE` counts the records it matched, not the ones it changed.
            .additional_capabilities(CapabilityFlags::CLIENT_FOUND_ROWS);
        let mode = param(params, "sslmode");
        let root = param(params, "opt:sslrootcert");
        // `prefer` without TLS in this build (or a TLS setup that fails)
        // connects in plain text at once.
        let secure = match tls(
            opts.clone(),
            if mode == "prefer" { "require" } else { mode },
            root,
        ) {
            Ok(secure) => secure,
            Err(_) if mode == "prefer" => {
                return Conn::new(opts).map_err(|e| format!("{host}:{port}: {}", error(e)));
            }
            Err(e) => return Err(e),
        };
        match Conn::new(secure) {
            Ok(c) => Ok(c),
            // `prefer`: plain text only when TLS could not be set up (a
            // server's own answer, such as a refused login, is final).
            Err(e) if mode == "prefer" && !matches!(e, mysql::Error::MySqlError(_)) => {
                Conn::new(opts).map_err(|e| format!("{host}:{port}: {}", error(e)))
            }
            Err(e) => Err(format!("{host}:{port}: {}", error(e))),
        }
    }

    #[cfg(feature = "db-mysql-tls")]
    fn tls(opts: OptsBuilder, mode: &str, root: &str) -> Result<OptsBuilder, String> {
        // `require` encrypts without verifying the certificate (as the
        // command line client's `--ssl`); `verify-ca` checks the chain,
        // `verify-full` also the host name.
        let ssl = match mode {
            "require" => mysql::SslOpts::default()
                .with_danger_accept_invalid_certs(true)
                .with_danger_skip_domain_validation(true),
            "verify-ca" => mysql::SslOpts::default().with_danger_skip_domain_validation(true),
            "verify-full" => mysql::SslOpts::default(),
            _ => return Ok(opts),
        };
        let ssl = if root.is_empty() {
            ssl
        } else {
            ssl.with_root_cert_path(Some(std::path::PathBuf::from(root)))
        };
        Ok(opts.ssl_opts(ssl))
    }

    #[cfg(not(feature = "db-mysql-tls"))]
    fn tls(opts: OptsBuilder, mode: &str, _root: &str) -> Result<OptsBuilder, String> {
        if matches!(mode, "require" | "verify-ca" | "verify-full") {
            return Err(
                "SslMode = smRequire needs TLS, which this build of the database engine does not have (CCL features db-postgres-tls / db-mysql-tls)".into(),
            );
        }
        Ok(opts)
    }

    /// The connection of `connection` (opened the first time, again when
    /// it no longer answers), or one of its own without a key.
    fn connect(params: &[(String, String)]) -> Result<Shared, String> {
        let key = param(params, "connection");
        if key.is_empty() {
            return connect_new(params).map(|c| Rc::new(RefCell::new(c)));
        }
        let known = OPEN.with(|o| o.borrow().get(key).cloned());
        if let Some(c) = &known {
            // `AutoReconnect`: a connection that no longer answers a ping
            // is opened again.
            if param(params, "reconnect") != "1" || c.borrow_mut().ping().is_ok() {
                return Ok(c.clone());
            }
        }
        let c = Rc::new(RefCell::new(open_keyed(params)?));
        OPEN.with(|o| o.borrow_mut().insert(key.to_string(), c.clone()));
        if known.is_some() {
            crate::db::engine::note_reconnected(key);
        }
        Ok(c)
    }

    /// A new connection for a keyed connection component: the pool's when
    /// it is pooled (`db-pool`; an idle one must still answer a ping), else
    /// a new one.
    fn open_keyed(params: &[(String, String)]) -> Result<Conn, String> {
        #[cfg(feature = "db-pool")]
        return crate::db::pool::acquire(
            "mysql",
            params,
            // Its session was reset when it came back.
            |c: &mut Conn| c.ping().is_ok() && limit_statements(c, params).is_ok(),
            || connect_new(params),
        );
        #[cfg(not(feature = "db-pool"))]
        connect_new(params)
    }

    /// Closes the connection `key` (datasets still open keep it until they
    /// close).  A pooled connection goes back to its pool: its transaction
    /// is rolled back and its session reset (`COM_RESET_CONNECTION`).
    pub fn release(key: &str) {
        let gone = OPEN.with(|o| o.borrow_mut().remove(key));
        #[cfg(feature = "db-pool")]
        if let Some(c) = gone {
            crate::db::pool::give_back(
                key,
                c,
                |s: Shared| Rc::try_unwrap(s).map(RefCell::into_inner),
                |c: &mut Conn| {
                    c.query_drop("ROLLBACK").is_ok() && (c.reset().is_ok() || c.ping().is_ok())
                },
            );
        }
        #[cfg(not(feature = "db-pool"))]
        drop(gone);
    }

    /// On the worker thread: its connection to the server, and how to
    /// cancel what it runs (`KILL QUERY` from a connection of its own).
    #[cfg(feature = "db-async")]
    pub fn async_accept(
        params: &[(String, String)],
    ) -> Result<Option<crate::db::engine::CancelFn>, String> {
        let id = connect(params)?.borrow().connection_id();
        let params = params.to_vec();
        Ok(Some(std::sync::Arc::new(move || {
            if let Ok(mut killer) = connect_new(&params) {
                let _ = killer.query_drop(format!("KILL QUERY {id}"));
            }
        })))
    }

    /// A connection of its own, for the UI thread to take over.
    #[cfg(feature = "db-async")]
    pub fn async_detach(
        params: &[(String, String)],
    ) -> Result<crate::db::engine::Detached, String> {
        Ok(Box::new(connect_new(params)?))
    }

    /// The UI thread takes over the connection a worker opened.
    #[cfg(feature = "db-async")]
    pub fn async_adopt(key: &str, conn: crate::db::engine::Detached) -> Result<(), String> {
        let conn = conn
            .downcast::<Conn>()
            .map_err(|_| "not a MySQL connection".to_string())?;
        OPEN.with(|o| {
            o.borrow_mut()
                .insert(key.to_string(), Rc::new(RefCell::new(*conn)))
        });
        Ok(())
    }

    // ---- values ---------------------------------------------------------------

    fn is_binary(col: &Column) -> bool {
        col.character_set() == 63
    }

    /// The field type of column `col`.
    pub fn kind_of(col: &Column) -> FieldKind {
        use ColumnType::*;
        match col.column_type() {
            MYSQL_TYPE_TINY | MYSQL_TYPE_BIT if col.column_length() == 1 => FieldKind::Boolean,
            MYSQL_TYPE_TINY | MYSQL_TYPE_SHORT | MYSQL_TYPE_LONG | MYSQL_TYPE_INT24
            | MYSQL_TYPE_LONGLONG | MYSQL_TYPE_YEAR | MYSQL_TYPE_BIT => FieldKind::Integer,
            #[cfg(feature = "db-decimal")]
            MYSQL_TYPE_DECIMAL | MYSQL_TYPE_NEWDECIMAL => FieldKind::Decimal,
            #[cfg(feature = "db-datetime")]
            MYSQL_TYPE_DATE | MYSQL_TYPE_NEWDATE => FieldKind::Date,
            #[cfg(feature = "db-datetime")]
            MYSQL_TYPE_TIME | MYSQL_TYPE_TIME2 => FieldKind::Time,
            #[cfg(feature = "db-datetime")]
            MYSQL_TYPE_DATETIME
            | MYSQL_TYPE_DATETIME2
            | MYSQL_TYPE_TIMESTAMP
            | MYSQL_TYPE_TIMESTAMP2 => FieldKind::DateTime,
            #[cfg(feature = "db-decimal")]
            MYSQL_TYPE_FLOAT | MYSQL_TYPE_DOUBLE => FieldKind::Float,
            #[cfg(not(feature = "db-decimal"))]
            MYSQL_TYPE_FLOAT | MYSQL_TYPE_DOUBLE | MYSQL_TYPE_DECIMAL | MYSQL_TYPE_NEWDECIMAL => {
                FieldKind::Float
            }
            MYSQL_TYPE_JSON | MYSQL_TYPE_ENUM | MYSQL_TYPE_SET => FieldKind::Text,
            _ if col
                .flags()
                .intersects(ColumnFlags::ENUM_FLAG | ColumnFlags::SET_FLAG) =>
            {
                FieldKind::Text
            }
            MYSQL_TYPE_TINY_BLOB
            | MYSQL_TYPE_MEDIUM_BLOB
            | MYSQL_TYPE_LONG_BLOB
            | MYSQL_TYPE_BLOB
            | MYSQL_TYPE_VAR_STRING
            | MYSQL_TYPE_STRING
            | MYSQL_TYPE_VARCHAR
                if is_binary(col) =>
            {
                FieldKind::Blob
            }
            MYSQL_TYPE_GEOMETRY => FieldKind::Blob,
            _ => FieldKind::Text,
        }
    }

    fn fraction(us: u32) -> String {
        if us == 0 {
            String::new()
        } else {
            format!(".{}", format!("{us:06}").trim_end_matches('0'))
        }
    }

    /// A value (binary or text protocol) of column `col` as a field value
    /// of type `kind`.
    pub fn decode(v: Value, col: &Column, kind: FieldKind) -> FieldValue {
        // Dates and times of a typed dataset (the zero date `0000-00-00`
        // has no day: its text).
        #[cfg(feature = "db-datetime")]
        {
            use crate::db::temporal::{Date, DateTime, Time};
            let typed = match (&v, kind) {
                (Value::Date(y, m, d, ..), FieldKind::Date) => {
                    Date::from_ymd(i32::from(*y), u32::from(*m), u32::from(*d))
                        .map(FieldValue::Date)
                }
                (Value::Date(y, m, d, h, mi, s, us), FieldKind::DateTime) => {
                    Date::from_ymd(i32::from(*y), u32::from(*m), u32::from(*d))
                        .and_then(|date| {
                            Time::from_hms_micro(u32::from(*h), u32::from(*mi), u32::from(*s), *us)
                                .and_then(|t| DateTime::from_parts(date, t))
                        })
                        .map(FieldValue::DateTime)
                }
                (Value::Time(neg, d, h, m, s, us), FieldKind::Time) => {
                    Time::from_hms_micro(*d * 24 + u32::from(*h), u32::from(*m), u32::from(*s), *us)
                        .map(|t| FieldValue::Time(Time(if *neg { -t.0 } else { t.0 })))
                }
                (Value::Bytes(b), FieldKind::Date) => Date::parse(&String::from_utf8_lossy(b))
                    .ok()
                    .map(FieldValue::Date),
                (Value::Bytes(b), FieldKind::Time) => Time::parse(&String::from_utf8_lossy(b))
                    .ok()
                    .map(FieldValue::Time),
                (Value::Bytes(b), FieldKind::DateTime) => {
                    DateTime::parse(&String::from_utf8_lossy(b))
                        .ok()
                        .map(FieldValue::DateTime)
                }
                _ => None,
            };
            if let Some(t) = typed {
                return t;
            }
        }
        #[cfg(feature = "db-decimal")]
        if kind == FieldKind::Decimal
            && let Value::Bytes(b) = &v
            && let Ok(d) = crate::db::Decimal::parse(&String::from_utf8_lossy(b))
        {
            return FieldValue::Decimal(d);
        }
        let int = |i: i64| match kind {
            FieldKind::Boolean => FieldValue::Boolean(i != 0),
            FieldKind::Float => FieldValue::Float(i as f64),
            FieldKind::Text => FieldValue::Text(i.to_string()),
            _ => FieldValue::Integer(i),
        };
        match v {
            Value::NULL => FieldValue::Null,
            Value::Int(i) => int(i),
            Value::UInt(u) => i64::try_from(u).map_or_else(|_| exact_wide(u.to_string()), int),
            // Through its shortest text: 0.1f32 stays 0.1.
            Value::Float(f) => FieldValue::Float(f.to_string().parse().unwrap_or(f.into())),
            Value::Double(d) => FieldValue::Float(d),
            Value::Date(y, m, d, h, mi, s, us) => FieldValue::Text(
                if matches!(
                    col.column_type(),
                    ColumnType::MYSQL_TYPE_DATE | ColumnType::MYSQL_TYPE_NEWDATE
                ) {
                    format!("{y:04}-{m:02}-{d:02}")
                } else {
                    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}{}", fraction(us))
                },
            ),
            Value::Time(neg, d, h, m, s, us) => FieldValue::Text(format!(
                "{}{:02}:{m:02}:{s:02}{}",
                if neg { "-" } else { "" },
                d * 24 + u32::from(h),
                fraction(us)
            )),
            Value::Bytes(b) => {
                let bit = col.column_type() == ColumnType::MYSQL_TYPE_BIT;
                let text = || String::from_utf8_lossy(&b).into_owned();
                match kind {
                    FieldKind::Blob => FieldValue::Blob(b),
                    FieldKind::Boolean if bit => FieldValue::Boolean(b.iter().any(|x| *x != 0)),
                    FieldKind::Integer if bit => {
                        FieldValue::Integer(b.iter().fold(0i64, |a, x| (a << 8) | i64::from(*x)))
                    }
                    FieldKind::Boolean => FieldValue::Boolean(!matches!(text().trim(), "0" | "")),
                    // Beyond i64 (`bigint unsigned`): exact (a decimal, else text), as the binary protocol's.
                    FieldKind::Integer => text().trim().parse().map_or_else(
                        |_| match text().trim().parse::<u64>() {
                            Ok(u) => exact_wide(u.to_string()),
                            Err(_) => text()
                                .trim()
                                .parse()
                                .map_or_else(|_| FieldValue::Text(text()), FieldValue::Float),
                        },
                        FieldValue::Integer,
                    ),
                    // A type of this build whose text did not read as one.
                    #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
                    FieldKind::Float | FieldKind::Text => text()
                        .trim()
                        .parse::<f64>()
                        .ok()
                        .filter(|_| kind == FieldKind::Float)
                        .map_or_else(|| mysql_text(col, &text()), FieldValue::Float),
                    #[cfg(not(any(feature = "db-decimal", feature = "db-datetime")))]
                    FieldKind::Float => text()
                        .trim()
                        .parse()
                        .map_or_else(|_| FieldValue::Text(text()), FieldValue::Float),
                    // The text protocol pads fractions (`30.500`); the binary does not.
                    #[cfg(not(any(feature = "db-decimal", feature = "db-datetime")))]
                    FieldKind::Text if is_temporal(col) => FieldValue::Text(trim_fraction(&text())),
                    #[cfg(not(any(feature = "db-decimal", feature = "db-datetime")))]
                    FieldKind::Text => FieldValue::Text(text()),
                    #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
                    _ => mysql_text(col, &text()),
                }
            }
        }
    }

    /// A value's text where there is no better type: temporal fractions
    /// trimmed (the text protocol pads `30.500`; the binary does not).
    #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
    fn mysql_text(col: &Column, text: &str) -> FieldValue {
        FieldValue::Text(if is_temporal(col) {
            trim_fraction(text)
        } else {
            text.to_string()
        })
    }

    fn is_temporal(col: &Column) -> bool {
        use ColumnType::*;
        matches!(
            col.column_type(),
            MYSQL_TYPE_TIME
                | MYSQL_TYPE_TIME2
                | MYSQL_TYPE_DATETIME
                | MYSQL_TYPE_DATETIME2
                | MYSQL_TYPE_TIMESTAMP
                | MYSQL_TYPE_TIMESTAMP2
        )
    }

    /// `13:45:30.500` as `13:45:30.5`, `13:45:30.000` as `13:45:30`.
    pub fn trim_fraction(t: &str) -> String {
        match t.rsplit_once('.') {
            Some((head, frac)) if frac.chars().all(|c| c.is_ascii_digit()) => {
                let f = frac.trim_end_matches('0');
                if f.is_empty() {
                    head.to_string()
                } else {
                    format!("{head}.{f}")
                }
            }
            _ => t.to_string(),
        }
    }

    /// `v` as a parameter.
    pub fn to_param(v: &FieldValue) -> Value {
        match v {
            FieldValue::Null => Value::NULL,
            FieldValue::Integer(i) => Value::Int(*i),
            FieldValue::Float(f) => Value::Double(*f),
            FieldValue::Boolean(b) => Value::Int(i64::from(*b)),
            FieldValue::Text(s) => Value::Bytes(s.clone().into_bytes()),
            FieldValue::Blob(b) => Value::Bytes(b.clone()),
            // Exact text, converted by the column's type when written.
            #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
            other => Value::Bytes(other.display().into_bytes()),
        }
    }

    fn positional(args: &[FieldValue]) -> Params {
        if args.is_empty() {
            Params::Empty
        } else {
            Params::Positional(args.iter().map(to_param).collect())
        }
    }

    fn collect<T: Protocol>(
        mut r: QueryResult<'_, '_, '_, T>,
    ) -> Result<(Vec<Column>, Vec<Vec<Value>>), String> {
        let cols: Vec<Column> = r.columns().as_ref().to_vec();
        let mut rows = Vec::new();
        for row in r.by_ref() {
            rows.push(row.map_err(error)?.unwrap());
        }
        Ok((cols, rows))
    }

    /// The columns and raw rows of `sql` with `args` (`?` placeholders;
    /// none: the text protocol, any statement).
    fn raw_select(
        conn: &mut Conn,
        sql: &str,
        args: &[FieldValue],
    ) -> Result<(Vec<Column>, Vec<Vec<Value>>), String> {
        if args.is_empty() {
            collect(conn.query_iter(sql).map_err(error)?)
        } else {
            collect(conn.exec_iter(sql, positional(args)).map_err(error)?)
        }
    }

    /// Fields, records, and the result's columns (their flags).
    type Selected = (Vec<Field>, Vec<Row>, Vec<Column>);

    fn select(conn: &mut Conn, sql: &str, args: &[FieldValue]) -> Result<Selected, String> {
        let (cols, raw) = raw_select(conn, sql, args)?;
        let fields: Vec<Field> = cols
            .iter()
            .map(|c| Field::new(c.name_str(), kind_of(c)))
            .collect();
        let rows = raw
            .into_iter()
            .map(|r| Row {
                key: None,
                values: r
                    .into_iter()
                    .zip(cols.iter().zip(&fields))
                    .map(|(v, (c, f))| decode(v, c, f.kind))
                    .collect(),
            })
            .collect();
        Ok((fields, rows, cols))
    }

    fn exec(conn: &mut Conn, sql: &str, args: &[FieldValue]) -> Result<u64, String> {
        conn.exec_drop(sql, positional(args)).map_err(error)?;
        Ok(conn.affected_rows())
    }

    /// A table (`kind` `table`, `table`) or a query (`sql`, `param:NAME`).
    pub fn open(params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
        let conn = connect(params)?;
        Ok(match param(params, "kind") {
            "table" => {
                let (db, table) = schema::split_table_name(param(params, "table"));
                let quoted = if db.is_empty() {
                    quote(&table)
                } else {
                    format!("{}.{}", quote(&db), quote(&table))
                };
                Box::new(MyTable {
                    conn,
                    quoted,
                    key: Vec::new(),
                    auto: None,
                    names: Vec::new(),
                })
            }
            _ => {
                let (sql, args) = params::bind(param(params, "sql"), params);
                Box::new(MyQuery { conn, sql, args })
            }
        })
    }

    /// Statements (several, separated by `;`: the rows they changed); one
    /// statement with `param:NAME` values.
    pub fn execute(params: &[(String, String)], sql: &str) -> Result<usize, String> {
        let conn = connect(params)?;
        let mut conn = conn.borrow_mut();
        let sql = sql.trim();
        if sql.is_empty() {
            return conn.ping().map(|_| 0).map_err(error);
        }
        // `StartTransaction` sends the standard statement; MySQL's is this.
        let sql = if sql.eq_ignore_ascii_case("BEGIN TRANSACTION") {
            "START TRANSACTION"
        } else {
            sql
        };
        if params::has_params(params) {
            let (sql, args) = params::bind(sql, params);
            return exec(&mut conn, &sql, &args).map(|n| n as usize);
        }
        let mut result = conn.query_iter(sql).map_err(error)?;
        let mut n = 0;
        while let Some(mut set) = result.iter() {
            n += set.affected_rows() as usize;
            for row in set.by_ref() {
                row.map_err(error)?;
            }
        }
        Ok(n)
    }

    /// One statement for many rows (`db-array-dml`): prepared once.
    #[cfg(feature = "db-array-dml")]
    pub fn execute_many(
        params: &[(String, String)],
        sql: &str,
        names: &[String],
        rows: &[Vec<FieldValue>],
    ) -> Result<usize, String> {
        let conn = connect(params)?;
        let mut conn = conn.borrow_mut();
        let (sql, order) = params::bind_order(sql, names, |_| "?".into());
        let stmt = conn.prep(&sql).map_err(error)?;
        let mut n = 0;
        for row in rows {
            conn.exec_drop(&stmt, positional(&params::ordered(&order, row)))
                .map_err(error)?;
            n += conn.affected_rows() as usize;
        }
        Ok(n)
    }

    /// A table of a MySQL database.
    pub struct MyTable {
        conn: Shared,
        /// `` `db`.`table` ``.
        quoted: String,
        /// The primary key's fields.
        key: Vec<usize>,
        /// The `AUTO_INCREMENT` field.
        auto: Option<usize>,
        names: Vec<String>,
    }

    impl MyTable {
        fn sql(&self) -> KeyedSql<'_> {
            KeyedSql {
                table: &self.quoted,
                quote,
                placeholder: |_| "?".into(),
            }
        }
        fn names(&self) -> Vec<&str> {
            self.names.iter().map(String::as_str).collect()
        }
    }

    impl Backend for MyTable {
        fn key_fields(&self) -> Vec<String> {
            self.key
                .iter()
                .filter_map(|&k| self.names.get(k).cloned())
                .collect()
        }
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            let mut c = self.conn.borrow_mut();
            let (fields, rows, cols) =
                select(&mut c, &format!("SELECT * FROM {}", self.quoted), &[])?;
            self.names = fields.iter().map(|f| f.name.clone()).collect();
            // The result's columns say which are the key and which count up.
            self.key = cols
                .iter()
                .enumerate()
                .filter(|(_, c)| c.flags().contains(ColumnFlags::PRI_KEY_FLAG))
                .map(|(i, _)| i)
                .collect();
            self.auto = cols
                .iter()
                .position(|c| c.flags().contains(ColumnFlags::AUTO_INCREMENT_FLAG));
            Ok((fields, rows))
        }
        fn writable(&self) -> bool {
            !self.key.is_empty()
        }
        /// `LIMIT`/`OFFSET` windows in primary key order (a table without
        /// a key is paged in column order, DB-17).
        #[cfg(feature = "db-fetch")]
        fn open_cursor(&mut self, spec: &FetchSpec) -> Result<Option<OpenedCursor>, String> {
            // No records yet: the columns say which are the key.
            let (fields, _, cols) = select(
                &mut self.conn.borrow_mut(),
                &format!("SELECT * FROM {} LIMIT 0", self.quoted),
                &[],
            )?;
            self.names = fields.iter().map(|f| f.name.clone()).collect();
            self.key = cols
                .iter()
                .enumerate()
                .filter(|(_, c)| c.flags().contains(ColumnFlags::PRI_KEY_FLAG))
                .map(|(i, _)| i)
                .collect();
            self.auto = cols
                .iter()
                .position(|c| c.flags().contains(ColumnFlags::AUTO_INCREMENT_FLAG));
            let order = if self.key.is_empty() {
                // DB-17: without a key the pages are cut in column order, so that two pages
                // never overlap or leave a gap (ties are equal rows).
                if self.names.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ORDER BY {}",
                        self.names
                            .iter()
                            .map(|n| quote(n))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            } else {
                format!(
                    " ORDER BY {}",
                    self.key
                        .iter()
                        .map(|&k| quote(&self.names[k]))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let (conn, quoted) = (self.conn.clone(), self.quoted.clone());
            let page = move |n: usize, pos: &Position| {
                select(
                    &mut conn.borrow_mut(),
                    &format!(
                        "SELECT * FROM {quoted}{order} LIMIT {n} OFFSET {}",
                        pos.offset
                    ),
                    &[],
                )
                .map(|(f, r, _)| (f, r))
            };
            page_cursor(spec.size, page).map(Some)
        }
        fn update(
            &mut self,
            _fields: &[Field],
            old: &Row,
            new: &[FieldValue],
        ) -> Result<(), String> {
            let Some((sql, args)) = self
                .sql()
                .update(&self.names(), &self.key, &old.values, new)
            else {
                return Ok(());
            };
            one_row(exec(&mut self.conn.borrow_mut(), &sql, &args)?, "update")
        }
        fn insert(&mut self, fields: &[Field], new: &[FieldValue]) -> Result<Option<i64>, String> {
            self.insert_returning(fields, new).map(|(k, _)| k)
        }
        fn insert_returning(
            &mut self,
            _fields: &[Field],
            new: &[FieldValue],
        ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
            let (mut sql, args) = self.sql().insert(&self.names(), new);
            if args.is_empty() {
                sql = format!("INSERT INTO {} () VALUES ()", self.quoted);
            }
            let mut c = self.conn.borrow_mut();
            exec(&mut c, &sql, &args)?;
            let mut values = new.to_vec();
            if let Some(a) = self.auto
                && values[a].is_null()
            {
                values[a] = FieldValue::Integer(c.last_insert_id() as i64);
            }
            // Read the record back for the defaults the server filled in.
            if self.key.is_empty() || self.key.iter().any(|&k| values[k].is_null()) {
                return Ok((None, Some(values)));
            }
            let (sql, args) = self.sql().select_by_key(&self.names(), &self.key, &values);
            let (_, rows, _) = select(&mut c, &sql, &args)?;
            Ok((
                None,
                Some(rows.into_iter().next().map_or(values, |r| r.values)),
            ))
        }
        fn delete(&mut self, _fields: &[Field], row: &Row) -> Result<(), String> {
            let (sql, args) = self.sql().delete(&self.names(), &self.key, &row.values);
            one_row(exec(&mut self.conn.borrow_mut(), &sql, &args)?, "delete")
        }
    }

    /// The rows of a query (read-only).
    pub struct MyQuery {
        conn: Shared,
        sql: String,
        args: Vec<FieldValue>,
    }

    impl Backend for MyQuery {
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            select(&mut self.conn.borrow_mut(), &self.sql, &self.args).map(|(f, r, _)| (f, r))
        }
        fn writable(&self) -> bool {
            false
        }
        /// `LIMIT`/`OFFSET` windows of the query (its own `ORDER BY` keeps
        /// them in step).
        #[cfg(feature = "db-fetch")]
        fn open_cursor(&mut self, spec: &FetchSpec) -> Result<Option<OpenedCursor>, String> {
            // DB-17: a statement that cannot be a derived table has no cursor (it is loaded).
            if params::limit_sql("mysql", &self.sql, 1, 0).is_none() {
                return Ok(None);
            }
            let (conn, sql, args) = (self.conn.clone(), self.sql.clone(), self.args.clone());
            let page = move |n: usize, pos: &Position| {
                select(
                    &mut conn.borrow_mut(),
                    &params::limit_sql("mysql", &sql, n, pos.offset).unwrap_or_else(|| sql.clone()),
                    &args,
                )
                .map(|(f, r, _)| (f, r))
            };
            // A join with two columns of one name is refused as a derived table (error 1060).
            match page_cursor(spec.size, page) {
                Err(e) if e.starts_with("ERROR 1060") => Ok(None),
                r => r.map(Some),
            }
        }
    }

    // ---- the catalog ----------------------------------------------------------

    fn text(v: &Value) -> Option<String> {
        match v {
            Value::NULL => None,
            Value::Bytes(b) => Some(String::from_utf8_lossy(b).into_owned()),
            Value::Int(i) => Some(i.to_string()),
            Value::UInt(u) => Some(u.to_string()),
            v => Some(format!("{v:?}")),
        }
    }

    fn text_rows(
        conn: &mut Conn,
        sql: &str,
        args: &[FieldValue],
    ) -> Result<Vec<Vec<Option<String>>>, String> {
        Ok(raw_select(conn, sql, args)?
            .1
            .iter()
            .map(|r| r.iter().map(text).collect())
            .collect())
    }

    /// A column default as an SQL expression.  MySQL reports a literal default without its quotes
    /// (`new`, `2024-01-01`) and an expression default (8.0.13 and later, `DEFAULT_GENERATED`) as
    /// bare text; MariaDB reports SQL (`'new'`).
    pub(crate) fn default_expression(data_type: &str, default: &str, generated: bool) -> String {
        let d = default.trim();
        if generated {
            let up = d.to_ascii_uppercase();
            // CURRENT_TIMESTAMP is allowed bare; any other expression needs its parentheses.
            return if up.starts_with("CURRENT_TIMESTAMP")
                || up.starts_with("NOW(")
                || d.starts_with('(')
            {
                d.to_string()
            } else {
                format!("({d})")
            };
        }
        if d.len() >= 2 && d.starts_with('\'') && d.ends_with('\'') {
            return d.to_string();
        }
        let ty = data_type.trim().to_ascii_lowercase();
        let numeric = [
            "int",
            "integer",
            "tinyint",
            "smallint",
            "mediumint",
            "bigint",
            "decimal",
            "numeric",
            "float",
            "double",
            "real",
            "bit",
            "year",
            "bool",
            "boolean",
            "serial",
        ]
        .iter()
        .any(|n| ty == *n || ty.starts_with(&format!("{n}(")) || ty.starts_with(&format!("{n} ")));
        if numeric || d.eq_ignore_ascii_case("null") || d.starts_with("b'") || d.starts_with("0x") {
            return d.to_string();
        }
        format!("'{}'", d.replace('\\', "\\\\").replace('\'', "''"))
    }

    /// The tables and views of the connection's database (or of the
    /// `schema` line of its `Params`).
    pub fn schema(params: &[(String, String)]) -> Result<Schema, String> {
        let conn = connect(params)?;
        let mut c = conn.borrow_mut();
        let mut db = param(params, "opt:schema").to_string();
        if db.is_empty() {
            db = text_rows(&mut c, "SELECT DATABASE()", &[])?
                .first()
                .and_then(|r| r[0].clone())
                .ok_or("DatabaseName is empty: no database is chosen")?;
        }
        let arg = [FieldValue::Text(db.clone())];
        let mut out = Schema::default();
        for r in text_rows(
            &mut c,
            "SELECT TABLE_NAME, TABLE_TYPE FROM information_schema.TABLES WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME",
            &arg,
        )? {
            let kind = if r[1].as_deref() == Some("VIEW") {
                TableKind::View
            } else {
                TableKind::Table
            };
            out.tables.push(TableInfo {
                schema: db.clone(),
                name: r[0].clone().unwrap_or_default(),
                kind,
                ..Default::default()
            });
        }
        let find = |out: &Schema, t: &Option<String>| {
            out.tables.iter().position(|x| Some(&x.name) == t.as_ref())
        };
        for r in text_rows(
            &mut c,
            "SELECT TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE, COLUMN_DEFAULT, EXTRA FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME, ORDINAL_POSITION",
            &arg,
        )? {
            let Some(t) = find(&out, &r[0]) else { continue };
            let data_type = r[2].clone().unwrap_or_default();
            let nullable = r[3].as_deref() == Some("YES");
            // MariaDB writes a NULL default as the text NULL.
            let extra = r[5].as_deref().unwrap_or("").to_ascii_lowercase();
            let default = r[4]
                .clone()
                .filter(|d| !(d == "NULL" && nullable))
                .map(|d| default_expression(&data_type, &d, extra.contains("default_generated")));
            let auto_increment = extra.contains("auto_increment");
            out.tables[t].columns.push(ColumnInfo {
                name: r[1].clone().unwrap_or_default(),
                kind: schema::kind_of_type(&data_type),
                data_type,
                nullable,
                default,
                auto_increment,
            });
        }
        let keys = text_rows(
            &mut c,
            "SELECT k.TABLE_NAME, k.CONSTRAINT_NAME, k.COLUMN_NAME, k.REFERENCED_TABLE_SCHEMA, k.REFERENCED_TABLE_NAME, k.REFERENCED_COLUMN_NAME, r.UPDATE_RULE, r.DELETE_RULE \
             FROM information_schema.KEY_COLUMN_USAGE k LEFT JOIN information_schema.REFERENTIAL_CONSTRAINTS r \
             ON r.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME AND r.TABLE_NAME = k.TABLE_NAME \
             WHERE k.TABLE_SCHEMA = ? AND (k.CONSTRAINT_NAME = 'PRIMARY' OR k.REFERENCED_TABLE_NAME IS NOT NULL) \
             ORDER BY k.TABLE_NAME, k.CONSTRAINT_NAME, k.ORDINAL_POSITION",
            &arg,
        )?;
        for r in keys {
            let Some(t) = find(&out, &r[0]) else { continue };
            let (name, col) = (
                r[1].clone().unwrap_or_default(),
                r[2].clone().unwrap_or_default(),
            );
            let table = &mut out.tables[t];
            if name == "PRIMARY" {
                table.primary_key.push(col);
                continue;
            }
            let i = match table.foreign_keys.iter().position(|f| f.name == name) {
                Some(i) => i,
                None => {
                    table.foreign_keys.push(ForeignKey {
                        name,
                        ref_schema: r[3].clone().unwrap_or_default(),
                        ref_table: r[4].clone().unwrap_or_default(),
                        on_update: r[6].clone().unwrap_or_else(|| "NO ACTION".into()),
                        on_delete: r[7].clone().unwrap_or_else(|| "NO ACTION".into()),
                        ..Default::default()
                    });
                    table.foreign_keys.len() - 1
                }
            };
            table.foreign_keys[i].columns.push(col);
            table.foreign_keys[i]
                .ref_columns
                .push(r[5].clone().unwrap_or_default());
        }
        for r in text_rows(
            &mut c,
            "SELECT TABLE_NAME, INDEX_NAME, NON_UNIQUE, COLUMN_NAME FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = ? ORDER BY TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX",
            &arg,
        )? {
            let Some(t) = find(&out, &r[0]) else { continue };
            let name = r[1].clone().unwrap_or_default();
            let table = &mut out.tables[t];
            let i = match table.indexes.iter().position(|x| x.name == name) {
                Some(i) => i,
                None => {
                    table.indexes.push(IndexInfo {
                        unique: r[2].as_deref() == Some("0"),
                        primary: name == "PRIMARY",
                        name,
                        ..Default::default()
                    });
                    table.indexes.len() - 1
                }
            };
            if let Some(col) = r[3].clone() {
                table.indexes[i].columns.push(col);
            }
        }
        Ok(out)
    }

    /// `databases` (or `schemas`: the same) of the server, but its own.
    pub fn list(params: &[(String, String)], what: &str) -> Result<Vec<String>, String> {
        if what != "databases" && what != "schemas" {
            return Err(format!("MySQL lists no {what}"));
        }
        let p: Vec<(String, String)> = params
            .iter()
            .filter(|(k, _)| k != "connection" && k != "database")
            .cloned()
            .collect();
        let mut c = connect_new(&p)?;
        let system = ["information_schema", "performance_schema", "mysql", "sys"];
        Ok(text_rows(&mut c, "SHOW DATABASES", &[])?
            .into_iter()
            .filter_map(|mut r| r.remove(0))
            .filter(|d| !system.contains(&d.as_str()))
            .collect())
    }
}

#[cfg(all(test, feature = "db-mysql"))]
mod default_tests {
    use super::native::default_expression;

    // Ticket DB18.
    #[test]
    fn an_unsigned_bigint_above_i64_keeps_every_digit() {
        let v = crate::db::server::exact_wide(u64::MAX.to_string());
        assert_eq!(v.display(), "18446744073709551615");
        assert!(!matches!(v, crate::db::FieldValue::Float(_)));
    }

    #[test]
    fn the_statement_limit_follows_the_server() {
        for (version, limit) in [
            ("8.4.2", "max_execution_time = 1500"),
            ("11.8.9-MariaDB-ubu2404", "max_statement_time = 1.500"),
            ("5.5.5-10.6.12-mariadb-log", "max_statement_time = 1.500"),
        ] {
            assert_eq!(
                super::native::limit_statement(version, 1500),
                format!("SET SESSION {limit}")
            );
        }
        let short = super::native::limit_statement("10.11.6-MariaDB", 20);
        assert!(short.ends_with(" = 0.020"), "{short}");
    }

    #[test]
    fn a_columns_default_is_written_as_sql() {
        // MySQL reports a literal without its quotes; numbers stay numbers.
        assert_eq!(default_expression("varchar(10)", "new", false), "'new'");
        assert_eq!(default_expression("varchar(10)", "it's", false), "'it''s'");
        assert_eq!(default_expression("int", "0", false), "0");
        assert_eq!(default_expression("decimal(10,2)", "0.00", false), "0.00");
        assert_eq!(default_expression("tinyint(1)", "1", false), "1");
        assert_eq!(
            default_expression("date", "2024-01-01", false),
            "'2024-01-01'"
        );
        // MariaDB reports SQL.
        assert_eq!(default_expression("varchar(10)", "'new'", false), "'new'");
        // Expression defaults.
        assert_eq!(
            default_expression("timestamp", "CURRENT_TIMESTAMP", true),
            "CURRENT_TIMESTAMP"
        );
        assert_eq!(
            default_expression("varchar(36)", "uuid()", true),
            "(uuid())"
        );
        assert_eq!(default_expression("int", "NULL", false), "NULL");
    }
}
