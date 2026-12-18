//! Connection recovery (`db-reconnect`, FireDAC's
//! `ResourceOptions.AutoReconnect`): with `AutoReconnect` on, a
//! connection asks the server whether it is still there before each of
//! its statements and transactions (MySQL's ping, PostgreSQL's
//! `is_valid`, ODBC's dead-connection attribute), and opens a lost one
//! again; a statement that fails because the server went away asks
//! `OnRecover` what to do (try again, fail, abort) and is run again once
//! the connection is back.
//!
//! The transaction state stays honest: a lost connection's transaction
//! is gone on the server, so `InTransaction` becomes false, `OnLost` and
//! `OnRestored` fire, and the statement that would have run inside it
//! fails ([`LOST_TRANSACTION`]) instead of running outside it.  Datasets
//! sharing the connection reopen it the same way (their next read or
//! write); the events fire on the connection's next statement.

use super::errors::{DbErrorKind, classify};
use super::transaction::{Connection, run_raw};
use crate::app::App;

crate::ccl_enum! {
    /// What `OnRecover` decides (FireDAC's `TFDPhysConnectionRecoverAction`).
    pub enum RecoverAction {
        /// Open the connection again (the default).
        Retry => "raRetry",
        /// Give up: the statement fails with the error.
        Fail => "raFail",
        /// Give up quietly (the operation is aborted).
        Abort => "raAbort",
    }
}

/// `OnRecover`: the connection is lost (`message`); `attempt` counts from
/// 1; set `action`.
#[derive(Clone, Debug, PartialEq)]
pub struct RecoverArgs {
    pub message: String,
    pub attempt: u32,
    pub action: RecoverAction,
}

/// How many times a lost connection is opened again before the statement
/// fails.
pub const MAX_ATTEMPTS: u32 = 3;

pub use super::transaction::LOST_TRANSACTION;

/// The connection was lost: its transaction is gone (`OnLost`).
fn lost(app: &mut App, c: &mut dyn Connection) {
    c.connection_mut().forget_lost_transaction();
    crate::fire!(
        c.connection_mut().on_lost,
        app,
        c.as_component_mut(),
        &mut ()
    );
}

/// Asks the server whether it is there (the engine opens a lost connection again): whether the
/// engine knows of a transaction lost with the connection, or why there is none.
fn probe(c: &mut dyn Connection) -> Result<bool, String> {
    match run_raw(c, "") {
        Ok(_) => Ok(false),
        Err(e) if e == LOST_TRANSACTION => Ok(true),
        Err(e) => Err(e),
    }
}

fn restored(app: &mut App, c: &mut dyn Connection) {
    crate::fire!(
        c.connection_mut().on_restored,
        app,
        c.as_component_mut(),
        &mut ()
    );
}

/// Before a statement: the server is asked (the engine opens a lost
/// connection again); a reopened one fires `OnLost` and `OnRestored`.
fn check(app: &mut App, c: &mut dyn Connection) -> Result<(), String> {
    let had = c.connection().in_transaction();
    let gone = probe(c).unwrap_or(false);
    if super::engine::reconnected(c.engine(), &c.connection().key) || gone {
        lost(app, c);
        restored(app, c);
        if had || gone {
            return Err(LOST_TRANSACTION.into());
        }
    }
    Ok(())
}

/// The connection failed with `err` (the server is gone): `OnRecover` is
/// asked, and the connection opened again, up to [`MAX_ATTEMPTS`] times.
fn recover(app: &mut App, c: &mut dyn Connection, mut err: String) -> Result<(), String> {
    let had = c.connection().in_transaction();
    lost(app, c);
    for attempt in 1..=MAX_ATTEMPTS {
        let mut a = RecoverArgs {
            message: err.clone(),
            attempt,
            action: RecoverAction::Retry,
        };
        crate::fire!(
            c.connection_mut().on_recover,
            app,
            c.as_component_mut(),
            &mut a
        );
        match a.action {
            RecoverAction::Fail => return Err(err),
            RecoverAction::Abort => return Err(super::ABORTED.into()),
            RecoverAction::Retry => {}
        }
        // PostgreSQL's engine opens it again itself, with the settings it had.
        if c.engine() != "postgres" {
            super::engine::release(c.engine(), &c.connection().key);
        }
        match probe(c) {
            Ok(gone) => {
                let _ = super::engine::reconnected(c.engine(), &c.connection().key);
                restored(app, c);
                return if had || gone {
                    Err(LOST_TRANSACTION.into())
                } else {
                    Ok(())
                };
            }
            Err(e) => err = e,
        }
    }
    Err(err)
}

/// Runs `sql` on `c` (`AutoReconnect` on): see the module docs.
pub(crate) fn run(app: &mut App, c: &mut dyn Connection, sql: &str) -> Result<usize, String> {
    check(app, c)?;
    match run_raw(c, sql) {
        Err(e) if classify(&e) == DbErrorKind::ServerGone => {
            recover(app, c, e)?;
            run_raw(c, sql)
        }
        r => r,
    }
}
