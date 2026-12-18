//! What was run (the query history) and the queries kept by name (the
//! snippets), per user: `sql-history/history.jsonl` and
//! `sql-history/snippets.json` beside the IDE's settings.  Without a
//! settings folder (tests) they are kept for the session only.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Entries kept; the oldest go first.
pub const KEPT: usize = 1000;
/// A statement longer than this is kept cut (the history is not a backup).
pub const MAX_SQL: usize = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Seconds since 1970.
    pub time: u64,
    /// The connection definition (or description) it ran on.
    pub connection: String,
    pub sql: String,
    pub ok: bool,
    pub millis: u64,
    /// Rows returned or changed.
    pub rows: Option<usize>,
    /// Why it failed.
    pub error: Option<String>,
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// How history entries are searched.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Text the statement contains (case insensitive).
    pub text: String,
    /// Only this connection.
    pub connection: Option<String>,
    /// Only the ones that worked (`Some(true)`) or failed.
    pub ok: Option<bool>,
    /// Only entries at or after this time.
    pub since: Option<u64>,
}

#[derive(Debug, Default)]
pub struct History {
    dir: Option<PathBuf>,
    entries: Vec<Entry>,
    snippets: Vec<Snippet>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub name: String,
    pub sql: String,
    /// The connection it was made for (informational).
    #[serde(default)]
    pub connection: String,
}

/// SQL-34: the statement with the string values that follow `PASSWORD` or `IDENTIFIED BY`
/// (up to the end of the statement) replaced by `'***'`.
pub fn redact_secrets(sql: &str) -> String {
    use crate::sqltools::dialect::Dialect;
    use crate::sqltools::lexer::{TokenKind, tokenize};
    let toks = tokenize(sql, Dialect::Generic);
    let mut armed = false;
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    for t in &toks {
        match t.kind {
            TokenKind::Word => {
                let w = t.text(sql);
                if w.eq_ignore_ascii_case("password") || w.eq_ignore_ascii_case("identified") {
                    armed = true;
                }
            }
            TokenKind::String if armed => cuts.push((t.start, t.end)),
            _ if t.is(sql, ";") => armed = false,
            _ => {}
        }
    }
    let mut out = sql.to_string();
    for (a, b) in cuts.into_iter().rev() {
        out.replace_range(a..b, "'***'");
    }
    out
}

impl History {
    /// The history in `dir` (made when it is first written); `None`: memory only.
    pub fn open(dir: Option<PathBuf>) -> History {
        let mut h = History {
            dir,
            ..Default::default()
        };
        if let Some(d) = &h.dir {
            if let Ok(text) = std::fs::read_to_string(d.join("history.jsonl")) {
                h.entries = text
                    .lines()
                    .filter_map(|l| serde_json::from_str(l).ok())
                    .collect();
                let extra = h.entries.len().saturating_sub(KEPT);
                h.entries.drain(..extra);
            }
            if let Ok(text) = std::fs::read_to_string(d.join("snippets.json")) {
                h.snippets = serde_json::from_str(&text).unwrap_or_default();
            }
        }
        h
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Adds `e` and writes it down.
    pub fn add(&mut self, mut e: Entry) {
        e.sql = redact_secrets(&e.sql);
        if e.sql.len() > MAX_SQL {
            let mut cut = MAX_SQL;
            while !e.sql.is_char_boundary(cut) {
                cut -= 1;
            }
            e.sql.truncate(cut);
        }
        // The same statement run again moves to the end instead of piling up.
        let replaced = self.entries.last().is_some_and(|last| {
            last.sql == e.sql
                && last.connection == e.connection
                && last.ok == e.ok
                && last.error == e.error
        });
        if replaced {
            self.entries.pop();
        }
        self.entries.push(e);
        let dropped = self.entries.len() > KEPT;
        if dropped {
            let extra = self.entries.len() - KEPT;
            self.entries.drain(..extra);
        }
        self.save(replaced || dropped);
    }

    /// Writes the history down: one line appended, or the whole file when an entry
    /// replaced its twin or the oldest went.
    fn save(&self, rewrite: bool) {
        let Some(dir) = &self.dir else { return };
        if std::fs::create_dir_all(dir).is_err() {
            return;
        }
        let path = dir.join("history.jsonl");
        let line = |e: &Entry| serde_json::to_string(e).unwrap_or_default();
        match self.entries.last() {
            Some(last) if !rewrite && path.exists() => {
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(&path) {
                    let _ = writeln!(f, "{}", line(last));
                }
            }
            _ => {
                let text: String = self.entries.iter().map(|e| line(e) + "\n").collect();
                if let Err(e) = write_atomic(&path, text.as_bytes()) {
                    report(format!("Could not rewrite {}: {e}", path.display()));
                }
            }
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        if let Some(d) = &self.dir {
            let _ = std::fs::remove_file(d.join("history.jsonl"));
        }
    }

    /// The entries matching `q`, newest first.
    pub fn search(&self, q: &Query) -> Vec<&Entry> {
        let text = q.text.trim().to_lowercase();
        self.entries
            .iter()
            .rev()
            .filter(|e| text.is_empty() || e.sql.to_lowercase().contains(&text))
            .filter(|e| {
                q.connection
                    .as_ref()
                    .is_none_or(|c| e.connection.eq_ignore_ascii_case(c))
            })
            .filter(|e| q.ok.is_none_or(|ok| e.ok == ok))
            .filter(|e| q.since.is_none_or(|t| e.time >= t))
            .collect()
    }

    // ---- snippets ---------------------------------------------------------------------

    pub fn snippets(&self) -> &[Snippet] {
        &self.snippets
    }

    /// Keeps `sql` as `name` (replacing a snippet of that name).
    pub fn save_snippet(&mut self, name: &str, sql: &str, connection: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let s = Snippet {
            name: name.to_string(),
            sql: sql.to_string(),
            connection: connection.to_string(),
        };
        match self
            .snippets
            .iter_mut()
            .find(|x| x.name.eq_ignore_ascii_case(name))
        {
            Some(old) => *old = s,
            None => self.snippets.push(s),
        }
        self.snippets.sort_by_key(|x| x.name.to_lowercase());
        self.save_snippets();
    }

    pub fn delete_snippet(&mut self, name: &str) -> bool {
        let before = self.snippets.len();
        self.snippets.retain(|x| !x.name.eq_ignore_ascii_case(name));
        let removed = self.snippets.len() != before;
        if removed {
            self.save_snippets();
        }
        removed
    }

    fn save_snippets(&self) {
        let Some(dir) = &self.dir else { return };
        if std::fs::create_dir_all(dir).is_ok() {
            let path = dir.join("snippets.json");
            if let Err(e) = write_atomic(
                &path,
                serde_json::to_string_pretty(&self.snippets)
                    .unwrap_or_default()
                    .as_bytes(),
            ) {
                report(format!("Could not save {}: {e}", path.display()));
            }
        }
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }
}

static PROBLEMS: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// A failure to write the history or the snippets: kept for the IDE (`take_problems`) and printed.
fn report(text: String) {
    eprintln!("SQL history: {text}");
    let mut q = PROBLEMS.lock().unwrap_or_else(|e| e.into_inner());
    if q.len() >= 50 {
        q.remove(0);
    }
    q.push(("SQL history".to_string(), text));
}

/// The `(source, text)` failures since the last call, for the IDE to show.
pub fn take_problems() -> Vec<(String, String)> {
    std::mem::take(&mut *PROBLEMS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Writes `data` through a temporary file and a rename, so a crash never leaves a torn file.
fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    ccl::fsutil::write_atomic(path, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_not_kept() {
        // SQL-34
        let r = redact_secrets("alter user a password 'x'; select 'y'");
        assert!(
            r.contains("'***'") && !r.contains("'x'") && r.contains("'y'"),
            "{r}"
        );
        let r = redact_secrets("CREATE USER app IDENTIFIED BY 's3cret'");
        assert!(!r.contains("s3cret"), "{r}");
        assert_eq!(redact_secrets("select 'password'"), "select 'password'");
    }

    fn entry(sql: &str, connection: &str, ok: bool, time: u64) -> Entry {
        Entry {
            time,
            connection: connection.into(),
            sql: sql.into(),
            ok,
            millis: 3,
            rows: Some(1),
            error: (!ok).then(|| "boom".to_string()),
        }
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sqlrun_history_{}_{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn the_history_survives_a_restart() {
        let d = dir("persist");
        {
            let mut h = History::open(Some(d.clone()));
            h.add(entry("select 1", "Shop", true, 100));
            h.add(entry("select nope", "Shop", false, 200));
            h.add(entry("select 2", "Other", true, 300));
        }
        let h = History::open(Some(d.clone()));
        assert_eq!(h.entries().len(), 3);
        assert_eq!(h.entries()[1].error.as_deref(), Some("boom"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn it_is_searched_by_text_connection_outcome_and_time() {
        let mut h = History::open(None);
        h.add(entry("SELECT * FROM customers", "Shop", true, 100));
        h.add(entry("select nope", "Shop", false, 200));
        h.add(entry("select * from orders", "Other", true, 300));
        let sqls = |q: Query| {
            h.search(&q)
                .into_iter()
                .map(|e| e.sql.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            sqls(Query::default()),
            [
                "select * from orders",
                "select nope",
                "SELECT * FROM customers"
            ],
            "newest first"
        );
        assert_eq!(
            sqls(Query {
                text: "CUSTOMERS".into(),
                ..Default::default()
            }),
            ["SELECT * FROM customers"]
        );
        assert_eq!(
            sqls(Query {
                connection: Some("shop".into()),
                ..Default::default()
            })
            .len(),
            2
        );
        assert_eq!(
            sqls(Query {
                ok: Some(false),
                ..Default::default()
            }),
            ["select nope"]
        );
        assert_eq!(
            sqls(Query {
                since: Some(250),
                ..Default::default()
            }),
            ["select * from orders"]
        );
    }

    #[test]
    fn a_repeated_statement_does_not_pile_up_and_the_list_is_bounded() {
        let mut h = History::open(None);
        h.add(entry("select 1", "Shop", true, 1));
        h.add(entry("select 1", "Shop", true, 2));
        assert_eq!(h.entries().len(), 1);
        assert_eq!(h.entries()[0].time, 2);
        for i in 0..(KEPT + 5) {
            h.add(entry(&format!("select {i}"), "Shop", true, i as u64));
        }
        assert_eq!(h.entries().len(), KEPT);
        assert_eq!(h.entries()[0].sql, "select 5");
        let d = dir("bounded");
        let mut h = History::open(Some(d.clone()));
        for i in 0..(KEPT + 3) {
            h.add(entry(&format!("select {i}"), "Shop", true, i as u64));
        }
        let again = History::open(Some(d.clone()));
        assert_eq!(again.entries().len(), KEPT);
        assert_eq!(
            again.entries().last().unwrap().sql,
            format!("select {}", KEPT + 2)
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn snippets_are_kept_by_name() {
        let d = dir("snippets");
        {
            let mut h = History::open(Some(d.clone()));
            h.save_snippet("Top customers", "select * from customers limit 10", "Shop");
            h.save_snippet("alpha", "select 1", "");
            h.save_snippet("TOP customers", "select 2", "Shop");
            h.save_snippet("  ", "ignored", "");
        }
        let mut h = History::open(Some(d.clone()));
        assert_eq!(
            h.snippets()
                .iter()
                .map(|s| (s.name.as_str(), s.sql.as_str()))
                .collect::<Vec<_>>(),
            [("alpha", "select 1"), ("TOP customers", "select 2")]
        );
        assert!(h.delete_snippet("ALPHA"));
        assert!(!h.delete_snippet("alpha"));
        assert_eq!(History::open(Some(d.clone())).snippets().len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }
}
