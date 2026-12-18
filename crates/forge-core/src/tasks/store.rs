//! The tasks of one project and their file.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::model::{ContextEntry, Status, Task, now_secs, valid_date};

#[derive(Default, Serialize, Deserialize)]
struct FileData {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    next_id: u64,
    #[serde(default)]
    active: Option<u64>,
    #[serde(default)]
    tasks: Vec<Task>,
}

/// The file of the project at `root` in the folder `dir` (keyed by a hash of the root, like the session).
pub fn store_file(dir: &Path, root: &Path) -> PathBuf {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in root
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase()
        .bytes()
    {
        h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
    }
    let name: String = root
        .file_name()
        .map(|n| {
            n.to_string_lossy()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect()
        })
        .unwrap_or_default();
    dir.join(format!("{name}-{h:016x}.json"))
}

/// The tasks of one project.
#[derive(Debug, Default)]
pub struct TaskStore {
    root: PathBuf,
    file: Option<PathBuf>,
    tasks: Vec<Task>,
    active: Option<u64>,
    next_id: u64,
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

fn is_abs(s: &str) -> bool {
    s.starts_with('/') || s.contains(":/") || Path::new(s).is_absolute()
}

impl TaskStore {
    /// An empty store that is not saved anywhere.
    pub fn new(root: &Path) -> TaskStore {
        TaskStore {
            root: root.to_path_buf(),
            file: None,
            tasks: Vec::new(),
            active: None,
            next_id: 1,
        }
    }

    /// Reads `file` (a missing or corrupt file gives an empty store); saves go there.
    pub fn load(root: &Path, file: &Path) -> TaskStore {
        let mut s = TaskStore::new(root);
        s.file = Some(file.to_path_buf());
        let Ok(text) = std::fs::read_to_string(file) else {
            return s;
        };
        match serde_json::from_str::<FileData>(&text) {
            Ok(d) => {
                s.next_id = d
                    .next_id
                    .max(
                        d.tasks
                            .iter()
                            .map(|t| t.id.saturating_add(1))
                            .max()
                            .unwrap_or(1),
                    )
                    .max(1);
                s.active = d.active.filter(|a| {
                    d.tasks
                        .iter()
                        .any(|t| t.id == *a && t.status == Status::Open)
                });
                s.tasks = d.tasks;
            }
            Err(e) => {
                // The next save replaces the file: keep the unreadable one beside it, so no task is lost unseen.
                let keep = file.with_extension("json.corrupt");
                forge_kit::workflow::report_problem(
                    "Tasks",
                    format!(
                        "{} could not be read ({e}); a copy was kept as {}",
                        file.display(),
                        keep.display()
                    ),
                );
                let _ = std::fs::copy(file, &keep);
            }
        }
        s
    }

    /// Writes the file: a temporary file beside it, then a rename.
    pub fn save(&self) -> std::io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let data = FileData {
            version: 1,
            next_id: self.next_id,
            active: self.active,
            tasks: self.tasks.clone(),
        };
        let text = serde_json::to_string_pretty(&data).map_err(std::io::Error::other)?;
        ccl::fsutil::write_atomic(file, text.as_bytes())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    pub fn tasks(&self) -> &[Task] {
        &self.tasks
    }

    pub fn get(&self, id: u64) -> Option<&Task> {
        self.tasks.iter().find(|t| t.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.tasks.iter_mut().find(|t| t.id == id)
    }

    pub fn active(&self) -> Option<&Task> {
        self.active.and_then(|a| self.get(a))
    }

    pub fn active_id(&self) -> Option<u64> {
        self.active
    }

    pub fn open_count(&self) -> usize {
        self.tasks
            .iter()
            .filter(|t| t.status == Status::Open)
            .count()
    }

    pub fn create(&mut self, title: &str) -> u64 {
        let id = self.next_id.max(1);
        self.next_id = id.saturating_add(1);
        let title = title.trim();
        self.tasks.push(Task {
            id,
            title: if title.is_empty() {
                "Untitled task".into()
            } else {
                title.into()
            },
            created: now_secs(),
            ..Task::default()
        });
        id
    }

    pub fn rename(&mut self, id: u64, title: &str) -> bool {
        let title = title.trim();
        match self.get_mut(id) {
            Some(t) if !title.is_empty() => {
                t.title = title.into();
                true
            }
            _ => false,
        }
    }

    pub fn set_notes(&mut self, id: u64, notes: &str) -> bool {
        self.get_mut(id)
            .map(|t| t.notes = notes.to_string())
            .is_some()
    }

    /// Sets (`Some("2026-11-02")`) or clears (`None` or empty) the due date; false for a bad date.
    pub fn set_due(&mut self, id: u64, due: Option<&str>) -> bool {
        let due = due.map(str::trim).filter(|d| !d.is_empty());
        if due.is_some_and(|d| !valid_date(d)) {
            return false;
        }
        self.get_mut(id)
            .map(|t| t.due = due.map(str::to_string))
            .is_some()
    }

    /// Marks the task done (it stops being the active one).
    pub fn set_done(&mut self, id: u64) -> bool {
        if self.active == Some(id) {
            self.active = None;
        }
        self.get_mut(id)
            .map(|t| {
                t.status = Status::Done;
                t.completed = Some(now_secs());
            })
            .is_some()
    }

    pub fn reopen(&mut self, id: u64) -> bool {
        self.get_mut(id)
            .map(|t| {
                t.status = Status::Open;
                t.completed = None;
            })
            .is_some()
    }

    pub fn delete(&mut self, id: u64) -> bool {
        if self.active == Some(id) {
            self.active = None;
        }
        let n = self.tasks.len();
        self.tasks.retain(|t| t.id != id);
        self.tasks.len() != n
    }

    /// Makes the task the active one (the only one); false for a missing or done task.
    pub fn activate(&mut self, id: u64) -> bool {
        if self.get(id).is_none_or(|t| t.status != Status::Open) {
            return false;
        }
        self.active = Some(id);
        true
    }

    pub fn deactivate(&mut self) {
        self.active = None;
    }

    pub fn add_time(&mut self, id: u64, secs: u64) {
        if let Some(t) = self.get_mut(id) {
            t.time_spent_secs = t.time_spent_secs.saturating_add(secs);
        }
    }

    /// `path` as stored: relative to the root with forward slashes, else absolute.
    pub fn relative(&self, path: &Path) -> String {
        let (p, r) = (norm(path), norm(&self.root));
        let r = r.trim_end_matches('/');
        if p.len() > r.len()
            && p.is_char_boundary(r.len())
            && p[..r.len()].eq_ignore_ascii_case(r)
            && p.as_bytes()[r.len()] == b'/'
        {
            p[r.len() + 1..].to_string()
        } else {
            p
        }
    }

    /// Whether `path` lies inside the project folder.
    pub fn contains(&self, path: &Path) -> bool {
        !is_abs(&self.relative(path))
    }

    /// A stored path as a file path under the current root.
    pub fn resolve(&self, stored: &str) -> PathBuf {
        if is_abs(stored) {
            PathBuf::from(stored)
        } else {
            self.root.join(stored)
        }
    }

    /// Replaces the context of a task: `(absolute path, line, col, front)` per file.
    pub fn set_context(&mut self, id: u64, files: &[(PathBuf, usize, usize, bool)]) {
        let entries: Vec<ContextEntry> = files
            .iter()
            .map(|(p, line, col, front)| ContextEntry {
                path: self.relative(p),
                line: *line,
                col: *col,
                front: *front,
            })
            .collect();
        if let Some(t) = self.get_mut(id) {
            t.context = entries;
        }
    }

    /// Adds a file to the context unless it is there; whether it was added.
    pub fn add_context(&mut self, id: u64, path: &Path, line: usize, col: usize) -> bool {
        let rel = self.relative(path);
        let Some(t) = self.get_mut(id) else {
            return false;
        };
        if t.context.iter().any(|e| e.path.eq_ignore_ascii_case(&rel)) {
            return false;
        }
        t.context.push(ContextEntry {
            path: rel,
            line,
            col,
            front: false,
        });
        true
    }

    /// Whether the context of the task holds `path`.
    pub fn in_context(&self, id: u64, path: &Path) -> bool {
        let rel = self.relative(path);
        self.get(id)
            .is_some_and(|t| t.context.iter().any(|e| e.path.eq_ignore_ascii_case(&rel)))
    }

    /// The context as `(absolute path, line, col, front)`.
    pub fn context_files(&self, id: u64) -> Vec<(PathBuf, usize, usize, bool)> {
        self.get(id)
            .map(|t| {
                t.context
                    .iter()
                    .map(|e| (self.resolve(&e.path), e.line, e.col, e.front))
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::super::{format_duration, today};
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs_tasks_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_store_round_trips() {
        let d = dir("round");
        let root = d.join("proj");
        let file = store_file(&d, &root);
        let mut s = TaskStore::load(&root, &file);
        let a = s.create("First");
        let b = s.create("Second");
        s.set_notes(a, "line1\nline2");
        assert!(s.set_due(a, Some("2026-02-28")));
        assert!(!s.set_due(a, Some("2026-02-30")));
        s.add_time(a, 3900);
        s.set_context(a, &[(root.join("src").join("a.rs"), 3, 4, true)]);
        s.set_done(b);
        s.activate(a);
        s.save().unwrap();
        let t = TaskStore::load(&root, &file);
        assert_eq!(t.tasks().len(), 2);
        assert_eq!(t.active_id(), Some(a));
        assert_eq!(t.get(a).unwrap().notes, "line1\nline2");
        assert_eq!(t.get(a).unwrap().due.as_deref(), Some("2026-02-28"));
        assert_eq!(t.get(a).unwrap().time_spent_secs, 3900);
        assert_eq!(
            t.get(a).unwrap().context[0],
            ContextEntry {
                path: "src/a.rs".into(),
                line: 3,
                col: 4,
                front: true
            }
        );
        assert_eq!(t.get(b).unwrap().status, Status::Done);
        assert!(t.get(b).unwrap().completed.is_some());
        assert!(!file.with_extension("json.tmp").exists());
        assert_eq!(format_duration(3900), "1h 05m");
    }

    #[test]
    fn only_one_task_is_active() {
        let mut s = TaskStore::new(Path::new("/p"));
        let (a, b) = (s.create("a"), s.create("b"));
        assert!(s.activate(a));
        assert!(s.activate(b));
        assert_eq!(s.active_id(), Some(b));
        s.set_done(b);
        assert_eq!(s.active_id(), None);
        assert!(!s.activate(b));
        s.reopen(b);
        assert!(s.activate(b));
        s.delete(b);
        assert!(s.active().is_none());
    }

    #[test]
    fn relative_paths_survive_a_move() {
        let d = dir("move");
        let file = d.join("t.json");
        let old = d.join("old");
        let mut s = TaskStore::load(&old, &file);
        let a = s.create("a");
        s.set_context(
            a,
            &[
                (old.join("src").join("m.rs"), 1, 2, false),
                (PathBuf::from("/elsewhere/x.txt"), 0, 0, false),
            ],
        );
        s.save().unwrap();
        let new = d.join("new");
        let t = TaskStore::load(&new, &file);
        let files = t.context_files(a);
        assert_eq!(files[0].0, new.join("src/m.rs"));
        assert_eq!(files[1].0, PathBuf::from("/elsewhere/x.txt"));
        assert!(t.contains(&new.join("src/m.rs")) && !t.contains(Path::new("/elsewhere/x.txt")));
    }

    #[test]
    fn a_corrupt_file_is_ignored() {
        let d = dir("bad");
        let file = d.join("t.json");
        std::fs::write(&file, "{ not json").unwrap();
        let mut s = TaskStore::load(&d, &file);
        assert!(s.tasks().is_empty());
        assert_eq!(
            std::fs::read_to_string(file.with_extension("json.corrupt")).unwrap(),
            "{ not json"
        );
        s.create("x");
        s.save().unwrap();
        assert_eq!(TaskStore::load(&d, &file).tasks().len(), 1);
    }

    #[test]
    fn valid_date_checks_leap_years_and_format_duration_drops_the_first_minute_and_pads_minutes() {
        use super::super::valid_date;
        assert!(
            valid_date("2024-02-29")
                && !valid_date("2023-02-29")
                && !valid_date("2023-13-01")
                && !valid_date("23-1-1")
        );
        assert!(valid_date(&today()));
        assert_eq!(format_duration(0), "");
        assert_eq!(format_duration(59), "", "not \"0m\"");
        assert_eq!(format_duration(60), "1m");
        assert_eq!(format_duration(720), "12m");
    }
}
