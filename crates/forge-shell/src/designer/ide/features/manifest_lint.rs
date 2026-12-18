//! Inline linting of `Cargo.toml` and `craw.toml`: squiggles in the editor and rows in Problems.
//!
//! The pure linter is `forge_pkg::lint`.  It runs when a manifest opens, 300 ms after an edit
//! and on save.  What rust-analyzer says about a manifest it cannot load (with the file and
//! `line N, column M` in the text) is put on that line too, instead of a dialog
//! ([`Ide::manifest_server_message`]); the same problem is shown once.

use std::time::{Duration, Instant};

use super::*;
use crate::designer::workspace;
use crate::pkg::lint::{self as mlint, Flavor, ManifestDiag, Severity};
use crate::pkg::tool_error::{self, ManifestError};
use ccl::extra::{DiagnosticSeverity, EditorDiagnostic, TextPos, TextRange};

/// The wait after the last edit.
const DEBOUNCE: Duration = Duration::from_millis(300);
/// The code of a finding that came from the language server's message.
const LOAD_CODE: &str = "manifest-load";

/// A finding and who said it.
#[derive(Clone, Debug)]
struct Entry {
    diag: ManifestDiag,
    source: String,
}

#[derive(Default)]
pub struct ManifestLintFeature {
    /// The linter's findings per file.
    found: Vec<(PathBuf, Vec<Entry>)>,
    /// What the server said per file.
    server: Vec<(PathBuf, Vec<Entry>)>,
    /// Files edited, with when to lint them.
    due: Vec<(PathBuf, Instant)>,
    /// Counts every change Problems must redraw for.
    revision: u64,
}

fn slot<'a>(list: &'a mut Vec<(PathBuf, Vec<Entry>)>, path: &Path) -> &'a mut Vec<Entry> {
    let n = match list.iter().position(|(p, _)| workspace::same_path(p, path)) {
        Some(n) => n,
        None => {
            list.push((path.to_path_buf(), Vec::new()));
            list.len() - 1
        }
    };
    &mut list[n].1
}

fn entries<'a>(list: &'a [(PathBuf, Vec<Entry>)], path: &Path) -> &'a [Entry] {
    list.iter()
        .find(|(p, _)| workspace::same_path(p, path))
        .map_or(&[], |(_, e)| e)
}

/// Whether an editor diagnostic is one this feature set (the language server's merge keeps them).
pub fn is_manifest_diagnostic(d: &EditorDiagnostic) -> bool {
    d.code.as_deref() == Some(LOAD_CODE)
        || matches!(d.source.as_deref(), Some("Cargo.toml" | "craw.toml"))
}

fn rank(s: Severity) -> u8 {
    match s {
        Severity::Error => 0,
        Severity::Warning => 1,
    }
}

impl ManifestLintFeature {
    /// The lint's findings, then the server's that the lint does not already say on that line.
    fn merged(&self, path: &Path) -> Vec<Entry> {
        let lint = entries(&self.found, path);
        let said = |line: usize| {
            lint.iter()
                .any(|e| e.diag.severity == Severity::Error && e.diag.line == line)
        };
        lint.iter()
            .cloned()
            .chain(
                entries(&self.server, path)
                    .iter()
                    .filter(|e| !said(e.diag.line))
                    .cloned(),
            )
            .collect()
    }

    fn has_error(&self, path: &Path) -> bool {
        entries(&self.found, path)
            .iter()
            .any(|e| e.diag.severity == Severity::Error)
    }

    /// Lints the open manifest `path` and puts the findings in its editor.
    fn lint_now(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        self.due.retain(|(p, _)| !workspace::same_path(p, path));
        let (Some(flavor), Some(editor)) = (Flavor::of(path), ide.editor_of(path)) else {
            return;
        };
        let text = app[editor].text();
        let found = mlint::lint(flavor, &text, path.parent())
            .into_iter()
            .map(|diag| Entry {
                diag,
                source: flavor.source().into(),
            })
            .collect();
        *slot(&mut self.found, path) = found;
        self.changed(ide, app, path);
    }

    /// Redraws the squiggles of `path` and tells Problems.
    fn changed(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        self.revision += 1;
        self.found.retain(|(_, e)| !e.is_empty());
        self.server.retain(|(_, e)| !e.is_empty());
        let mine: Vec<EditorDiagnostic> = self.merged(path).iter().map(editor_diagnostic).collect();
        for i in ide.doc_tabs_of(path) {
            let editor = ide.docs[i].editor;
            let mut all: Vec<EditorDiagnostic> = app[editor]
                .diagnostics()
                .iter()
                .filter(|d| !is_manifest_diagnostic(d))
                .cloned()
                .collect();
            all.extend(mine.iter().cloned());
            app[editor].set_diagnostics(all);
        }
    }

    fn forget(&mut self, ide: &mut Ide, app: &mut App, path: &Path) {
        self.due.retain(|(p, _)| !workspace::same_path(p, path));
        slot(&mut self.found, path).clear();
        slot(&mut self.server, path).clear();
        self.changed(ide, app, path);
    }

    /// Applies the "did you mean" fix of the finding at `line` (the one under `col` first).
    fn quick_fix(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        path: &Path,
        line: usize,
        col: Option<usize>,
    ) -> bool {
        let Some(editor) = ide.editor_of(path) else {
            return false;
        };
        let fixes: Vec<&ManifestDiag> = entries(&self.found, path)
            .iter()
            .map(|e| &e.diag)
            .filter(|d| d.line == line && d.fix.is_some())
            .collect();
        let under = |d: &&ManifestDiag| col.is_some_and(|c| (d.col..=d.end_col).contains(&c));
        let Some(d) = fixes.iter().find(|d| under(d)).or(fixes.first()) else {
            return false;
        };
        let Some(new) = d.fix.clone() else {
            return false;
        };
        let range = TextRange::new(TextPos::new(d.line, d.col), TextPos::new(d.line, d.end_col));
        let applied = app
            .with_taken_as::<CodeEdit, _>(editor.id(), |app, ed| {
                ed.apply_edits(app, &[(range, new.clone())])
            })
            .unwrap_or(false);
        if applied {
            ide.set_status(
                app,
                format!("Replaced with `{new}` (unsaved; Ctrl+Z undoes it)."),
            );
        }
        applied
    }

    /// Puts a manifest error of the language server on its line; `true`: said inline, no dialog.
    fn server_message(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        server: &str,
        e: &ManifestError,
    ) -> bool {
        let Some(path) = resolve(ide, &e.file) else {
            return false;
        };
        let Some((line, col)) = e.at else {
            // No position: the lint, when it knows the problem, says it already.
            return self.has_error(&path);
        };
        let (line, col) = (line.saturating_sub(1), col.saturating_sub(1));
        let end_col = ide.editor_of(&path).map_or(col + 1, |ed| {
            let text = app[ed].line_text(line);
            let word = text
                .chars()
                .skip(col)
                .take_while(|c| !c.is_whitespace())
                .count();
            col + word.max(1)
        });
        let diag = ManifestDiag {
            line,
            col,
            end_col,
            severity: Severity::Error,
            code: LOAD_CODE,
            message: e.message.clone(),
            fix: None,
        };
        *slot(&mut self.server, &path) = vec![Entry {
            diag,
            source: server.into(),
        }];
        self.changed(ide, app, &path);
        true
    }
}

fn editor_diagnostic(e: &Entry) -> EditorDiagnostic {
    let d = &e.diag;
    EditorDiagnostic {
        range: TextRange::new(TextPos::new(d.line, d.col), TextPos::new(d.line, d.end_col)),
        severity: match d.severity {
            Severity::Error => DiagnosticSeverity::Error,
            Severity::Warning => DiagnosticSeverity::Warning,
        },
        message: d.message.clone(),
        source: Some(e.source.clone()),
        code: Some(d.code.into()),
        related: Vec::new(),
    }
}

/// The file a tool's message names: absolute, or relative to the project folder or an open file's.
fn resolve(ide: &Ide, file: &str) -> Option<PathBuf> {
    let p = Path::new(file);
    if p.is_absolute() {
        return Some(p.to_path_buf());
    }
    ide.project_root
        .as_ref()
        .map(|r| r.join(p))
        .filter(|f| f.is_file())
        .or_else(|| {
            ide.docs
                .iter()
                .map(|d| &d.path)
                .find(|d| d.ends_with(p))
                .cloned()
        })
}

impl IdeFeature for ManifestLintFeature {
    fn id(&self) -> &'static str {
        "manifest_lint"
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::FileOpened { path, .. } | IdeEvent::FileSaved(path)
                if Flavor::of(path).is_some() =>
            {
                // A saved file is loaded again: what the server said before is stale.
                slot(&mut self.server, path).clear();
                self.lint_now(ide, app, path);
            }
            IdeEvent::FileEdited(path) if Flavor::of(path).is_some() => {
                slot(&mut self.server, path).clear();
                self.due.retain(|(p, _)| !workspace::same_path(p, path));
                self.due
                    .push((path.to_path_buf(), Instant::now() + DEBOUNCE));
            }
            IdeEvent::FileClosed(path)
                if Flavor::of(path).is_some() && ide.doc_tabs_of(path).len() <= 1 =>
            {
                self.forget(ide, app, path);
            }
            IdeEvent::ProjectClosed(_) => {
                self.found.clear();
                self.server.clear();
                self.due.clear();
                self.revision += 1;
            }
            _ => {}
        }
    }

    fn idle(&mut self, ide: &mut Ide, app: &mut App) {
        let now = Instant::now();
        let ready: Vec<PathBuf> = self
            .due
            .iter()
            .filter(|(_, t)| *t <= now)
            .map(|(p, _)| p.clone())
            .collect();
        for path in ready {
            self.lint_now(ide, app, &path);
        }
    }
}

// ---- what the rest of the IDE asks -----------------------------------------------------------

/// Counts every change Problems must redraw for.
pub fn revision(ide: &Ide) -> u64 {
    ide.feature::<ManifestLintFeature>()
        .map_or(0, |f| f.revision)
}

/// The findings as Problems rows.
pub fn problems(ide: &Ide) -> Vec<lsp::Problem> {
    let Some(f) = ide.feature::<ManifestLintFeature>() else {
        return Vec::new();
    };
    f.found
        .iter()
        .chain(f.server.iter())
        .map(|(p, _)| p)
        .fold(Vec::<&PathBuf>::new(), |mut seen, p| {
            if !seen.iter().any(|q| workspace::same_path(q, p)) {
                seen.push(p);
            }
            seen
        })
        .into_iter()
        .flat_map(|path| {
            f.merged(path).into_iter().map(move |e| lsp::Problem {
                path: path.clone(),
                pos: TextPos::new(e.diag.line, e.diag.col),
                rank: rank(e.diag.severity),
                message: e.diag.message,
                code: Some(e.diag.code.into()),
                source: e.source,
                lsp: None,
                detail: None,
            })
        })
        .collect()
}

impl Ide {
    /// Ctrl+. in a manifest: the "did you mean" fix at the caret's line; `false` when there is none.
    pub fn manifest_quick_fix(&mut self, app: &mut App) -> bool {
        let Some(i) = self.active_doc(app) else {
            return false;
        };
        let (path, caret) = (self.docs[i].path.clone(), app[self.docs[i].editor].caret());
        Flavor::of(&path).is_some()
            && self
                .with_feature::<ManifestLintFeature, _>(app, |f, ide, app| {
                    f.quick_fix(ide, app, &path, caret.line, Some(caret.col))
                })
                .unwrap_or(false)
    }

    /// The Problems pane's quick fix of a manifest finding.
    pub fn manifest_quick_fix_problem(&mut self, app: &mut App, p: &lsp::Problem) -> bool {
        Flavor::of(&p.path).is_some()
            && self
                .with_feature::<ManifestLintFeature, _>(app, |f, ide, app| {
                    f.quick_fix(ide, app, &p.path, p.pos.line, Some(p.pos.col))
                })
                .unwrap_or(false)
    }

    /// A language server's error or warning `text`: when it is about a manifest with a position,
    /// the finding goes on that line and `true` says no dialog is needed (the caller keeps the
    /// line in Output).  A manifest the linter already flags counts too.
    pub fn manifest_server_message(&mut self, app: &mut App, server: &str, text: &str) -> bool {
        let Some(e) = tool_error::manifest_error(text) else {
            return false;
        };
        self.with_feature::<ManifestLintFeature, _>(app, |f, ide, app| {
            f.server_message(ide, app, server, &e)
        })
        .unwrap_or(false)
    }
}
