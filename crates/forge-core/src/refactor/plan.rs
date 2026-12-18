//! A `WorkspaceEdit` as a [`Plan`], and the plan resolved against the text
//! the files have now.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lsp_types as lt;

use super::textpos::{self, ByteEdit, CharEdit, EditError};
use crate::lsp::Encoding;

/// The text edits of one file.
#[derive(Clone, Debug, PartialEq)]
pub struct FileEdit {
    pub path: PathBuf,
    /// The document version the server computed the edits for (open
    /// documents only).
    pub version: Option<i32>,
    pub edits: Vec<lt::TextEdit>,
}

/// One change of a plan.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Edit(FileEdit),
    Create {
        path: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Delete {
        path: PathBuf,
        ignore_if_not_exists: bool,
    },
}

impl Change {
    fn touches(&self, p: &Path) -> bool {
        match self {
            Change::Edit(f) => same(&f.path, p),
            Change::Create { path, .. } | Change::Delete { path, .. } => same(path, p),
            Change::Rename { from, to, .. } => same(from, p) || same(to, p),
        }
    }
}

fn same(a: &Path, b: &Path) -> bool {
    crate::lsp::same_path(a, b)
}

/// What a refactoring does, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub label: String,
    pub changes: Vec<Change>,
}

fn edit_of(x: &lt::OneOf<lt::TextEdit, lt::AnnotatedTextEdit>) -> lt::TextEdit {
    match x {
        lt::OneOf::Left(t) => t.clone(),
        lt::OneOf::Right(a) => a.text_edit.clone(),
    }
}

impl Plan {
    pub fn new(label: impl Into<String>) -> Plan {
        Plan {
            label: label.into(),
            changes: Vec::new(),
        }
    }

    /// A plan editing one file.
    pub fn edit(label: impl Into<String>, path: &Path, edits: Vec<lt::TextEdit>) -> Plan {
        let mut p = Plan::new(label);
        p.changes.push(Change::Edit(FileEdit {
            path: path.to_path_buf(),
            version: None,
            edits,
        }));
        p
    }

    /// The plan of a server's edit (`documentChanges` win over `changes`,
    /// as the protocol says).
    pub fn from_workspace_edit(label: impl Into<String>, edit: &lt::WorkspaceEdit) -> Plan {
        let mut plan = Plan::new(label);
        match &edit.document_changes {
            Some(lt::DocumentChanges::Edits(list)) => {
                for e in list {
                    plan.push_doc_edit(e);
                }
            }
            Some(lt::DocumentChanges::Operations(ops)) => {
                for op in ops {
                    match op {
                        lt::DocumentChangeOperation::Edit(e) => plan.push_doc_edit(e),
                        lt::DocumentChangeOperation::Op(lt::ResourceOp::Create(c)) => {
                            if let Some(path) = crate::lsp::uri_to_path(&c.uri) {
                                let o = c.options.as_ref();
                                plan.changes.push(Change::Create {
                                    path,
                                    overwrite: o.and_then(|o| o.overwrite) == Some(true),
                                    ignore_if_exists: o.and_then(|o| o.ignore_if_exists)
                                        == Some(true),
                                });
                            }
                        }
                        lt::DocumentChangeOperation::Op(lt::ResourceOp::Rename(r)) => {
                            if let (Some(from), Some(to)) = (
                                crate::lsp::uri_to_path(&r.old_uri),
                                crate::lsp::uri_to_path(&r.new_uri),
                            ) {
                                let o = r.options.as_ref();
                                plan.changes.push(Change::Rename {
                                    from,
                                    to,
                                    overwrite: o.and_then(|o| o.overwrite) == Some(true),
                                    ignore_if_exists: o.and_then(|o| o.ignore_if_exists)
                                        == Some(true),
                                });
                            }
                        }
                        lt::DocumentChangeOperation::Op(lt::ResourceOp::Delete(d)) => {
                            if let Some(path) = crate::lsp::uri_to_path(&d.uri) {
                                plan.changes.push(Change::Delete {
                                    path,
                                    ignore_if_not_exists: d
                                        .options
                                        .as_ref()
                                        .and_then(|o| o.ignore_if_not_exists)
                                        == Some(true),
                                });
                            }
                        }
                    }
                }
            }
            None => {
                if let Some(changes) = &edit.changes {
                    let mut list: Vec<(PathBuf, Vec<lt::TextEdit>)> = changes
                        .iter()
                        .filter_map(|(u, e)| crate::lsp::uri_to_path(u).map(|p| (p, e.clone())))
                        .collect();
                    // A map has no order: files in path order.
                    list.sort_by(|a, b| a.0.cmp(&b.0));
                    for (path, edits) in list {
                        plan.changes.push(Change::Edit(FileEdit {
                            path,
                            version: None,
                            edits,
                        }));
                    }
                }
            }
        }
        plan.merged()
    }

    fn push_doc_edit(&mut self, e: &lt::TextDocumentEdit) {
        if let Some(path) = crate::lsp::uri_to_path(&e.text_document.uri) {
            self.changes.push(Change::Edit(FileEdit {
                path,
                version: e.text_document.version,
                edits: e.edits.iter().map(edit_of).collect(),
            }));
        }
    }

    /// Edits of one file made one change, when no create / rename / delete
    /// of it lies between them.
    pub fn merged(mut self) -> Plan {
        let mut out: Vec<Change> = Vec::new();
        for c in self.changes.drain(..) {
            if let Change::Edit(f) = &c {
                let at = out.iter().rposition(|o| o.touches(&f.path));
                if let Some(Change::Edit(prev)) = at.map(|i| &mut out[i]) {
                    prev.edits.extend(f.edits.iter().cloned());
                    prev.version = prev.version.or(f.version);
                    continue;
                }
            }
            out.push(c);
        }
        self.changes = out;
        self
    }

    /// The files whose text it edits, once each.
    pub fn edited_files(&self) -> Vec<&Path> {
        let mut v: Vec<&Path> = Vec::new();
        for c in &self.changes {
            if let Change::Edit(f) = c
                && !v.iter().any(|p| same(p, &f.path))
            {
                v.push(&f.path);
            }
        }
        v
    }

    /// The text edits of all files.
    pub fn edit_count(&self) -> usize {
        self.changes
            .iter()
            .map(|c| {
                if let Change::Edit(f) = c {
                    f.edits.len()
                } else {
                    0
                }
            })
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.changes
            .iter()
            .all(|c| matches!(c, Change::Edit(f) if f.edits.is_empty()))
    }

    /// Whether it creates, renames or deletes a file.
    pub fn has_file_ops(&self) -> bool {
        self.changes.iter().any(|c| !matches!(c, Change::Edit(_)))
    }
}

/// Where the current text of files comes from: an open buffer first, else
/// the disk.
pub trait Source {
    /// The text now; `None`: no such file.
    fn text(&self, path: &Path) -> Option<String>;
    /// A resource operation keeps the file's storage as well as its text.
    fn snapshot(&self, path: &Path) -> Option<FileSnapshot> {
        self.text(path).map(FileSnapshot::plain)
    }
    /// The version the server knows an open document by.
    fn version(&self, _path: &Path) -> Option<i32> {
        None
    }
    /// Whether the path exists (a folder too).
    fn exists(&self, path: &Path) -> bool {
        self.text(path).is_some()
    }
}

/// Text and storage needed to restore an overwritten or removed file.
#[derive(Clone, Debug, PartialEq)]
pub struct FileSnapshot {
    pub text: String,
    pub format: forge_kit::textfile::TextFormat,
    pub bytes: Option<Vec<u8>>,
    pub permissions: Option<std::fs::Permissions>,
}

impl FileSnapshot {
    pub fn plain(text: String) -> Self {
        Self {
            text,
            format: Default::default(),
            bytes: None,
            permissions: None,
        }
    }

    fn edited(mut self, text: String) -> Self {
        self.text = text;
        self.bytes = None;
        self
    }
}

/// One checked, ready to run step.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// `old` becomes `new`; `edits` as the editor takes them.
    Write {
        path: PathBuf,
        old: String,
        new: String,
        edits: Vec<CharEdit>,
    },
    /// A new empty file; `prior` is what an overwritten file held.
    Create {
        path: PathBuf,
        prior: Option<FileSnapshot>,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        prior: Option<FileSnapshot>,
    },
    Delete {
        path: PathBuf,
        old: FileSnapshot,
    },
}

/// A plan checked against the files: every step can be run.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved {
    pub label: String,
    pub steps: Vec<Step>,
}

impl Resolved {
    /// The files whose text changes.
    pub fn written(&self) -> Vec<&Path> {
        self.steps
            .iter()
            .filter_map(|s| {
                if let Step::Write { path, .. } = s {
                    Some(path.as_path())
                } else {
                    None
                }
            })
            .collect()
    }
}

impl Plan {
    /// Checks the plan against the current files (nothing is changed):
    /// versions, positions, overlaps, missing and existing files.
    pub fn resolve(&self, src: &dyn Source, enc: Encoding) -> Result<Resolved, EditError> {
        let plan = self.clone().merged();
        // The text of each file as the steps so far leave it.
        let mut state: HashMap<String, Option<FileSnapshot>> = HashMap::new();
        let key = |p: &Path| {
            let k = crate::lsp::path_to_uri(p).as_str().to_string();
            if cfg!(windows) { k.to_lowercase() } else { k }
        };
        let current =
            |state: &HashMap<String, Option<FileSnapshot>>, p: &Path| -> Option<FileSnapshot> {
                match state.get(&key(p)) {
                    Some(t) => t.clone(),
                    None => src.snapshot(p),
                }
            };
        let exists = |state: &HashMap<String, Option<FileSnapshot>>, p: &Path| -> bool {
            match state.get(&key(p)) {
                Some(t) => t.is_some(),
                None => src.exists(p),
            }
        };
        let mut steps = Vec::new();
        for c in &plan.changes {
            match c {
                Change::Edit(f) => {
                    if let (Some(expected), Some(actual)) = (f.version, src.version(&f.path))
                        && expected != actual
                    {
                        return Err(EditError::Version {
                            path: f.path.clone(),
                            expected,
                            actual,
                        });
                    }
                    let storage_needed = plan.changes.iter().any(|change| {
                        !matches!(change, Change::Edit(_)) && change.touches(&f.path)
                    });
                    let snapshot = if !storage_needed && !state.contains_key(&key(&f.path)) {
                        src.text(&f.path).map(FileSnapshot::plain)
                    } else {
                        current(&state, &f.path)
                    }
                    .ok_or_else(|| EditError::Missing(f.path.clone()))?;
                    let old = snapshot.text.clone();
                    let bytes: Vec<ByteEdit> = textpos::resolve_edits(&old, &f.edits, enc)?;
                    let new = textpos::apply_resolved(&old, &bytes);
                    let edits = textpos::char_edits(&old, &bytes);
                    state.insert(key(&f.path), Some(snapshot.edited(new.clone())));
                    steps.push(Step::Write {
                        path: f.path.clone(),
                        old,
                        new,
                        edits,
                    });
                }
                Change::Create {
                    path,
                    overwrite,
                    ignore_if_exists,
                } => {
                    if exists(&state, path) {
                        if *ignore_if_exists && !*overwrite {
                            continue;
                        }
                        if !*overwrite {
                            return Err(EditError::Exists(path.clone()));
                        }
                    }
                    let prior = current(&state, path);
                    if exists(&state, path) && prior.is_none() {
                        return Err(EditError::Unsupported(format!(
                            "overwriting {} could not be undone",
                            path.display()
                        )));
                    }
                    let mut created = FileSnapshot::plain(String::new());
                    created.permissions = prior.as_ref().and_then(|s| s.permissions.clone());
                    state.insert(key(path), Some(created));
                    steps.push(Step::Create {
                        path: path.clone(),
                        prior,
                    });
                }
                Change::Rename {
                    from,
                    to,
                    overwrite,
                    ignore_if_exists,
                } => {
                    if !exists(&state, from) {
                        return Err(EditError::Missing(from.clone()));
                    }
                    let same_path = same(from, to);
                    if !same_path && exists(&state, to) {
                        if *ignore_if_exists && !*overwrite {
                            continue;
                        }
                        if !*overwrite {
                            return Err(EditError::Exists(to.clone()));
                        }
                    }
                    let text = current(&state, from);
                    if text.is_none() {
                        // A folder: later edits under its old name would need mapping.
                        let under = plan
                            .changes
                            .iter()
                            .any(|o| matches!(o, Change::Edit(f) if f.path.starts_with(from)));
                        if under {
                            return Err(EditError::Unsupported(format!(
                                "{} is a folder; edits inside it are not supported",
                                from.display()
                            )));
                        }
                    }
                    let prior = if same_path { None } else { current(&state, to) };
                    if !same_path && exists(&state, to) && prior.is_none() {
                        return Err(EditError::Unsupported(format!(
                            "overwriting {} could not be undone",
                            to.display()
                        )));
                    }
                    state.insert(key(from), None);
                    state.insert(key(to), text);
                    steps.push(Step::Rename {
                        from: from.clone(),
                        to: to.clone(),
                        prior,
                    });
                }
                Change::Delete {
                    path,
                    ignore_if_not_exists,
                } => {
                    if !exists(&state, path) {
                        if *ignore_if_not_exists {
                            continue;
                        }
                        return Err(EditError::Missing(path.clone()));
                    }
                    let Some(old) = current(&state, path) else {
                        return Err(EditError::Unsupported(format!(
                            "deleting the folder {} could not be undone",
                            path.display()
                        )));
                    };
                    state.insert(key(path), None);
                    steps.push(Step::Delete {
                        path: path.clone(),
                        old,
                    });
                }
            }
        }
        Ok(Resolved {
            label: plan.label.clone(),
            steps,
        })
    }
}
