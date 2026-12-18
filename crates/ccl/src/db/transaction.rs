//! Connections, transactions and scripts: what `SQLiteConnection`,
//! `DuckDBConnection` and the server connections share ([`ConnectionCore`]: `Connected`,
//! `LoginPrompt`, `Params`, `StartTransaction`/`Commit`/`Rollback`,
//! `Before`/`AfterConnect`, `ExecSQL`, `ConnectionDefName`,
//! `ActiveStoredUsage`), `SQLTransaction` (Lazarus'
//! `TSQLTransaction`: a transaction object over a connection) and
//! `SQLScript` (statements run one after another).
//!
//! # Transactions (FireDAC's `TxOptions`)
//!
//! * [`start_transaction`] starts one; started again while one is active
//!   (`NestedTransactions`, on by default), it sets a savepoint, and the
//!   matching [`commit`] releases it, [`rollback`] rolls back to it (DuckDB
//!   has no savepoints: a nested start fails there).  [`transaction_depth`]
//!   says how deep.
//! * `TxIsolation` is the isolation level a top-level transaction starts
//!   with (`xiUnspecified`: the server's).
//! * `AutoCommit` (on by default): off, the connection is always in a
//!   transaction: one starts on connecting and after each commit or
//!   rollback.
//! * `CmdExecTimeout` (milliseconds; 0: none) limits each statement:
//!   PostgreSQL's `statement_timeout`, MySQL's `max_execution_time`
//!   (`SELECT`s), MariaDB's `max_statement_time`, ODBC's query timeout;
//!   SQLite waits that long for a locked database; DuckDB has none.
//! * A dataset's `UpdateTransaction` (an `SQLTransaction`) holds its
//!   writes: [`begin_write`] before writing starts it unless it is active,
//!   [`end_write`] commits it (or rolls it back) when it was started there.
//! * Errors are noted with their kind ([`super::errors`]): the
//!   connection's [`ConnectionCore::last_error`] and the thread's
//!   [`super::errors::last_error_kind`].
#![cfg_attr(
    not(any(
        feature = "db-classes",
        all(feature = "db-sqlite", feature = "db-csv", feature = "db-parquet", feature = "db-postgres", feature = "db-mysql", feature = "db-odbc")
    )),
    // What only an engine's classes use goes unused in a program without
    // them (the linker drops it): that is the point of gating them.
    allow(dead_code, unused_macros, unused_imports)
)]

use super::engine;
use crate::app::App;
use crate::component::{Component, ComponentBase, ComponentId};

/// What every connection has: its state, transaction and events.  A
/// connection component publishes it as its base.
#[derive(Debug)]
pub struct ConnectionCore {
    pub(crate) base: ComponentBase,
    /// Which open database is this connection's: the engine keeps it open
    /// for the connection's datasets and statements to share.
    pub(crate) key: String,
    /// `Connected` as set (connected on the next idle cycle).
    want_connected: bool,
    connected: bool,
    in_transaction: bool,
    /// The savepoints of the nested transactions, innermost last.
    savepoints: Vec<String>,
    /// `NestedTransactions` (FireDAC's `TxOptions.EnableNested`): a
    /// transaction started inside one sets a savepoint.
    pub nested_transactions: bool,
    /// `TxIsolation`: the isolation level a transaction starts with.
    pub isolation: TxIsolation,
    /// `AutoCommit`: off, the connection is always in a transaction.
    pub auto_commit: bool,
    /// `CmdExecTimeout`: the longest a statement may run, in
    /// milliseconds (0: no limit).
    pub cmd_exec_timeout: u32,
    /// The last error of the connection's statements and transactions.
    pub last_error: Option<super::errors::DbError>,
    /// `LoginPrompt`: at run time, a server connection asks for the user
    /// name and password before it connects (`db-login`; `OnLogin` can
    /// answer instead).
    pub login_prompt: bool,
    /// `OnLogin`: before the login prompt; set the values and `handled`
    /// to skip the prompt.
    #[cfg(feature = "db-login")]
    pub on_login: crate::event::Event<super::login::LoginArgs>,
    /// `AutoReconnect` (`db-reconnect`): a lost connection is opened
    /// again (`OnLost`, `OnRecover`, `OnRestored`).
    #[cfg(feature = "db-reconnect")]
    pub auto_reconnect: bool,
    /// `OnLost`: the connection to the server was lost.
    #[cfg(feature = "db-reconnect")]
    pub on_lost: crate::event::Event<()>,
    /// `OnRecover`: the connection is lost; the handler says what to do
    /// (`Action`: retry, fail or abort).
    #[cfg(feature = "db-reconnect")]
    pub on_recover: crate::event::Event<super::reconnect::RecoverArgs>,
    /// `OnRestored`: the connection is open again (a transaction it had
    /// was rolled back by the server).
    #[cfg(feature = "db-reconnect")]
    pub on_restored: crate::event::Event<()>,
    /// `Pooled` (`db-pool`): the connection takes its engine connection
    /// from the pool of its database and gives it back (see
    /// [`super::pool`]).  A definition's `Pooled = True` counts when this
    /// is off.
    #[cfg(feature = "db-pool")]
    pub pooled: bool,
    /// `PoolMaximumItems`: connections a pool holds (50).
    #[cfg(feature = "db-pool")]
    pub pool_maximum_items: u32,
    /// `PoolCleanupTimeout`: milliseconds between the looks for expired
    /// idle connections (30000).
    #[cfg(feature = "db-pool")]
    pub pool_cleanup_timeout: u32,
    /// `PoolExpireTimeout`: milliseconds an idle connection stays (60000).
    #[cfg(feature = "db-pool")]
    pub pool_expire_timeout: u32,
    /// `PoolWaitTimeout`: milliseconds a connect waits when the pool is
    /// full (30000).
    #[cfg(feature = "db-pool")]
    pub pool_wait_timeout: u32,
    /// `CmdExecMode` (`db-async`): how the connection's commands and its
    /// datasets' open run (see [`super::async_exec`]).
    #[cfg(feature = "db-async")]
    pub cmd_exec_mode: super::async_exec::CmdExecMode,
    /// `AfterExecute`: an asynchronous command finished.
    #[cfg(feature = "db-async")]
    pub after_execute: crate::event::Event<super::async_exec::ExecuteArgs>,
    /// `OnExecuteError`: an asynchronous command failed.
    #[cfg(feature = "db-async")]
    pub on_execute_error: crate::event::Event<super::async_exec::ExecuteErrorArgs>,
    /// `Params`: `name=value` lines for the engine.
    pub params: Vec<String>,
    /// `RowsAffected` of the last `ExecSQL`.
    pub rows_affected: usize,
    /// What runs now is one statement.
    single: bool,
    /// `ConnectionDefName`: the connection definition (see
    /// [`super::conndefs`]) whose parameters fill those not set.
    pub connection_def_name: String,
    /// `ActiveStoredUsage`: where a streamed `Connected = True` counts
    /// (FireDAC's; both by default).
    pub active_stored_usage: super::location::ActiveStoredUsage,
    pub before_connect: crate::event::Event<super::AbortArgs>,
    pub after_connect: crate::event::Event<()>,
    pub before_disconnect: crate::event::Event<super::AbortArgs>,
    pub after_disconnect: crate::event::Event<()>,
}

impl ConnectionCore {
    pub(crate) fn new(prefix: &str) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        ConnectionCore {
            base: ComponentBase::default(),
            key: format!("{prefix}{}", NEXT.fetch_add(1, Ordering::Relaxed)),
            want_connected: false,
            connected: false,
            in_transaction: false,
            savepoints: Vec::new(),
            nested_transactions: true,
            isolation: TxIsolation::Unspecified,
            auto_commit: true,
            cmd_exec_timeout: 0,
            last_error: None,
            login_prompt: false,
            #[cfg(feature = "db-login")]
            on_login: crate::event::Event::new(),
            #[cfg(feature = "db-reconnect")]
            auto_reconnect: false,
            #[cfg(feature = "db-reconnect")]
            on_lost: crate::event::Event::new(),
            #[cfg(feature = "db-reconnect")]
            on_recover: crate::event::Event::new(),
            #[cfg(feature = "db-reconnect")]
            on_restored: crate::event::Event::new(),
            #[cfg(feature = "db-pool")]
            pooled: false,
            #[cfg(feature = "db-pool")]
            pool_maximum_items: super::pool::DEFAULT_MAXIMUM_ITEMS,
            #[cfg(feature = "db-pool")]
            pool_cleanup_timeout: super::pool::DEFAULT_CLEANUP_TIMEOUT,
            #[cfg(feature = "db-pool")]
            pool_expire_timeout: super::pool::DEFAULT_EXPIRE_TIMEOUT,
            #[cfg(feature = "db-pool")]
            pool_wait_timeout: super::pool::DEFAULT_WAIT_TIMEOUT,
            #[cfg(feature = "db-async")]
            cmd_exec_mode: Default::default(),
            #[cfg(feature = "db-async")]
            after_execute: crate::event::Event::new(),
            #[cfg(feature = "db-async")]
            on_execute_error: crate::event::Event::new(),
            params: Vec::new(),
            rows_affected: 0,
            single: false,
            connection_def_name: String::new(),
            active_stored_usage: super::location::default_stored_usage(),
            before_connect: crate::event::Event::new(),
            after_connect: crate::event::Event::new(),
            before_disconnect: crate::event::Event::new(),
            after_disconnect: crate::event::Event::new(),
        }
    }
    /// `Connected`.
    pub fn connected(&self) -> bool {
        self.connected
    }
    /// `Connected := v`: (dis)connects on the next idle cycle, or now
    /// through [`connect`] / [`disconnect`].
    pub fn set_connected(&mut self, v: bool) {
        self.want_connected = v;
    }
    /// `InTransaction`.
    pub fn in_transaction(&self) -> bool {
        self.in_transaction
    }
    /// How many transactions are active: 0, 1, or more when nested
    /// (savepoints).
    pub fn transaction_depth(&self) -> usize {
        if self.in_transaction {
            1 + self.savepoints.len()
        } else {
            0
        }
    }
    /// The kind of [`ConnectionCore::last_error`] (`Other` without one).
    pub fn last_error_kind(&self) -> super::errors::DbErrorKind {
        self.last_error
            .as_ref()
            .map_or(super::errors::DbErrorKind::Other, |e| e.kind)
    }
    /// `CmdExecTimeout := ms` (the open connection is closed: the next
    /// use opens it with the limit).
    pub fn set_cmd_exec_timeout(&mut self, ms: u32, engine: &str) {
        self.cmd_exec_timeout = ms;
        engine::release(engine, &self.key);
    }
    /// What every engine gets besides the database: `cmd_timeout`
    /// (milliseconds) and `reconnect`, when set.
    pub(crate) fn engine_extras(&self) -> engine::Params {
        let mut p = Vec::new();
        if self.cmd_exec_timeout > 0 {
            p.push(("cmd_timeout".to_string(), self.cmd_exec_timeout.to_string()));
        }
        #[cfg(feature = "db-reconnect")]
        if self.auto_reconnect {
            p.push(("reconnect".to_string(), "1".to_string()));
        }
        #[cfg(feature = "db-pool")]
        p.extend(self.pool_params());
        p
    }
    /// What the engine needs to pool: `pool=1` and the pool's limits, when
    /// `Pooled` is on or the connection's definition says `Pooled = True`.
    /// A limit set on the component wins over the definition's
    /// (`PoolMaximumItems`, `PoolCleanupTimeout`, `PoolExpireTimeout`,
    /// `PoolWaitTimeout`), which wins over the default.
    #[cfg(feature = "db-pool")]
    pub(crate) fn pool_params(&self) -> engine::Params {
        let def = super::conndefs::definition(&self.connection_def_name, self.base.is_designing())
            .ok()
            .flatten();
        let truthy = |v: &str| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        };
        if !(self.pooled
            || def
                .as_ref()
                .and_then(|d| d.get("Pooled"))
                .is_some_and(truthy))
        {
            return Vec::new();
        }
        let limit = |own: u32, default: u32, key: &str| -> String {
            if own != default {
                return own.to_string();
            }
            def.as_ref()
                .and_then(|d| d.get(key))
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(default)
                .to_string()
        };
        vec![
            ("pool".to_string(), "1".to_string()),
            (
                "pool_max".to_string(),
                limit(
                    self.pool_maximum_items,
                    super::pool::DEFAULT_MAXIMUM_ITEMS,
                    "PoolMaximumItems",
                ),
            ),
            (
                "pool_cleanup".to_string(),
                limit(
                    self.pool_cleanup_timeout,
                    super::pool::DEFAULT_CLEANUP_TIMEOUT,
                    "PoolCleanupTimeout",
                ),
            ),
            (
                "pool_expire".to_string(),
                limit(
                    self.pool_expire_timeout,
                    super::pool::DEFAULT_EXPIRE_TIMEOUT,
                    "PoolExpireTimeout",
                ),
            ),
            (
                "pool_wait".to_string(),
                limit(
                    self.pool_wait_timeout,
                    super::pool::DEFAULT_WAIT_TIMEOUT,
                    "PoolWaitTimeout",
                ),
            ),
        ]
    }
    fn forget_transaction(&mut self) {
        self.in_transaction = false;
        self.savepoints.clear();
    }
    /// The connection was lost (`db-reconnect`): its transaction with it.
    #[cfg(feature = "db-reconnect")]
    pub(crate) fn forget_lost_transaction(&mut self) {
        self.forget_transaction();
    }
    pub(crate) fn wants_idle(&self) -> bool {
        // Not while it opens on a worker (`db-async`): nothing to do yet.
        #[cfg(feature = "db-async")]
        if self.base.try_id().is_some_and(super::async_exec::busy) {
            return false;
        }
        self.want_connected != self.connected
    }
    /// Streaming is done: a `Connected = True` that `ActiveStoredUsage`
    /// does not count now (designing or running) is dropped.
    pub(crate) fn loaded(&mut self) {
        if self.want_connected
            && !self.connected
            && !super::location::stored_active_counts(
                self.active_stored_usage,
                self.base.is_designing(),
            )
        {
            self.want_connected = false;
        }
    }
    /// `ConnectionDefName := v` (the open database is closed).
    pub fn set_connection_def_name(&mut self, v: impl Into<String>, engine: &str) {
        self.connection_def_name = v.into();
        engine::release(engine, &self.key);
    }
}

/// `ConnectionCore`'s published properties, with `extra` (the optional
/// features' ones).
macro_rules! core_published {
    ([$($extra:tt)*]) => {
        crate::published! {
            impl ConnectionCore {
                @base base;
                ConnectionDefName: Str { get(s) s.connection_def_name.clone(); set(s, v) s.connection_def_name = v; }
                ActiveStoredUsage: Set { get(s) s.active_stored_usage; set(s, v) s.active_stored_usage = v; }
                Connected: Bool { get(s) s.want_connected; set(s, v) s.set_connected(v); }
                LoginPrompt: Bool (login_prompt);
                Params: Strings { get(s) s.params.clone(); set(s, v) s.params = v; }
                NestedTransactions: Bool (nested_transactions);
                TxIsolation: Ident (isolation);
                AutoCommit: Bool (auto_commit);
                CmdExecTimeout: Int { get(s) s.cmd_exec_timeout; set(s, v) s.cmd_exec_timeout = v; }
                BeforeConnect: Event (before_connect);
                AfterConnect: Event (after_connect);
                BeforeDisconnect: Event (before_disconnect);
                AfterDisconnect: Event (after_disconnect);
                $($extra)*
            }
        }
    };
}

// The optional features add their properties one after the other: each
// `with_<feature>!` hands the list so far, and what the feature adds
// (nothing when it is off), to the next step.
#[cfg(feature = "db-login")]
macro_rules! with_login {
    ($next:ident, [$($acc:tt)*]) => { $next!([$($acc)* OnLogin: Event (on_login);]); };
}
#[cfg(not(feature = "db-login"))]
macro_rules! with_login {
    ($next:ident, [$($acc:tt)*]) => { $next!([$($acc)*]); };
}
#[cfg(feature = "db-reconnect")]
macro_rules! with_reconnect {
    ($next:ident, [$($acc:tt)*]) => {
        $next!([$($acc)* AutoReconnect: Bool (auto_reconnect); OnLost: Event (on_lost); OnRecover: Event (on_recover); OnRestored: Event (on_restored);]);
    };
}
#[cfg(not(feature = "db-reconnect"))]
macro_rules! with_reconnect {
    ($next:ident, [$($acc:tt)*]) => { $next!([$($acc)*]); };
}
#[cfg(feature = "db-pool")]
macro_rules! with_pool {
    ($next:ident, [$($acc:tt)*]) => {
        $next!([$($acc)* Pooled: Bool (pooled); PoolMaximumItems: Int { get(s) s.pool_maximum_items; set(s, v) s.pool_maximum_items = v; } PoolCleanupTimeout: Int { get(s) s.pool_cleanup_timeout; set(s, v) s.pool_cleanup_timeout = v; } PoolExpireTimeout: Int { get(s) s.pool_expire_timeout; set(s, v) s.pool_expire_timeout = v; } PoolWaitTimeout: Int { get(s) s.pool_wait_timeout; set(s, v) s.pool_wait_timeout = v; }]);
    };
}
#[cfg(not(feature = "db-pool"))]
macro_rules! with_pool {
    ($next:ident, [$($acc:tt)*]) => { $next!([$($acc)*]); };
}
#[cfg(feature = "db-async")]
macro_rules! with_async {
    ($next:ident, [$($acc:tt)*]) => {
        $next!([$($acc)* CmdExecMode: Ident (cmd_exec_mode); AfterExecute: Event (after_execute); OnExecuteError: Event (on_execute_error);]);
    };
}
#[cfg(not(feature = "db-async"))]
macro_rules! with_async {
    ($next:ident, [$($acc:tt)*]) => { $next!([$($acc)*]); };
}
macro_rules! step_reconnect {
    ([$($acc:tt)*]) => { with_reconnect!(step_pool, [$($acc)*]); };
}
macro_rules! step_pool {
    ([$($acc:tt)*]) => { with_pool!(step_async, [$($acc)*]); };
}
macro_rules! step_async {
    ([$($acc:tt)*]) => { with_async!(core_published, [$($acc)*]); };
}
with_login!(step_reconnect, []);

crate::ccl_enum! {
    /// `TxIsolation`: how much a transaction sees of the others (FireDAC's
    /// `TFDTxIsolation`).
    pub enum TxIsolation {
        /// The server's default.
        Unspecified => "xiUnspecified",
        /// Read uncommitted.
        DirtyRead => "xiDirtyRead",
        ReadCommitted => "xiReadCommitted",
        RepeatableRead => "xiRepeatableRead",
        /// Snapshot isolation (PostgreSQL and MySQL: repeatable read).
        Snapshot => "xiSnapshot",
        Serializable => "xiSerializable",
    }
}

/// The statements that start a top-level transaction on `engine` with
/// isolation `iso`.
pub fn begin_statements(engine: &str, iso: TxIsolation) -> Vec<String> {
    let level = |snapshot: &str| match iso {
        TxIsolation::Unspecified => None,
        TxIsolation::DirtyRead => Some("READ UNCOMMITTED".to_string()),
        TxIsolation::ReadCommitted => Some("READ COMMITTED".to_string()),
        TxIsolation::RepeatableRead => Some("REPEATABLE READ".to_string()),
        TxIsolation::Snapshot => Some(snapshot.to_string()),
        TxIsolation::Serializable => Some("SERIALIZABLE".to_string()),
    };
    let begin = "BEGIN TRANSACTION".to_string();
    match engine {
        // `BEGIN` takes the level.
        "postgres" => match level("REPEATABLE READ") {
            Some(l) => vec![format!("BEGIN TRANSACTION ISOLATION LEVEL {l}")],
            None => vec![begin],
        },
        // The level is set for the next transaction, before it starts.
        "mysql" => level("REPEATABLE READ")
            .map(|l| format!("SET TRANSACTION ISOLATION LEVEL {l}"))
            .into_iter()
            .chain([begin])
            .collect(),
        "odbc" => level("SNAPSHOT")
            .map(|l| format!("SET TRANSACTION ISOLATION LEVEL {l}"))
            .into_iter()
            .chain([begin])
            .collect(),
        // SQLite is serializable; only reading uncommitted data (with a
        // shared cache) is a choice.  DuckDB: snapshot isolation.
        "sqlite" if iso != TxIsolation::Unspecified => vec![
            format!(
                "PRAGMA read_uncommitted = {}",
                (iso == TxIsolation::DirtyRead) as u8
            ),
            begin,
        ],
        _ => vec![begin],
    }
}

/// A connection component (`SQLiteConnection`, `DuckDBConnection`,
/// `PostgreSQLConnection`, `MySQLConnection`, `ODBCConnection`).
pub trait Connection: Component {
    fn connection(&self) -> &ConnectionCore;
    fn connection_mut(&mut self) -> &mut ConnectionCore;
    /// Its engine (`sqlite`, `duckdb`, `postgres`, `mysql`, `odbc`).
    fn engine(&self) -> &'static str;
    /// What the engine needs to reach the database (its definition's and
    /// location's parameters resolved; an error names what failed).
    fn engine_params(&self) -> Result<engine::Params, String>;
    /// Before connecting at run time: a file connection's
    /// `LocationPrompt` asks for the file.
    fn prepare(&mut self, _app: &mut App) {}
    /// The user name the login prompt proposes (servers).
    #[cfg(feature = "db-login")]
    fn login_user(&self) -> Option<String> {
        None
    }
    /// The login prompt's answer (servers).
    #[cfg(feature = "db-login")]
    fn set_login(&mut self, _user: &str, _password: &str) {}
}

/// Runs connection `id`'s [`Connection::prepare`] (its location prompt).
pub(crate) fn prepare_connection(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_connection(app, id, |app, c| {
        c.prepare(app);
        Ok(())
    })
}

/// `$c` (a component) as a connection: each connection class that is
/// compiled in (its engine's feature, or `db-classes`) is tried, and the
/// first that matches is downcast with `$down` and `$conv`.
macro_rules! each_connection {
    ($c:ident, $down:ident, $conv:expr) => {{
        #[cfg(any(feature = "db-sqlite", feature = "db-classes"))]
        each_connection!(@one $c, $down, $conv, super::sqlite::SQLiteConnection);
        #[cfg(any(feature = "db-postgres", feature = "db-classes"))]
        each_connection!(@one $c, $down, $conv, super::postgres::PostgreSQLConnection);
        #[cfg(any(feature = "db-mysql", feature = "db-classes"))]
        each_connection!(@one $c, $down, $conv, super::mysql::MySQLConnection);
        #[cfg(any(feature = "db-odbc", feature = "db-classes"))]
        each_connection!(@one $c, $down, $conv, super::odbc::ODBCConnection);
        // (No engine's classes at all: not a connection.)
        let _ = &$c;
        None
    }};
    (@one $c:ident, $down:ident, $conv:expr, $t:ty) => {
        if $c.downcast_ref::<$t>().is_some() {
            return $c.$down::<$t>().map($conv);
        }
    };
}

/// The connection component `id`, if it is one.
pub fn connection(app: &App, id: ComponentId) -> Option<&dyn Connection> {
    let c = app.get_dyn(id)?;
    each_connection!(c, downcast_ref, |c| c as &dyn Connection)
}

fn connection_mut(c: &mut dyn Component) -> Option<&mut dyn Connection> {
    each_connection!(c, downcast_mut, |c| c as &mut dyn Connection)
}

/// Runs `f` on connection `id`, taken out of `app`.
pub(super) fn with_connection<R>(
    app: &mut App,
    id: ComponentId,
    f: impl FnOnce(&mut App, &mut dyn Connection) -> Result<R, String>,
) -> Result<R, String> {
    app.with_taken(id, |app, c| match connection_mut(c) {
        Some(c) => f(app, c),
        None => Err("not a connection".to_string()),
    })
    .unwrap_or_else(|| Err("the connection is busy".into()))
}

/// Opens connection `c` (`Connected := True`) with its events.
pub fn open_connection(app: &mut App, c: &mut dyn Connection) -> Result<(), String> {
    if c.connection().connected {
        return Ok(());
    }
    // Opening on a worker already (`db-async`): it ends by itself.
    #[cfg(feature = "db-async")]
    if c.connection()
        .base
        .try_id()
        .is_some_and(super::async_exec::busy)
    {
        return Ok(());
    }
    let mut a = super::AbortArgs::default();
    crate::fire!(
        c.connection_mut().before_connect,
        app,
        c.as_component_mut(),
        &mut a
    );
    if a.abort {
        c.connection_mut().want_connected = false;
        return Err(super::ABORTED.into());
    }
    c.prepare(app);
    #[cfg(feature = "db-login")]
    if let Err(e) = super::login::login(app, c) {
        c.connection_mut().want_connected = false;
        return Err(e);
    }
    // An asynchronous `CmdExecMode`: a worker opens the connection (the
    // rest of this function runs when it is done).
    #[cfg(feature = "db-async")]
    if super::async_exec::connect_hook(app, c)? {
        return Ok(());
    }
    // An empty statement opens the database (and checks it can be).
    run_raw(c, "")?;
    connected(app, c)
}

/// The connection is open: `Connected`, a transaction when `AutoCommit` is
/// off, `AfterConnect`.
pub(crate) fn connected(app: &mut App, c: &mut dyn Connection) -> Result<(), String> {
    let core = c.connection_mut();
    (core.connected, core.want_connected) = (true, true);
    core.forget_transaction();
    // `AutoCommit` off: always in a transaction.
    if !c.connection().auto_commit {
        begin_top(c)?;
    }
    crate::fire!(
        c.connection_mut().after_connect,
        app,
        c.as_component_mut(),
        &mut ()
    );
    Ok(())
}

/// Runs `sql` on `c`'s database, its error noted (the connection's and
/// the thread's last error).
pub(crate) fn run_raw(c: &mut dyn Connection, sql: &str) -> Result<usize, String> {
    let r = c.engine_params().and_then(|mut p| {
        if c.connection().single {
            p.push(("single".into(), "1".into()));
        }
        engine::execute(c.engine(), &p, sql)
    });
    if let Err(e) = &r {
        super::errors::note(e);
        c.connection_mut().last_error = Some(super::errors::DbError::new(e));
        if e == LOST_TRANSACTION {
            c.connection_mut().forget_transaction();
            // The engine refuses everything until it hears that the transaction is over.
            if let Ok(p) = c.engine_params() {
                let _ = engine::execute(c.engine(), &p, "ROLLBACK");
            }
        }
    }
    r
}

/// Runs `sql` on connected `c`: with `AutoReconnect` (`db-reconnect`), a
/// lost connection is opened again first or after the failure.
fn run(app: &mut App, c: &mut dyn Connection, sql: &str) -> Result<usize, String> {
    #[cfg(feature = "db-reconnect")]
    if c.connection().auto_reconnect {
        return super::reconnect::run(app, c, sql);
    }
    let _ = app;
    run_raw(c, sql)
}

/// Why a `Commit` failed although the server took it: PostgreSQL answers the `COMMIT` of a
/// transaction that has a failed statement with a rollback.  The transaction is over.
pub const ROLLED_BACK: &str = "nothing was committed: a statement of the transaction had failed, so the server rolled all of it back";

/// Why a statement did not run: the connection was lost inside a
/// transaction.
pub const LOST_TRANSACTION: &str = "the connection to the server was lost and opened again: its transaction was rolled back by the server";

/// Starts a top-level transaction on `c` (with its isolation level).
fn begin_top(c: &mut dyn Connection) -> Result<(), String> {
    for sql in begin_statements(c.engine(), c.connection().isolation) {
        run_raw(c, &sql)?;
    }
    c.connection_mut().in_transaction = true;
    Ok(())
}

/// Closes connection `c` (`Connected := False`) with its events.
pub fn close_connection(app: &mut App, c: &mut dyn Connection) -> Result<(), String> {
    // `Connected := False` while a worker still opens it: given up.
    #[cfg(feature = "db-async")]
    if let Some(id) = c.connection().base.try_id()
        && super::async_exec::abort_job(app, id)
    {
        c.connection_mut().want_connected = false;
    }
    if !c.connection().connected {
        return Ok(());
    }
    let mut a = super::AbortArgs::default();
    crate::fire!(
        c.connection_mut().before_disconnect,
        app,
        c.as_component_mut(),
        &mut a
    );
    if a.abort {
        c.connection_mut().want_connected = true;
        return Err(super::ABORTED.into());
    }
    engine::release(c.engine(), &c.connection().key);
    let core = c.connection_mut();
    (core.connected, core.want_connected) = (false, false);
    core.forget_transaction();
    crate::fire!(
        c.connection_mut().after_disconnect,
        app,
        c.as_component_mut(),
        &mut ()
    );
    Ok(())
}

/// `Connected` as set, on idle.
pub(crate) fn sync_connected(app: &mut App, c: &mut dyn Connection) {
    let r = if c.connection().want_connected {
        open_connection(app, c)
    } else {
        close_connection(app, c)
    };
    if let Err(e) = r {
        let core = c.connection_mut();
        core.want_connected = core.connected;
        if e != super::ABORTED {
            app.handle_exception(format!("could not connect: {e}"));
        }
    }
}

/// `Connected := True` now.
pub fn connect(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_connection(app, id, open_connection)
}

/// `Connected := False` now.
pub fn disconnect(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_connection(app, id, close_connection)
}

/// `ExecSQL` / `ExecuteDirect` on connection `id`: the rows changed.
pub fn exec_sql(app: &mut App, id: ComponentId, sql: &str) -> Result<usize, String> {
    with_connection(app, id, |app, c| {
        open_connection(app, c)?;
        let n = run(app, c, sql)?;
        c.connection_mut().rows_affected = n;
        Ok(n)
    })
}

/// [`exec_sql`] of one statement: no engine splits it again.
fn exec_single(app: &mut App, id: ComponentId, sql: &str) -> Result<usize, String> {
    with_connection(app, id, |app, c| {
        open_connection(app, c)?;
        c.connection_mut().single = true;
        let r = run(app, c, sql);
        c.connection_mut().single = false;
        c.connection_mut().rows_affected = r.clone()?;
        r
    })
}

/// `StartTransaction`: a transaction, or (one being active, with
/// `NestedTransactions`) a savepoint in it.
pub fn start_transaction(app: &mut App, id: ComponentId) -> Result<(), String> {
    with_connection(app, id, |app, c| {
        if c.connection().in_transaction {
            if !c.connection().nested_transactions {
                return Err("a transaction is already active".into());
            }
            let name = format!("ccl_sp{}", c.connection().savepoints.len() + 1);
            run(app, c, &format!("SAVEPOINT {name}"))?;
            c.connection_mut().savepoints.push(name);
            return Ok(());
        }
        open_connection(app, c)?;
        // `AutoCommit` off: connecting started one already.
        if c.connection().in_transaction {
            return Ok(());
        }
        for sql in begin_statements(c.engine(), c.connection().isolation) {
            run(app, c, &sql)?;
        }
        c.connection_mut().in_transaction = true;
        Ok(())
    })
}

/// How many transactions connection `id` has active (0: none; more than
/// one: nested).
pub fn transaction_depth(app: &App, id: ComponentId) -> usize {
    connection(app, id).map_or(0, |c| c.connection().transaction_depth())
}

/// `Commit` (`retaining`: `CommitRetaining`, a new transaction starts):
/// the innermost transaction (a nested one's savepoint is released).
pub fn commit(app: &mut App, id: ComponentId, retaining: bool) -> Result<(), String> {
    end(app, id, true, retaining)
}

/// `Rollback` (`retaining`: `RollbackRetaining`): the innermost
/// transaction (a nested one rolls back to its savepoint).
pub fn rollback(app: &mut App, id: ComponentId, retaining: bool) -> Result<(), String> {
    end(app, id, false, retaining)
}

fn end(app: &mut App, id: ComponentId, commit: bool, retaining: bool) -> Result<(), String> {
    with_connection(app, id, |app, c| {
        if !c.connection().in_transaction {
            return Err("no transaction is active".into());
        }
        if let Some(sp) = c.connection_mut().savepoints.pop() {
            let r = if commit {
                run(app, c, &format!("RELEASE SAVEPOINT {sp}"))
            } else {
                run(app, c, &format!("ROLLBACK TO SAVEPOINT {sp}"))
                    .and_then(|_| run(app, c, &format!("RELEASE SAVEPOINT {sp}")))
            };
            if let Err(e) = r {
                c.connection_mut().savepoints.push(sp);
                return Err(e);
            }
            if retaining {
                run(app, c, &format!("SAVEPOINT {sp}"))?;
                c.connection_mut().savepoints.push(sp);
            }
            return Ok(());
        }
        let r = run(app, c, if commit { "COMMIT" } else { "ROLLBACK" });
        if r.as_ref().is_err_and(|e| e != ROLLED_BACK) {
            return r.map(|_| ());
        }
        c.connection_mut().in_transaction = false;
        if retaining || !c.connection().auto_commit {
            for sql in begin_statements(c.engine(), c.connection().isolation) {
                run(app, c, &sql)?;
            }
            c.connection_mut().in_transaction = true;
        }
        r.map(|_| ())
    })
}

/// Before a dataset writes (posts, deletes, applies its updates) with
/// `UpdateTransaction` `tx` (an `SQLTransaction`): starts it unless it is
/// active.  The connection when it was started here, for [`end_write`].
pub fn begin_write(app: &mut App, tx: Option<ComponentId>) -> Result<Option<ComponentId>, String> {
    let Some(db) = tx
        .and_then(|t| app.get::<SQLTransaction>(t))
        .and_then(|t| t.data_base)
    else {
        return Ok(None);
    };
    if connection(app, db).is_some_and(|c| c.connection().in_transaction()) {
        return Ok(None);
    }
    start_transaction(app, db)?;
    Ok(Some(db))
}

/// After a dataset's write: the transaction [`begin_write`] started is
/// committed (`ok`) or rolled back.
pub fn end_write(app: &mut App, started: Option<ComponentId>, ok: bool) -> Result<(), String> {
    match started {
        // A failed commit (a deferred constraint) leaves the transaction
        // open on some engines: it is rolled back, as the dataset is.
        Some(db) if ok => commit(app, db, false).inspect_err(|_| {
            let _ = rollback(app, db, false);
        }),
        Some(db) => rollback(app, db, false),
        None => Ok(()),
    }
}

/// Declares the shared part of a connection component: `Component` with
/// the idle (dis)connect, and [`Connection`].
macro_rules! connection_component {
    ($name:ident, $engine:literal) => {
        $crate::db::transaction::connection_component!(@impl $name, $engine, |_s: &mut $name, _app: &mut $crate::app::App| {}, {});
    };
    // A server: `UserName` and `Password` (fields `user_name`, a
    // `String`, and `password`, set by `set_password`) for the login
    // prompt.
    ($name:ident, $engine:literal, server) => {
        $crate::db::transaction::connection_component!(@impl $name, $engine, |_s: &mut $name, _app: &mut $crate::app::App| {}, {
            #[cfg(feature = "db-login")]
            fn login_user(&self) -> Option<String> {
                Some(self.user_name.clone())
            }
            #[cfg(feature = "db-login")]
            fn set_login(&mut self, user: &str, password: &str) {
                self.user_name = user.to_string();
                self.password = $crate::db::server::Secret::new(password);
                $crate::db::engine::release($engine, &self.conn.key);
            }
        });
    };
    // A file database: `DatabaseLocation` and `LocationPrompt` (field
    // `location`, a `FileLocation`).
    ($name:ident, $engine:literal, file) => {
        $crate::db::transaction::connection_component!(@impl $name, $engine, |s: &mut $name, app: &mut $crate::app::App| {
            if s.conn.base.is_designing() || s.location.prompt == $crate::db::location::LocationPrompt::Never {
                return;
            }
            let key = s.conn.base.name().to_string();
            let file = s.params().ok().and_then(|p| p.into_iter().find(|(k, _)| k == "database").map(|(_, v)| v)).unwrap_or_default();
            $crate::db::location::prompt(app, &key, &mut s.location, &file);
            $crate::db::engine::release($engine, &s.conn.key);
        }, {});
        impl $name {
            /// `DatabaseLocation`: where the database is at run time (a path
            /// with `$(AppDir)`, `$(AppData)`, ... placeholders).
            pub fn set_database_location(&mut self, v: impl Into<String>) {
                self.location.location = v.into();
                self.location.reset();
                $crate::db::engine::release($engine, &self.conn.key);
            }
            /// `LocationPrompt`.
            pub fn set_location_prompt(&mut self, v: $crate::db::location::LocationPrompt) {
                self.location.prompt = v;
                self.location.reset();
                if v != $crate::db::location::LocationPrompt::Never && let Some(id) = self.conn.base.try_id() {
                    $crate::db::location::register_prompt(id);
                }
            }
            /// `DatabaseLocation`, `LocationPrompt` and this run's choice.
            pub fn location(&self) -> &$crate::db::location::FileLocation {
                &self.location
            }
        }
    };
    (@impl $name:ident, $engine:literal, $prepare:expr, { $($login:tt)* }) => {
        impl $crate::component::Component for $name {
            fn wants_idle(&self) -> bool {
                self.conn.wants_idle()
            }
            fn idle(&mut self, app: &mut $crate::app::App) {
                $crate::db::transaction::sync_connected(app, self);
            }
            fn loaded(&mut self, _app: &mut $crate::app::App) {
                self.conn.loaded();
            }
        }
        impl $crate::db::transaction::Connection for $name {
            fn connection(&self) -> &$crate::db::transaction::ConnectionCore {
                &self.conn
            }
            fn connection_mut(&mut self) -> &mut $crate::db::transaction::ConnectionCore {
                &mut self.conn
            }
            fn engine(&self) -> &'static str {
                $engine
            }
            fn engine_params(&self) -> Result<$crate::db::engine::Params, String> {
                self.params()
            }
            fn prepare(&mut self, app: &mut $crate::app::App) {
                let f = $prepare;
                f(self, app);
            }
            $($login)*
        }
        impl Drop for $name {
            fn drop(&mut self) {
                $crate::db::engine::release($engine, &self.conn.key);
            }
        }
        impl $name {
            /// `Connected`, `InTransaction`, `Params`, ... (see
            /// [`ConnectionCore`]($crate::db::transaction::ConnectionCore)).
            pub fn conn(&self) -> &$crate::db::transaction::ConnectionCore {
                &self.conn
            }
            pub fn conn_mut(&mut self) -> &mut $crate::db::transaction::ConnectionCore {
                &mut self.conn
            }
        }
    };
}
pub(crate) use connection_component;

// ---------------------------------------------------------------------------
// SQLTransaction
// ---------------------------------------------------------------------------

crate::ccl_enum! {
    /// What a transaction does when it is closed while active.
    pub enum TransactionAction {
        None => "caNone",
        Commit => "caCommit",
        Rollback => "caRollback",
    }
}

/// `SQLTransaction`: a transaction over a connection (`DataBase`).
/// `Active := True` starts it; `Commit` and `Rollback` end it.
#[derive(Debug)]
pub struct SQLTransaction {
    pub(crate) base: ComponentBase,
    /// `DataBase`: the connection.
    pub data_base: Option<ComponentId>,
    want_active: bool,
    /// `Active = True` streamed in: started on the next idle cycle.
    pending: bool,
    /// `Action`: what closing an active transaction does.
    pub action: TransactionAction,
}

impl Default for SQLTransaction {
    fn default() -> Self {
        SQLTransaction {
            base: ComponentBase::default(),
            data_base: None,
            want_active: false,
            pending: false,
            action: TransactionAction::Rollback,
        }
    }
}

impl SQLTransaction {
    fn db(&self) -> Result<ComponentId, String> {
        self.data_base
            .ok_or_else(|| "DataBase is not set".to_string())
    }
    /// `Active`: whether the connection has a transaction.
    pub fn active(&self, app: &App) -> bool {
        self.data_base
            .and_then(|d| connection(app, d))
            .is_some_and(|c| c.connection().in_transaction())
    }
    /// `StartTransaction`.
    pub fn start_transaction(&mut self, app: &mut App) -> Result<(), String> {
        self.want_active = true;
        start_transaction(app, self.db()?)
    }
    /// `Commit`.
    pub fn commit(&mut self, app: &mut App) -> Result<(), String> {
        self.want_active = false;
        commit(app, self.db()?, false)
    }
    /// `CommitRetaining`: commits and goes on in a new transaction.
    pub fn commit_retaining(&mut self, app: &mut App) -> Result<(), String> {
        commit(app, self.db()?, true)
    }
    /// `Rollback`.
    pub fn rollback(&mut self, app: &mut App) -> Result<(), String> {
        self.want_active = false;
        rollback(app, self.db()?, false)
    }
    /// `RollbackRetaining`.
    pub fn rollback_retaining(&mut self, app: &mut App) -> Result<(), String> {
        rollback(app, self.db()?, true)
    }
}

crate::impl_component!(SQLTransaction, class = "SQLTransaction", base = base);

impl Component for SQLTransaction {
    fn wants_idle(&self) -> bool {
        self.pending && self.data_base.is_some()
    }
    fn idle(&mut self, app: &mut App) {
        // `Active = True` in the form: started once the connection is there.
        if !self.active(app)
            && let Some(db) = self.data_base
            && let Err(e) = start_transaction(app, db)
        {
            app.handle_exception(format!("could not start the transaction: {e}"));
        }
        self.pending = false;
    }
    fn before_destruction(&mut self, app: &mut App) {
        if self.active(app)
            && let Some(db) = self.data_base
        {
            let _ = match self.action {
                TransactionAction::Commit => commit(app, db, false),
                TransactionAction::Rollback => rollback(app, db, false),
                TransactionAction::None => Ok(()),
            };
        }
    }
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.data_base == Some(component) {
            self.data_base = None;
        }
    }
}

crate::published! {
    impl SQLTransaction {
        @base base;
        DataBase: Ref { get(s) s.data_base; set(s, v) s.data_base = v; }
        Active: Bool { get(s) s.want_active; set(s, v) { s.want_active = v; s.pending = v; }; }
        Action: Ident (action);
    }
}

// ---------------------------------------------------------------------------
// SQLScript
// ---------------------------------------------------------------------------

/// `SQLScript`: statements separated by `Terminator`, run one after
/// another on `DataBase` (in a transaction with `UseTransaction`).
#[derive(Debug)]
pub struct SQLScript {
    pub(crate) base: ComponentBase,
    /// `DataBase`: the connection.
    pub data_base: Option<ComponentId>,
    /// `Script`: the statements' lines.
    pub script: Vec<String>,
    /// `Terminator` (`;`).
    pub terminator: String,
    /// `UseTransaction`: all or nothing.
    pub use_transaction: bool,
    /// `OnException`: a statement failed (its message).
    pub on_exception: crate::event::Event<String>,
}

impl Default for SQLScript {
    fn default() -> Self {
        SQLScript {
            base: ComponentBase::default(),
            data_base: None,
            script: Vec::new(),
            terminator: ";".into(),
            use_transaction: false,
            on_exception: crate::event::Event::new(),
        }
    }
}

impl SQLScript {
    /// The statements of the script.
    pub fn statements(&self) -> Vec<String> {
        split_statements(&self.script.join("\n"), &self.terminator)
    }
    /// `Execute`: runs every statement; the rows they changed.
    pub fn execute(&mut self, app: &mut App) -> Result<usize, String> {
        let db = self.data_base.ok_or("DataBase is not set")?;
        let own = self.use_transaction
            && !connection(app, db).is_some_and(|c| c.connection().in_transaction());
        if own {
            start_transaction(app, db)?;
        }
        let mut total = 0;
        for s in self.statements() {
            match exec_single(app, db, &s) {
                Ok(n) => total += n,
                Err(e) => {
                    let mut m = e.clone();
                    crate::fire!(self.on_exception, app, self, &mut m);
                    if own {
                        let _ = rollback(app, db, false);
                    }
                    return Err(e);
                }
            }
        }
        if own {
            commit(app, db, false)?;
        }
        Ok(total)
    }
}

/// `sql` split at `terminator` outside quotes, comments and dollar quotes, and, when it is `;`,
/// outside the `BEGIN ... END` bodies of triggers and routines (statements of comments only are
/// dropped).
pub fn split_statements(sql: &str, terminator: &str) -> Vec<String> {
    let term = if terminator.is_empty() {
        ";"
    } else {
        terminator
    };
    let (mut out, mut cur, mut code) = (Vec::new(), String::new(), false);
    let mut body = Body::default();
    let mut before = ' ';
    let mut rest = sql;
    while let Some(ch) = rest.chars().next() {
        let in_name = is_name(before);
        let (len, is_code) = match ch {
            '\'' | '"' | '`' => (rest[1..].find(ch).map_or(rest.len(), |n| n + 2), true),
            '-' if rest.starts_with("--") => {
                rest = &rest[rest.find('\n').unwrap_or(rest.len())..];
                before = ' ';
                continue;
            }
            // MySQL runs what is in `/*! ... */`.
            '/' if rest.starts_with("/*") => (
                rest.find("*/").map_or(rest.len(), |n| n + 2),
                rest.starts_with("/*!"),
            ),
            _ if body.depth == 0 && rest.starts_with(term) => {
                if code {
                    out.push(cur.trim().to_string());
                }
                cur.clear();
                (code, body, before) = (false, Body::default(), ' ');
                rest = &rest[term.len()..];
                continue;
            }
            '$' if !in_name => (dollar_quoted(rest).unwrap_or(1), true),
            _ if term == ";" && is_name(ch) && !in_name => {
                let word = name_at(rest);
                // Not a part of `new.begin` or `@end`.
                if !matches!(before, '.' | '@' | ':') {
                    body.word(word, &rest[word.len()..]);
                }
                (word.len(), true)
            }
            '(' => {
                body.named = true;
                (1, true)
            }
            _ => (ch.len_utf8(), !ch.is_whitespace()),
        };
        code |= is_code;
        cur.push_str(&rest[..len]);
        before = rest[..len].chars().next_back().unwrap_or(' ');
        rest = &rest[len..];
    }
    if code {
        out.push(cur.trim().to_string());
    }
    out
}

fn is_name(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '$')
}

/// The name `s` begins with.
fn name_at(s: &str) -> &str {
    &s[..s.find(|c| !is_name(c)).unwrap_or(s.len())]
}

/// The length of the dollar quote (`$$ ... $$`, `$tag$ ... $tag$`) `s` begins with, if it is one.
fn dollar_quoted(s: &str) -> Option<usize> {
    let tag = &s[..s[1..].find('$')? + 2];
    let name = &tag[1..tag.len() - 1];
    if name.starts_with(|c: char| c.is_ascii_digit())
        || name.contains(|c: char| !(c.is_alphanumeric() || c == '_'))
    {
        return None;
    }
    s[tag.len()..].find(tag).map(|n| n + 2 * tag.len())
}

/// The first word of `s` after blanks and comments, upper case.
fn next_word(s: &str) -> String {
    let mut s = s.trim_start();
    while let Some(comment) = s.strip_prefix("/*") {
        s = comment.split_once("*/").map_or("", |(_, r)| r).trim_start();
    }
    name_at(s).to_ascii_uppercase()
}

/// How far a statement is inside the body of the trigger or routine it creates.
#[derive(Default)]
struct Body {
    /// The statement's first word was read; it is `CREATE` or `ALTER`.
    begun: bool,
    creates: bool,
    /// What it creates is named: later words say nothing of its type.
    named: bool,
    routine: bool,
    depth: usize,
    /// The next word is the `CASE` of an `END CASE`.
    end_case: bool,
}

impl Body {
    /// The statement goes on with `word`, and then `rest`.
    fn word(&mut self, word: &str, rest: &str) {
        let word = word.to_ascii_uppercase();
        let end_case = std::mem::take(&mut self.end_case);
        let first = !std::mem::replace(&mut self.begun, true);
        match word.as_str() {
            "CREATE" | "ALTER" if first => self.creates = true,
            "TRIGGER" | "FUNCTION" | "PROCEDURE" | "EVENT" if !self.named => {
                self.routine |= self.creates;
            }
            "AS" => self.named = true,
            "BEGIN" => {
                self.named = true;
                let next = next_word(rest);
                let transaction = matches!(
                    next.as_str(),
                    "TRANSACTION" | "TRAN" | "WORK" | "DISTRIBUTED"
                );
                // MariaDB: `BEGIN NOT ATOMIC` is a body without a routine.
                if (self.routine && !transaction) || (first && next == "NOT") {
                    self.depth += 1;
                }
            }
            "CASE" if self.depth > 0 && !end_case => self.depth += 1,
            "END" if self.depth > 0 => {
                let next = next_word(rest);
                if !matches!(next.as_str(), "IF" | "LOOP" | "WHILE" | "REPEAT" | "FOR") {
                    self.depth -= 1;
                    self.end_case = next == "CASE";
                }
            }
            _ => {}
        }
    }
}

crate::impl_component!(SQLScript, class = "SQLScript", base = base);

impl Component for SQLScript {
    fn notification(
        &mut self,
        _app: &mut App,
        component: ComponentId,
        op: crate::component::Operation,
    ) {
        if op == crate::component::Operation::Remove && self.data_base == Some(component) {
            self.data_base = None;
        }
    }
}

crate::published! {
    impl SQLScript {
        @base base;
        DataBase: Ref { get(s) s.data_base; set(s, v) s.data_base = v; }
        Script: Strings { get(s) s.script.clone(); set(s, v) s.script = v; }
        Terminator: Str (terminator);
        UseTransaction: Bool (use_transaction);
        OnException: Event (on_exception);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn scripts_split_at_terminators() {
        let s = super::split_statements(
            "create table t (a text);\ninsert into t values ('x;y'); -- done;\n\n;insert into t values (\"q\")",
            ";",
        );
        assert_eq!(
            s,
            [
                "create table t (a text)",
                "insert into t values ('x;y')",
                "insert into t values (\"q\")"
            ]
        );
        assert_eq!(super::split_statements("a GO b", "GO"), ["a", "b"]);
    }

    #[test]
    fn scripts_split_outside_comments_quotes_and_bodies() {
        let split = |sql: &str| super::split_statements(sql, ";");
        assert_eq!(
            split("/* a; b */ select 1; /* only; this */ ; select /* x;y */ 2"),
            ["/* a; b */ select 1", "select /* x;y */ 2"]
        );
        assert_eq!(split("/*!40101 set a = 1 */; select 1").len(), 2);
        assert_eq!(split("select `a;b`; select 1").len(), 2);
        assert_eq!(
            split("select 1 /* open; ended by the text"),
            ["select 1 /* open; ended by the text"]
        );
        let function = "create function f() returns int as $body$ begin; -- keep\n return 1; end $body$ language plpgsql";
        assert_eq!(
            split(&format!("{function}; select $1; select a$b$c")),
            [function, "select $1", "select a$b$c"]
        );
        let trigger = "CREATE TRIGGER g AFTER UPDATE ON t BEGIN
             UPDATE t SET a = CASE WHEN new.a THEN 1 ELSE 2 END; DELETE FROM u; END";
        assert_eq!(
            split(&format!("{trigger};\nselect 1;")),
            [trigger, "select 1"]
        );
        let procedure =
            "create procedure p() begin if a then set b = 1; end if; begin set c = 2; end;
             case x when 1 then set d = 1; end case; while y do set z = 1; end while; end";
        assert_eq!(
            split(&format!("{procedure}; select 1")),
            [procedure, "select 1"]
        );
        let atomic =
            "create function f() returns int language sql begin atomic select 1; select 2; end";
        assert_eq!(split(&format!("{atomic}; select 1")), [atomic, "select 1"]);
        // A transaction is no body, and neither are names.
        assert_eq!(
            split("begin; insert into t values (1); end; select 1").len(),
            4
        );
        assert_eq!(
            split("create procedure p as begin transaction; commit").len(),
            2
        );
        assert_eq!(
            split("create table trigger_log (begin int); select begin from t; select 1").len(),
            3
        );
        // A terminator that is also a quote or a comment's beginning.
        assert_eq!(super::split_statements("a; b $$ c", "$$"), ["a; b", "c"]);
        assert_eq!(super::split_statements("a; b // c", "//"), ["a; b", "c"]);
    }

    #[test]
    fn transactions_start_with_the_engines_isolation_statements() {
        use super::{TxIsolation, begin_statements};
        assert_eq!(
            begin_statements("postgres", TxIsolation::Unspecified),
            ["BEGIN TRANSACTION"]
        );
        assert_eq!(
            begin_statements("postgres", TxIsolation::RepeatableRead),
            ["BEGIN TRANSACTION ISOLATION LEVEL REPEATABLE READ"]
        );
        assert_eq!(
            begin_statements("mysql", TxIsolation::DirtyRead),
            [
                "SET TRANSACTION ISOLATION LEVEL READ UNCOMMITTED",
                "BEGIN TRANSACTION"
            ]
        );
        assert_eq!(
            begin_statements("sqlite", TxIsolation::Serializable),
            ["PRAGMA read_uncommitted = 0", "BEGIN TRANSACTION"]
        );
    }
}
