//! A plan as a tree of files and hunks to accept or reject one by one.

use std::path::{Path, PathBuf};

use lsp_types as lt;

use super::plan::{Change, FileEdit, Plan, Source};
use super::textpos::{self, EditError, LineIndex};
use crate::lsp::Encoding;

/// One text edit of a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    /// Its index among the file's edits in the plan.
    pub index: usize,
    /// First line, counted from 1.
    pub line: u32,
    /// The lines it touches before and after.
    pub before: String,
    pub after: String,
    pub accepted: bool,
}

/// The hunks of one file.
#[derive(Clone, Debug, PartialEq)]
pub struct FilePreview {
    pub path: PathBuf,
    pub version: Option<i32>,
    pub hunks: Vec<Hunk>,
}

/// A create, rename or delete.
#[derive(Clone, Debug, PartialEq)]
pub struct OpPreview {
    pub text: String,
    pub accepted: bool,
}

/// What a row of the tree is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    File(usize),
    Hunk(usize, usize),
    Op(usize),
}

/// A row of the preview tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub depth: u8,
    pub text: String,
    /// `None`: some of the hunks.
    pub checked: Option<bool>,
    pub kind: RowKind,
}

/// The preview of a plan; [`Preview::accepted_plan`] is what to apply.
#[derive(Clone, Debug)]
pub struct Preview {
    plan: Plan,
    /// One per `Change::Edit`, in order.
    pub files: Vec<FilePreview>,
    /// One per create / rename / delete, in order.
    pub ops: Vec<OpPreview>,
    /// Notes about the plan (what rejecting an operation drops).
    pub notes: Vec<String>,
}

fn rel(p: &Path, root: Option<&Path>) -> String {
    let p = root.and_then(|r| p.strip_prefix(r).ok()).unwrap_or(p);
    p.to_string_lossy().replace('\\', "/")
}

impl Preview {
    /// Previews `plan` against the current files.  Fails like
    /// [`Plan::resolve`] does (overlaps, missing files, stale versions).
    pub fn new(plan: &Plan, src: &dyn Source, enc: Encoding) -> Result<Preview, EditError> {
        let plan = plan.clone().merged();
        // Fail early with the same errors as applying.
        plan.resolve(src, enc)?;
        let mut files = Vec::new();
        let mut ops = Vec::new();
        for c in &plan.changes {
            match c {
                Change::Edit(f) => files.push(file_preview(f, src, enc)),
                Change::Create { path, .. } => ops.push(OpPreview {
                    text: format!("Create {}", path.display()),
                    accepted: true,
                }),
                Change::Rename { from, to, .. } => ops.push(OpPreview {
                    text: format!("Rename {} to {}", from.display(), to.display()),
                    accepted: true,
                }),
                Change::Delete { path, .. } => ops.push(OpPreview {
                    text: format!("Delete {}", path.display()),
                    accepted: true,
                }),
            }
        }
        Ok(Preview {
            plan,
            files,
            ops,
            notes: Vec::new(),
        })
    }

    pub fn label(&self) -> &str {
        &self.plan.label
    }

    /// `(accepted hunks, hunks)`.
    pub fn counts(&self) -> (usize, usize) {
        let all = self.files.iter().map(|f| f.hunks.len()).sum();
        let yes = self
            .files
            .iter()
            .map(|f| f.hunks.iter().filter(|h| h.accepted).count())
            .sum();
        (yes, all)
    }

    pub fn toggle_hunk(&mut self, file: usize, hunk: usize) {
        if let Some(h) = self.files.get_mut(file).and_then(|f| f.hunks.get_mut(hunk)) {
            h.accepted = !h.accepted;
        }
    }

    pub fn set_hunk(&mut self, file: usize, hunk: usize, on: bool) {
        if let Some(h) = self.files.get_mut(file).and_then(|f| f.hunks.get_mut(hunk)) {
            h.accepted = on;
        }
    }

    pub fn set_file(&mut self, file: usize, on: bool) {
        if let Some(f) = self.files.get_mut(file) {
            f.hunks.iter_mut().for_each(|h| h.accepted = on);
        }
    }

    /// A file is on when not every hunk is.
    pub fn toggle_file(&mut self, file: usize) {
        let all = self
            .files
            .get(file)
            .is_some_and(|f| f.hunks.iter().all(|h| h.accepted));
        self.set_file(file, !all);
    }

    pub fn set_op(&mut self, op: usize, on: bool) {
        if let Some(o) = self.ops.get_mut(op) {
            o.accepted = on;
        }
    }

    pub fn set_all(&mut self, on: bool) {
        for f in 0..self.files.len() {
            self.set_file(f, on);
        }
        self.ops.iter_mut().for_each(|o| o.accepted = on);
    }

    /// Whether anything is accepted.
    pub fn any_accepted(&self) -> bool {
        self.files
            .iter()
            .any(|f| f.hunks.iter().any(|h| h.accepted))
            || self.ops.iter().any(|o| o.accepted)
    }

    /// The tree: operations first, then each file with its hunks.
    pub fn rows(&self, root: Option<&Path>) -> Vec<Row> {
        let mut rows = Vec::new();
        for (i, o) in self.ops.iter().enumerate() {
            rows.push(Row {
                depth: 0,
                text: o.text.clone(),
                checked: Some(o.accepted),
                kind: RowKind::Op(i),
            });
        }
        for (fi, f) in self.files.iter().enumerate() {
            let yes = f.hunks.iter().filter(|h| h.accepted).count();
            let checked = if yes == f.hunks.len() {
                Some(true)
            } else if yes == 0 {
                Some(false)
            } else {
                None
            };
            rows.push(Row {
                depth: 0,
                text: format!("{}  ({})", rel(&f.path, root), f.hunks.len()),
                checked,
                kind: RowKind::File(fi),
            });
            for (hi, h) in f.hunks.iter().enumerate() {
                rows.push(Row {
                    depth: 1,
                    text: format!("{}: {}", h.line, summary(&h.before, &h.after)),
                    checked: Some(h.accepted),
                    kind: RowKind::Hunk(fi, hi),
                });
            }
        }
        rows
    }

    /// The hunk as a small diff (`-` lines, `+` lines).
    pub fn diff(&self, file: usize, hunk: usize) -> String {
        let Some((f, h)) = self
            .files
            .get(file)
            .and_then(|f| f.hunks.get(hunk).map(|h| (f, h)))
        else {
            return String::new();
        };
        let mut s = format!("@@ {}:{}\n", f.path.display(), h.line);
        for l in h.before.split('\n') {
            s.push_str(&format!("- {}\n", l.trim_end_matches('\r')));
        }
        for l in h.after.split('\n') {
            s.push_str(&format!("+ {}\n", l.trim_end_matches('\r')));
        }
        s
    }

    /// What is accepted, as a plan.  Edits of a file made by an operation
    /// that is rejected are left out (they would hit the wrong file).
    pub fn accepted_plan(&mut self) -> Plan {
        self.notes.clear();
        let mut out = Plan::new(self.plan.label.clone());
        let (mut fi, mut oi) = (0, 0);
        let mut dropped: Vec<PathBuf> = Vec::new();
        for c in &self.plan.changes {
            match c {
                Change::Edit(f) => {
                    let p = &self.files[fi];
                    fi += 1;
                    if dropped.iter().any(|d| crate::lsp::same_path(d, &f.path)) {
                        self.notes.push(format!(
                            "Left out the edits in {}: its creation or rename was rejected.",
                            f.path.display()
                        ));
                        continue;
                    }
                    let edits: Vec<lt::TextEdit> = f
                        .edits
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| p.hunks.iter().any(|h| h.index == *i && h.accepted))
                        .map(|(_, e)| e.clone())
                        .collect();
                    if !edits.is_empty() {
                        out.changes.push(Change::Edit(FileEdit {
                            path: f.path.clone(),
                            version: f.version,
                            edits,
                        }));
                    }
                }
                other => {
                    let on = self.ops[oi].accepted;
                    oi += 1;
                    if on {
                        out.changes.push(other.clone());
                    } else {
                        match other {
                            Change::Create { path, .. } => dropped.push(path.clone()),
                            Change::Rename { to, .. } => dropped.push(to.clone()),
                            _ => {}
                        }
                    }
                }
            }
        }
        out
    }
}

fn file_preview(f: &FileEdit, src: &dyn Source, enc: Encoding) -> FilePreview {
    let text = src.text(&f.path).unwrap_or_default();
    let idx = LineIndex::new(&text);
    let resolved = textpos::resolve_edits(&text, &f.edits, enc).unwrap_or_default();
    let hunks = resolved
        .iter()
        .map(|e| {
            let (ls, _) = idx.line_range(idx.line_of(e.start));
            let (_, le) = idx.line_range(idx.line_of(e.end));
            let before = text[ls..le].to_string();
            let after = format!("{}{}{}", &text[ls..e.start], e.text, &text[e.end..le]);
            Hunk {
                index: e.index,
                line: idx.line_of(e.start) as u32 + 1,
                before,
                after,
                accepted: true,
            }
        })
        .collect();
    FilePreview {
        path: f.path.clone(),
        version: f.version,
        hunks,
    }
}

/// One line for a hunk: the first changed line before and after.
fn summary(before: &str, after: &str) -> String {
    let b: Vec<&str> = before.lines().collect();
    let a: Vec<&str> = after.lines().collect();
    let first = |l: &[&str]| l.first().map(|s| s.trim().to_string()).unwrap_or_default();
    let cut = |s: String| {
        if s.chars().count() > 70 {
            format!("{}...", s.chars().take(67).collect::<String>())
        } else {
            s
        }
    };
    if before == after {
        return cut(first(&b));
    }
    let more = if b.len() > 1 || a.len() > 1 {
        format!("  (+{}/-{} lines)", a.len(), b.len())
    } else {
        String::new()
    };
    format!("{}  ->  {}{more}", cut(first(&b)), cut(first(&a)))
}
