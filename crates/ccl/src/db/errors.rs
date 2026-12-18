//! Typed database errors (FireDAC's `EFDDBEngineException.Kind`): every
//! engine reports errors as text, and [`classify`] reads the kind from
//! the SQLSTATE or the engine's own code or words in it, so a program can
//! act on "the key exists" or "the server is gone" whatever the engine.
//! The last error's kind is kept ([`last_error_kind`]) and handed to the
//! datasets' error events (`DataSetErrorArgs::kind`).

use std::cell::RefCell;

crate::ccl_enum! {
    /// What kind of error a database reported (FireDAC's `TFDCommandExceptionKind`).
    pub enum DbErrorKind {
        /// Anything else.
        Other => "ekOther",
        /// A unique or primary key exists already.
        UKViolated => "ekUKViolated",
        /// A foreign key has no master, or a master still has details.
        FKViolated => "ekFKViolated",
        /// A `NOT NULL` or `CHECK` constraint.
        ConstraintViolated => "ekConstraintViolated",
        /// The record or table is locked by another transaction.
        RecordLocked => "ekRecordLocked",
        /// A deadlock or serialization failure: run the transaction again.
        Deadlock => "ekDeadlock",
        /// No such table, column or object.
        ObjNotExists => "ekObjNotExists",
        /// The user name or password was refused.
        UserPwdInvalid => "ekUserPwdInvalid",
        /// The connection was lost (the server went away or closed it).
        ServerGone => "ekServerGone",
        /// The statement took longer than `CmdExecTimeout`.
        Timeout => "ekCmdTimeout",
        /// The statement was canceled.
        Cancelled => "ekCmdAborted",
        /// The SQL has a syntax error.
        Syntax => "ekSyntax",
        /// A value does not fit its column (too long, out of range, wrong type).
        DataInvalid => "ekInvalidParams",
    }
}

/// A classified error: its kind, the SQLSTATE when the message has one,
/// and the message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DbError {
    pub kind: DbErrorKind,
    pub sqlstate: Option<String>,
    pub message: String,
}

impl DbError {
    pub fn new(message: &str) -> Self {
        DbError {
            kind: classify(message),
            sqlstate: sqlstate(message),
            message: message.to_string(),
        }
    }
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// The five-character SQLSTATE in `message`: PostgreSQL's and MySQL's
/// messages carry it as `[23505]` (or `SQLSTATE 23505`), ODBC's as
/// `State: 23000`.
pub fn sqlstate(message: &str) -> Option<String> {
    let ok = |s: &str| {
        s.len() == 5
            && s.chars().all(|c| c.is_ascii_alphanumeric())
            && s.chars().any(|c| c.is_ascii_digit())
    };
    for (i, _) in message.match_indices('[') {
        if let Some(end) = message[i + 1..].find(']') {
            let s = &message[i + 1..i + 1 + end];
            if ok(s) {
                return Some(s.to_ascii_uppercase());
            }
        }
    }
    let lower = message.to_ascii_lowercase();
    for tag in ["sqlstate ", "sqlstate: ", "sqlstate=", "state: ", "state "] {
        if let Some(i) = lower.find(tag) {
            let s: String = message[i + tag.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            if ok(&s) {
                return Some(s.to_ascii_uppercase());
            }
        }
    }
    None
}

fn of_sqlstate(state: &str) -> Option<DbErrorKind> {
    use DbErrorKind::*;
    Some(match state {
        "23505" => UKViolated,
        "23503" => FKViolated,
        "23502" | "23514" => ConstraintViolated,
        // MySQL and ODBC put every integrity error under 23000: the words
        // tell which.
        "23000" => return None,
        "40001" | "40P01" => Deadlock,
        "55P03" => RecordLocked,
        // PostgreSQL's query_canceled is both a cancel and a statement
        // timeout: the words tell which.
        "57014" => return None,
        "42P01" | "42S02" | "42703" | "42S22" | "42883" | "3F000" => ObjNotExists,
        "28000" | "28P01" => UserPwdInvalid,
        "08000" | "08001" | "08003" | "08006" | "08S01" | "57P01" | "57P02" | "57P03" | "HYT01" => {
            ServerGone
        }
        "HYT00" => Timeout,
        "42000" | "42601" => Syntax,
        "22001" | "22003" | "22007" | "22008" | "22P02" | "22012" => DataInvalid,
        _ => return None,
    })
}

/// The kind of the error `message` says (from its SQLSTATE, MySQL's or
/// SQLite's codes and words).
pub fn classify(message: &str) -> DbErrorKind {
    use DbErrorKind::*;
    if let Some(k) = sqlstate(message).and_then(|s| of_sqlstate(&s)) {
        return k;
    }
    let m = message.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    // MySQL's error numbers (`ERROR 1062 (23000)` / `MySqlError { ERROR 1062 ...`).
    let code = |n: &str| {
        m.contains(&format!("error {n}"))
            || m.contains(&format!("({n})"))
            || m.contains(&format!("code: {n}"))
            || m.contains(&format!("#{n}"))
    };
    if code("1062")
        || code("1586")
        || has(&[
            "unique constraint failed",
            "duplicate key",
            "duplicate entry",
            "violates unique constraint",
            "primary key constraint",
            "is not unique",
        ])
    {
        return UKViolated;
    }
    if code("1451")
        || code("1452")
        || code("1216")
        || code("1217")
        || has(&["foreign key constraint", "violates foreign key"])
    {
        return FKViolated;
    }
    // MySQL: 1048 NOT NULL, 1364 no default for a NOT NULL column, 3819 a CHECK ("Check constraint 'x' is violated"); MariaDB: 4025 ("CONSTRAINT `x` failed for ...").
    if code("1048")
        || code("1364")
        || code("3819")
        || code("4025")
        || has(&[
            "not null constraint failed",
            "check constraint failed",
            "violates not-null",
            "violates check constraint",
            "cannot be null",
            "constraint error",
            "check constraint '",
            "constraint `",
        ])
    {
        return ConstraintViolated;
    }
    if code("1213") || has(&["deadlock", "could not serialize"]) {
        return Deadlock;
    }
    if code("1205")
        || has(&[
            "database is locked",
            "database table is locked",
            "lock wait timeout",
            "could not obtain lock",
            "is locked",
        ])
    {
        return RecordLocked;
    }
    if code("3024")
        || has(&[
            "statement timeout",
            "canceling statement due to statement timeout",
            "query execution was interrupted, maximum statement execution time exceeded",
            "query timeout",
            "timed out",
        ])
    {
        return Timeout;
    }
    if code("1317")
        || has(&[
            "interrupted",
            "canceling statement due to user request",
            "operation canceled",
            "canceled",
            "canceled",
        ])
    {
        return Cancelled;
    }
    if code("2006")
        || code("2013")
        || code("2055")
        || has(&[
            "server has gone away",
            "lost connection",
            "connection closed",
            "connection reset",
            "broken pipe",
            "connection refused",
            "the connection is closed",
            "terminating connection",
            "communication link failure",
            "no connection to the server",
            "server closed the connection",
        ])
    {
        return ServerGone;
    }
    if code("1045")
        || has(&[
            "password authentication failed",
            "access denied for user",
            "login failed",
            "authentication failed",
        ])
    {
        return UserPwdInvalid;
    }
    if code("1146")
        || code("1054")
        || has(&[
            "no such table",
            "no such column",
            "does not exist",
            "doesn't exist",
            "unknown column",
            "catalog error",
            "invalid object name",
        ])
    {
        return ObjNotExists;
    }
    if code("1064") || has(&["syntax error", "parser error"]) {
        return Syntax;
    }
    if code("1406")
        || code("1264")
        || code("1366")
        || has(&[
            "value too long",
            "out of range",
            "invalid input syntax",
            "conversion error",
            "data too long",
            "datatype mismatch",
        ])
    {
        return DataInvalid;
    }
    Other
}

thread_local! {
    static LAST: RefCell<Option<DbError>> = const { RefCell::new(None) };
}

/// Notes `message` as the last database error (and gives its kind).
pub fn note(message: &str) -> DbErrorKind {
    let e = DbError::new(message);
    let kind = e.kind;
    LAST.with(|l| *l.borrow_mut() = Some(e));
    kind
}

/// The last database error noted on this thread (by a connection, a
/// statement or a dataset's write).
pub fn last_error() -> Option<DbError> {
    LAST.with(|l| l.borrow().clone())
}

/// The kind of [`last_error`] (`Other` when there was none).
pub fn last_error_kind() -> DbErrorKind {
    LAST.with(|l| l.borrow().as_ref().map_or(DbErrorKind::Other, |e| e.kind))
}

/// Forgets the last error.
pub fn clear_last_error() {
    LAST.with(|l| *l.borrow_mut() = None);
}

/// `r`, its error noted (see [`note`]).
pub fn noted<T>(r: Result<T, String>) -> Result<T, String> {
    if let Err(e) = &r {
        note(e);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::DbErrorKind::*;
    use super::*;

    #[test]
    fn errors_are_classified_whatever_the_engine() {
        // PostgreSQL (`ERROR: ... [23505]`), MySQL, SQLite, DuckDB, ODBC.
        assert_eq!(
            classify(
                "ERROR: duplicate key value violates unique constraint \"t_pkey\" [SQLSTATE 23505]"
            ),
            UKViolated
        );
        assert_eq!(
            classify("ERROR 1062 (23000): Duplicate entry '1' for key 'PRIMARY'"),
            UKViolated
        );
        assert_eq!(classify("UNIQUE constraint failed: t.id"), UKViolated);
        assert_eq!(
            classify("Constraint Error: Duplicate key \"id: 1\" violates primary key constraint"),
            UKViolated
        );
        assert_eq!(
            classify(
                "ERROR 1452 (23000): Cannot add or update a child row: a foreign key constraint fails"
            ),
            FKViolated
        );
        assert_eq!(classify("FOREIGN KEY constraint failed"), FKViolated);
        assert_eq!(
            classify("NOT NULL constraint failed: t.name"),
            ConstraintViolated
        );
        assert_eq!(classify("database is locked"), RecordLocked);
        assert_eq!(
            classify("ERROR: could not serialize access due to concurrent update [SQLSTATE 40001]"),
            Deadlock
        );
        assert_eq!(
            classify("ERROR: canceling statement due to statement timeout [SQLSTATE 57014]"),
            Timeout
        );
        assert_eq!(
            classify("ERROR: canceling statement due to user request [SQLSTATE 57014]"),
            Cancelled
        );
        assert_eq!(
            classify("ERROR 3819 (HY000): Check constraint 'p_chk_1' is violated."),
            ConstraintViolated
        );
        assert_eq!(
            classify("ERROR 4025 (23000): CONSTRAINT `p.age` failed for `db`.`p`"),
            ConstraintViolated
        );
        assert_eq!(
            classify("ERROR 1364 (HY000): Field 'name' doesn't have a default value"),
            ConstraintViolated
        );
        assert_eq!(
            classify("ERROR 1062: Duplicate entry '1' for key 'PRIMARY' [SQLSTATE 23000]"),
            UKViolated
        );
        assert_eq!(
            classify(
                "ERROR 3024 (HY000): Query execution was interrupted, maximum statement execution time exceeded"
            ),
            Timeout
        );
        assert_eq!(
            classify("MySqlError { ERROR 2006 (HY000): MySQL server has gone away }"),
            ServerGone
        );
        assert_eq!(
            classify("[Microsoft][ODBC Driver] Communication link failure State: 08S01"),
            ServerGone
        );
        assert_eq!(classify("no such table: nope"), ObjNotExists);
        assert_eq!(classify("near \"selec\": syntax error"), Syntax);
        assert_eq!(
            classify("FATAL: password authentication failed for user \"x\" [SQLSTATE 28P01]"),
            UserPwdInvalid
        );
        assert_eq!(
            classify(
                "ODBC emitted an error calling 'SQLExecDirect':\nState: 23000, Native error: 2627, Message: Violation of PRIMARY KEY constraint; duplicate key"
            ),
            UKViolated
        );
        assert_eq!(classify("something odd"), Other);
        assert_eq!(sqlstate("x [23505] y").as_deref(), Some("23505"));
        assert_eq!(
            sqlstate("ERROR: x [SQLSTATE 42P01]").as_deref(),
            Some("42P01")
        );
        assert_eq!(
            sqlstate("ODBC State: 08S01, native 10054").as_deref(),
            Some("08S01")
        );
        assert_eq!(sqlstate("[the table]"), None);
        clear_last_error();
        assert_eq!(last_error_kind(), Other);
        assert_eq!(
            noted::<()>(Err("UNIQUE constraint failed: t.id".into())).unwrap_err(),
            "UNIQUE constraint failed: t.id"
        );
        assert_eq!(last_error_kind(), UKViolated);
        assert_eq!(
            last_error().unwrap().message,
            "UNIQUE constraint failed: t.id"
        );
    }
}
