//! What a statement is, from its leading words: whether it returns rows, whether a page can be
//! cut from it with `LIMIT` (SQL-21), how it changes the transaction (SQL-20, SQL-13).  Built on
//! the dialect-aware lexer, so comments, strings and quoted names never count.

use crate::sqltools::dialect::Dialect;
use crate::sqltools::lexer::{Token, TokenKind, tokenize};

/// How a statement is run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// Gives rows.  `wrappable`: a page can be cut from it as a derived table.
    Rows { wrappable: bool },
    /// Is executed; the rows it changed are all it reports.
    NoRows,
}

/// What a statement does to the open transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxEffect {
    None,
    /// `BEGIN`, `START TRANSACTION`.
    Begin,
    /// `COMMIT`, `END`, `ROLLBACK` (not `ROLLBACK TO`).
    End,
    /// A statement that makes MySQL commit what is open.
    ImplicitCommit,
}

fn code_tokens(sql: &str, d: Dialect) -> Vec<Token> {
    tokenize(sql, d)
        .into_iter()
        .filter(|t| !t.is_comment())
        .collect()
}

/// The lower-case words of the statement from its first one (past comments and opening
/// parentheses), at most `n`.
fn leading_words(sql: &str, d: Dialect, n: usize) -> Vec<String> {
    let mut out = Vec::new();
    let toks = code_tokens(sql, d);
    let mut it = toks.iter().skip_while(|t| t.is(sql, "("));
    for t in it.by_ref() {
        if t.kind == TokenKind::Word {
            out.push(t.text(sql).to_ascii_lowercase());
        } else {
            break;
        }
        if out.len() >= n {
            break;
        }
    }
    out
}

/// The first word of `sql`, lower case, past blanks, comments and opening parentheses.
pub fn first_word_for(sql: &str, d: Dialect) -> String {
    leading_words(sql, d, 1)
        .into_iter()
        .next()
        .unwrap_or_default()
}

/// Words of `toks` at parenthesis depth 0, with their index.
fn top_level_words<'a>(
    sql: &'a str,
    toks: &'a [Token],
) -> impl Iterator<Item = (usize, String)> + 'a {
    let mut depth = 0i32;
    toks.iter().enumerate().filter_map(move |(i, t)| {
        if t.is(sql, "(") {
            depth += 1;
            None
        } else if t.is(sql, ")") {
            depth -= 1;
            None
        } else if depth == 0 && t.kind == TokenKind::Word {
            Some((i, t.text(sql).to_ascii_lowercase()))
        } else {
            None
        }
    })
}

/// Whether `sql` has its own `LIMIT` or `FETCH` outside parentheses.
pub fn has_top_level_limit_for(sql: &str, d: Dialect) -> bool {
    let toks = code_tokens(sql, d);
    top_level_words(sql, &toks).any(|(_, w)| w == "limit" || w == "fetch")
}

/// A `SELECT` that cannot be a derived table or take a `LIMIT` after it.
fn select_is_wrappable(sql: &str, toks: &[Token]) -> bool {
    let words: Vec<(usize, String)> = top_level_words(sql, toks).collect();
    for (k, (_, w)) in words.iter().enumerate() {
        match w.as_str() {
            "limit" | "fetch" | "into" => return false,
            "for" => {
                let next = words.get(k + 1).map(|(_, n)| n.as_str());
                if matches!(next, Some("update" | "share" | "no" | "key")) {
                    return false;
                }
            }
            _ => {}
        }
    }
    // A data-modifying CTE (`WITH x AS (DELETE ... RETURNING *) SELECT ...`) must stay at the
    // top level on PostgreSQL.
    let modifies = toks.windows(2).any(|w| {
        w[0].is(sql, "(")
            && w[1].kind == TokenKind::Word
            && matches!(
                w[1].text(sql).to_ascii_lowercase().as_str(),
                "insert" | "update" | "delete" | "merge"
            )
    });
    !modifies
}

/// How `sql` is run (see [`Shape`]).
pub fn statement_shape(sql: &str, d: Dialect) -> Shape {
    let toks = code_tokens(sql, d);
    let first = first_word_for(sql, d);
    let dml = || -> Shape {
        // `RETURNING` (`OUTPUT` on SQL Server) hands the changed rows back.
        let returns = top_level_words(sql, &toks)
            .any(|(_, w)| w == "returning" || (d == Dialect::Generic && w == "output"));
        if returns {
            Shape::Rows { wrappable: false }
        } else {
            Shape::NoRows
        }
    };
    match first.as_str() {
        "select" => Shape::Rows {
            wrappable: select_is_wrappable(sql, &toks),
        },
        "with" => {
            let main = top_level_words(sql, &toks)
                .map(|(_, w)| w)
                .find(|w| {
                    matches!(
                        w.as_str(),
                        "select" | "insert" | "update" | "delete" | "merge" | "values"
                    )
                })
                .unwrap_or_else(|| "select".into());
            match main.as_str() {
                "select" | "values" => Shape::Rows {
                    wrappable: select_is_wrappable(sql, &toks),
                },
                _ => dml(),
            }
        }
        "insert" | "update" | "delete" | "merge" | "replace" => dml(),
        "call" | "exec" | "execute" => Shape::Rows { wrappable: false },
        "values" | "show" | "explain" | "describe" | "desc" | "table" | "summarize" | "from" => {
            Shape::Rows { wrappable: false }
        }
        // `PRAGMA x` reads; `PRAGMA x = 1` sets.
        "pragma" => {
            if sql.contains('=') {
                Shape::NoRows
            } else {
                Shape::Rows { wrappable: false }
            }
        }
        _ => Shape::NoRows,
    }
}

/// What `sql` does to the transaction, from its leading words only (a `BEGIN` that opens a
/// block is never a statement's first word).
pub fn tx_effect(sql: &str, d: Dialect) -> TxEffect {
    let w = leading_words(sql, d, 3);
    let second = w.get(1).map(String::as_str);
    match w.first().map(String::as_str) {
        Some("begin") => match second {
            None
            | Some("transaction" | "tran" | "work" | "deferred" | "immediate" | "exclusive")
            | Some("distributed") => TxEffect::Begin,
            _ => TxEffect::None,
        },
        Some("start") if second == Some("transaction") => TxEffect::Begin,
        Some("commit" | "abort") => TxEffect::End,
        Some("end") => match second {
            None | Some("transaction" | "tran" | "work") => TxEffect::End,
            _ => TxEffect::None,
        },
        Some("rollback") => {
            if second == Some("to")
                || (second == Some("transaction") && w.get(2).map(String::as_str) == Some("to"))
            {
                TxEffect::None
            } else {
                TxEffect::End
            }
        }
        Some(
            "create" | "alter" | "drop" | "truncate" | "rename" | "grant" | "revoke" | "lock"
            | "unlock",
        ) if d == Dialect::MySql => TxEffect::ImplicitCommit,
        _ => TxEffect::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(sql: &str, d: Dialect) -> Option<bool> {
        match statement_shape(sql, d) {
            Shape::Rows { wrappable } => Some(wrappable),
            Shape::NoRows => None,
        }
    }

    #[test]
    fn data_modifying_ctes_are_not_wrapped() {
        // SQL-21
        let d = Dialect::Postgres;
        assert_eq!(
            rows(
                "WITH moved AS (DELETE FROM a RETURNING *) INSERT INTO b SELECT * FROM moved",
                d
            ),
            None
        );
        assert_eq!(
            rows(
                "WITH x AS (UPDATE a SET n = 1 RETURNING *) SELECT * FROM x",
                d
            ),
            Some(false)
        );
        assert_eq!(
            rows("WITH x AS (SELECT 1 AS n) UPDATE t SET a = 1", d),
            None
        );
        assert_eq!(rows("WITH x AS (SELECT 1) SELECT * FROM x", d), Some(true));
    }

    #[test]
    fn returning_makes_dml_return_rows() {
        // SQL-21
        assert_eq!(
            rows("INSERT INTO t (a) VALUES (1) RETURNING id", Dialect::Sqlite),
            Some(false)
        );
        assert_eq!(rows("DELETE FROM t WHERE a = 1", Dialect::Sqlite), None);
        assert_eq!(
            rows("insert into t values ('returning')", Dialect::Sqlite),
            None,
            "a word in a string is not the clause"
        );
        assert_eq!(rows("CALL p()", Dialect::MySql), Some(false));
        assert_eq!(rows("EXEC sp_who", Dialect::Generic), Some(false));
    }

    #[test]
    fn select_into_and_for_update_are_not_wrapped() {
        // SQL-21
        let d = Dialect::Postgres;
        assert_eq!(rows("SELECT * INTO copy FROM t", d), Some(false));
        assert_eq!(rows("SELECT * FROM t FOR UPDATE", d), Some(false));
        assert_eq!(rows("SELECT * FROM t FOR SHARE", d), Some(false));
        assert_eq!(rows("SELECT * FROM t", d), Some(true));
        assert_eq!(rows("select * from t limit 5", d), Some(false));
    }

    #[test]
    fn transactions_are_told_from_the_leading_words() {
        // SQL-20
        let d = Dialect::Sqlite;
        assert_eq!(tx_effect("BEGIN", d), TxEffect::Begin);
        assert_eq!(tx_effect("begin immediate transaction", d), TxEffect::Begin);
        assert_eq!(tx_effect("-- x\nSTART TRANSACTION", d), TxEffect::Begin);
        assert_eq!(tx_effect("COMMIT", d), TxEffect::End);
        assert_eq!(tx_effect("end transaction", d), TxEffect::End);
        assert_eq!(tx_effect("ROLLBACK", d), TxEffect::End);
        assert_eq!(tx_effect("ROLLBACK TO SAVEPOINT a", d), TxEffect::None);
        assert_eq!(tx_effect("BEGIN TRY", Dialect::Generic), TxEffect::None);
        assert_eq!(tx_effect("select 1", d), TxEffect::None);
        assert_eq!(
            tx_effect("create table t (a int)", Dialect::MySql),
            TxEffect::ImplicitCommit
        );
        assert_eq!(tx_effect("create table t (a int)", d), TxEffect::None);
    }
}
