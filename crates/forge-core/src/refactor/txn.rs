//! Running a resolved plan as one step: every file changes or none does
//! (a failure rolls the steps done so far back), and the whole refactoring
//! undoes as one step.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::plan::{FileSnapshot, Plan, Resolved, Source, Step};
use super::textpos::{CharEdit, EditError};
use crate::lsp::Encoding;

/// Where a plan is applied: the IDE's open editors (and the disk for what
/// is not open), or memory in tests.
pub trait Buffers: Source {
    /// Changes `path`'s text from the old text to `new` with `edits` (an
    /// open buffer takes them as one undo step).
    fn write(&mut self, path: &Path, edits: &[CharEdit], new: &str) -> Result<(), String>;
    /// Takes the last [`write`](Buffers::write) back (`old`: the text before it).
    fn unwrite(&mut self, path: &Path, old: &str) -> Result<(), String>;
    fn create(&mut self, path: &Path) -> Result<(), String>;
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String>;
    /// Makes a file with a text (undoing a delete, or an overwrite).
    fn put(&mut self, path: &Path, text: &str) -> Result<(), String>;
    fn restore(&mut self, path: &Path, snapshot: &FileSnapshot) -> Result<(), String> {
        self.put(path, &snapshot.text)
    }
    fn remove(&mut self, path: &Path) -> Result<(), String>;
}

/// What running a plan did, enough to undo it.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub label: String,
    pub steps: Vec<Step>,
    final_state: HashMap<PathBuf, (bool, Option<String>)>,
}

impl Applied {
    /// The files whose text changed.
    pub fn files(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = Vec::new();
        for s in &self.steps {
            if let Step::Write { path, .. } = s
                && !v.contains(path)
            {
                v.push(path.clone());
            }
        }
        v
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum TxnError {
    /// Not applied: the plan does not fit the files.
    Invalid(EditError),
    /// Step `step` failed; the earlier ones were rolled back (`rollback`
    /// holds what could not be).
    Failed {
        step: usize,
        message: String,
        rollback: Vec<String>,
    },
    /// The files changed since the refactoring; nothing was undone.
    ChangedSince(PathBuf),
}

impl std::fmt::Display for TxnError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TxnError::Invalid(e) => write!(f, "Nothing was changed: {e}."),
            TxnError::Failed {
                step,
                message,
                rollback,
            } if rollback.is_empty() => write!(
                f,
                "Step {} failed ({message}); everything was rolled back.",
                step + 1
            ),
            TxnError::Failed {
                step,
                message,
                rollback,
            } => write!(
                f,
                "Step {} failed ({message}); rolling back failed too: {}.",
                step + 1,
                rollback.join("; ")
            ),
            TxnError::ChangedSince(p) => {
                write!(f, "{} was edited since; nothing was undone.", p.display())
            }
        }
    }
}

fn run(step: &Step, b: &mut dyn Buffers) -> Result<(), String> {
    match step {
        Step::Write {
            path, edits, new, ..
        } => b.write(path, edits, new),
        Step::Create { path, .. } => b.create(path),
        Step::Rename { from, to, .. } => b.rename(from, to),
        Step::Delete { path, .. } => b.remove(path),
    }
}

fn reverse(step: &Step, b: &mut dyn Buffers) -> Result<(), String> {
    match step {
        Step::Write { path, old, .. } => b.unwrite(path, old),
        Step::Create { path, prior } => match prior {
            Some(t) => b.restore(path, t),
            None => b.remove(path),
        },
        Step::Rename { from, to, prior } => {
            b.rename(to, from)?;
            match prior {
                Some(t) => b.restore(to, t),
                None => Ok(()),
            }
        }
        Step::Delete { path, old } => b.restore(path, old),
    }
}

/// Checks `plan` against the files, then runs every step.  A failing step
/// rolls the earlier ones back.
pub fn apply(plan: &Plan, b: &mut dyn Buffers, enc: Encoding) -> Result<Applied, TxnError> {
    let resolved = plan.resolve(&*b, enc).map_err(TxnError::Invalid)?;
    apply_resolved(resolved, b)
}

pub fn apply_resolved(resolved: Resolved, b: &mut dyn Buffers) -> Result<Applied, TxnError> {
    let Resolved { label, steps } = resolved;
    for (i, s) in steps.iter().enumerate() {
        if let Err(message) = run(s, b) {
            let mut rollback = Vec::new();
            for done in steps[..i].iter().rev() {
                if let Err(e) = reverse(done, b) {
                    rollback.push(e);
                }
            }
            return Err(TxnError::Failed {
                step: i,
                message,
                rollback,
            });
        }
    }
    let mut final_state = HashMap::new();
    for step in &steps {
        let paths = match step {
            Step::Write { path, .. } | Step::Create { path, .. } | Step::Delete { path, .. } => {
                [path, path]
            }
            Step::Rename { from, to, .. } => [from, to],
        };
        for path in paths {
            final_state
                .entry(path.clone())
                .or_insert_with(|| (b.exists(path), b.text(path)));
        }
    }
    Ok(Applied {
        label,
        steps,
        final_state,
    })
}

/// Takes a refactoring back as one step.  Nothing is undone when a file
/// changed after it (its text is not what the refactoring left).
pub fn undo(applied: &Applied, b: &mut dyn Buffers) -> Result<(), TxnError> {
    for (path, (exists, text)) in &applied.final_state {
        let norm =
            |s: &Option<String>| s.as_deref().map(|s| super::textpos::normalize_eol(s, "\n"));
        if b.exists(path) != *exists || norm(&b.text(path)) != norm(text) {
            return Err(TxnError::ChangedSince(path.clone()));
        }
    }
    let mut failures = Vec::new();
    for s in applied.steps.iter().rev() {
        if let Err(e) = reverse(s, b) {
            failures.push(e);
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(TxnError::Failed {
            step: 0,
            message: failures.join("; "),
            rollback: Vec::new(),
        })
    }
}

/// Buffers in memory (tests, and dry runs).
#[derive(Default, Clone, Debug)]
pub struct MemBuffers {
    pub files: HashMap<PathBuf, String>,
    pub versions: HashMap<PathBuf, i32>,
    /// The call (counting `write`, `create`, `rename`, `put` and `remove`)
    /// that fails, for tests.
    pub fail_at: Option<usize>,
    pub calls: usize,
    /// Files that fail to be written (a read-only file).
    pub read_only: Vec<PathBuf>,
}

impl MemBuffers {
    pub fn with(files: &[(&str, &str)]) -> MemBuffers {
        MemBuffers {
            files: files
                .iter()
                .map(|(p, t)| (PathBuf::from(p), t.to_string()))
                .collect(),
            ..Default::default()
        }
    }
    fn tick(&mut self) -> Result<(), String> {
        self.calls += 1;
        if self.fail_at == Some(self.calls - 1) {
            Err(format!("injected failure at call {}", self.calls - 1))
        } else {
            Ok(())
        }
    }
}

impl Source for MemBuffers {
    fn text(&self, path: &Path) -> Option<String> {
        self.files.get(path).cloned()
    }
    fn version(&self, path: &Path) -> Option<i32> {
        self.versions.get(path).copied()
    }
}

impl Buffers for MemBuffers {
    fn write(&mut self, path: &Path, _edits: &[CharEdit], new: &str) -> Result<(), String> {
        self.tick()?;
        if self.read_only.iter().any(|p| p == path) {
            return Err(format!("{} is read-only", path.display()));
        }
        self.files.insert(path.to_path_buf(), new.to_string());
        if let Some(v) = self.versions.get_mut(path) {
            *v += 1;
        }
        Ok(())
    }
    fn unwrite(&mut self, path: &Path, old: &str) -> Result<(), String> {
        self.files.insert(path.to_path_buf(), old.to_string());
        Ok(())
    }
    fn create(&mut self, path: &Path) -> Result<(), String> {
        self.tick()?;
        self.files.insert(path.to_path_buf(), String::new());
        Ok(())
    }
    fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        self.tick()?;
        let t = self
            .files
            .remove(from)
            .ok_or_else(|| format!("{} is gone", from.display()))?;
        self.files.insert(to.to_path_buf(), t);
        Ok(())
    }
    fn put(&mut self, path: &Path, text: &str) -> Result<(), String> {
        self.files.insert(path.to_path_buf(), text.to_string());
        Ok(())
    }
    fn remove(&mut self, path: &Path) -> Result<(), String> {
        self.tick()?;
        self.files.remove(path);
        Ok(())
    }
}
