//! The notes database.  `MIGRATIONS` brings a file of any older version
//! up to date: SQLite's `user_version` counts the steps it has had.

use std::path::Path;

use rusqlite::{Connection, Params, Result, Row, params};

/// The schema, a step per change: add steps at the end, never edit one
/// that has shipped.
const MIGRATIONS: &[&str] = &[
    "CREATE TABLE notes (
        id INTEGER PRIMARY KEY,
        text TEXT NOT NULL,
        created TEXT NOT NULL DEFAULT (datetime('now'))
    );",
    "ALTER TABLE notes ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
     CREATE INDEX notes_by_pinned ON notes (pinned);",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    pub id: i64,
    pub text: String,
    pub created: String,
    pub pinned: bool,
}

impl Note {
    fn from_row(row: &Row) -> Result<Note> {
        Ok(Note { id: row.get("id")?, text: row.get("text")?, created: row.get("created")?, pinned: row.get("pinned")? })
    }
}

pub struct Notes {
    conn: Connection,
}

impl Notes {
    /// Opens (or makes) the database file and migrates it.
    pub fn open(path: &Path) -> Result<Notes> {
        Notes::migrate(Connection::open(path)?)
    }

    #[cfg(test)]
    fn in_memory() -> Result<Notes> {
        Notes::migrate(Connection::open_in_memory()?)
    }

    /// Runs the steps the database has not had, all or none.
    fn migrate(mut conn: Connection) -> Result<Notes> {
        let done: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let tx = conn.transaction()?;
        for (step, sql) in MIGRATIONS.iter().enumerate().skip(done as usize) {
            tx.execute_batch(sql)?;
            tx.pragma_update(None, "user_version", step as i64 + 1)?;
        }
        tx.commit()?;
        Ok(Notes { conn })
    }

    /// Adds a note: its id.
    pub fn add(&self, text: &str) -> Result<i64> {
        self.conn.execute("INSERT INTO notes (text) VALUES (?1)", params![text])?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Every note, pinned first.
    pub fn list(&self) -> Result<Vec<Note>> {
        self.query("SELECT * FROM notes ORDER BY pinned DESC, id", ())
    }

    /// The notes containing `text` (the ? parameter keeps it out of the SQL).
    pub fn search(&self, text: &str) -> Result<Vec<Note>> {
        self.query("SELECT * FROM notes WHERE text LIKE '%' || ?1 || '%' ORDER BY pinned DESC, id", params![text])
    }

    /// Pins or unpins a note: whether it exists.
    pub fn pin(&self, id: i64, pinned: bool) -> Result<bool> {
        Ok(self.conn.execute("UPDATE notes SET pinned = ?1 WHERE id = ?2", params![pinned, id])? == 1)
    }

    /// Deletes a note: whether it existed.
    pub fn delete(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM notes WHERE id = ?1", params![id])? == 1)
    }

    fn query(&self, sql: &str, args: impl Params) -> Result<Vec<Note>> {
        let mut statement = self.conn.prepare(sql)?;
        let notes = statement.query_map(args, Note::from_row)?.collect();
        notes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_search_pin_delete() {
        let notes = Notes::in_memory().unwrap();
        let milk = notes.add("buy milk").unwrap();
        let call = notes.add("call Ada").unwrap();
        assert_eq!(notes.search("milk").unwrap().len(), 1);
        assert!(notes.pin(call, true).unwrap());
        let all = notes.list().unwrap();
        assert_eq!(all.iter().map(|n| n.id).collect::<Vec<_>>(), [call, milk], "pinned first");
        assert!(notes.delete(milk).unwrap());
        assert!(!notes.delete(milk).unwrap());
        assert!(!notes.pin(99, true).unwrap());
    }

    #[test]
    fn text_is_a_parameter_not_sql() {
        let notes = Notes::in_memory().unwrap();
        notes.add("it's 100% fine; DROP TABLE notes").unwrap();
        assert_eq!(notes.search("'").unwrap().len(), 1);
        assert_eq!(notes.list().unwrap().len(), 1);
    }

    #[test]
    fn a_file_is_migrated_once() {
        let dir = std::env::temp_dir().join(format!("$ID-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.db");
        let _ = std::fs::remove_file(&path);
        let id = Notes::open(&path).unwrap().add("kept").unwrap();
        let again = Notes::open(&path).unwrap();
        assert_eq!(again.list().unwrap()[0].id, id);
        let version: i64 = again.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, MIGRATIONS.len() as i64);
        drop(again);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
