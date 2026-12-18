//! Secondary language startup and background preparation of generated Rust projects.

use super::*;
use std::sync::{Mutex, OnceLock, Weak};

fn preparation_project(path: &Path) -> PathBuf {
    let root = langs::find_project(path).map_or_else(|| path.to_path_buf(), |(root, _)| root);
    root.canonicalize().unwrap_or(root)
}

fn preparation_lock(path: &Path) -> Arc<Mutex<()>> {
    static LOCKS: OnceLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> = OnceLock::new();
    let root = preparation_project(path);
    let mut locks = LOCKS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    locks.retain(|_, lock| lock.strong_count() != 0);
    if let Some(lock) = locks.get(&root).and_then(Weak::upgrade) {
        return lock;
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(root, Arc::downgrade(&lock));
    lock
}

/// The folder of the Cargo package that holds `path`, inside the project (of any language) that holds it: a mixed project (a
/// `Cargo.toml` and a `craw.toml`) is found as the other language's, so Rust's own root is asked for apart.  A Rust module
/// of the other language's program is not one of the package's files: its generated crate reads it.
fn cargo_root_in_project(path: &Path) -> Option<PathBuf> {
    if langs::is_rust_module(path) {
        return None;
    }
    let (project, _) = langs::find_project(path)?;
    let rust = langs::rust();
    path.ancestors()
        .skip(1)
        .take_while(|dir| crate::debug::adapters::is_inside(dir, &project))
        .find(|dir| rust.is_project(dir))
        .map(Path::to_path_buf)
}

pub(super) struct RootPreparation {
    path: PathBuf,
    editor: ComponentId,
    project: PathBuf,
}

impl Ide {
    /// Starts a secondary session in its own project, or in its generated Rust project.
    pub fn start_session_for(&mut self, app: &mut App, path: &Path) {
        let l = self.lsp.language();
        let Some(server) = l.server() else { return };
        if self.lsp.root_preparation.is_some()
            || !server.enabled(&self.tool_paths_for(l.id(), path))
        {
            return;
        }
        if l.id() == "rust" && self.rust_start_held(app) {
            return;
        }
        self.lsp.tried = true;
        let own = langs::find_project(path)
            .filter(|(_, project)| project.id() == l.id())
            .map(|(root, _)| root)
            .or_else(|| {
                (l.id() == "rust")
                    .then(|| cargo_root_in_project(path))
                    .flatten()
            });
        let root = if server.needs_project() {
            if own.is_none() && l.id() == "rust" {
                // Preparing may run a language hook (a compiler): not in an untrusted project (TRUST-02).
                let home = langs::find_project(path)
                    .map(|(r, _)| r)
                    .or_else(|| path.parent().map(Path::to_path_buf));
                if home.is_some_and(|h| !self.path_trusted(&h)) {
                    self.set_lsp_status(
                        app,
                        "rust-analyzer: off in Restricted Mode (trust the folder to start it)",
                    );
                    return;
                }
                self.prepare_rust_root(app, path);
                return;
            }
            own
        } else {
            own.or_else(|| self.session_folder_for(path))
                .or_else(|| path.parent().map(Path::to_path_buf))
        };
        if let Some(root) = root {
            self.start_server(app, &root);
        }
    }

    fn rust_start_held(&mut self, app: &mut App) -> bool {
        if self.analyzer_paused {
            self.set_lsp_status(app, "rust-analyzer: paused (click to resume)");
            true
        } else if settings::analyzer_start_mode(&self.settings.analyzer_start) == "manual" {
            self.set_lsp_status(app, "rust-analyzer: not started (click to start)");
            true
        } else {
            false
        }
    }

    fn prepare_rust_root(&mut self, app: &mut App, path: &Path) {
        if self.lsp.root_preparation.is_some() || self.rust_start_held(app) {
            return;
        }
        let Some(i) = self.doc_index(path) else {
            // Nothing to prepare for a file that is not open: allow a later start attempt.
            self.lsp.tried = false;
            return;
        };
        let job = Arc::new(RootPreparation {
            path: path.to_path_buf(),
            editor: self.docs[i].editor.id(),
            project: preparation_project(path),
        });
        self.lsp.root_preparation = Some(job.clone());
        self.lsp.tried = true;
        self.set_lsp_status(app, "rust-analyzer: preparing project...");
        let (sender, me) = (app.sender(), self.me());
        let pending = Arc::downgrade(&job);
        let path = job.path.clone();
        let spawned = std::thread::Builder::new()
            .name("rust-project-preparation".into())
            .spawn(move || {
                // A language hook can run a compiler (Craw's `shadow` command).
                let lock = preparation_lock(&path);
                let guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let Some(job) = pending.upgrade() else { return };
                let root = langs::rust_root_for(&job.path);
                drop(guard);
                sender.queue(move |app| {
                    app.defer_until_back(me, move |app| {
                        app.with_taken_as::<Ide, _>(me, |app, ide| {
                            ide.rust_root_prepared(app, job, root);
                        });
                    });
                });
            });
        if let Err(error) = spawned {
            self.lsp.root_preparation = None;
            self.lsp.tried = false;
            self.set_lsp_status(app, "rust-analyzer: project preparation failed");
            let text = format!(
                "Could not prepare Rust analysis for {}: {error}",
                job.path.display()
            );
            self.add_output(app, text.clone());
            self.notify(
                app,
                crate::designer::ide::notifications::Severity::Error,
                "Language server",
                Some(crate::designer::ide::notifications::Action::open_pane(
                    "Open Output",
                    "output",
                )),
                &text,
            );
        }
    }

    fn rust_root_prepared(
        &mut self,
        app: &mut App,
        job: Arc<RootPreparation>,
        root: Option<PathBuf>,
    ) {
        let matches = |session: &LspState| {
            session
                .root_preparation
                .as_ref()
                .is_some_and(|pending| Arc::ptr_eq(pending, &job))
        };
        let parked = if matches(&self.lsp) {
            None
        } else if let Some(i) = self.lsp_parked.iter().position(matches) {
            Some(i)
        } else {
            return;
        };
        if let Some(i) = parked {
            std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
        }
        self.lsp.root_preparation = None;
        let document_open = self
            .docs
            .iter()
            .any(|doc| doc.editor.id() == job.editor && doc.path == job.path);
        if self.rust_start_held(app) {
            self.lsp.tried = false;
        } else if !document_open {
            self.lsp.tried = false;
            let survivor = self
                .docs
                .iter()
                .find(|doc| {
                    doc.path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("rs"))
                        && preparation_project(&doc.path) == job.project
                        && session_matches(
                            &self.workspace,
                            &self.lsp,
                            self.lsp.lang,
                            &self.path_home(&doc.path),
                        )
                })
                .map(|doc| doc.path.clone());
            match survivor {
                Some(path) => self.prepare_rust_root(app, &path),
                None => self.set_lsp_status(app, "rust-analyzer: not started"),
            }
        } else if let Some(root) = root {
            self.start_server(app, &root);
        } else {
            self.set_lsp_status(app, "rust-analyzer: no analysis project");
            self.add_output(
                app,
                format!(
                    "Could not prepare a Rust analysis project for {}.",
                    job.path.display()
                ),
            );
        }
        if let Some(i) = parked {
            std::mem::swap(&mut self.lsp, &mut self.lsp_parked[i]);
        }
    }
}

#[cfg(test)]
#[path = "session_startup_tests.rs"]
mod tests;
