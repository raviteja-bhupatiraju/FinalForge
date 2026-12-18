//! Connection pooling (`db-pool`; FireDAC's `Pooled`, `PoolMaximumItems`,
//! `PoolCleanupTimeout` and `PoolExpireTimeout`).
//!
//! A pool belongs to a *definition*: the engine plus what identifies the
//! database (host, port, database, user, password, SSL mode, connection
//! string, `Params` lines, timeouts), so every connection component that
//! reaches the same database with `Pooled = True` shares one pool, whether
//! it names a [`super::conndefs`] definition or sets the same properties.
//!
//! * A connection component that connects takes a free handle from its
//!   pool (one that answers: a dead one is dropped, and the pool opens a
//!   new one) or opens one while the pool has fewer than
//!   `PoolMaximumItems` handles.  Else it waits for one up to
//!   `PoolWaitTimeout` and fails with an error that says the pool is full.
//! * A component that disconnects (or is destroyed) gives its handle back:
//!   an open transaction is rolled back and the session's state is
//!   cleared where the engine allows it (PostgreSQL `DISCARD ALL`, MySQL
//!   `COM_RESET_CONNECTION`).  A handle that cannot be reset is closed.
//!   Datasets that still hold the handle keep it; it goes back when the
//!   last of them closes (see [`reap`]).
//! * A handle idle for longer than `PoolExpireTimeout` is closed.  A
//!   background thread looks every `PoolCleanupTimeout`; [`cleanup`] does
//!   it at once.
//! * Handles are plain `Send` engine connections in a pool shared by every
//!   thread: the UI thread and the worker threads of `db-async` take from
//!   the same pool.  (A worker's handle is closed, not given back, when
//!   its thread ends; the pool counts it free again.)
//! * An in-memory SQLite or DuckDB database is the database itself and
//!   never pools.  DuckDB allows one handle per database file in a
//!   process, so its pools hold one: a second pooled connection to the
//!   same file reports that the pool is full at once.
//!
//! A pool is the engines' business: each engine calls [`acquire`] where it
//! opens a keyed connection and [`give_back`] where it releases one.
// Only an engine calls them: a program with `db-pool` and no engine has
// nothing to pool (and the linker drops what is unused).
#![cfg_attr(
    not(any(
        feature = "db-sqlite",
        feature = "db-postgres",
        feature = "db-mysql",
        feature = "db-odbc"
    )),
    allow(dead_code)
)]

use std::any::Any;
use std::cell::RefCell;
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

use super::engine::param;

/// `PoolMaximumItems`: handles a pool holds, in use and idle.
pub const DEFAULT_MAXIMUM_ITEMS: u32 = 50;
/// `PoolCleanupTimeout`: milliseconds between the looks for expired handles.
pub const DEFAULT_CLEANUP_TIMEOUT: u32 = 30_000;
/// `PoolExpireTimeout`: milliseconds a handle may stay idle.
pub const DEFAULT_EXPIRE_TIMEOUT: u32 = 60_000;
/// `PoolWaitTimeout`: milliseconds a connect waits for a free handle of a
/// full pool.
pub const DEFAULT_WAIT_TIMEOUT: u32 = 30_000;

/// What a pool is set to (from the connection's properties).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolOptions {
    pub max: usize,
    pub cleanup: Duration,
    pub expire: Duration,
    pub wait: Duration,
}

impl PoolOptions {
    /// The options a connection's engine parameters carry: `None` unless
    /// `pool=1`.
    pub fn from_params(params: &[(String, String)]) -> Option<PoolOptions> {
        if param(params, "pool") != "1" {
            return None;
        }
        let ms = |key: &str, default: u32| {
            Duration::from_millis(u64::from(
                param(params, key).parse::<u32>().unwrap_or(default),
            ))
        };
        Some(PoolOptions {
            max: param(params, "pool_max")
                .parse::<usize>()
                .ok()
                .filter(|m| *m > 0)
                .unwrap_or(DEFAULT_MAXIMUM_ITEMS as usize),
            cleanup: ms("pool_cleanup", DEFAULT_CLEANUP_TIMEOUT).max(Duration::from_millis(10)),
            expire: ms("pool_expire", DEFAULT_EXPIRE_TIMEOUT),
            wait: ms("pool_wait", DEFAULT_WAIT_TIMEOUT),
        })
    }
}

/// What a pool holds now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoolStats {
    /// Handles waiting for a connect.
    pub idle: usize,
    /// Handles a connection component has.
    pub in_use: usize,
    /// Handles opened by this pool so far.
    pub opened: u64,
    /// Handles closed because they expired, were dead or could not be reset.
    pub discarded: u64,
    /// Connects served by an idle handle.
    pub reused: u64,
}

struct State {
    idle: Vec<(Instant, Box<dyn Any + Send>)>,
    in_use: usize,
    opts: PoolOptions,
    last_cleanup: Instant,
    stats: PoolStats,
}

struct PoolInner {
    engine: &'static str,
    key: String,
    state: Mutex<State>,
    free: Condvar,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl State {
    /// Takes out the handles idle for longer than `PoolExpireTimeout`.  The
    /// caller drops them after unlocking: closing a server connection can
    /// take a network round trip, which must not hold up the pool.
    #[must_use]
    fn expire(&mut self, now: Instant) -> Vec<Box<dyn Any + Send>> {
        let expire = self.opts.expire;
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.idle)
            .into_iter()
            .partition(|(since, _)| now.duration_since(*since) < expire);
        self.idle = keep;
        self.stats.discarded += gone.len() as u64;
        self.last_cleanup = now;
        gone.into_iter().map(|(_, h)| h).collect()
    }
}

/// A handle taken from (or opened by) a pool: it counts as in use until it
/// goes back or is dropped.
struct Lease {
    pool: Arc<PoolInner>,
    armed: bool,
}

impl Lease {
    /// The handle goes back to the pool (`None`: it is closed).
    fn finish(mut self, handle: Option<Box<dyn Any + Send>>) {
        self.armed = false;
        let mut s = lock(&self.pool.state);
        s.in_use = s.in_use.saturating_sub(1);
        match handle {
            Some(h) if s.idle.len() + s.in_use < s.opts.max => s.idle.push((Instant::now(), h)),
            Some(_) | None => s.stats.discarded += 1,
        }
        drop(s);
        self.pool.free.notify_one();
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if self.armed {
            let mut s = lock(&self.pool.state);
            s.in_use = s.in_use.saturating_sub(1);
            s.stats.discarded += 1;
            drop(s);
            self.pool.free.notify_one();
        }
    }
}

type Deferred = Box<dyn FnMut() -> bool>;

thread_local! {
    /// The leases of this thread's connections, by connection key.
    static LEASES: RefCell<HashMap<String, Lease>> = RefCell::new(HashMap::new());
    /// Handles given back while datasets still held them: tried again.
    static DEFERRED: RefCell<Vec<Deferred>> = const { RefCell::new(Vec::new()) };
}

static REGISTRY: Mutex<Vec<Arc<PoolInner>>> = Mutex::new(Vec::new());
static CLEANER: Once = Once::new();

/// What identifies the database of `params` (not who asks: the connection
/// key, the pool's own options and the dataset's table or SQL are left
/// out).  The password is hashed with the rest, never kept.
pub fn pool_key(engine: &str, params: &[(String, String)]) -> String {
    const IDENTITY: &[&str] = &[
        "database",
        "host",
        "port",
        "user",
        "password",
        "sslmode",
        "connstr",
        "timeout",
        "cmd_timeout",
        "reconnect",
    ];
    let mut h = DefaultHasher::new();
    engine.hash(&mut h);
    for (k, v) in params {
        if IDENTITY.contains(&k.as_str()) || k.starts_with("opt:") {
            k.hash(&mut h);
            v.hash(&mut h);
        }
    }
    format!("{engine}:{:016x}", h.finish())
}

/// Whether the database of `params` can pool: not an in-memory one.
fn poolable(engine: &str, params: &[(String, String)]) -> bool {
    if matches!(engine, "sqlite" | "duckdb") {
        let name = param(params, "database").trim();
        return !(name.is_empty() || name == ":memory:");
    }
    true
}

fn pool_of(engine: &'static str, params: &[(String, String)], opts: PoolOptions) -> Arc<PoolInner> {
    let key = pool_key(engine, params);
    // DuckDB: one handle per database file in a process.
    let opts = if engine == "duckdb" {
        PoolOptions {
            max: 1,
            wait: Duration::ZERO,
            ..opts
        }
    } else {
        opts
    };
    let pool = {
        let mut reg = lock(&REGISTRY);
        match reg.iter().find(|p| p.key == key) {
            Some(p) => p.clone(),
            None => {
                let p = Arc::new(PoolInner {
                    engine,
                    key,
                    state: Mutex::new(State {
                        idle: Vec::new(),
                        in_use: 0,
                        opts,
                        last_cleanup: Instant::now(),
                        stats: PoolStats::default(),
                    }),
                    free: Condvar::new(),
                });
                reg.push(p.clone());
                p
            }
        }
    };
    // The latest connection's options apply.
    lock(&pool.state).opts = opts;
    start_cleaner();
    pool
}

/// The background look for expired handles, started with the first pool.
fn start_cleaner() {
    CLEANER.call_once(|| {
        let _ = std::thread::Builder::new()
            .name("ccl-db-pool".into())
            .spawn(|| {
                loop {
                    std::thread::sleep(Duration::from_millis(100));
                    let pools: Vec<Arc<PoolInner>> = lock(&REGISTRY).clone();
                    let now = Instant::now();
                    for p in pools {
                        let mut s = lock(&p.state);
                        if now.duration_since(s.last_cleanup) >= s.opts.cleanup {
                            let gone = s.expire(now);
                            drop(s);
                            drop(gone);
                        }
                    }
                }
            });
    });
}

fn full_message(pool: &PoolInner, s: &State, waited: Duration) -> String {
    let what = if pool.engine == "duckdb" {
        " (DuckDB allows one handle per database file in a process)"
    } else {
        ""
    };
    format!(
        "connection pool full: all {} connections of this {} database are in use{what}; waited {} ms (raise PoolMaximumItems or PoolWaitTimeout, or disconnect a connection component)",
        s.opts.max,
        pool.engine,
        waited.as_millis()
    )
}

/// A connection for `params`: when they ask for a pool (`pool=1`) and the
/// database can pool, an idle handle of its pool that `alive` says still
/// works, else one `create` opens while the pool has room, else the
/// connect waits.  Without a pool it is just `create`.  The connection key
/// (`connection`) the handle is for is the key [`give_back`] finds it by.
pub(crate) fn acquire<T: Send + 'static>(
    engine: &'static str,
    params: &[(String, String)],
    alive: impl Fn(&mut T) -> bool,
    create: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let conn_key = param(params, "connection");
    let Some(opts) = PoolOptions::from_params(params)
        .filter(|_| !conn_key.is_empty() && poolable(engine, params))
    else {
        return create();
    };
    reap();
    // A lease this connection still had (its handle was lost and is
    // replaced): given up first.
    LEASES.with(|l| l.borrow_mut().remove(conn_key));
    let pool = pool_of(engine, params, opts);
    let started = Instant::now();
    let deadline = started + opts.wait;
    loop {
        let mut s = lock(&pool.state);
        let gone = s.expire(Instant::now());
        if !gone.is_empty() {
            drop(s);
            drop(gone);
            s = lock(&pool.state);
        }
        // The most recently used handle first.
        if let Some((_, handle)) = s.idle.pop() {
            s.in_use += 1;
            drop(s);
            let lease = Lease {
                pool: pool.clone(),
                armed: true,
            };
            if let Ok(mut h) = handle.downcast::<T>()
                && alive(&mut h)
            {
                lock(&pool.state).stats.reused += 1;
                LEASES.with(|l| l.borrow_mut().insert(conn_key.to_string(), lease));
                return Ok(*h);
            }
            // Dead, or not this engine's: closed, and the next one tried.
            drop(lease);
            continue;
        }
        if s.idle.len() + s.in_use < s.opts.max {
            s.in_use += 1;
            s.stats.opened += 1;
            drop(s);
            let lease = Lease {
                pool: pool.clone(),
                armed: true,
            };
            let handle = create()?;
            LEASES.with(|l| l.borrow_mut().insert(conn_key.to_string(), lease));
            return Ok(handle);
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(full_message(&pool, &s, now.duration_since(started)));
        }
        let (guard, _) = pool
            .free
            .wait_timeout(s, deadline - now)
            .unwrap_or_else(|e| e.into_inner());
        drop(guard);
    }
}

/// Connection `conn_key` is released and its engine hands over what it had
/// (`shared`: the engine's shared handle).  A pooled one goes back to its
/// pool: `unwrap` takes the plain handle out of `shared` (it fails while a
/// dataset still holds a copy, and is tried again by [`reap`]), and
/// `reset` rolls back and clears the session (`false`: the handle is
/// closed).  One that is not pooled is just dropped.
pub(crate) fn give_back<S: 'static, T: Send + 'static>(
    conn_key: &str,
    shared: S,
    unwrap: fn(S) -> Result<T, S>,
    reset: fn(&mut T) -> bool,
) {
    reap();
    let Some(lease) = LEASES.with(|l| l.borrow_mut().remove(conn_key)) else {
        return;
    };
    let mut slot = Some((lease, shared));
    let mut attempt: Deferred = Box::new(move || {
        let Some((lease, shared)) = slot.take() else {
            return true;
        };
        match unwrap(shared) {
            Ok(mut handle) => {
                let usable = reset(&mut handle);
                lease.finish(usable.then(|| Box::new(handle) as Box<dyn Any + Send>));
                true
            }
            Err(shared) => {
                slot = Some((lease, shared));
                false
            }
        }
    });
    if !attempt() {
        DEFERRED.with(|d| d.borrow_mut().push(attempt));
    }
}

/// Gives back the handles that datasets held when their connection
/// component let go and that are free now.  Called at every pooled connect
/// and release; a program can call it too (it is cheap).
pub fn reap() {
    // Taken out first: a handle going back can run engine code.
    let mut waiting = DEFERRED.with(|d| std::mem::take(&mut *d.borrow_mut()));
    waiting.retain_mut(|attempt| !attempt());
    DEFERRED.with(|d| {
        let mut d = d.borrow_mut();
        waiting.append(&mut d);
        *d = waiting;
    });
}

/// Closes the idle handles of every pool that expired, at once (the
/// background thread does it every `PoolCleanupTimeout`).
pub fn cleanup() {
    reap();
    let pools: Vec<Arc<PoolInner>> = lock(&REGISTRY).clone();
    let now = Instant::now();
    for p in pools {
        let gone = lock(&p.state).expire(now);
        drop(gone);
    }
}

/// Closes every idle handle of every pool (a program ending, or a server
/// restarting).  Handles in use are not touched.
pub fn close_idle() {
    reap();
    let pools: Vec<Arc<PoolInner>> = lock(&REGISTRY).clone();
    for p in pools {
        let mut s = lock(&p.state);
        let idle = std::mem::take(&mut s.idle);
        s.stats.discarded += idle.len() as u64;
        drop(s);
        drop(idle);
    }
}

/// What the pool of the database `params` reach with `engine` holds (`None`:
/// no such pool yet).
pub fn stats(engine: &str, params: &[(String, String)]) -> Option<PoolStats> {
    let key = pool_key(engine, params);
    let reg = lock(&REGISTRY);
    let p = reg.iter().find(|p| p.key == key)?;
    let s = lock(&p.state);
    Some(PoolStats {
        idle: s.idle.len(),
        in_use: s.in_use,
        ..s.stats
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Polls `cond` every 2 ms until it holds; panics after `timeout`.
    fn wait_until(timeout: Duration, mut cond: impl FnMut() -> bool) {
        let t = Instant::now();
        while !cond() {
            assert!(
                t.elapsed() < timeout,
                "condition not met within {timeout:?}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn params(db: &str, key: &str, extra: &[(&str, &str)]) -> Vec<(String, String)> {
        let mut p: Vec<(String, String)> = vec![
            ("connection".into(), key.into()),
            ("database".into(), db.into()),
            ("pool".into(), "1".into()),
        ];
        p.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        p
    }

    #[test]
    fn options_come_from_the_params_and_default() {
        assert_eq!(PoolOptions::from_params(&[]), None);
        let o = PoolOptions::from_params(&params("a", "k", &[])).unwrap();
        assert_eq!(
            (
                o.max,
                o.cleanup.as_millis(),
                o.expire.as_millis(),
                o.wait.as_millis()
            ),
            (50, 30_000, 60_000, 30_000)
        );
        let o = PoolOptions::from_params(&params(
            "a",
            "k",
            &[
                ("pool_max", "3"),
                ("pool_expire", "250"),
                ("pool_wait", "0"),
            ],
        ))
        .unwrap();
        assert_eq!(
            (o.max, o.expire.as_millis(), o.wait.as_millis()),
            (3, 250, 0)
        );
    }

    #[test]
    fn a_pool_belongs_to_the_database_not_to_the_component() {
        let a = pool_key(
            "postgres",
            &params("shop", "c1", &[("host", "h"), ("pool_max", "2")]),
        );
        let b = pool_key(
            "postgres",
            &params(
                "shop",
                "c2",
                &[("host", "h"), ("pool_max", "9"), ("table", "t")],
            ),
        );
        assert_eq!(
            a, b,
            "the connection key, pool options and table are not the database"
        );
        assert_ne!(
            a,
            pool_key("postgres", &params("other", "c1", &[("host", "h")]))
        );
        assert_ne!(
            a,
            pool_key(
                "postgres",
                &params(
                    "shop",
                    "c1",
                    &[("host", "h"), ("opt:application_name", "x")]
                )
            )
        );
        assert!(
            !a.contains("shop"),
            "nothing readable (a password could be in the params)"
        );
    }

    #[test]
    fn handles_are_reused_limited_and_expire() {
        let p = params(
            "/tmp/ccl-pool-unit.db",
            "unit1",
            &[("pool_max", "2"), ("pool_wait", "0"), ("pool_expire", "60")],
        );
        let make = |n: u32| move || Ok::<u32, String>(n);
        let alive = |_: &mut u32| true;
        // Two in use; the third finds the pool full at once.
        let a = acquire("sqlite", &p, alive, make(1)).unwrap();
        let mut p2 = p.clone();
        p2[0].1 = "unit2".into();
        let b = acquire("sqlite", &p2, alive, make(2)).unwrap();
        let mut p3 = p.clone();
        p3[0].1 = "unit3".into();
        let full = acquire("sqlite", &p3, alive, make(3)).unwrap_err();
        assert!(
            full.contains("pool full") && full.contains("PoolMaximumItems"),
            "{full}"
        );
        assert_eq!(
            stats("sqlite", &p).map(|s| (s.in_use, s.idle)),
            Some((2, 0))
        );
        // One goes back: the next connect gets that very handle.
        give_back(
            "unit1",
            Box::new(a),
            |s: Box<u32>| Ok::<u32, Box<u32>>(*s),
            |_| true,
        );
        assert_eq!(
            stats("sqlite", &p).map(|s| (s.in_use, s.idle)),
            Some((1, 1))
        );
        assert_eq!(
            acquire("sqlite", &p3, alive, make(9)).unwrap(),
            1,
            "the idle handle, not a new one"
        );
        assert_eq!(stats("sqlite", &p).map(|s| s.reused), Some(1));
        // A dead idle handle is dropped and replaced.
        give_back(
            "unit3",
            Box::new(1u32),
            |s: Box<u32>| Ok::<u32, Box<u32>>(*s),
            |_| true,
        );
        let replaced = acquire("sqlite", &p3, |_: &mut u32| false, make(7)).unwrap();
        assert_eq!(replaced, 7);
        // A handle that cannot be reset is closed, not kept.
        give_back(
            "unit3",
            Box::new(7u32),
            |s: Box<u32>| Ok::<u32, Box<u32>>(*s),
            |_| false,
        );
        assert_eq!(stats("sqlite", &p).map(|s| s.idle), Some(0));
        // Idle handles expire.
        give_back(
            "unit2",
            Box::new(b),
            |s: Box<u32>| Ok::<u32, Box<u32>>(*s),
            |_| true,
        );
        assert_eq!(stats("sqlite", &p).map(|s| s.idle), Some(1));
        wait_until(Duration::from_secs(5), || {
            cleanup();
            stats("sqlite", &p).map(|s| s.idle) == Some(0)
        });
    }

    #[test]
    fn in_memory_databases_and_unkeyed_connections_never_pool() {
        let mem = params(":memory:", "m1", &[]);
        assert_eq!(
            acquire("sqlite", &mem, |_: &mut u32| true, || Ok(5u32)).unwrap(),
            5
        );
        assert_eq!(stats("sqlite", &mem), None);
        let unkeyed = params("/tmp/ccl-pool-unit2.db", "", &[]);
        assert_eq!(
            acquire("sqlite", &unkeyed, |_: &mut u32| true, || Ok(6u32)).unwrap(),
            6
        );
        assert_eq!(stats("sqlite", &unkeyed), None);
    }

    #[test]
    fn a_handle_a_dataset_still_holds_goes_back_when_it_is_free() {
        use std::rc::Rc;
        let p = params(
            "/tmp/ccl-pool-unit3.db",
            "late1",
            &[("pool_max", "1"), ("pool_wait", "0")],
        );
        let h = acquire("sqlite", &p, |_: &mut u32| true, || Ok(11u32)).unwrap();
        let shared = Rc::new(h);
        let dataset = shared.clone();
        give_back("late1", shared, |s: Rc<u32>| Rc::try_unwrap(s), |_| true);
        // The dataset has it: still in use.
        assert_eq!(
            stats("sqlite", &p).map(|s| (s.in_use, s.idle)),
            Some((1, 0))
        );
        drop(dataset);
        reap();
        assert_eq!(
            stats("sqlite", &p).map(|s| (s.in_use, s.idle)),
            Some((0, 1))
        );
    }

    #[test]
    fn a_full_pool_waits_for_a_handle_that_comes_back() {
        let p = params(
            "/tmp/ccl-pool-unit4.db",
            "wait1",
            &[("pool_max", "1"), ("pool_wait", "3000")],
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let holder_params = p.clone();
        // Another thread (a worker, say) holds the only handle for a while.
        let holder = std::thread::spawn(move || {
            let a = acquire("sqlite", &holder_params, |_: &mut u32| true, || Ok(1u32)).unwrap();
            tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            give_back(
                "wait1",
                Box::new(a),
                |s: Box<u32>| Ok::<u32, Box<u32>>(*s),
                |_| true,
            );
        });
        rx.recv().unwrap();
        let mut other = p.clone();
        other[0].1 = "wait2".into();
        let t = Instant::now();
        let got = acquire("sqlite", &other, |_: &mut u32| true, || Ok(2u32)).unwrap();
        assert_eq!(got, 1, "the handle that came back, not a new one");
        assert!(t.elapsed() >= Duration::from_millis(100), "it waited");
        holder.join().unwrap();
        // The wait ends with the error when nobody gives one back.
        let third = params(
            "/tmp/ccl-pool-unit4.db",
            "wait3",
            &[("pool_max", "1"), ("pool_wait", "60")],
        );
        let err = acquire("sqlite", &third, |_: &mut u32| true, || Ok(3u32)).unwrap_err();
        assert!(err.contains("pool full") && err.contains("waited"), "{err}");
    }
}
