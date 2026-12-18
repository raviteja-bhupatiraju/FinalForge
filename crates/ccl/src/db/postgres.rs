//! PostgreSQL: `PostgreSQLConnection` reaches a server (`HostName`,
//! `Port`, `DatabaseName`, `UserName`, `Password` / `PasswordEnv`,
//! `SslMode`); `PostgreSQLTable` is a table's rows (written back by
//! primary key), `PostgreSQLQuery` a `SELECT`'s (`:name` parameters,
//! `ExecSQL`).  The engine (rust-postgres' blocking client) is the
//! `db-postgres` feature's; TLS is `db-postgres-tls`'s.
//!
//! Types: `boolean` is Boolean; `smallint`, `integer`, `bigint`, `oid`
//! are Integer; `real`, `double precision`, `numeric`, `money` are Float;
//! `bytea` is Blob; the rest is text: dates (`2024-02-29`), times,
//! timestamps (`2024-02-29 13:45:30.5`; `timestamptz` in UTC with
//! `+00`), intervals, `uuid`, `json`/`jsonb`, enums, arrays (`{1,2,3}`),
//! `inet`, `macaddr`, ranges (`[1,10)`), composites (`(1,a)`), `tsvector`
//! and geometric values (`(1,2)`).  Values are sent as text and converted by the server, so any
//! column type takes them.

use super::Backend;
use super::engine;
use crate::app::App;
use crate::component::ComponentId;

super::server::server_connection! {
    /// `PostgreSQLConnection`: a PostgreSQL server's database, shared by
    /// its datasets, statements and transactions.
    PostgreSQLConnection, "PostgreSQLConnection", "postgres", 5432
}

fn connection_params(
    app: &App,
    connection: Option<ComponentId>,
    extra: Vec<(String, String)>,
) -> Result<engine::Params, String> {
    super::server::connection_params::<PostgreSQLConnection>(app, connection, extra)
}

super::data_set_component! {
    /// `PostgreSQLTable`: a table's rows (`schema.table` or `table`);
    /// changes are written back by primary key (a table without one is
    /// read-only).
    PostgreSQLTable, "PostgreSQLTable" {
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

impl super::DataSet for PostgreSQLTable {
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
        let inner = engine::open("postgres", &p)?;
        Ok(super::writer::wrap(app, self, "postgres", &p, inner))
    }
}

super::querycomp::query_component! {
    /// `PostgreSQLQuery`: the rows of `SQL` (read-only); `ExecSQL` runs it
    /// as a statement.
    PostgreSQLQuery, "PostgreSQLQuery", "postgres", connection_params
}

/// The rust-postgres engine.
#[cfg(feature = "db-postgres")]
pub(crate) mod native {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::time::Duration;

    use postgres::error::SqlState;
    use postgres::types::{FromSql, IsNull, Kind, ToSql, Type};
    use postgres::{Client, SimpleQueryMessage};

    use crate::db::engine::param;
    #[cfg(feature = "db-fetch")]
    use crate::db::fetch::{FetchSpec, OpenedCursor, Position, page_cursor};
    use crate::db::schema::{
        self, ColumnInfo, ForeignKey, IndexInfo, Schema, TableInfo, TableKind,
    };
    use crate::db::server::{KeyedSql, datetime, one_row};
    use crate::db::transaction::{LOST_TRANSACTION, ROLLED_BACK, split_statements};
    use crate::db::{Backend, Field, FieldKind, FieldValue, Row, ident, params};

    type Shared = Rc<RefCell<Client>>;

    /// A thread's open connections.  Those left when the thread ends are not dropped: a `Client`
    /// closes itself on tokio's thread-local context, which is destroyed by then, and a panic
    /// while a thread-local is dropped aborts the whole process.  A worker thread closes its
    /// connections itself first ([`close_thread_connections`]); what is left here is let go.
    #[derive(Default)]
    struct Open<T>(HashMap<String, T>);

    impl<T> std::ops::Deref for Open<T> {
        type Target = HashMap<String, T>;
        fn deref(&self) -> &HashMap<String, T> {
            &self.0
        }
    }

    impl<T> std::ops::DerefMut for Open<T> {
        fn deref_mut(&mut self) -> &mut HashMap<String, T> {
            &mut self.0
        }
    }

    impl<T> Drop for Open<T> {
        fn drop(&mut self) {
            for (_, c) in self.0.drain() {
                std::mem::forget(c);
            }
        }
    }

    thread_local! {
        /// The open connections, by connection key.
        static OPEN: RefCell<Open<Shared>> = RefCell::new(Open(HashMap::new()));
        /// What their sessions have that a new connection lacks.
        static SESSIONS: RefCell<HashMap<String, Session>> = RefCell::new(HashMap::new());
    }

    /// What a connection's statements did to its session: the server forgets it with the
    /// connection, so one opened in its place is given the settings again, and a transaction
    /// that was open is not taken up silently.
    #[derive(Default)]
    struct Session {
        in_transaction: bool,
        /// The connection was lost inside a transaction, which nobody has ended yet: as in a
        /// failed one, every statement is refused until then.
        lost: bool,
        settings: Vec<Setting>,
        /// The settings when the transaction began (a rollback undoes a `SET`).
        before: Vec<Setting>,
    }

    /// A `SET` of the session: what it sets, and the statement.
    #[derive(Clone)]
    struct Setting {
        name: String,
        statement: String,
    }

    /// What `SET` or `RESET` statement `sql` is about (`search_path`, `time`, `my.var`).
    fn setting_name(sql: &str) -> String {
        let lower = sql.to_lowercase();
        let mut words = lower
            .split(|c: char| c.is_whitespace() || c == '=')
            .filter(|w| !w.is_empty())
            .skip(1)
            .skip_while(|w| *w == "session");
        match words.next() {
            // Each names its own options: the statement stands for itself.
            Some("characteristics") | None => lower.clone(),
            Some(name) => name.to_string(),
        }
    }

    impl Session {
        /// The server ran `sql` (a batch).
        fn ran(&mut self, sql: &str) {
            if sql.trim_end().trim_end_matches(';').contains(';') {
                split_statements(sql, ";")
                    .iter()
                    .for_each(|s| self.ran_one(s));
            } else {
                self.ran_one(sql);
            }
        }

        fn ran_one(&mut self, sql: &str) {
            let words = head_words(sql);
            let has = |w: &str| words.iter().any(|x| x == w);
            let second = words.get(1).map_or("", String::as_str);
            match words.first().map_or("", String::as_str) {
                "begin" | "start" if !self.in_transaction => self.begun(),
                "rollback" | "abort" if !has("to") && second != "prepared" => {
                    self.ended(false, has("chain") && !has("no"));
                }
                _ if commits(&words) => self.ended(true, has("chain") && !has("no")),
                "set" if !matches!(second, "local" | "transaction" | "constraints") => {
                    let name = setting_name(sql);
                    self.settings.retain(|s| s.name != name);
                    self.settings.push(Setting {
                        name,
                        statement: sql.trim().trim_end_matches(';').to_string(),
                    });
                }
                "reset" | "discard" if second == "all" => self.settings.clear(),
                "reset" => {
                    let name = setting_name(sql);
                    self.settings.retain(|s| s.name != name);
                }
                _ => {}
            }
        }

        fn begun(&mut self) {
            self.in_transaction = true;
            self.before = self.settings.clone();
        }

        /// The transaction ended; `chain`: the next one began with it.
        fn ended(&mut self, committed: bool, chain: bool) {
            if self.in_transaction && !committed {
                self.settings = std::mem::take(&mut self.before);
            }
            self.in_transaction = false;
            if chain {
                self.begun();
            }
        }

        /// A batch failed somewhere: whether a transaction is open now.
        fn failed(&mut self, in_transaction: bool) {
            match (self.in_transaction, in_transaction) {
                (false, true) => self.begun(),
                (true, false) => self.ended(false, false),
                _ => {}
            }
        }

        /// The connection is gone, and its transaction with it.
        fn connection_lost(&mut self) {
            self.lost |= self.in_transaction;
            self.ended(false, false);
        }
    }

    /// Runs `f` on the session of the keyed connection of `params` (one without a key has none).
    fn with_session<R: Default>(
        params: &[(String, String)],
        f: impl FnOnce(&mut Session) -> R,
    ) -> R {
        match param(params, "connection") {
            "" => R::default(),
            key => SESSIONS.with(|s| f(s.borrow_mut().entry(key.to_string()).or_default())),
        }
    }

    /// An error when the transaction of `params`' connection was lost and nobody has ended it.
    fn check_lost(params: &[(String, String)]) -> Result<(), String> {
        if with_session(params, |s| s.lost) {
            return Err(LOST_TRANSACTION.into());
        }
        Ok(())
    }

    /// Closes every connection and listener this thread holds (a worker thread does it before it
    /// ends, while tokio's context still exists).
    pub fn close_thread_connections() {
        let open: Vec<Shared> = OPEN.with(|o| o.borrow_mut().drain().map(|(_, c)| c).collect());
        drop(open);
        SESSIONS.with(|s| s.borrow_mut().clear());
        #[cfg(feature = "db-events")]
        {
            let listeners: Vec<Client> =
                LISTENERS.with(|l| l.borrow_mut().drain().map(|(_, c)| c).collect());
            drop(listeners);
        }
    }

    /// A server error as a message: severity, text, detail, hint and the
    /// SQLSTATE.
    pub fn error(e: postgres::Error) -> String {
        match e.as_db_error() {
            Some(db) => {
                let mut m = format!("{}: {}", db.severity(), db.message());
                if let Some(d) = db.detail() {
                    m.push_str(&format!(" ({d})"));
                }
                if let Some(h) = db.hint() {
                    m.push_str(&format!(" Hint: {h}"));
                }
                m.push_str(&format!(" [SQLSTATE {}]", db.code().code()));
                m
            }
            None => e.to_string(),
        }
    }

    /// A new connection to the server of `params`.
    fn connect_new(params: &[(String, String)]) -> Result<Client, String> {
        // The connection's `Params` lines are libpq keywords
        // (`application_name`, `options`, `keepalives`, ...).
        let opts: Vec<String> = params
            .iter()
            .filter_map(|(k, v)| {
                k.strip_prefix("opt:")
                    .filter(|k| *k != "sslrootcert")
                    .map(|k| format!("{k}='{}'", v.replace('\\', "\\\\").replace('\'', "\\'")))
            })
            .collect();
        let mut c: postgres::Config = opts
            .join(" ")
            .parse()
            .map_err(|e: postgres::Error| format!("Params: {e}"))?;
        let host = param(params, "host");
        c.host(if host.is_empty() { "localhost" } else { host });
        c.port(param(params, "port").parse().unwrap_or(5432));
        if !param(params, "database").is_empty() {
            c.dbname(param(params, "database"));
        }
        let user = param(params, "user");
        if !user.is_empty() {
            c.user(user);
        } else if let Ok(u) = std::env::var("USER").or_else(|_| std::env::var("USERNAME")) {
            c.user(&u);
        }
        if !param(params, "password").is_empty() {
            c.password(param(params, "password"));
        }
        if c.get_application_name().is_none() {
            c.application_name("CCL");
        }
        if let Ok(t) = param(params, "timeout").parse::<u64>()
            && t > 0
        {
            c.connect_timeout(Duration::from_secs(t));
        }
        let place = format!(
            "{}:{}",
            if host.is_empty() { "localhost" } else { host },
            param(params, "port")
        );
        let mut client = tls_connect(
            &mut c,
            param(params, "sslmode"),
            param(params, "opt:sslrootcert"),
        )
        .map_err(|e| format!("{place}: {e}"))?;
        // `CmdExecTimeout`: the session's statement timeout.
        if let Ok(ms) = param(params, "cmd_timeout").parse::<u64>() {
            client
                .batch_execute(&format!("SET statement_timeout = {ms}"))
                .map_err(error)?;
        }
        Ok(client)
    }

    /// The TLS connector of `mode`: `require` and `prefer` encrypt without
    /// verifying (libpq's `require`), `verify-ca` checks the certificate
    /// chain, `verify-full` also the host name. `root` is an optional PEM
    /// file with the authority to trust.
    #[cfg(feature = "db-postgres-tls")]
    fn connector(mode: &str, root: &str) -> Result<native_tls::TlsConnector, String> {
        let mut b = native_tls::TlsConnector::builder();
        match mode {
            "verify-full" => {}
            "verify-ca" => {
                b.danger_accept_invalid_hostnames(true);
            }
            _ => {
                b.danger_accept_invalid_certs(true)
                    .danger_accept_invalid_hostnames(true);
            }
        }
        if !root.is_empty() && mode != "disable" {
            let pem = std::fs::read(root).map_err(|e| format!("sslrootcert {root}: {e}"))?;
            let cert = native_tls::Certificate::from_pem(&pem)
                .map_err(|e| format!("sslrootcert {root}: {e}"))?;
            b.add_root_certificate(cert);
        }
        b.build().map_err(|e| e.to_string())
    }

    #[cfg(feature = "db-postgres-tls")]
    fn tls_connect(c: &mut postgres::Config, mode: &str, root: &str) -> Result<Client, String> {
        use postgres::config::SslMode;
        if mode == "disable" {
            c.ssl_mode(SslMode::Disable);
            return c.connect(postgres::NoTls).map_err(error);
        }
        c.ssl_mode(if matches!(mode, "require" | "verify-ca" | "verify-full") {
            SslMode::Require
        } else {
            SslMode::Prefer
        });
        let tls = connector(mode, root)?;
        c.connect(postgres_native_tls::MakeTlsConnector::new(tls))
            .map_err(error)
    }

    #[cfg(not(feature = "db-postgres-tls"))]
    fn tls_connect(c: &mut postgres::Config, mode: &str, _root: &str) -> Result<Client, String> {
        if matches!(mode, "require" | "verify-ca" | "verify-full") {
            return Err(
                "SslMode = smRequire needs TLS, which this build of the database engine does not have (CCL features db-postgres-tls / db-mysql-tls)".into(),
            );
        }
        c.ssl_mode(postgres::config::SslMode::Disable);
        c.connect(postgres::NoTls).map_err(error)
    }

    /// The connection of `connection` (opened the first time, again when
    /// the server closed it, with the settings it had: see [`Session`]), or
    /// one of its own without a key.
    fn connect(params: &[(String, String)]) -> Result<Shared, String> {
        let key = param(params, "connection");
        if key.is_empty() {
            return connect_new(params).map(|c| Rc::new(RefCell::new(c)));
        }
        let known = OPEN.with(|o| o.borrow().get(key).cloned());
        if let Some(c) = &known {
            // `AutoReconnect`: the server is asked whether it is still there.
            let alive = !c.borrow().is_closed()
                && (param(params, "reconnect") != "1"
                    || c.borrow_mut().is_valid(Duration::from_secs(5)).is_ok());
            if alive {
                return Ok(c.clone());
            }
        }
        let mut c = open_keyed(params)?;
        let settings = with_session(params, |s| {
            s.connection_lost();
            s.settings.clone()
        });
        for s in settings {
            c.batch_execute(&s.statement).map_err(|e| {
                format!(
                    "the connection to the server was lost; on the new one its setting failed ({}): {}",
                    s.statement,
                    error(e)
                )
            })?;
        }
        let c = Rc::new(RefCell::new(c));
        OPEN.with(|o| o.borrow_mut().insert(key.to_string(), c.clone()));
        if known.is_some() {
            crate::db::engine::note_reconnected(key);
        }
        Ok(c)
    }

    /// A new connection for a keyed connection component: the pool's when
    /// it is pooled (`db-pool`; an idle one must still answer), else a new
    /// one.
    fn open_keyed(params: &[(String, String)]) -> Result<Client, String> {
        #[cfg(feature = "db-pool")]
        return crate::db::pool::acquire(
            "postgres",
            params,
            |c: &mut Client| !c.is_closed() && c.is_valid(Duration::from_secs(5)).is_ok(),
            || connect_new(params),
        );
        #[cfg(not(feature = "db-pool"))]
        connect_new(params)
    }

    /// Closes the connection `key` (datasets still open keep it until they
    /// close).  A pooled connection goes back to its pool: its transaction
    /// is rolled back and its session cleared (`DISCARD ALL`).
    pub fn release(key: &str) {
        let gone = OPEN.with(|o| o.borrow_mut().remove(key));
        SESSIONS.with(|s| s.borrow_mut().remove(key));
        #[cfg(feature = "db-pool")]
        if let Some(c) = gone {
            crate::db::pool::give_back(
                key,
                c,
                |s: Shared| Rc::try_unwrap(s).map(RefCell::into_inner),
                |c: &mut Client| {
                    !c.is_closed()
                        && c.batch_execute("ROLLBACK").is_ok()
                        && c.batch_execute("DISCARD ALL").is_ok()
                },
            );
        }
        #[cfg(not(feature = "db-pool"))]
        drop(gone);
    }

    /// On the worker thread: its connection to the server, and how to
    /// cancel what it runs (a cancel request on a connection of its own).
    #[cfg(feature = "db-async")]
    pub fn async_accept(
        params: &[(String, String)],
    ) -> Result<Option<crate::db::engine::CancelFn>, String> {
        let token = connect(params)?.borrow().cancel_token();
        let mode = param(params, "sslmode").to_string();
        let root = param(params, "opt:sslrootcert").to_string();
        Ok(Some(std::sync::Arc::new(move || {
            cancel(&token, &mode, &root)
        })))
    }

    #[cfg(all(feature = "db-async", feature = "db-postgres-tls"))]
    fn cancel(token: &postgres::CancelToken, mode: &str, root: &str) {
        if mode == "disable" {
            let _ = token.cancel_query(postgres::NoTls);
        } else if let Ok(tls) = connector(mode, root) {
            let _ = token.cancel_query(postgres_native_tls::MakeTlsConnector::new(tls));
        }
    }

    #[cfg(all(feature = "db-async", not(feature = "db-postgres-tls")))]
    fn cancel(token: &postgres::CancelToken, _mode: &str, _root: &str) {
        let _ = token.cancel_query(postgres::NoTls);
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
            .downcast::<Client>()
            .map_err(|_| "not a PostgreSQL connection".to_string())?;
        SESSIONS.with(|s| s.borrow_mut().remove(key));
        OPEN.with(|o| {
            o.borrow_mut()
                .insert(key.to_string(), Rc::new(RefCell::new(*conn)))
        });
        Ok(())
    }

    #[cfg(feature = "db-events")]
    thread_local! {
        /// The event listeners (`EventAlerter`s), each on a connection of
        /// its own, by listener key.
        static LISTENERS: RefCell<Open<Client>> = RefCell::new(Open(HashMap::new()));
    }

    /// `LISTEN` to `names` on a new connection kept as listener `key`
    /// (`db-events`).
    #[cfg(feature = "db-events")]
    pub fn listen(params: &[(String, String)], key: &str, names: &[String]) -> Result<(), String> {
        let mut c = connect_new(params)?;
        for n in names {
            c.batch_execute(&format!("LISTEN {}", ident(n)))
                .map_err(error)?;
        }
        LISTENERS.with(|l| l.borrow_mut().insert(key.to_string(), c));
        Ok(())
    }

    /// The notifications listener `key` received: `(channel, payload)`
    /// (does not wait).
    #[cfg(feature = "db-events")]
    pub fn poll_events(key: &str) -> Result<Vec<(String, String)>, String> {
        use postgres::fallible_iterator::FallibleIterator;
        LISTENERS.with(|l| {
            let mut l = l.borrow_mut();
            let c = l.get_mut(key).ok_or("the event alerter is not listening")?;
            let mut out = Vec::new();
            let mut n = c.notifications();
            let mut it = n.timeout_iter(Duration::ZERO);
            while let Some(e) = it.next().map_err(error)? {
                out.push((e.channel().to_string(), e.payload().to_string()));
            }
            Ok(out)
        })
    }

    /// Stops listener `key` (its connection closes).
    #[cfg(feature = "db-events")]
    pub fn unlisten(key: &str) {
        LISTENERS.with(|l| l.borrow_mut().remove(key));
    }

    // ---- values ---------------------------------------------------------------

    /// A value sent to the server as text (the server converts it to the
    /// parameter's type: numeric, date, uuid, enum, ...).
    #[derive(Debug)]
    pub struct PgText(String);

    impl ToSql for PgText {
        fn to_sql(
            &self,
            _ty: &Type,
            out: &mut postgres::types::private::BytesMut,
        ) -> Result<IsNull, Box<dyn std::error::Error + Sync + Send>> {
            out.extend_from_slice(self.0.as_bytes());
            Ok(IsNull::No)
        }
        fn accepts(_ty: &Type) -> bool {
            true
        }
        fn encode_format(&self, _ty: &Type) -> postgres::types::Format {
            postgres::types::Format::Text
        }
        postgres::types::to_sql_checked!();
    }

    /// `v` as a parameter (`NULL`: `None`).
    pub fn to_param(v: &FieldValue) -> Option<PgText> {
        Some(PgText(match v {
            FieldValue::Null => return None,
            FieldValue::Integer(i) => i.to_string(),
            FieldValue::Float(f) if f.is_nan() => "NaN".into(),
            FieldValue::Float(f) if f.is_infinite() => {
                if *f > 0.0 { "Infinity" } else { "-Infinity" }.into()
            }
            FieldValue::Float(f) => f.to_string(),
            FieldValue::Boolean(b) => if *b { "t" } else { "f" }.into(),
            FieldValue::Text(s) => s.clone(),
            FieldValue::Blob(b) => hex_text(b),
            // Exact text; the server reads it as the column's type.
            #[cfg(any(feature = "db-decimal", feature = "db-datetime"))]
            other => other.display(),
        }))
    }

    /// Runs `f` with `args` as parameters.
    fn with_args<R>(args: &[FieldValue], f: impl FnOnce(&[&(dyn ToSql + Sync)]) -> R) -> R {
        let owned: Vec<Option<PgText>> = args.iter().map(to_param).collect();
        let refs: Vec<&(dyn ToSql + Sync)> =
            owned.iter().map(|p| p as &(dyn ToSql + Sync)).collect();
        f(&refs)
    }

    /// The field type of a column of type `ty`.
    pub fn kind_of(ty: &Type) -> FieldKind {
        if let Kind::Domain(inner) = ty.kind() {
            return kind_of(inner);
        }
        match *ty {
            Type::BOOL => FieldKind::Boolean,
            Type::INT2 | Type::INT4 | Type::INT8 | Type::OID => FieldKind::Integer,
            #[cfg(feature = "db-decimal")]
            Type::NUMERIC => FieldKind::Decimal,
            #[cfg(feature = "db-decimal")]
            Type::MONEY => FieldKind::Currency,
            #[cfg(feature = "db-datetime")]
            Type::DATE => FieldKind::Date,
            #[cfg(feature = "db-datetime")]
            Type::TIME => FieldKind::Time,
            #[cfg(feature = "db-datetime")]
            Type::TIMESTAMP => FieldKind::DateTime,
            #[cfg(feature = "db-datetime")]
            Type::TIMESTAMPTZ => FieldKind::Timestamp,
            #[cfg(feature = "db-datetime")]
            Type::UUID => FieldKind::Guid,
            #[cfg(feature = "db-decimal")]
            Type::FLOAT4 | Type::FLOAT8 => FieldKind::Float,
            #[cfg(not(feature = "db-decimal"))]
            Type::FLOAT4 | Type::FLOAT8 | Type::NUMERIC | Type::MONEY => FieldKind::Float,
            Type::BYTEA => FieldKind::Blob,
            _ => FieldKind::Text,
        }
    }

    fn be<const N: usize>(raw: &[u8], at: usize) -> Option<[u8; N]> {
        raw.get(at..at + N)?.try_into().ok()
    }

    /// `numeric`'s binary form as decimal text.
    pub fn numeric_text(raw: &[u8]) -> Option<String> {
        let n = u16::from_be_bytes(be(raw, 0)?) as usize;
        let weight = i16::from_be_bytes(be(raw, 2)?) as i64;
        let sign = u16::from_be_bytes(be(raw, 4)?);
        let dscale = u16::from_be_bytes(be(raw, 6)?) as usize;
        match sign {
            0xC000 => return Some("NaN".into()),
            0xD000 => return Some("Infinity".into()),
            0xF000 => return Some("-Infinity".into()),
            _ => {}
        }
        let digits: Vec<u16> = (0..n)
            .map(|i| be(raw, 8 + 2 * i).map(u16::from_be_bytes))
            .collect::<Option<_>>()?;
        let digit = |i: i64| {
            if i >= 0 {
                digits.get(i as usize).copied().unwrap_or(0)
            } else {
                0
            }
        };
        let mut s = String::new();
        if sign == 0x4000 {
            s.push('-');
        }
        if weight < 0 {
            s.push('0');
        } else {
            for i in 0..=weight {
                if i == 0 {
                    s.push_str(&digit(i).to_string())
                } else {
                    s.push_str(&format!("{:04}", digit(i)))
                }
            }
        }
        if dscale > 0 {
            let mut frac = String::new();
            let mut k = weight + 1;
            while frac.len() < dscale {
                frac.push_str(&format!("{:04}", digit(k)));
                k += 1;
            }
            frac.truncate(dscale);
            s.push('.');
            s.push_str(&frac);
        }
        Some(s)
    }

    fn offset_text(east_secs: i32) -> String {
        let (sign, a) = if east_secs < 0 {
            ('-', -east_secs)
        } else {
            ('+', east_secs)
        };
        let (h, m, s) = (a / 3600, a / 60 % 60, a % 60);
        match (m, s) {
            (0, 0) => format!("{sign}{h:02}"),
            (_, 0) => format!("{sign}{h:02}:{m:02}"),
            _ => format!("{sign}{h:02}:{m:02}:{s:02}"),
        }
    }

    /// PostgreSQL's epoch (2000-01-01) in days and microseconds since 1970.
    const EPOCH_DAYS: i64 = 10_957;
    const EPOCH_MICROS: i64 = EPOCH_DAYS * 86_400_000_000;

    fn interval_text(micros: i64, days: i32, months: i32) -> String {
        let mut parts = Vec::new();
        let (y, mo) = (months / 12, months % 12);
        let unit = |n: i64, one: &str, many: &str| {
            format!("{n} {}", if n.abs() == 1 { one } else { many })
        };
        if y != 0 {
            parts.push(unit(y.into(), "year", "years"));
        }
        if mo != 0 {
            parts.push(unit(mo.into(), "mon", "mons"));
        }
        if days != 0 {
            parts.push(unit(days.into(), "day", "days"));
        }
        if micros != 0 || parts.is_empty() {
            parts.push(if micros < 0 {
                format!("-{}", datetime::time(-micros))
            } else {
                datetime::time(micros)
            });
        }
        parts.join(" ")
    }

    fn text_or_blob(raw: &[u8]) -> FieldValue {
        match std::str::from_utf8(raw) {
            Ok(s)
                if !s
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')) =>
            {
                FieldValue::Text(s.to_string())
            }
            _ => FieldValue::Blob(raw.to_vec()),
        }
    }

    /// An array's binary form as PostgreSQL's text (`{1,2,3}`).
    fn array_text(elem: &Type, raw: &[u8]) -> Option<String> {
        let ndim = i32::from_be_bytes(be(raw, 0)?).max(0) as usize;
        if ndim == 0 {
            return Some("{}".into());
        }
        let dims: Vec<usize> = (0..ndim)
            .map(|d| be(raw, 12 + 8 * d).map(|b| i32::from_be_bytes(b).max(0) as usize))
            .collect::<Option<_>>()?;
        // The one type whose arrays are not parted by commas: its own text has them.
        let delim = if *elem == Type::BOX { ';' } else { ',' };
        let mut at = 12 + 8 * ndim;
        let mut items = Vec::new();
        for _ in 0..dims.iter().product::<usize>() {
            let len = i32::from_be_bytes(be(raw, at)?);
            at += 4;
            if len < 0 {
                items.push("NULL".to_string());
                continue;
            }
            let v = decode(elem, raw.get(at..at + len as usize)?);
            at += len as usize;
            let t = v.display();
            let plain = !t.is_empty()
                && !t.eq_ignore_ascii_case("null")
                && !t.chars().any(|c| {
                    matches!(c, '{' | '}' | '"' | '\\') || c == delim || c.is_whitespace()
                });
            items.push(if plain {
                t
            } else {
                format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
            });
        }
        // Nest from the innermost dimension out.
        for &d in dims.iter().rev() {
            let d = d.max(1);
            items = items
                .chunks(d)
                .map(|c| format!("{{{}}}", c.join(delim.encode_utf8(&mut [0; 4]))))
                .collect();
        }
        items.pop()
    }

    /// The next item at `at`, which moves past it: its length (-1: `NULL`) and its bytes.
    fn next_item<'a>(raw: &'a [u8], at: &mut usize) -> Option<Option<&'a [u8]>> {
        let len = i32::from_be_bytes(be(raw, *at)?);
        *at += 4;
        let Ok(len) = usize::try_from(len) else {
            return Some(None);
        };
        let item = raw.get(*at..*at + len)?;
        *at += len;
        Some(Some(item))
    }

    /// A value inside a range or a composite as PostgreSQL writes it: quoted when it is empty or
    /// has a blank, a quote or one of `special`.
    fn member_text(ty: &Type, raw: &[u8], special: &str) -> String {
        let t = match decode(ty, raw) {
            FieldValue::Boolean(b) => if b { "t" } else { "f" }.to_string(),
            FieldValue::Blob(b) => hex_text(&b),
            // Every digit, also in a build that reads `numeric` as a float.
            FieldValue::Float(f) if *ty == Type::NUMERIC => {
                numeric_text(raw).unwrap_or_else(|| f.to_string())
            }
            v => v.display(),
        };
        let quoted = t.is_empty()
            || t.chars()
                .any(|c| matches!(c, '"' | '\\') || special.contains(c) || c.is_whitespace());
        if quoted {
            format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\"\""))
        } else {
            t
        }
    }

    /// A range's binary form as its text (`[1,10)`, `empty`).
    fn range_text(elem: &Type, raw: &[u8]) -> Option<String> {
        const EMPTY: u8 = 0x01;
        const LOWER_INCLUSIVE: u8 = 0x02;
        const UPPER_INCLUSIVE: u8 = 0x04;
        const LOWER_INFINITE: u8 = 0x08;
        const UPPER_INFINITE: u8 = 0x10;
        let flags = *raw.first()?;
        let is = |f: u8| flags & f != 0;
        if is(EMPTY) {
            return Some("empty".into());
        }
        let mut at = 1;
        let mut bound = |infinite: bool| {
            if infinite {
                return Some(String::new());
            }
            next_item(raw, &mut at)?.map(|b| member_text(elem, b, "()[],"))
        };
        let (lower, upper) = (bound(is(LOWER_INFINITE))?, bound(is(UPPER_INFINITE))?);
        Some(format!(
            "{}{lower},{upper}{}",
            if is(LOWER_INCLUSIVE) { '[' } else { '(' },
            if is(UPPER_INCLUSIVE) { ']' } else { ')' }
        ))
    }

    /// A multirange's binary form as its text (`{[1,3),[5,9)}`).
    fn multirange_text(elem: &Type, raw: &[u8]) -> Option<String> {
        let n = i32::from_be_bytes(be(raw, 0)?);
        let mut at = 4;
        let ranges = (0..n)
            .map(|_| range_text(elem, next_item(raw, &mut at)??))
            .collect::<Option<Vec<_>>>()?;
        Some(format!("{{{}}}", ranges.join(",")))
    }

    /// A composite's binary form as its text (`(1,"a b",)`).  Each value says its type's number;
    /// `types` knows those of the user's own types.
    fn composite_text(types: &[Type], raw: &[u8]) -> Option<String> {
        let n = i32::from_be_bytes(be(raw, 0)?);
        let mut at = 4;
        let values = (0..n)
            .map(|_| {
                let oid = u32::from_be_bytes(be(raw, at)?);
                at += 4;
                let ty = types
                    .iter()
                    .find(|t| t.oid() == oid)
                    .cloned()
                    .or_else(|| Type::from_oid(oid))
                    .unwrap_or(Type::UNKNOWN);
                Some(next_item(raw, &mut at)?.map_or(String::new(), |b| member_text(&ty, b, "(),")))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(format!("({})", values.join(",")))
    }

    fn hex_text(raw: &[u8]) -> String {
        format!(
            "\\x{}",
            raw.iter().map(|x| format!("{x:02x}")).collect::<String>()
        )
    }

    /// `macaddr` and `macaddr8`: `08:00:2b:01:02:03`.
    fn mac_text(raw: &[u8]) -> String {
        raw.iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(":")
    }

    /// A geometric value's binary form as its text.
    fn geometric_text(ty: &Type, raw: &[u8]) -> Option<String> {
        let coord = |at: usize| {
            be(raw, at).map(f64::from_be_bytes).map(|f| match f {
                f if f.is_infinite() => if f > 0.0 { "Infinity" } else { "-Infinity" }.to_string(),
                f => f.to_string(),
            })
        };
        let point = |at: usize| Some(format!("({},{})", coord(at)?, coord(at + 8)?));
        // A count and that many points.
        let points = |at: usize| {
            let n = usize::try_from(i32::from_be_bytes(be(raw, at)?)).ok()?;
            let all = (0..n).map(|i| point(at + 4 + 16 * i));
            Some(all.collect::<Option<Vec<_>>>()?.join(","))
        };
        Some(match *ty {
            Type::POINT => point(0)?,
            Type::LSEG => format!("[{},{}]", point(0)?, point(16)?),
            Type::BOX => format!("{},{}", point(0)?, point(16)?),
            Type::LINE => format!("{{{},{},{}}}", coord(0)?, coord(8)?, coord(16)?),
            Type::CIRCLE => format!("<{},{}>", point(0)?, coord(16)?),
            Type::POLYGON => format!("({})", points(0)?),
            Type::PATH if *raw.first()? != 0 => format!("({})", points(1)?),
            Type::PATH => format!("[{}]", points(1)?),
            _ => return None,
        })
    }

    /// A `tsvector`'s binary form as its text (`'cat':3A 'rat':2,12`).
    fn tsvector_text(raw: &[u8]) -> Option<String> {
        let n = i32::from_be_bytes(be(raw, 0)?);
        let mut at = 4;
        let words = (0..n)
            .map(|_| {
                let len = raw.get(at..)?.iter().position(|b| *b == 0)?;
                let word = std::str::from_utf8(&raw[at..at + len]).ok()?;
                at += len + 1;
                let count = u16::from_be_bytes(be(raw, at)?);
                at += 2;
                let places = (0..count)
                    .map(|_| {
                        let p = u16::from_be_bytes(be(raw, at)?);
                        at += 2;
                        // The top two bits are the weight; D, the lowest, is not written.
                        let weight = ["", "C", "B", "A"][usize::from(p >> 14)];
                        Some(format!("{}{weight}", p & 0x3FFF))
                    })
                    .collect::<Option<Vec<_>>>()?
                    .join(",");
                let word = word.replace('\\', "\\\\").replace('\'', "''");
                let colon = if places.is_empty() { "" } else { ":" };
                Some(format!("'{word}'{colon}{places}"))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(words.join(" "))
    }

    fn inet_text(raw: &[u8]) -> Option<String> {
        let (family, bits, cidr, n) = (
            *raw.first()?,
            *raw.get(1)?,
            *raw.get(2)? != 0,
            *raw.get(3)? as usize,
        );
        let addr = raw.get(4..4 + n)?;
        let (text, full) = if family == 2 && n == 4 {
            (
                std::net::Ipv4Addr::new(addr[0], addr[1], addr[2], addr[3]).to_string(),
                32,
            )
        } else if n == 16 {
            (
                std::net::Ipv6Addr::from(<[u8; 16]>::try_from(addr).ok()?).to_string(),
                128,
            )
        } else {
            return None;
        };
        Some(if cidr || bits != full {
            format!("{text}/{bits}")
        } else {
            text
        })
    }

    /// A value in PostgreSQL's binary form as a field value.
    pub fn decode(ty: &Type, raw: &[u8]) -> FieldValue {
        let text_or_bytes =
            |t: Option<String>| t.map_or_else(|| FieldValue::Blob(raw.to_vec()), FieldValue::Text);
        match ty.kind() {
            Kind::Domain(inner) => return decode(inner, raw),
            Kind::Enum(_) => return FieldValue::Text(String::from_utf8_lossy(raw).into_owned()),
            Kind::Array(elem) => {
                return text_or_bytes(array_text(elem, raw));
            }
            Kind::Range(elem) => return text_or_bytes(range_text(elem, raw)),
            Kind::Multirange(elem) => return text_or_bytes(multirange_text(elem, raw)),
            Kind::Composite(fields) => {
                let types: Vec<Type> = fields.iter().map(|f| f.type_().clone()).collect();
                return text_or_bytes(composite_text(&types, raw));
            }
            _ => {}
        }
        let v = match *ty {
            Type::BOOL => raw.first().map(|b| FieldValue::Boolean(*b != 0)),
            Type::INT2 => be(raw, 0).map(|b| FieldValue::Integer(i16::from_be_bytes(b).into())),
            Type::INT4 => be(raw, 0).map(|b| FieldValue::Integer(i32::from_be_bytes(b).into())),
            Type::INT8 => be(raw, 0).map(|b| FieldValue::Integer(i64::from_be_bytes(b))),
            Type::OID | Type::XID | Type::CID | Type::REGCLASS | Type::REGTYPE | Type::REGPROC => {
                be(raw, 0).map(|b| FieldValue::Integer(u32::from_be_bytes(b).into()))
            }
            // Through its shortest text: 0.1f32 stays 0.1.
            Type::FLOAT4 => be(raw, 0)
                .map(f32::from_be_bytes)
                .map(|f| FieldValue::Float(f.to_string().parse().unwrap_or(f.into()))),
            Type::FLOAT8 => be(raw, 0).map(|b| FieldValue::Float(f64::from_be_bytes(b))),
            // Exact: the digits PostgreSQL sent (`NaN` stays its text).
            #[cfg(feature = "db-decimal")]
            Type::NUMERIC => numeric_text(raw).map(|t| {
                crate::db::Decimal::parse(&t)
                    .map_or_else(|_| FieldValue::Text(t), FieldValue::Decimal)
            }),
            #[cfg(feature = "db-decimal")]
            Type::MONEY => be(raw, 0).map(|b| {
                crate::db::Decimal::from_parts(i128::from(i64::from_be_bytes(b)), 2)
                    .map_or(FieldValue::Null, FieldValue::Decimal)
            }),
            #[cfg(not(feature = "db-decimal"))]
            Type::NUMERIC => {
                numeric_text(raw).map(|t| FieldValue::Float(t.parse().unwrap_or(f64::NAN)))
            }
            #[cfg(not(feature = "db-decimal"))]
            Type::MONEY => {
                be(raw, 0).map(|b| FieldValue::Float(i64::from_be_bytes(b) as f64 / 100.0))
            }
            Type::BYTEA => Some(FieldValue::Blob(raw.to_vec())),
            // Typed (`infinity` stays text).
            #[cfg(feature = "db-datetime")]
            Type::DATE => be(raw, 0).map(|b| match i32::from_be_bytes(b) {
                i32::MAX => FieldValue::Text("infinity".into()),
                i32::MIN => FieldValue::Text("-infinity".into()),
                d => FieldValue::Date(crate::db::temporal::Date(d + EPOCH_DAYS as i32)),
            }),
            #[cfg(feature = "db-datetime")]
            Type::TIME => be(raw, 0)
                .map(|b| FieldValue::Time(crate::db::temporal::Time(i64::from_be_bytes(b)))),
            #[cfg(feature = "db-datetime")]
            Type::TIMESTAMP | Type::TIMESTAMPTZ => {
                be(raw, 0).map(|b| match i64::from_be_bytes(b) {
                    i64::MAX => FieldValue::Text("infinity".into()),
                    i64::MIN => FieldValue::Text("-infinity".into()),
                    t if *ty == Type::TIMESTAMPTZ => FieldValue::Timestamp(
                        crate::db::temporal::Timestamp::new(t + EPOCH_MICROS, 0),
                    ),
                    t => FieldValue::DateTime(crate::db::temporal::DateTime(t + EPOCH_MICROS)),
                })
            }
            #[cfg(feature = "db-datetime")]
            Type::UUID if raw.len() == 16 => {
                crate::db::temporal::Guid::from_bytes(raw).map(FieldValue::Guid)
            }
            #[cfg(not(feature = "db-datetime"))]
            Type::DATE => be(raw, 0).map(|b| {
                FieldValue::Text(match i32::from_be_bytes(b) {
                    i32::MAX => "infinity".into(),
                    i32::MIN => "-infinity".into(),
                    d => datetime::date(i64::from(d) + EPOCH_DAYS),
                })
            }),
            #[cfg(not(feature = "db-datetime"))]
            Type::TIME => {
                be(raw, 0).map(|b| FieldValue::Text(datetime::time(i64::from_be_bytes(b))))
            }
            Type::TIMETZ => be::<8>(raw, 0).zip(be::<4>(raw, 8)).map(|(t, z)| {
                FieldValue::Text(format!(
                    "{}{}",
                    datetime::time(i64::from_be_bytes(t)),
                    offset_text(-i32::from_be_bytes(z))
                ))
            }),
            #[cfg(not(feature = "db-datetime"))]
            Type::TIMESTAMP | Type::TIMESTAMPTZ => be(raw, 0).map(|b| {
                FieldValue::Text(match i64::from_be_bytes(b) {
                    i64::MAX => "infinity".into(),
                    i64::MIN => "-infinity".into(),
                    t if *ty == Type::TIMESTAMPTZ => {
                        format!("{}+00", datetime::timestamp(t + EPOCH_MICROS))
                    }
                    t => datetime::timestamp(t + EPOCH_MICROS),
                })
            }),
            Type::INTERVAL => be::<8>(raw, 0)
                .zip(be::<4>(raw, 8))
                .zip(be::<4>(raw, 12))
                .map(|((us, d), m)| {
                    FieldValue::Text(interval_text(
                        i64::from_be_bytes(us),
                        i32::from_be_bytes(d),
                        i32::from_be_bytes(m),
                    ))
                }),
            #[cfg(not(feature = "db-datetime"))]
            Type::UUID if raw.len() == 16 => {
                let h: String = raw.iter().map(|b| format!("{b:02x}")).collect();
                Some(FieldValue::Text(format!(
                    "{}-{}-{}-{}-{}",
                    &h[0..8],
                    &h[8..12],
                    &h[12..16],
                    &h[16..20],
                    &h[20..32]
                )))
            }
            Type::JSONB => raw
                .get(1..)
                .map(|t| FieldValue::Text(String::from_utf8_lossy(t).into_owned())),
            Type::INET | Type::CIDR => inet_text(raw).map(FieldValue::Text),
            Type::MACADDR | Type::MACADDR8 => Some(FieldValue::Text(mac_text(raw))),
            Type::TS_VECTOR => tsvector_text(raw).map(FieldValue::Text),
            Type::RECORD => composite_text(&[], raw).map(FieldValue::Text),
            Type::POINT
            | Type::LSEG
            | Type::BOX
            | Type::LINE
            | Type::CIRCLE
            | Type::POLYGON
            | Type::PATH => geometric_text(ty, raw).map(FieldValue::Text),
            Type::BIT | Type::VARBIT => be(raw, 0).map(|b| {
                let n = i32::from_be_bytes(b).max(0) as usize;
                FieldValue::Text(
                    (0..n)
                        .map(|i| {
                            if raw
                                .get(4 + i / 8)
                                .is_some_and(|byte| byte & (0x80 >> (i % 8)) != 0)
                            {
                                '1'
                            } else {
                                '0'
                            }
                        })
                        .collect(),
                )
            }),
            Type::CHAR => raw
                .first()
                .map(|c| FieldValue::Text(char::from(*c).to_string())),
            _ => Some(text_or_blob(raw)),
        };
        v.unwrap_or_else(|| FieldValue::Blob(raw.to_vec()))
    }

    /// Any column's value, decoded by [`decode`].
    struct Cell(FieldValue);

    impl<'a> FromSql<'a> for Cell {
        fn from_sql(
            ty: &Type,
            raw: &'a [u8],
        ) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
            Ok(Cell(decode(ty, raw)))
        }
        fn from_sql_null(_ty: &Type) -> Result<Self, Box<dyn std::error::Error + Sync + Send>> {
            Ok(Cell(FieldValue::Null))
        }
        fn accepts(_ty: &Type) -> bool {
            true
        }
    }

    /// The fields and rows of `sql` with `args` (`$n` placeholders).
    fn select(
        client: &mut Client,
        sql: &str,
        args: &[FieldValue],
    ) -> Result<(Vec<Field>, Vec<Row>), String> {
        let stmt = client.prepare(sql).map_err(error)?;
        let fields: Vec<Field> = stmt
            .columns()
            .iter()
            .map(|c| Field::new(c.name(), kind_of(c.type_())))
            .collect();
        let rows = with_args(args, |a| client.query(&stmt, a)).map_err(error)?;
        let rows = rows
            .iter()
            .map(|r| Row {
                key: None,
                values: (0..fields.len())
                    .map(|i| r.try_get::<_, Cell>(i).map_or(FieldValue::Null, |c| c.0))
                    .collect(),
            })
            .collect();
        Ok((fields, rows))
    }

    /// The rows of a simple (text) query, every value text or `None`.
    fn text_rows(client: &mut Client, sql: &str) -> Result<Vec<Vec<Option<String>>>, String> {
        let msgs = client.simple_query(sql).map_err(error)?;
        Ok(msgs
            .into_iter()
            .filter_map(|m| match m {
                SimpleQueryMessage::Row(r) => {
                    Some((0..r.len()).map(|i| r.get(i).map(str::to_string)).collect())
                }
                _ => None,
            })
            .collect())
    }

    /// A table (`kind` `table`, `table`) or a query (`sql`, `param:NAME`).
    pub fn open(params: &[(String, String)]) -> Result<Box<dyn Backend>, String> {
        let client = connect(params)?;
        check_lost(params)?;
        Ok(match param(params, "kind") {
            "table" => {
                let (schema, table) = schema::split_table_name(param(params, "table"));
                let quoted = if schema.is_empty() {
                    ident(&table)
                } else {
                    format!("{}.{}", ident(&schema), ident(&table))
                };
                Box::new(PgTable {
                    client,
                    quoted,
                    key: Vec::new(),
                    names: Vec::new(),
                })
            }
            _ => {
                let (sql, args) =
                    params::bind_numbered(param(params, "sql"), params, |n| format!("${n}"));
                Box::new(PgQuery { client, sql, args })
            }
        })
    }

    /// The first words of `sql`, lower case (comments before them skipped).
    fn head_words(sql: &str) -> Vec<String> {
        let mut s = sql.trim_start();
        loop {
            let rest = if s.starts_with("--") {
                s.split_once('\n')
            } else if s.starts_with("/*") {
                s.split_once("*/")
            } else {
                break;
            };
            s = rest.map_or("", |(_, r)| r).trim_start();
        }
        s.split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .filter(|w| !w.is_empty())
            .take(5)
            .map(str::to_ascii_lowercase)
            .collect()
    }

    /// Whether a statement that begins with `words` commits the transaction.
    fn commits(words: &[String]) -> bool {
        match words.first().map(String::as_str) {
            Some("commit") => words.get(1).is_none_or(|w| w != "prepared"),
            Some("prepare") => words.get(1).is_some_and(|w| w == "transaction"),
            Some(w) => w == "end",
            None => false,
        }
    }

    /// Whether the open transaction has a failed statement: the server then refuses every
    /// other one until the transaction ends.  (It answers the `COMMIT` with a rollback, and
    /// the client library does not pass that answer on.)  `None`: no answer.
    fn transaction_failed(client: &mut Client) -> Option<bool> {
        match client.batch_execute("SELECT 1") {
            Ok(()) => Some(false),
            Err(e) => (e.code() == Some(&SqlState::IN_FAILED_SQL_TRANSACTION)).then_some(true),
        }
    }

    /// Statements (a batch, the rows they changed); one statement with
    /// `param:NAME` values.
    pub fn execute(params: &[(String, String)], sql: &str) -> Result<usize, String> {
        let client = connect(params)?;
        let mut client = client.borrow_mut();
        let words = head_words(sql);
        let commit = commits(&words);
        if with_session(params, |s| s.lost) {
            let word = words.first().map_or("", String::as_str);
            let rollback = matches!(word, "rollback" | "abort") && !words.iter().any(|w| w == "to");
            let ended = rollback || commit || matches!(word, "begin" | "start");
            with_session(params, |s| s.lost = !ended);
            if rollback {
                return Ok(0);
            }
            if commit || !ended {
                return Err(LOST_TRANSACTION.into());
            }
        }
        if sql.trim().is_empty() {
            return Ok(0);
        }
        if params::has_params(params) {
            let (sql, args) = params::bind_numbered(sql, params, |n| format!("${n}"));
            return with_args(&args, |a| client.execute(sql.as_str(), a))
                .map(|n| n as usize)
                .map_err(error);
        }
        let failed = commit && transaction_failed(&mut client) == Some(true);
        let msgs = match client.simple_query(sql) {
            Ok(msgs) => msgs,
            Err(e) => {
                // Inside a transaction an error fails it: asking tells whether one is open.  (A
                // lost connection keeps what it had, for the one opened in its place.)
                if let Some(open) = transaction_failed(&mut client) {
                    with_session(params, |s| s.failed(open));
                }
                return Err(error(e));
            }
        };
        if failed {
            with_session(params, |s| {
                s.ended(false, words.iter().any(|w| w == "chain"))
            });
            return Err(ROLLED_BACK.into());
        }
        with_session(params, |s| s.ran(sql));
        Ok(msgs
            .iter()
            .map(|m| {
                if let SimpleQueryMessage::CommandComplete(n) = m {
                    *n as usize
                } else {
                    0
                }
            })
            .sum())
    }

    /// One statement for many rows (`db-array-dml`): prepared once.
    #[cfg(feature = "db-array-dml")]
    pub fn execute_many(
        params: &[(String, String)],
        sql: &str,
        names: &[String],
        rows: &[Vec<FieldValue>],
    ) -> Result<usize, String> {
        let client = connect(params)?;
        check_lost(params)?;
        let mut client = client.borrow_mut();
        let (sql, order) = params::bind_order(sql, names, |n| format!("${n}"));
        let stmt = client.prepare(&sql).map_err(error)?;
        let mut n = 0;
        for row in rows {
            n += with_args(&params::ordered(&order, row), |a| client.execute(&stmt, a))
                .map_err(error)? as usize;
        }
        Ok(n)
    }

    /// A table of a PostgreSQL database.
    pub struct PgTable {
        client: Shared,
        /// `"schema"."table"`.
        quoted: String,
        /// The primary key's fields.
        key: Vec<usize>,
        names: Vec<String>,
    }

    impl PgTable {
        fn sql(&self) -> KeyedSql<'_> {
            KeyedSql {
                table: &self.quoted,
                quote: ident,
                placeholder: |n| format!("${n}"),
            }
        }
        fn names(&self) -> Vec<&str> {
            self.names.iter().map(String::as_str).collect()
        }
        fn run(&self, sql: &str, args: &[FieldValue]) -> Result<u64, String> {
            let mut c = self.client.borrow_mut();
            with_args(args, |a| c.execute(sql, a)).map_err(error)
        }
        /// The primary key's column names, in key order.
        fn primary_key(&self) -> Result<Vec<String>, String> {
            let mut c = self.client.borrow_mut();
            let pk = "SELECT a.attname FROM pg_index i JOIN pg_attribute a ON a.attrelid = i.indrelid AND a.attnum = ANY(i.indkey) \
                      WHERE i.indrelid = $1::regclass AND i.indisprimary ORDER BY array_position(i.indkey::int2[], a.attnum)";
            Ok(
                with_args(&[FieldValue::Text(self.quoted.clone())], |a| c.query(pk, a))
                    .map_err(error)?
                    .iter()
                    .filter_map(|r| r.try_get::<_, String>(0).ok())
                    .collect(),
            )
        }
        /// The fields' names and which of them are the key (none, when
        /// the result lacks one of the key's columns).
        fn use_key(&mut self, fields: &[Field], key_names: &[String]) {
            self.names = fields.iter().map(|f| f.name.clone()).collect();
            self.key = key_names
                .iter()
                .filter_map(|k| self.names.iter().position(|n| n == k))
                .collect();
            if self.key.len() != key_names.len() {
                self.key.clear();
            }
        }
    }

    impl Backend for PgTable {
        fn key_fields(&self) -> Vec<String> {
            self.key
                .iter()
                .filter_map(|&k| self.names.get(k).cloned())
                .collect()
        }
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            let key_names = self.primary_key()?;
            let (fields, rows) = select(
                &mut self.client.borrow_mut(),
                &format!("SELECT * FROM {}", self.quoted),
                &[],
            )?;
            self.use_key(&fields, &key_names);
            Ok((fields, rows))
        }
        fn writable(&self) -> bool {
            !self.key.is_empty()
        }
        /// `LIMIT`/`OFFSET` windows in primary key order (a table without
        /// a key is paged in the order of its columns' text, DB-17).
        #[cfg(feature = "db-fetch")]
        fn open_cursor(&mut self, spec: &FetchSpec) -> Result<Option<OpenedCursor>, String> {
            let key_names = self.primary_key()?;
            let order = if key_names.is_empty() {
                // DB-17: without a key the pages are cut in the order of every column's text, so
                // that two pages never overlap or leave a gap (ties are equal rows).
                let (probe, _) = select(
                    &mut self.client.borrow_mut(),
                    &format!("SELECT * FROM {} LIMIT 0", self.quoted),
                    &[],
                )?;
                if probe.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ORDER BY {}",
                        probe
                            .iter()
                            .map(|f| format!("{}::text", ident(&f.name)))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )
                }
            } else {
                format!(
                    " ORDER BY {}",
                    key_names
                        .iter()
                        .map(|k| ident(k))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            let (client, quoted) = (self.client.clone(), self.quoted.clone());
            let page = move |n: usize, pos: &Position| {
                select(
                    &mut client.borrow_mut(),
                    &format!(
                        "SELECT * FROM {quoted}{order} LIMIT {n} OFFSET {}",
                        pos.offset
                    ),
                    &[],
                )
            };
            let (fields, cursor) = page_cursor(spec.size, page)?;
            self.use_key(&fields, &key_names);
            Ok(Some((fields, cursor)))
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
            one_row(self.run(&sql, &args)?, "update")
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
                sql = format!("INSERT INTO {} DEFAULT VALUES", self.quoted);
            }
            sql.push_str(" RETURNING *");
            let mut c = self.client.borrow_mut();
            let (_, rows) = select(&mut c, &sql, &args)?;
            Ok((None, rows.into_iter().next().map(|r| r.values)))
        }
        fn delete(&mut self, _fields: &[Field], row: &Row) -> Result<(), String> {
            let (sql, args) = self.sql().delete(&self.names(), &self.key, &row.values);
            one_row(self.run(&sql, &args)?, "delete")
        }
    }

    /// The rows of a query (read-only).
    pub struct PgQuery {
        client: Shared,
        sql: String,
        args: Vec<FieldValue>,
    }

    impl Backend for PgQuery {
        fn load(&mut self) -> Result<(Vec<Field>, Vec<Row>), String> {
            select(&mut self.client.borrow_mut(), &self.sql, &self.args)
        }
        fn writable(&self) -> bool {
            false
        }
        /// `LIMIT`/`OFFSET` windows of the query (its own `ORDER BY` keeps
        /// them in step).
        #[cfg(feature = "db-fetch")]
        fn open_cursor(&mut self, spec: &FetchSpec) -> Result<Option<OpenedCursor>, String> {
            // DB-17: a statement that cannot be a derived table has no cursor (it is loaded).
            if params::limit_sql("postgres", &self.sql, 1, 0).is_none() {
                return Ok(None);
            }
            let (client, sql, args) = (self.client.clone(), self.sql.clone(), self.args.clone());
            let page = move |n: usize, pos: &Position| {
                select(
                    &mut client.borrow_mut(),
                    &params::limit_sql("postgres", &sql, n, pos.offset)
                        .unwrap_or_else(|| sql.clone()),
                    &args,
                )
            };
            page_cursor(spec.size, page).map(Some)
        }
    }

    // ---- the catalog ----------------------------------------------------------

    const USER_SCHEMAS: &str =
        "n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg\\_%'";

    fn rule(c: Option<&str>) -> String {
        match c.unwrap_or("a") {
            "r" => "RESTRICT",
            "c" => "CASCADE",
            "n" => "SET NULL",
            "d" => "SET DEFAULT",
            _ => "NO ACTION",
        }
        .into()
    }

    fn names(s: Option<&str>) -> Vec<String> {
        s.map(|s| {
            s.split('\u{1f}')
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
    }

    /// The tables and views of the user's schemas (or of the `schema`
    /// line of the connection's `Params`).
    pub fn schema(params: &[(String, String)]) -> Result<Schema, String> {
        let client = connect(params)?;
        let mut c = client.borrow_mut();
        let only = param(params, "opt:schema");
        let filter = if only.is_empty() {
            USER_SCHEMAS.to_string()
        } else {
            format!("n.nspname = '{}'", only.replace('\'', "''"))
        };
        let mut out = Schema::default();
        let tables = text_rows(
            &mut c,
            &format!(
                "SELECT n.nspname, c.relname, c.relkind FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE c.relkind IN ('r', 'p', 'v', 'm', 'f') AND NOT c.relispartition AND {filter} ORDER BY 1, 2"
            ),
        )?;
        for r in tables {
            let kind = if matches!(r[2].as_deref(), Some("v" | "m")) {
                TableKind::View
            } else {
                TableKind::Table
            };
            out.tables.push(TableInfo {
                schema: r[0].clone().unwrap_or_default(),
                name: r[1].clone().unwrap_or_default(),
                kind,
                ..Default::default()
            });
        }
        let find = |out: &mut Schema, s: &Option<String>, t: &Option<String>| -> Option<usize> {
            out.tables
                .iter()
                .position(|x| Some(&x.schema) == s.as_ref() && Some(&x.name) == t.as_ref())
        };
        let columns = text_rows(
            &mut c,
            &format!(
                "SELECT n.nspname, c.relname, a.attname, format_type(a.atttypid, a.atttypmod), NOT a.attnotnull, pg_get_expr(d.adbin, d.adrelid), a.attidentity, \
                 CASE WHEN t.typtype = 'd' THEN format_type(t.typbasetype, t.typtypmod) ELSE format_type(a.atttypid, a.atttypmod) END, t.typtype \
                 FROM pg_attribute a JOIN pg_class c ON c.oid = a.attrelid JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_type t ON t.oid = a.atttypid \
                 LEFT JOIN pg_attrdef d ON d.adrelid = a.attrelid AND d.adnum = a.attnum \
                 WHERE a.attnum > 0 AND NOT a.attisdropped AND c.relkind IN ('r', 'p', 'v', 'm', 'f') AND {filter} ORDER BY 1, 2, a.attnum"
            ),
        )?;
        for r in columns {
            let Some(t) = find(&mut out, &r[0], &r[1]) else {
                continue;
            };
            let default = r[5].clone();
            let base = r[7].clone().unwrap_or_default();
            let kind = if r[8].as_deref() == Some("e") || base.starts_with("bit") {
                FieldKind::Text
            } else {
                schema::kind_of_type(&base)
            };
            let auto_increment = matches!(r[6].as_deref(), Some("a" | "d"))
                || default
                    .as_deref()
                    .is_some_and(|d| d.starts_with("nextval("));
            out.tables[t].columns.push(ColumnInfo {
                name: r[2].clone().unwrap_or_default(),
                data_type: r[3].clone().unwrap_or_default(),
                kind,
                nullable: r[4].as_deref() == Some("t"),
                default,
                auto_increment,
            });
        }
        let keys = text_rows(
            &mut c,
            &format!(
                "SELECT n.nspname, c.relname, con.conname, con.contype, \
                 (SELECT string_agg(a.attname, E'\\x1f' ORDER BY k.ord) FROM unnest(con.conkey) WITH ORDINALITY k(num, ord) JOIN pg_attribute a ON a.attrelid = con.conrelid AND a.attnum = k.num), \
                 fn.nspname, fc.relname, \
                 (SELECT string_agg(a.attname, E'\\x1f' ORDER BY k.ord) FROM unnest(con.confkey) WITH ORDINALITY k(num, ord) JOIN pg_attribute a ON a.attrelid = con.confrelid AND a.attnum = k.num), \
                 con.confupdtype, con.confdeltype \
                 FROM pg_constraint con JOIN pg_class c ON c.oid = con.conrelid JOIN pg_namespace n ON n.oid = c.relnamespace \
                 LEFT JOIN pg_class fc ON fc.oid = con.confrelid LEFT JOIN pg_namespace fn ON fn.oid = fc.relnamespace \
                 WHERE con.contype IN ('p', 'f') AND {filter} ORDER BY 1, 2, 3"
            ),
        )?;
        for r in keys {
            let Some(t) = find(&mut out, &r[0], &r[1]) else {
                continue;
            };
            let cols = names(r[4].as_deref());
            if r[3].as_deref() == Some("p") {
                out.tables[t].primary_key = cols;
            } else {
                out.tables[t].foreign_keys.push(ForeignKey {
                    name: r[2].clone().unwrap_or_default(),
                    columns: cols,
                    ref_schema: r[5].clone().unwrap_or_default(),
                    ref_table: r[6].clone().unwrap_or_default(),
                    ref_columns: names(r[7].as_deref()),
                    on_update: rule(r[8].as_deref()),
                    on_delete: rule(r[9].as_deref()),
                });
            }
        }
        let indexes = text_rows(
            &mut c,
            &format!(
                "SELECT n.nspname, t.relname, i.relname, x.indisunique, x.indisprimary, \
                 (SELECT string_agg(a.attname, E'\\x1f' ORDER BY k.ord) FROM unnest(x.indkey::int2[]) WITH ORDINALITY k(num, ord) JOIN pg_attribute a ON a.attrelid = x.indrelid AND a.attnum = k.num) \
                 FROM pg_index x JOIN pg_class i ON i.oid = x.indexrelid JOIN pg_class t ON t.oid = x.indrelid JOIN pg_namespace n ON n.oid = t.relnamespace \
                 WHERE {filter} ORDER BY 1, 2, 3"
            ),
        )?;
        for r in indexes {
            let Some(t) = find(&mut out, &r[0], &r[1]) else {
                continue;
            };
            out.tables[t].indexes.push(IndexInfo {
                name: r[2].clone().unwrap_or_default(),
                columns: names(r[5].as_deref()),
                unique: r[3].as_deref() == Some("t"),
                primary: r[4].as_deref() == Some("t"),
            });
        }
        Ok(out)
    }

    /// `databases` or `schemas` of the server (a connection of its own, to
    /// database `postgres` when none is chosen).
    pub fn list(params: &[(String, String)], what: &str) -> Result<Vec<String>, String> {
        let sql = match what {
            "databases" => {
                "SELECT datname FROM pg_database WHERE datallowconn AND NOT datistemplate ORDER BY 1"
            }
            "schemas" => {
                "SELECT nspname FROM pg_namespace n WHERE nspname NOT IN ('pg_catalog', 'information_schema') AND nspname NOT LIKE 'pg\\_%' ORDER BY 1"
            }
            _ => return Err(format!("PostgreSQL lists no {what}")),
        };
        let mut p: Vec<(String, String)> = params
            .iter()
            .filter(|(k, _)| k != "connection")
            .cloned()
            .collect();
        if param(params, "database").is_empty() {
            p.retain(|(k, _)| k != "database");
            p.push(("database".into(), "postgres".into()));
        }
        let mut c = connect_new(&p)?;
        Ok(text_rows(&mut c, sql)?
            .into_iter()
            .filter_map(|mut r| r.remove(0))
            .collect())
    }

    /// DB-03: the verify modes against a local server that speaks the PostgreSQL SSLRequest and then
    /// TLS with a self-signed certificate (the fixture is for `localhost` / `127.0.0.1`).
    #[cfg(all(test, feature = "db-postgres-tls"))]
    mod tls_tests {
        use super::*;
        use std::io::{Read, Write};
        use std::net::TcpListener;

        const P12: &[u8] = include_bytes!("testdata/tls-localhost.p12");

        /// A server for `n` connections: answers `S` to the SSLRequest, does the TLS handshake and
        /// hangs up.  Its port.
        fn server(n: usize) -> u16 {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            let id = native_tls::Identity::from_pkcs12(P12, "test").unwrap();
            let acceptor = native_tls::TlsAcceptor::new(id).unwrap();
            std::thread::spawn(move || {
                for _ in 0..n {
                    let Ok((mut s, _)) = l.accept() else { return };
                    let mut req = [0u8; 8];
                    if s.read_exact(&mut req).is_err() {
                        continue;
                    }
                    let _ = s.write_all(b"S");
                    if let Ok(mut t) = acceptor.accept(s) {
                        let mut b = [0u8; 1];
                        let _ = t.read(&mut b);
                    }
                }
            });
            port
        }

        fn attempt(port: u16, mode: &str, root: &str) -> String {
            let mut c = postgres::Config::new();
            c.host("localhost")
                .port(port)
                .user("u")
                .connect_timeout(Duration::from_secs(10));
            match tls_connect(&mut c, mode, root) {
                Ok(_) => "connected".into(),
                Err(e) => e.to_lowercase(),
            }
        }

        // Ticket DB03.
        #[test]
        fn tls_verify_modes_check_the_certificate() {
            let pem = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("src/db/testdata/tls-localhost.pem");
            let root = pem.to_str().unwrap();
            let port = server(4);
            // `require` encrypts without verifying: the handshake passes, the dead server then fails the startup.
            let e = attempt(port, "require", "");
            assert!(!e.contains("certificate"), "require must not verify: {e}");
            // `verify-full` and `verify-ca` refuse a self-signed certificate nobody trusts.
            let e = attempt(port, "verify-full", "");
            assert!(
                e.contains("certificate") || e.contains("tls") || e.contains("ssl"),
                "{e}"
            );
            assert!(
                e.contains("certificate"),
                "verify-full must fail on the certificate: {e}"
            );
            let e = attempt(port, "verify-ca", "");
            assert!(
                e.contains("certificate"),
                "verify-ca must fail on the certificate: {e}"
            );
            // With the certificate as the root the chain and the name check out.
            let e = attempt(port, "verify-full", root);
            assert!(!e.contains("certificate"), "a trusted root must pass: {e}");
        }

        // Ticket DB03.
        #[test]
        fn a_missing_tls_root_file_is_the_connect_error() {
            let e = attempt(1, "verify-full", "/no/such/root.pem");
            assert!(e.contains("sslrootcert"), "{e}");
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::component::ComponentId;

        #[test]
        fn binary_values_decode() {
            // numeric 12345678.1234: weight 1, digits 1234 5678 1234, dscale 4.
            let n = [0u8, 3, 0, 1, 0, 0, 0, 4, 0x04, 0xD2, 0x16, 0x2E, 0x04, 0xD2];
            assert_eq!(numeric_text(&n).unwrap(), "12345678.1234");
            // -0.05: weight -1, digit 500, dscale 2.
            assert_eq!(
                numeric_text(&[0, 1, 0xFF, 0xFF, 0x40, 0, 0, 2, 0x01, 0xF4]).unwrap(),
                "-0.05"
            );
            #[cfg(not(feature = "db-decimal"))]
            assert_eq!(decode(&Type::NUMERIC, &n), FieldValue::Float(12345678.1234));
            // Exact: the digits PostgreSQL sent, with their scale.
            #[cfg(feature = "db-decimal")]
            assert_eq!(decode(&Type::NUMERIC, &n).display(), "12345678.1234");
            #[cfg(feature = "db-decimal")]
            assert!(
                matches!(decode(&Type::NUMERIC, &n), FieldValue::Decimal(d) if d.scale() == 4 && d.mantissa() == 123_456_781_234)
            );
            #[cfg(not(feature = "db-datetime"))]
            assert_eq!(
                decode(&Type::DATE, &8825i32.to_be_bytes()),
                FieldValue::Text("2024-02-29".into())
            );
            #[cfg(feature = "db-datetime")]
            assert_eq!(
                decode(&Type::DATE, &8825i32.to_be_bytes()),
                FieldValue::Date(crate::db::temporal::Date::parse("2024-02-29").unwrap())
            );
            #[cfg(not(feature = "db-datetime"))]
            let ts = (8825i64 * 86_400 + 13 * 3600 + 45 * 60 + 30) * 1_000_000 + 500_000;
            #[cfg(not(feature = "db-datetime"))]
            assert_eq!(
                decode(&Type::TIMESTAMP, &ts.to_be_bytes()),
                FieldValue::Text("2024-02-29 13:45:30.5".into())
            );
            #[cfg(not(feature = "db-datetime"))]
            assert_eq!(
                decode(&Type::TIMESTAMPTZ, &ts.to_be_bytes()),
                FieldValue::Text("2024-02-29 13:45:30.5+00".into())
            );
            #[cfg(feature = "db-datetime")]
            {
                // PostgreSQL counts microseconds from 2000-01-01.
                let wall = crate::db::temporal::DateTime::parse("2024-02-29 13:45:30.5").unwrap();
                let dts = (wall.0 - EPOCH_MICROS).to_be_bytes();
                assert_eq!(decode(&Type::TIMESTAMP, &dts), FieldValue::DateTime(wall));
                assert_eq!(
                    decode(&Type::TIMESTAMPTZ, &dts).display(),
                    "2024-02-29 13:45:30.5+00:00"
                );
                assert_eq!(
                    decode(&Type::TIMESTAMP, &i64::MAX.to_be_bytes()),
                    FieldValue::Text("infinity".into())
                );
            }
            let mut tz = (49_530_000_000i64).to_be_bytes().to_vec();
            tz.extend((-7200i32).to_be_bytes());
            assert_eq!(
                decode(&Type::TIMETZ, &tz),
                FieldValue::Text("13:45:30+02".into())
            );
            let mut iv = (7_200_000_000i64).to_be_bytes().to_vec();
            iv.extend(1i32.to_be_bytes());
            iv.extend(0i32.to_be_bytes());
            assert_eq!(
                decode(&Type::INTERVAL, &iv),
                FieldValue::Text("1 day 02:00:00".into())
            );
            let u = [
                0xa0, 0xee, 0xbc, 0x99, 0x9c, 0x0b, 0x4e, 0xf8, 0xbb, 0x6d, 0x6b, 0xb9, 0xbd, 0x38,
                0x0a, 0x11,
            ];
            #[cfg(not(feature = "db-datetime"))]
            assert_eq!(
                decode(&Type::UUID, &u),
                FieldValue::Text("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11".into())
            );
            #[cfg(feature = "db-datetime")]
            assert_eq!(
                decode(&Type::UUID, &u).display(),
                "a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11"
            );
            assert_eq!(
                decode(&Type::JSONB, b"\x01{\"b\": 1}"),
                FieldValue::Text("{\"b\": 1}".into())
            );
            assert_eq!(decode(&Type::BOOL, &[1]), FieldValue::Boolean(true));
            assert_eq!(
                decode(&Type::INT2, &(-2i16).to_be_bytes()),
                FieldValue::Integer(-2)
            );
            #[cfg(not(feature = "db-decimal"))]
            assert_eq!(
                decode(&Type::MONEY, &1234i64.to_be_bytes()),
                FieldValue::Float(12.34)
            );
            #[cfg(feature = "db-decimal")]
            assert_eq!(
                decode(&Type::MONEY, &1234i64.to_be_bytes()).display(),
                "12.34"
            );
            // int4[] {1,NULL,3}
            let mut a = Vec::new();
            for v in [1i32, 1, 23, 3, 1] {
                a.extend(v.to_be_bytes());
            }
            a.extend(4i32.to_be_bytes());
            a.extend(1i32.to_be_bytes());
            a.extend((-1i32).to_be_bytes());
            a.extend(4i32.to_be_bytes());
            a.extend(3i32.to_be_bytes());
            assert_eq!(
                decode(&Type::INT4_ARRAY, &a),
                FieldValue::Text("{1,NULL,3}".into())
            );
            assert_eq!(
                decode(&Type::INET, &[2, 32, 0, 4, 127, 0, 0, 1]),
                FieldValue::Text("127.0.0.1".into())
            );
            #[cfg(not(feature = "db-decimal"))]
            assert_eq!(kind_of(&Type::NUMERIC), FieldKind::Float);
            #[cfg(feature = "db-decimal")]
            assert_eq!(kind_of(&Type::NUMERIC), FieldKind::Decimal);
            #[cfg(not(feature = "db-datetime"))]
            assert_eq!(kind_of(&Type::TIMESTAMPTZ), FieldKind::Text);
            #[cfg(feature = "db-datetime")]
            assert_eq!(kind_of(&Type::TIMESTAMPTZ), FieldKind::Timestamp);
            assert_eq!(
                to_param(&FieldValue::Blob(vec![0, 255])).unwrap().0,
                "\\x00ff"
            );
            assert_eq!(to_param(&FieldValue::Boolean(false)).unwrap().0, "f");
            assert!(to_param(&FieldValue::Null).is_none());
        }

        fn f64s(v: &[f64]) -> Vec<u8> {
            v.iter().flat_map(|x| x.to_be_bytes()).collect()
        }

        /// `len` and the bytes of each item (`None`: `NULL`).
        fn items(v: &[Option<&[u8]>]) -> Vec<u8> {
            v.iter()
                .flat_map(|x| match x {
                    Some(b) => [&(b.len() as i32).to_be_bytes()[..], b].concat(),
                    None => (-1i32).to_be_bytes().to_vec(),
                })
                .collect()
        }

        fn shown(ty: &Type, raw: &[u8]) -> String {
            match decode(ty, raw) {
                FieldValue::Text(t) => t,
                other => panic!("{ty}: {other:?}"),
            }
        }

        #[test]
        fn a_real_is_shown_by_its_shortest_digits() {
            for (f, want) in [
                (0.1f32, 0.1f64),
                (-2.5, -2.5),
                (1e30, 1e30),
                (16_777_216.0, 16_777_216.0),
            ] {
                assert_eq!(
                    decode(&Type::FLOAT4, &f.to_be_bytes()),
                    FieldValue::Float(want)
                );
            }
            assert!(
                matches!(decode(&Type::FLOAT4, &f32::NAN.to_be_bytes()), FieldValue::Float(f) if f.is_nan())
            );
        }

        #[test]
        fn geometric_values_decode_to_their_text() {
            assert_eq!(shown(&Type::POINT, &f64s(&[1.0, -2.5])), "(1,-2.5)");
            assert_eq!(
                shown(&Type::LSEG, &f64s(&[1.0, 2.0, 3.0, 4.0])),
                "[(1,2),(3,4)]"
            );
            assert_eq!(
                shown(&Type::BOX, &f64s(&[3.0, 4.0, 1.0, 2.0])),
                "(3,4),(1,2)"
            );
            assert_eq!(shown(&Type::LINE, &f64s(&[1.0, -1.0, 0.0])), "{1,-1,0}");
            assert_eq!(shown(&Type::CIRCLE, &f64s(&[1.0, 2.0, 0.5])), "<(1,2),0.5>");
            assert_eq!(
                shown(&Type::POINT, &f64s(&[f64::INFINITY, f64::NAN])),
                "(Infinity,NaN)"
            );
            let two = [&2i32.to_be_bytes()[..], &f64s(&[0.0, 0.0, 1.0, 1.0])].concat();
            assert_eq!(shown(&Type::POLYGON, &two), "((0,0),(1,1))");
            assert_eq!(
                shown(&Type::PATH, &[&[1][..], &two].concat()),
                "((0,0),(1,1))"
            );
            assert_eq!(
                shown(&Type::PATH, &[&[0][..], &two].concat()),
                "[(0,0),(1,1)]"
            );
            // A value cut short stays its bytes.
            assert_eq!(
                decode(&Type::POINT, &f64s(&[1.0])),
                FieldValue::Blob(f64s(&[1.0]))
            );
            assert_eq!(
                decode(&Type::POLYGON, &i32::MAX.to_be_bytes()),
                FieldValue::Blob(i32::MAX.to_be_bytes().to_vec())
            );
        }

        #[test]
        fn mac_addresses_and_text_search_vectors_decode_to_their_text() {
            assert_eq!(
                shown(&Type::MACADDR, &[8, 0, 0x2b, 1, 2, 3]),
                "08:00:2b:01:02:03"
            );
            assert_eq!(
                shown(&Type::MACADDR8, &[8, 0, 0x2b, 0xff, 0xfe, 1, 2, 3]),
                "08:00:2b:ff:fe:01:02:03"
            );
            let mut v = 2i32.to_be_bytes().to_vec();
            v.extend(b"it's\0");
            v.extend(0u16.to_be_bytes());
            v.extend(b"rat\0");
            v.extend(2u16.to_be_bytes());
            v.extend((0xC000u16 | 3).to_be_bytes());
            v.extend(12u16.to_be_bytes());
            assert_eq!(shown(&Type::TS_VECTOR, &v), "'it''s' 'rat':3A,12");
            assert_eq!(shown(&Type::TS_VECTOR, &0i32.to_be_bytes()), "");
        }

        #[test]
        fn ranges_decode_to_their_text() {
            let r = |flags: u8, bounds: &[Option<&[u8]>]| [&[flags][..], &items(bounds)].concat();
            let (one, ten) = (1i32.to_be_bytes(), 10i32.to_be_bytes());
            let int = &Type::INT4_RANGE;
            assert_eq!(shown(int, &r(0x02, &[Some(&one), Some(&ten)])), "[1,10)");
            assert_eq!(shown(int, &r(0x04, &[Some(&one), Some(&ten)])), "(1,10]");
            assert_eq!(shown(int, &r(0x12, &[Some(&one)])), "[1,)");
            assert_eq!(shown(int, &r(0x08, &[Some(&ten)])), "(,10)");
            assert_eq!(shown(int, &r(0x18, &[])), "(,)");
            assert_eq!(shown(int, &r(0x01, &[])), "empty");
            let ts = 0i64.to_be_bytes();
            assert_eq!(
                shown(&Type::TS_RANGE, &r(0x12, &[Some(&ts)])),
                "[\"2000-01-01 00:00:00\",)"
            );
            let a = r(0x02, &[Some(&one), Some(&ten)]);
            let multi = [&2i32.to_be_bytes()[..], &items(&[Some(&a), Some(&a)])].concat();
            assert_eq!(shown(&Type::INT4MULTI_RANGE, &multi), "{[1,10),[1,10)}");
            assert_eq!(shown(&Type::INT4MULTI_RANGE, &0i32.to_be_bytes()), "{}");
            // In an array a range is quoted: it has a comma.
            let mut arr = Vec::new();
            for v in [1i32, 0, 3904, 1, 1] {
                arr.extend(v.to_be_bytes());
            }
            arr.extend(items(&[Some(&a)]));
            assert_eq!(shown(&Type::INT4_RANGE_ARRAY, &arr), "{\"[1,10)\"}");
            assert_eq!(
                decode(int, &[0x02, 0, 0]),
                FieldValue::Blob(vec![0x02, 0, 0])
            );
        }

        #[test]
        fn composites_decode_to_their_text() {
            let record = |v: &[(Type, Option<&[u8]>)]| {
                let mut out = (v.len() as i32).to_be_bytes().to_vec();
                for (t, b) in v {
                    out.extend(t.oid().to_be_bytes());
                    out.extend(items(&[*b]));
                }
                out
            };
            let raw = record(&[
                (Type::INT4, Some(&7i32.to_be_bytes())),
                (Type::TEXT, Some(b"a \"b\", c\\")),
                (Type::TEXT, None),
                (Type::TEXT, Some(b"")),
                (Type::BOOL, Some(&[1])),
                (Type::BYTEA, Some(&[0, 255])),
            ]);
            let want = r#"(7,"a ""b"", c\\",,"",t,"\\x00ff")"#;
            let pair = Type::new(
                "pair".into(),
                90_001,
                Kind::Composite(vec![]),
                "public".into(),
            );
            assert_eq!(shown(&pair, &raw), want);
            assert_eq!(shown(&Type::RECORD, &raw), want);
            assert_eq!(shown(&pair, &record(&[])), "()");
            assert_eq!(kind_of(&pair), FieldKind::Text);
        }

        #[test]
        fn boxes_in_an_array_are_parted_by_semicolons() {
            let b = f64s(&[1.0, 1.0, 0.0, 0.0]);
            let mut arr = Vec::new();
            for v in [1i32, 0, 603, 2, 1] {
                arr.extend(v.to_be_bytes());
            }
            arr.extend(items(&[Some(&b), Some(&b)]));
            assert_eq!(shown(&Type::BOX_ARRAY, &arr), "{(1,1),(0,0);(1,1),(0,0)}");
        }

        #[test]
        fn a_commit_the_server_turned_into_a_rollback_is_an_error() {
            let server = crate::db::fakepg::FakePg::start();
            let p = server.params("pg-commit");
            let run = |sql: &str| execute(&p, sql);
            for commit in ["COMMIT", "commit work;", "END"] {
                run("BEGIN TRANSACTION").unwrap();
                run("FAIL").unwrap_err();
                assert_eq!(run(commit).unwrap_err(), ROLLED_BACK, "{commit}");
                assert_eq!(run("SET x = 1"), Ok(0), "the transaction is over");
                // One whose statements all ran is committed.
                run("BEGIN TRANSACTION").unwrap();
                assert_eq!(run(commit), Ok(0), "{commit}");
            }
            assert!(commits(&head_words("-- keep it\n /* now */ Commit;")));
            assert!(commits(&head_words("PREPARE TRANSACTION 'a'")));
            for other in [
                "",
                "COMMIT PREPARED 'a'",
                "PREPARE q AS SELECT 1",
                "-- commit",
            ] {
                assert!(!commits(&head_words(other)), "{other}");
            }
            // A failure undone by a savepoint does not count.
            run("BEGIN; SAVEPOINT a").unwrap();
            run("FAIL").unwrap_err();
            assert_eq!(run("ROLLBACK TO SAVEPOINT a; COMMIT"), Ok(0));
            release("pg-commit");
        }

        #[test]
        fn a_connection_component_is_out_of_the_transaction_its_commit_lost() {
            use crate::db::transaction;
            let server = crate::db::fakepg::FakePg::start();
            let mut app = crate::app::App::headless();
            let id = component(&mut app, server.port);
            transaction::start_transaction(&mut app, id).unwrap();
            transaction::exec_sql(&mut app, id, "FAIL").unwrap_err();
            let e = transaction::commit(&mut app, id, false).unwrap_err();
            assert_eq!(e, ROLLED_BACK);
            assert_eq!(transaction::transaction_depth(&app, id), 0);
            // Retaining: the next transaction has begun all the same.
            transaction::start_transaction(&mut app, id).unwrap();
            transaction::exec_sql(&mut app, id, "FAIL").unwrap_err();
            transaction::commit(&mut app, id, true).unwrap_err();
            assert_eq!(transaction::transaction_depth(&app, id), 1);
            transaction::exec_sql(&mut app, id, "SET x = 1").unwrap();
            transaction::commit(&mut app, id, false).unwrap();
        }

        /// The statements a new connection ran (each is `connection: statement`).
        fn second(log: Vec<String>) -> Vec<String> {
            log.iter()
                .filter_map(|s| s.strip_prefix("2: "))
                .map(str::to_string)
                .collect()
        }

        #[test]
        fn a_lost_connection_is_opened_again_with_its_settings() {
            let server = crate::db::fakepg::FakePg::start();
            let p = server.params("pg-setup");
            let run = |sql: &str| execute(&p, sql);
            run("SET default_transaction_read_only = on").unwrap();
            run("SET search_path TO a; SET my.x = 1; SET my.y = 2").unwrap();
            run("set search_path = b").unwrap();
            run("SET SESSION my.x = 3").unwrap();
            run("RESET my.y").unwrap();
            // Undone with their transaction, or never the session's.
            run("BEGIN; SET my.z = 1; SET LOCAL my.l = 1").unwrap();
            run("ROLLBACK").unwrap();
            run("SET FAIL").unwrap_err();
            run("BEGIN; SET my.kept = 1; COMMIT").unwrap();
            run("HANGUP").unwrap_err();
            server.take_log();
            run("SELECT 1").unwrap();
            assert_eq!(
                second(server.take_log()),
                [
                    "SET default_transaction_read_only = on",
                    "set search_path = b",
                    "SET SESSION my.x = 3",
                    "SET my.kept = 1",
                    "SELECT 1"
                ]
            );
            assert!(crate::db::engine::reconnected("postgres", "pg-setup"));
            release("pg-setup");
        }

        #[test]
        fn a_lost_connection_whose_settings_fail_is_not_used() {
            let server = crate::db::fakepg::FakePg::start();
            let p = server.params("pg-setup-fails");
            execute(&p, "SET my.x = 1").unwrap();
            SESSIONS.with(|s| {
                let mut s = s.borrow_mut();
                s.get_mut("pg-setup-fails").unwrap().settings[0].statement = "SET FAIL".into();
            });
            execute(&p, "HANGUP").unwrap_err();
            for _ in 0..2 {
                let e = execute(&p, "SELECT 1").unwrap_err();
                assert!(e.contains("SET FAIL") && e.contains("syntax error"), "{e}");
            }
            release("pg-setup-fails");
        }

        #[test]
        fn a_transaction_lost_with_its_connection_fails_until_it_is_ended() {
            let server = crate::db::fakepg::FakePg::start();
            let p = server.params("pg-lost");
            let run = |sql: &str| execute(&p, sql);
            let query = || {
                let mut q = p.clone();
                q.push(("sql".into(), "SELECT 1".into()));
                open(&q).map(|_| ())
            };
            for (end, result) in [
                ("COMMIT", Err(LOST_TRANSACTION.to_string())),
                ("ROLLBACK", Ok(0)),
            ] {
                run("SET my.x = 1").unwrap();
                run("BEGIN TRANSACTION").unwrap();
                run("SET my.x = 2").unwrap();
                run("HANGUP").unwrap_err();
                server.take_log();
                for _ in 0..2 {
                    assert_eq!(
                        run("INSERT INTO t (id) VALUES (1)").unwrap_err(),
                        LOST_TRANSACTION
                    );
                    assert_eq!(query().unwrap_err(), LOST_TRANSACTION);
                }
                assert_eq!(run(end), result);
                run("SET my.after = 1").unwrap();
                query().unwrap();
                let log = server.take_log();
                assert!(!log.iter().any(|s| s.contains("INSERT")), "{log:?}");
                // As before the transaction.
                assert!(log.iter().any(|s| s.ends_with(": SET my.x = 1")), "{log:?}");
                assert!(!log.iter().any(|s| s.contains("my.x = 2")), "{log:?}");
            }
            release("pg-lost");
        }

        #[test]
        fn a_batch_that_fails_leaves_the_transaction_as_the_server_has_it() {
            let server = crate::db::fakepg::FakePg::start();
            let p = server.params("pg-batch");
            let open = || SESSIONS.with(|s| s.borrow()["pg-batch"].in_transaction);
            execute(&p, "BEGIN; FAIL").unwrap_err();
            assert!(open());
            execute(&p, "SET x = 1; COMMIT").unwrap_err();
            assert!(open(), "the COMMIT did not run");
            execute(&p, "ROLLBACK; FAIL").unwrap_err();
            assert!(!open());
            execute(&p, "BEGIN; COMMIT AND CHAIN").unwrap();
            assert!(open());
            release("pg-batch");
        }

        fn component(app: &mut crate::app::App, port: u16) -> ComponentId {
            let c = app.create::<crate::db::postgres::PostgreSQLConnection>(None);
            app[c].set_host_name("127.0.0.1");
            app[c].set_port(port);
            app[c].set_ssl_mode(crate::db::server::SslMode::Disable);
            c.id()
        }

        #[test]
        fn a_connection_component_is_out_of_a_transaction_it_lost() {
            use crate::db::transaction;
            let server = crate::db::fakepg::FakePg::start();
            let mut app = crate::app::App::headless();
            let id = component(&mut app, server.port);
            transaction::start_transaction(&mut app, id).unwrap();
            transaction::exec_sql(&mut app, id, "HANGUP").unwrap_err();
            let e = transaction::commit(&mut app, id, false).unwrap_err();
            assert_eq!(e, LOST_TRANSACTION);
            assert_eq!(transaction::transaction_depth(&app, id), 0);
            transaction::exec_sql(&mut app, id, "SELECT 1").unwrap();
        }

        #[cfg(feature = "db-reconnect")]
        #[test]
        fn auto_reconnect_keeps_the_settings_and_tells_of_the_lost_transaction() {
            use crate::db::transaction;
            let server = crate::db::fakepg::FakePg::start();
            let mut app = crate::app::App::headless();
            let id = component(&mut app, server.port);
            let events = Rc::new(RefCell::new(Vec::new()));
            let core = app
                .get_mut::<crate::db::postgres::PostgreSQLConnection>(id)
                .unwrap()
                .conn_mut();
            core.auto_reconnect = true;
            let (a, b) = (events.clone(), events.clone());
            core.on_lost.set(move |_, _, _| a.borrow_mut().push("lost"));
            core.on_restored
                .set(move |_, _, _| b.borrow_mut().push("restored"));
            transaction::exec_sql(&mut app, id, "SET my.x = 1").unwrap();
            // Lost by the statement itself: every new connection gets the setting.
            transaction::exec_sql(&mut app, id, "HANGUP").unwrap_err();
            transaction::exec_sql(&mut app, id, "SELECT 1").unwrap();
            let log = server.take_log();
            let last = log.last().unwrap().split(':').next().unwrap().to_string();
            assert_ne!(last, "1", "{log:?}");
            assert!(log.contains(&format!("{last}: SET my.x = 1")), "{log:?}");
            assert_eq!(events.borrow()[..2], ["lost", "restored"]);
            // In a transaction the statement fails, and the next one runs.
            transaction::start_transaction(&mut app, id).unwrap();
            let e = transaction::exec_sql(&mut app, id, "HANGUP").unwrap_err();
            assert_eq!(e, LOST_TRANSACTION);
            assert_eq!(transaction::transaction_depth(&app, id), 0);
            transaction::exec_sql(&mut app, id, "SELECT 1").unwrap();
        }
    }
}
