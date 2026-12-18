//! ODBC: `ODBCConnection` reaches any database with an ODBC driver,
//! through the system's driver manager (built into Windows; unixODBC on
//! Linux), by `ConnectionString` or `DataSourceName` (a DSN) with
//! `UserName` and `Password` / `PasswordEnv`; `ODBCTable` is a table's
//! rows (written back by primary key), `ODBCQuery` a `SELECT`'s (`:name`
//! parameters, `ExecSQL`).  The engine (`odbc-api`) is the `db-odbc`
//! feature's.
//!
//! Types follow the driver's SQL types: `INTEGER`, `SMALLINT`, `BIGINT`,
//! `TINYINT` are Integer; `BIT` is Boolean; `REAL`, `FLOAT`, `DOUBLE`,
//! `NUMERIC`, `DECIMAL` are Float; binary types are Blob; everything
//! else (dates and times included) is text as the driver writes it.

use super::Backend;
use super::engine;
use crate::app::App;
use crate::component::ComponentId;

/// `ODBCConnection`: a database through an ODBC driver.
#[derive(Debug)]
pub struct ODBCConnection {
    pub(crate) conn: super::transaction::ConnectionCore,
    /// `ConnectionString`: `Driver={...};Server=...;Database=...` (with
    /// `DataSourceName` empty), or more keywords for the DSN.
    pub connection_string: String,
    /// `DataSourceName`: a DSN set up in the ODBC administrator / odbc.ini.
    pub data_source_name: String,
    /// `UserName` (`UID`).
    pub user_name: String,
    /// `Password` (`PWD`; prefer `PasswordEnv`).
    pub password: super::server::Secret,
    /// `PasswordEnv`: the environment variable holding the password.
    pub password_env: String,
}

impl Default for ODBCConnection {
    fn default() -> Self {
        ODBCConnection {
            conn: super::transaction::ConnectionCore::new("odbc"),
            connection_string: String::new(),
            data_source_name: String::new(),
            user_name: String::new(),
            password: Default::default(),
            password_env: String::new(),
        }
    }
}

/// `value` as an ODBC connection string attribute (braced when it has
/// special characters).
fn attr(value: &str) -> String {
    if value.contains([';', '{', '}', '=']) || value.starts_with(' ') || value.ends_with(' ') {
        format!("{{{}}}", value.replace('}', "}}"))
    } else {
        value.to_string()
    }
}

/// Whether connection string `cs` sets keyword `key`.
fn has_key(cs: &str, key: &str) -> bool {
    cs.split(';').any(|kv| {
        kv.split_once('=')
            .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key))
    })
}

impl ODBCConnection {
    /// Runs statements that return no rows; the rows they changed.
    pub fn execute(&self, sql: &str) -> Result<usize, String> {
        engine::execute("odbc", &self.params()?, sql)
    }
    fn changed(&mut self) {
        engine::release("odbc", &self.conn.key);
    }
    pub fn set_connection_string(&mut self, v: impl Into<String>) {
        self.connection_string = v.into();
        self.changed();
    }
    pub fn set_data_source_name(&mut self, v: impl Into<String>) {
        self.data_source_name = v.into();
        self.changed();
    }
    pub fn set_user_name(&mut self, v: impl Into<String>) {
        self.user_name = v.into();
        self.changed();
    }
    pub fn set_password(&mut self, v: impl Into<String>) {
        self.password = super::server::Secret::new(v);
        self.changed();
    }
    pub fn set_password_env(&mut self, v: impl Into<String>) {
        self.password_env = v.into();
        self.changed();
    }
    /// The connection string the driver manager gets: `DSN`, the
    /// `ConnectionString`, `UID`, `PWD` and the `Params` lines (the
    /// `ConnectionDefName` definition's values for those not set,
    /// `$(Env:NAME)` placeholders expanded).
    pub(crate) fn full_connection_string(&self) -> Result<String, String> {
        use super::conndefs::value;
        let def = super::conndefs::of_connection(&self.conn, "odbc")?;
        let def = def.as_ref();
        let what = |e: String| format!("{}: {e}", self.conn.base.name());
        let mut parts: Vec<String> = Vec::new();
        let cs = value(def, &self.connection_string, "ConnectionString").map_err(what)?;
        let cs = cs.trim().trim_end_matches(';');
        let dsn = value(def, &self.data_source_name, "DataSourceName").map_err(what)?;
        if !dsn.trim().is_empty() && !has_key(cs, "DSN") {
            parts.push(format!("DSN={}", attr(dsn.trim())));
        }
        if !cs.is_empty() {
            parts.push(cs.to_string());
        }
        let all = parts.join(";");
        let user = value(def, &self.user_name, "UserName").map_err(what)?;
        if !user.trim().is_empty() && !has_key(&all, "UID") {
            parts.push(format!("UID={}", attr(user.trim())));
        }
        let pw = if !self.password.is_empty() || !self.password_env.trim().is_empty() {
            super::server::resolve_password(&self.password, &self.password_env)
        } else {
            let env = value(def, "", "PasswordEnv").map_err(what)?;
            super::server::resolve_password(
                &super::server::Secret::new(
                    def.and_then(|d| d.get("Password")).unwrap_or_default(),
                ),
                &env,
            )
        };
        if !pw.is_empty() && !has_key(&all, "PWD") {
            parts.push(format!("PWD={}", attr(&pw)));
        }
        for line in &self.conn.params {
            if line.contains('=') {
                parts.push(super::location::expand(line.trim()).map_err(what)?);
            }
        }
        Ok(parts.join(";"))
    }
    fn params(&self) -> Result<engine::Params, String> {
        let mut p: engine::Params = vec![
            ("connection".into(), self.conn.key.clone()),
            ("connstr".into(), self.full_connection_string()?),
        ];
        p.extend(self.conn.engine_extras());
        Ok(p)
    }
}

crate::impl_component!(ODBCConnection, class = "ODBCConnection", base = conn.base);
super::transaction::connection_component!(ODBCConnection, "odbc", server);

crate::published! {
    impl ODBCConnection {
        @base conn;
        ConnectionString: Str { get(s) s.connection_string.clone(); set(s, v) s.set_connection_string(v); }
        DataSourceName: Str { get(s) s.data_source_name.clone(); set(s, v) s.set_data_source_name(v); }
        UserName: Str { get(s) s.user_name.clone(); set(s, v) s.set_user_name(v); }
        Password: Str { get(s) s.password.expose().to_string(); set(s, v) s.set_password(v); }
        PasswordEnv: Str { get(s) s.password_env.clone(); set(s, v) s.set_password_env(v); }
    }
}

fn connection_params(
    app: &App,
    connection: Option<ComponentId>,
    extra: Vec<(String, String)>,
) -> Result<engine::Params, String> {
    super::server::connection_params::<ODBCConnection>(app, connection, extra)
}

super::data_set_component! {
    /// `ODBCTable`: a table's rows (`schema.table` or `table`); changes
    /// are written back by primary key (a table without one is
    /// read-only).
    ODBCTable, "ODBCTable" {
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

impl super::DataSet for ODBCTable {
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
        let inner = engine::open("odbc", &p)?;
        Ok(super::writer::wrap(app, self, "odbc", &p, inner))
    }
}

super::querycomp::query_component! {
    /// `ODBCQuery`: the rows of `SQL` (read-only); `ExecSQL` runs it as a
    /// statement.
    ODBCQuery, "ODBCQuery", "odbc", connection_params
}

/// The `odbc-api` engine.
#[cfg(feature = "db-odbc")]
pub(crate) mod native {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use odbc_api::handles::StatementImpl;
    use odbc_api::parameter::{InputParameter, VarBinaryBox, VarWCharBox};
    use odbc_api::{Bit, Connection, ConnectionOptions, Cursor, CursorImpl, DataType};

    use crate::db::engine::param;
    use crate::db::schema::{
        self, ColumnInfo, ForeignKey, IndexInfo, Schema, TableInfo, TableKind,
    };
    use crate::db::server::{KeyedSql, exact_wide, one_row};
    use crate::db::transaction::split_statements;
    use crate::db::{Backend, Field, FieldKind, FieldValue, Row, params};

    /// An open connection and what the driver told about it.
    pub struct Odbc {
        conn: Connection<'static>,
        /// The identifier quote (`"`, MySQL's `` ` ``, Access' none).
        quote: char,
        /// `SQL_DBMS_NAME`: `PostgreSQL`, `MariaDB`, `Microsoft SQL Server`...
        dbms: String,
        /// `CmdExecTimeout` in whole seconds (ODBC's query timeout).
        timeout: Option<usize>,
    }

    type Shared = Rc<Odbc>;

    thread_local! {
        /// The open connections, by connection key.
        static OPEN: RefCell<HashMap<String, Shared>> = RefCell::new(HashMap::new());
    }

    pub fn error(e: odbc_api::Error) -> String {
        e.to_string()
    }

    fn env() -> Result<&'static odbc_api::Environment, String> {
        odbc_api::environment().map_err(|e| format!("the ODBC driver manager could not start: {e}"))
    }

    fn connect_new(params: &[(String, String)]) -> Result<Odbc, String> {
        let cs = param(params, "connstr");
        if cs.trim().is_empty() {
            return Err("ConnectionString and DataSourceName are empty".into());
        }
        let conn = env()?
            .connect_with_connection_string(
                cs,
                ConnectionOptions {
                    // DB-12: a dead server answers within the connect timeout.
                    login_timeout_sec: param(params, "timeout")
                        .parse::<u32>()
                        .ok()
                        .filter(|t| *t > 0),
                    ..Default::default()
                },
            )
            .map_err(error)?;
        let quote = conn
            .identifier_quote_char()
            .ok()
            .flatten()
            .filter(|c| !c.is_whitespace())
            .unwrap_or('\0');
        let dbms = conn.database_management_system_name().unwrap_or_default();
        let timeout = param(params, "cmd_timeout")
            .parse::<usize>()
            .ok()
            .filter(|ms| *ms > 0)
            .map(|ms| ms.div_ceil(1000));
        Ok(Odbc {
            conn,
            quote,
            dbms,
            timeout,
        })
    }

    fn connect(params: &[(String, String)]) -> Result<Shared, String> {
        let key = param(params, "connection");
        if key.is_empty() {
            return connect_new(params).map(Rc::new);
        }
        if let Some(c) = OPEN.with(|o| o.borrow().get(key).cloned()) {
            // `AutoReconnect`: a dead connection is opened again.
            if param(params, "reconnect") != "1" || !c.conn.is_dead().unwrap_or(false) {
                return Ok(c);
            }
            let c = Rc::new(open_keyed(params)?);
            OPEN.with(|o| o.borrow_mut().insert(key.to_string(), c.clone()));
            crate::db::engine::note_reconnected(key);
            return Ok(c);
        }
        let c = Rc::new(open_keyed(params)?);
        OPEN.with(|o| o.borrow_mut().insert(key.to_string(), c.clone()));
        Ok(c)
    }

    /// A new connection for a keyed connection component: the pool's when
    /// it is pooled (`db-pool`; an idle one must not be dead), else a new
    /// one.
    fn open_keyed(params: &[(String, String)]) -> Result<Odbc, String> {
        #[cfg(feature = "db-pool")]
        return crate::db::pool::acquire(
            "odbc",
            params,
            |c: &mut Odbc| !c.conn.is_dead().unwrap_or(true),
            || connect_new(params),
        );
        #[cfg(not(feature = "db-pool"))]
        connect_new(params)
    }

    /// Closes the connection `key` (datasets still open keep it until they
    /// close).  A pooled connection goes back to its pool, its transaction
    /// rolled back.
    pub fn release(key: &str) {
        let gone = OPEN.with(|o| o.borrow_mut().remove(key));
        #[cfg(feature = "db-pool")]
        if let Some(c) = gone {
            crate::db::pool::give_back(key, c, Rc::try_unwrap, |c: &mut Odbc| {
                c.conn.rollback().is_ok() && !c.conn.is_dead().unwrap_or(true)
            });
        }
        #[cfg(not(feature = "db-pool"))]
        drop(gone);
    }

    /// On the worker thread: its connection to the data source.  ODBC
    /// cannot cancel what it runs (the driver manager's `SQLCancel` is not
    /// in the safe API): a job aborted meanwhile is given up, its result
    /// dropped when it comes.
    #[cfg(feature = "db-async")]
    pub fn async_accept(
        params: &[(String, String)],
    ) -> Result<Option<crate::db::engine::CancelFn>, String> {
        connect(params)?;
        Ok(None)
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
            .downcast::<Odbc>()
            .map_err(|_| "not an ODBC connection".to_string())?;
        OPEN.with(|o| o.borrow_mut().insert(key.to_string(), Rc::new(*conn)));
        Ok(())
    }

    impl Odbc {
        fn quote(&self, name: &str) -> String {
            match self.quote {
                '\0' => name.to_string(),
                '[' => format!("[{}]", name.replace(']', "]]")),
                q => format!("{q}{}{q}", name.replace(q, &format!("{q}{q}"))),
            }
        }
        fn quoted_table(&self, schema: &str, table: &str) -> String {
            if schema.is_empty() {
                self.quote(table)
            } else {
                format!("{}.{}", self.quote(schema), self.quote(table))
            }
        }
        fn is(&self, dbms: &str) -> bool {
            self.dbms.to_ascii_lowercase().contains(dbms)
        }
    }

    // ---- values ---------------------------------------------------------------

    /// The field type of a column of SQL type `t`.
    pub fn kind_of(t: DataType) -> FieldKind {
        match t {
            DataType::Integer | DataType::SmallInt | DataType::BigInt | DataType::TinyInt => {
                FieldKind::Integer
            }
            DataType::Bit => FieldKind::Boolean,
            #[cfg(feature = "db-decimal")]
            DataType::Numeric { .. } | DataType::Decimal { .. } => FieldKind::Decimal,
            #[cfg(feature = "db-datetime")]
            DataType::Date => FieldKind::Date,
            #[cfg(feature = "db-datetime")]
            DataType::Time { .. } => FieldKind::Time,
            #[cfg(feature = "db-datetime")]
            DataType::Timestamp { .. } => FieldKind::DateTime,
            // SQL_GUID.
            #[cfg(feature = "db-datetime")]
            DataType::Other { data_type, .. } if data_type.0 == -11 => FieldKind::Guid,
            #[cfg(feature = "db-decimal")]
            DataType::Real | DataType::Float { .. } | DataType::Double => FieldKind::Float,
            #[cfg(not(feature = "db-decimal"))]
            DataType::Real
            | DataType::Float { .. }
            | DataType::Double
            | DataType::Numeric { .. }
            | DataType::Decimal { .. } => FieldKind::Float,
            DataType::Binary { .. }
            | DataType::Varbinary { .. }
            | DataType::LongVarbinary { .. } => FieldKind::Blob,
            _ => FieldKind::Text,
        }
    }

    /// The field type of a column of SQL type code `code` (`SQLColumns`'
    /// `DATA_TYPE`).
    pub fn kind_of_code(code: i16) -> FieldKind {
        match code {
            4 | 5 | -5 | -6 => FieldKind::Integer,
            -7 => FieldKind::Boolean,
            #[cfg(feature = "db-decimal")]
            2 | 3 => FieldKind::Decimal,
            #[cfg(feature = "db-decimal")]
            6..=8 => FieldKind::Float,
            #[cfg(not(feature = "db-decimal"))]
            2 | 3 | 6 | 7 | 8 => FieldKind::Float,
            // SQL_TYPE_DATE / SQL_DATE, TIME, TIMESTAMP (and their `9`, `10`, `11`), GUID.
            #[cfg(feature = "db-datetime")]
            9 | 91 => FieldKind::Date,
            #[cfg(feature = "db-datetime")]
            10 | 92 => FieldKind::Time,
            #[cfg(feature = "db-datetime")]
            11 | 93 => FieldKind::DateTime,
            #[cfg(feature = "db-datetime")]
            -11 => FieldKind::Guid,
            // BINARY, VARBINARY, LONGVARBINARY.
            -4..=-2 => FieldKind::Blob,
            _ => FieldKind::Text,
        }
    }

    /// The letter [`FieldValue::typed_code`] gives the values of `kind`.
    #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
    fn typed_code_of(kind: FieldKind) -> Option<char> {
        match kind {
            #[cfg(feature = "db-decimal")]
            FieldKind::Decimal | FieldKind::Currency => Some('d'),
            #[cfg(feature = "db-datetime")]
            FieldKind::Date => Some('D'),
            #[cfg(feature = "db-datetime")]
            FieldKind::Time => Some('t'),
            #[cfg(feature = "db-datetime")]
            FieldKind::DateTime => Some('T'),
            #[cfg(feature = "db-datetime")]
            FieldKind::Timestamp => Some('z'),
            #[cfg(feature = "db-datetime")]
            FieldKind::Guid => Some('g'),
            _ => None,
        }
    }

    /// Text a driver gave for a field of type `kind`.
    pub fn from_text(text: String, kind: FieldKind) -> FieldValue {
        let t = text.trim();
        match kind {
            FieldKind::Integer => t.parse().map_or_else(
                |_| {
                    if t.parse::<i128>().is_ok() {
                        return exact_wide(t.to_string());
                    }
                    t.parse::<f64>()
                        .map_or(FieldValue::Text(text.clone()), |f| {
                            FieldValue::Integer(f as i64)
                        })
                },
                FieldValue::Integer,
            ),
            FieldKind::Float => t
                .parse()
                .map_or_else(|_| FieldValue::Text(text.clone()), FieldValue::Float),
            FieldKind::Boolean => FieldValue::Boolean(matches!(
                t.to_ascii_lowercase().as_str(),
                "1" | "t" | "true" | "y" | "yes" | "-1"
            )),
            // The digits the driver sent, as they are; a text that does not
            // read as the type stays text.
            #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
            FieldKind::Text | FieldKind::Blob => FieldValue::Text(text),
            #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
            other => match typed_code_of(other).map(|c| FieldValue::from_typed(c, t)) {
                Some(v) => v,
                None => FieldValue::Text(text),
            },
            #[cfg(not(any(feature = "db-decimal", feature = "db-datetime")))]
            _ => FieldValue::Text(text),
        }
    }

    /// `v` as a parameter.
    pub fn to_param(v: &FieldValue) -> Box<dyn InputParameter> {
        match v {
            FieldValue::Null => Box::new(VarWCharBox::null()),
            // INTEGER where it fits: some drivers (Access, Jet) take no BIGINT.
            FieldValue::Integer(i) => match i32::try_from(*i) {
                Ok(i) => Box::new(i),
                Err(_) => Box::new(*i),
            },
            FieldValue::Float(f) => Box::new(*f),
            FieldValue::Boolean(b) => Box::new(Bit::from_bool(*b)),
            FieldValue::Text(s) => Box::new(VarWCharBox::from_str_slice(s)),
            FieldValue::Blob(b) => Box::new(VarBinaryBox::from_vec(b.clone())),
            // Exact text; the driver converts it to the column's type.
            #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
            other => Box::new(VarWCharBox::from_str_slice(&other.display())),
        }
    }

    /// The fields and rows of a result set.
    fn read(cursor: &mut impl Cursor) -> Result<(Vec<Field>, Vec<Row>), String> {
        let n = cursor.num_result_cols().map_err(error)?.max(0) as u16;
        let mut fields = Vec::new();
        for i in 1..=n {
            let name = cursor.col_name(i).map_err(error)?;
            let kind = cursor
                .col_data_type(i)
                .map(kind_of)
                .unwrap_or(FieldKind::Text);
            fields.push(Field::new(name, kind));
        }
        let (mut wide, mut bin) = (Vec::new(), Vec::new());
        let mut rows = Vec::new();
        while let Some(mut row) = cursor.next_row().map_err(error)? {
            let mut values = Vec::with_capacity(fields.len());
            for (i, f) in fields.iter().enumerate() {
                let col = i as u16 + 1;
                values.push(if f.kind == FieldKind::Blob {
                    if row.get_binary(col, &mut bin).map_err(error)? {
                        FieldValue::Blob(bin.clone())
                    } else {
                        FieldValue::Null
                    }
                } else if row.get_wide_text(col, &mut wide).map_err(error)? {
                    from_text(String::from_utf16_lossy(&wide), f.kind)
                } else {
                    FieldValue::Null
                });
            }
            rows.push(Row { key: None, values });
        }
        Ok((fields, rows))
    }

    fn select(c: &Odbc, sql: &str, args: &[FieldValue]) -> Result<(Vec<Field>, Vec<Row>), String> {
        let p: Vec<Box<dyn InputParameter>> = args.iter().map(to_param).collect();
        match c.conn.execute(sql, &p[..], c.timeout).map_err(error)? {
            Some(mut cursor) => read(&mut cursor),
            None => Ok((Vec::new(), Vec::new())),
        }
    }

    /// Runs one statement: the rows it changed.
    fn run(c: &Odbc, sql: &str, args: &[FieldValue]) -> Result<u64, String> {
        let p: Vec<Box<dyn InputParameter>> = args.iter().map(to_param).collect();
        let mut stmt = c.conn.preallocate().map_err(error)?;
        if let Some(t) = c.timeout {
            stmt.set_query_timeout_sec(t).map_err(error)?;
        }
        drop(stmt.execute(sql, &p[..]).map_err(error)?);
        Ok(stmt.row_count().map_err(error)?.unwrap_or(0) as u64)
    }

    /// A table (`kind` `table`, `table`) or a query (`sql`, `param:NAME`).
    pub fn open(params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
        let c = connect(params)?;
        Ok(match param(params, "kind") {
            "table" => {
                let (schema, table) = schema::split_table_name(param(params, "table"));
                let quoted = c.quoted_table(&schema, &table);
                Box::new(OdbcTable {
                    c,
                    schema,
                    table,
                    quoted,
                    key: Vec::new(),
                    names: Vec::new(),
                })
            }
            _ => {
                let (sql, args) = params::bind(param(params, "sql"), params);
                Box::new(OdbcQuery { c, sql, args })
            }
        })
    }

    /// Statements (separated by `;`, run one by one: the rows they
    /// changed; with `single` there is one); one statement with `param:NAME` values.  `BEGIN
    /// TRANSACTION`, `COMMIT` and `ROLLBACK` switch the connection's
    /// auto-commit.
    pub fn execute(params: &[(String, String)], sql: &str) -> Result<usize, String> {
        let c = connect(params)?;
        let s = sql.trim().trim_end_matches(';').trim();
        match s.to_ascii_uppercase().as_str() {
            "" => return Ok(0),
            "BEGIN TRANSACTION" | "BEGIN" | "START TRANSACTION" => {
                return c.conn.set_autocommit(false).map(|_| 0).map_err(error);
            }
            "COMMIT" => {
                return c
                    .conn
                    .commit()
                    .and_then(|_| c.conn.set_autocommit(true))
                    .map(|_| 0)
                    .map_err(error);
            }
            "ROLLBACK" => {
                return c
                    .conn
                    .rollback()
                    .and_then(|_| c.conn.set_autocommit(true))
                    .map(|_| 0)
                    .map_err(error);
            }
            _ => {}
        }
        if params::has_params(params) {
            let (sql, args) = params::bind(s, params);
            return run(&c, &sql, &args).map(|n| n as usize);
        }
        if param(params, "single") == "1" {
            return run(&c, s, &[]).map(|n| n as usize);
        }
        let mut n = 0;
        for stmt in split_statements(s, ";") {
            n += run(&c, &stmt, &[])? as usize;
        }
        Ok(n)
    }

    /// The primary key's columns of `schema.table`, in key order (none
    /// when the driver cannot tell).
    fn primary_key(c: &Odbc, catalog: Option<&str>, schema: &str, table: &str) -> Vec<String> {
        let schema = Some(schema).filter(|s| !s.is_empty());
        let Ok(rows) = c.conn.primary_keys(catalog, schema, table) else {
            return Vec::new();
        };
        let mut cols: Vec<(i16, String)> = rows
            .filter_map(|r| r.ok())
            .filter_map(|r| Some((r.key_seq, r.column.as_str().ok()??.to_string())))
            .collect();
        cols.sort();
        cols.into_iter().map(|(_, n)| n).collect()
    }

    /// `insert` and the key it counted up, for SQL Server, as one batch: `SCOPE_IDENTITY()` knows
    /// only its own (`@@IDENTITY` would also be a trigger's).  `NOCOUNT`: the key is the first
    /// result.
    fn insert_with_identity(insert: &str) -> String {
        format!(
            "SET NOCOUNT ON; {insert}; SELECT CAST(SCOPE_IDENTITY() AS bigint); SET NOCOUNT OFF"
        )
    }

    /// A table through ODBC.
    pub struct OdbcTable {
        c: Shared,
        schema: String,
        table: String,
        quoted: String,
        key: Vec<usize>,
        names: Vec<String>,
    }

    impl OdbcTable {
        fn sql(&self) -> KeyedSql<'_> {
            let quote = match self.c.quote {
                '`' => crate::db::server::backtick as fn(&str) -> String,
                '"' => crate::db::ident,
                '[' => |n: &str| format!("[{}]", n.replace(']', "]]")),
                _ => |n: &str| n.to_string(),
            };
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

    impl Backend for OdbcTable {
        fn key_fields(&self) -> Vec<String> {
            self.key
                .iter()
                .filter_map(|&k| self.names.get(k).cloned())
                .collect()
        }
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            let (fields, rows) = select(&self.c, &format!("SELECT * FROM {}", self.quoted), &[])?;
            self.names = fields.iter().map(|f| f.name.clone()).collect();
            let key_names = primary_key(&self.c, None, &self.schema, &self.table);
            self.key = key_names
                .iter()
                .filter_map(|k| self.names.iter().position(|n| n.eq_ignore_ascii_case(k)))
                .collect();
            if self.key.len() != key_names.len() {
                self.key.clear();
            }
            Ok((fields, rows))
        }
        fn writable(&self) -> bool {
            !self.key.is_empty()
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
            one_row(run(&self.c, &sql, &args)?, "update")
        }
        fn insert(&mut self, fields: &[Field], new: &[FieldValue]) -> Result<Option<i64>, String> {
            self.insert_returning(fields, new).map(|(k, _)| k)
        }
        fn insert_returning(
            &mut self,
            _fields: &[Field],
            new: &[FieldValue],
        ) -> Result<(Option<i64>, Option<Vec<FieldValue>>), String> {
            let (sql, args) = self.sql().insert(&self.names(), new);
            let missing: Vec<usize> = self
                .key
                .iter()
                .copied()
                .filter(|&k| new[k].is_null())
                .collect();
            // PostgreSQL hands the record back; the others say the key
            // they counted up.
            if self.c.is("postgres") {
                let (_, rows) = select(&self.c, &format!("{sql} RETURNING *"), &args)?;
                return Ok((None, rows.into_iter().next().map(|r| r.values)));
            }
            let mut values = new.to_vec();
            let counted = |rows: Vec<Row>| {
                let key = rows.into_iter().next()?.values.into_iter().next()?;
                Some(key)
                    .filter(|v| !v.is_null())
                    .map(|v| from_text(v.display(), FieldKind::Integer))
            };
            if let [k] = missing[..]
                && self.c.is("sql server")
            {
                let (_, rows) = select(&self.c, &insert_with_identity(&sql), &args)?;
                values[k] = counted(rows).unwrap_or_default();
            } else {
                run(&self.c, &sql, &args)?;
            }
            if let [k] = missing[..]
                && values[k].is_null()
            {
                let ask = if self.c.is("mysql") || self.c.is("mariadb") {
                    Some("SELECT LAST_INSERT_ID()")
                } else if self.c.is("sqlite") {
                    Some("SELECT last_insert_rowid()")
                } else {
                    None
                };
                if let Some(ask) = ask
                    && let Ok((_, rows)) = select(&self.c, ask, &[])
                {
                    values[k] = counted(rows).unwrap_or_default();
                }
            }
            if self.key.is_empty() || self.key.iter().any(|&k| values[k].is_null()) {
                return Ok((None, Some(values)));
            }
            let (sql, args) = self.sql().select_by_key(&self.names(), &self.key, &values);
            let (_, rows) = select(&self.c, &sql, &args)?;
            Ok((
                None,
                Some(rows.into_iter().next().map_or(values, |r| r.values)),
            ))
        }
        fn delete(&mut self, _fields: &[Field], row: &Row) -> Result<(), String> {
            let (sql, args) = self.sql().delete(&self.names(), &self.key, &row.values);
            one_row(run(&self.c, &sql, &args)?, "delete")
        }
    }

    /// The rows of a query (read-only).
    pub struct OdbcQuery {
        c: Shared,
        sql: String,
        args: Vec<FieldValue>,
    }

    impl Backend for OdbcQuery {
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            select(&self.c, &self.sql, &self.args)
        }
        fn writable(&self) -> bool {
            false
        }
    }

    // ---- the catalog ----------------------------------------------------------

    const SYSTEM_SCHEMAS: [&str; 6] = [
        "pg_catalog",
        "information_schema",
        "sys",
        "mysql",
        "performance_schema",
        "INFORMATION_SCHEMA",
    ];

    fn rule(r: Option<i16>) -> String {
        match r {
            Some(0) => "CASCADE",
            Some(1) => "RESTRICT",
            Some(2) => "SET NULL",
            Some(4) => "SET DEFAULT",
            _ => "NO ACTION",
        }
        .into()
    }

    #[cfg_attr(windows, link(name = "odbc32"))]
    #[cfg_attr(not(windows), link(name = "odbc"))]
    unsafe extern "system" {
        fn SQLStatistics(
            stmt: odbc_api::sys::HStmt,
            catalog: *const u8,
            catalog_len: i16,
            schema: *const u8,
            schema_len: i16,
            table: *const u8,
            table_len: i16,
            unique: u16,
            reserved: u16,
        ) -> odbc_api::sys::SqlReturn;
    }

    /// The indexes of `schema.table` (`SQLStatistics`; none when the
    /// driver cannot tell).
    fn indexes(c: &Odbc, catalog: &str, schema: &str, table: &str) -> Vec<IndexInfo> {
        use odbc_api::handles::Statement;
        let Ok(stmt) = c.conn.preallocate() else {
            return Vec::new();
        };
        let stmt: StatementImpl<'_> = stmt.into_handle();
        let arg = |s: &str| {
            if s.is_empty() {
                (std::ptr::null(), 0i16)
            } else {
                (s.as_ptr(), s.len() as i16)
            }
        };
        let ((cp, cl), (sp, sl), (tp, tl)) = (arg(catalog), arg(schema), arg(table));
        // SAFETY: a live statement handle; the names outlive the call; SQL_INDEX_ALL, SQL_QUICK.
        let r = unsafe { SQLStatistics(stmt.as_sys(), cp, cl, sp, sl, tp, tl, 1, 0) };
        if r != odbc_api::sys::SqlReturn::SUCCESS
            && r != odbc_api::sys::SqlReturn::SUCCESS_WITH_INFO
        {
            return Vec::new();
        }
        // SAFETY: the statement has just produced a result set.
        let mut cursor = unsafe { CursorImpl::new(stmt) };
        let mut out: Vec<IndexInfo> = Vec::new();
        let mut buf = Vec::new();
        let mut text = |row: &mut odbc_api::CursorRow<'_>, col: u16| -> Option<String> {
            row.get_text(col, &mut buf)
                .ok()
                .filter(|v| *v)
                .map(|_| String::from_utf8_lossy(&buf).into_owned())
        };
        while let Ok(Some(mut row)) = cursor.next_row() {
            // TYPE 0 is the table's statistics row, not an index; some
            // drivers (MariaDB's) answer for every table.
            if text(&mut row, 7).as_deref() == Some("0")
                || text(&mut row, 3).is_some_and(|t| t != table)
            {
                continue;
            }
            let Some(name) = text(&mut row, 6) else {
                continue;
            };
            let unique = text(&mut row, 4).as_deref() == Some("0");
            let i = match out.iter().position(|x| x.name == name) {
                Some(i) => i,
                None => {
                    out.push(IndexInfo {
                        name,
                        unique,
                        ..Default::default()
                    });
                    out.len() - 1
                }
            };
            if let Some(col) = text(&mut row, 9) {
                out[i].columns.push(col);
            }
        }
        out
    }

    /// The tables and views the driver lists (the user's: system schemas
    /// left out), their columns, keys and indexes.
    pub fn schema(params: &[(String, String)]) -> Result<Schema, String> {
        let c = connect(params)?;
        let only = param(params, "opt:schema");
        let mut out = Schema::default();
        let mut catalogs = Vec::new();
        for r in c.conn.tables("", only, "", "TABLE,VIEW").map_err(error)? {
            let r = r.map_err(error)?;
            let s = |v: &odbc_api::parameter::VarCharArray<128>| {
                v.as_str().ok().flatten().unwrap_or("").to_string()
            };
            let schema = s(&r.schema);
            if SYSTEM_SCHEMAS.contains(&schema.as_str()) {
                continue;
            }
            let name = r.table.as_str().ok().flatten().unwrap_or("").to_string();
            let kind = if r
                .table_type
                .as_str()
                .ok()
                .flatten()
                .is_some_and(|t| t.eq_ignore_ascii_case("VIEW"))
            {
                TableKind::View
            } else {
                TableKind::Table
            };
            catalogs.push(s(&r.catalog));
            out.tables.push(TableInfo {
                schema,
                name,
                kind,
                ..Default::default()
            });
        }
        for (t, catalog) in out.tables.iter_mut().zip(&catalogs) {
            let escaped = |s: &str| {
                s.replace('\\', "\\\\")
                    .replace('_', "\\_")
                    .replace('%', "\\%")
            };
            let mut cols: Vec<(i32, ColumnInfo)> = Vec::new();
            for r in c
                .conn
                .columns(catalog, &escaped(&t.schema), &escaped(&t.name), "%")
                .map_err(error)?
            {
                let r = r.map_err(error)?;
                if r.table.as_str().ok().flatten() != Some(t.name.as_str()) {
                    continue;
                }
                let type_name = r
                    .type_name
                    .as_str()
                    .ok()
                    .flatten()
                    .unwrap_or("")
                    .to_string();
                let lower = type_name.to_ascii_lowercase();
                let data_type = match (r.column_size.into_opt(), r.decimal_digits.into_opt()) {
                    (Some(n), _) if lower.contains("char") => format!("{type_name}({n})"),
                    (Some(n), Some(d))
                        if lower.contains("numeric") || lower.contains("decimal") =>
                    {
                        format!("{type_name}({n},{d})")
                    }
                    _ => type_name.clone(),
                };
                let default = r
                    .column_default
                    .as_str()
                    .ok()
                    .flatten()
                    .map(str::to_string)
                    .filter(|d| !d.is_empty() && d != "NULL");
                let auto_increment = ["serial", "identity", "auto_increment", "counter"]
                    .iter()
                    .any(|a| lower.contains(a))
                    || default
                        .as_deref()
                        .is_some_and(|d| d.starts_with("nextval("));
                let name = r
                    .column_name
                    .as_str()
                    .ok()
                    .flatten()
                    .unwrap_or("")
                    .to_string();
                cols.push((
                    r.ordinal_position,
                    ColumnInfo {
                        name,
                        data_type,
                        kind: kind_of_code(r.data_type),
                        nullable: r.nullable != 0,
                        default,
                        auto_increment,
                    },
                ));
            }
            cols.sort_by_key(|(p, _)| *p);
            t.columns = cols.into_iter().map(|(_, c)| c).collect();
            let cat = Some(catalog.as_str()).filter(|c| !c.is_empty());
            t.primary_key = primary_key(&c, cat, &t.schema, &t.name);
            if let Ok(rows) = c.conn.foreign_keys("", "", "", catalog, &t.schema, &t.name) {
                let mut fks: Vec<(String, i16, ForeignKey, String, String)> = Vec::new();
                for r in rows.filter_map(|r| r.ok()) {
                    let s = |v: Option<&str>| v.unwrap_or("").to_string();
                    fks.push((
                        s(r.fk_name.as_str().ok().flatten()),
                        r.key_seq,
                        ForeignKey {
                            name: s(r.fk_name.as_str().ok().flatten()),
                            ref_schema: s(r.pk_schema.as_str().ok().flatten()),
                            ref_table: s(r.pk_table.as_str().ok().flatten()),
                            on_update: rule(r.update_rule.into_opt()),
                            on_delete: rule(r.delete_rule.into_opt()),
                            ..Default::default()
                        },
                        s(r.fk_column.as_str().ok().flatten()),
                        s(r.pk_column.as_str().ok().flatten()),
                    ));
                }
                for (name, seq, fk, col, ref_col) in fks {
                    // Unnamed keys: a new one starts at key position 1.
                    let i = match t.foreign_keys.iter().rposition(|f| {
                        f.ref_table == fk.ref_table
                            && (if name.is_empty() {
                                seq != 1
                            } else {
                                f.name == name
                            })
                    }) {
                        Some(i) => i,
                        None => {
                            t.foreign_keys.push(fk);
                            t.foreign_keys.len() - 1
                        }
                    };
                    t.foreign_keys[i].columns.push(col);
                    t.foreign_keys[i].ref_columns.push(ref_col);
                }
            }
            t.indexes = indexes(&c, catalog, &t.schema, &t.name);
            for ix in &mut t.indexes {
                ix.primary = !t.primary_key.is_empty() && ix.columns == t.primary_key && ix.unique;
            }
        }
        Ok(out)
    }

    /// `dsns` (the data sources set up), `drivers` (the drivers
    /// installed), or `databases` / `schemas` of the connection.
    pub fn list(params: &[(String, String)], what: &str) -> Result<Vec<String>, String> {
        match what {
            "dsns" => Ok(env()?
                .data_sources()
                .map_err(error)?
                .into_iter()
                .map(|d| d.server_name)
                .collect()),
            "drivers" => Ok(env()?
                .drivers()
                .map_err(error)?
                .into_iter()
                .map(|d| d.description)
                .collect()),
            "databases" | "schemas" => {
                let c = connect(params)?;
                let mut names: Vec<String> = Vec::new();
                let (cat, sch) = if what == "databases" {
                    ("%", "")
                } else {
                    ("", "%")
                };
                for r in c.conn.tables(cat, sch, "", "").map_err(error)? {
                    let r = r.map_err(error)?;
                    let v = if what == "databases" {
                        r.catalog.as_str()
                    } else {
                        r.schema.as_str()
                    };
                    if let Some(n) = v.ok().flatten().filter(|n| !n.is_empty())
                        && !names.iter().any(|x| x == n)
                    {
                        names.push(n.to_string());
                    }
                }
                Ok(names)
            }
            _ => Err(format!("ODBC lists no {what}")),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn wide_integers_keep_every_digit() {
            for wide in ["18446744073709551615", "9223372036854775808"] {
                let v = from_text(wide.into(), FieldKind::Integer);
                assert_eq!(v.display(), wide);
            }
            let int = |t: &str| from_text(t.into(), FieldKind::Integer);
            assert_eq!(int("-9223372036854775808"), FieldValue::Integer(i64::MIN));
            assert_eq!(int("42.0"), FieldValue::Integer(42));
        }

        #[test]
        fn sql_server_is_asked_for_the_identity_of_the_insert_itself() {
            let sql = insert_with_identity("INSERT INTO [t] ([a]) VALUES (?)");
            assert_eq!(
                sql,
                "SET NOCOUNT ON; INSERT INTO [t] ([a]) VALUES (?); \
                 SELECT CAST(SCOPE_IDENTITY() AS bigint); SET NOCOUNT OFF"
            );
        }

        #[test]
        fn driver_text_converts() {
            assert_eq!(
                from_text("42".into(), FieldKind::Integer),
                FieldValue::Integer(42)
            );
            assert_eq!(
                from_text("12.50".into(), FieldKind::Float),
                FieldValue::Float(12.5)
            );
            assert_eq!(
                from_text("1".into(), FieldKind::Boolean),
                FieldValue::Boolean(true)
            );
            assert_eq!(
                from_text("0".into(), FieldKind::Boolean),
                FieldValue::Boolean(false)
            );
            // NUMERIC is exact with `db-decimal`, a timestamp typed with `db-datetime`.
            #[cfg(feature = "db-decimal")]
            let decimal = FieldKind::Decimal;
            #[cfg(not(feature = "db-decimal"))]
            let decimal = FieldKind::Float;
            #[cfg(feature = "db-datetime")]
            let stamp = FieldKind::DateTime;
            #[cfg(not(feature = "db-datetime"))]
            let stamp = FieldKind::Text;
            assert_eq!(
                kind_of(DataType::Decimal {
                    precision: 10,
                    scale: 2
                }),
                decimal
            );
            assert_eq!(kind_of_code(-5), FieldKind::Integer);
            assert_eq!(kind_of_code(93), stamp);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_strings_are_assembled() {
        let mut c = ODBCConnection::default();
        c.set_data_source_name("ccl_pg");
        c.set_user_name("ccl");
        c.set_password("p;w}");
        assert_eq!(
            c.full_connection_string().unwrap(),
            "DSN=ccl_pg;UID=ccl;PWD={p;w}}}"
        );
        assert!(
            !format!("{c:?}").contains("p;w"),
            "Debug hides the password"
        );
        let mut c = ODBCConnection::default();
        c.set_connection_string("Driver={PostgreSQL Unicode};Server=h;Uid=me;");
        c.set_user_name("ignored");
        assert_eq!(
            c.full_connection_string().unwrap(),
            "Driver={PostgreSQL Unicode};Server=h;Uid=me"
        );
    }
}
