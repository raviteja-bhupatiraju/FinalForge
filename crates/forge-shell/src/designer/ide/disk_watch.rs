//! Changes made outside the IDE (VS Code beside it, git switching
//! branches): the project folder is watched
//! ([`crate::workflow::watch`]) and each burst of changes is taken in
//! here, so both editors can edit the same files.
//!
//! * An open file without unsaved edits reloads at once, as one undoable
//!   edit of only the changed lines (the caret, folds and breakpoints
//!   elsewhere stay).
//! * One with unsaved edits gets a bar over its editor: *Reload*, *Keep
//!   Mine* or *Compare* (the diff tab).  A deleted file's bar offers
//!   *Close* or *Keep*; a renamed one's tab follows it.
//! * The form open in the designer reloads (the designer asks when it has
//!   unsaved changes), and a handler renamed in the form's code is renamed
//!   in the form's events too.
//! * The Projects tree shows files that came or went, and the language
//!   servers hear of every change.
//!
//! What the IDE wrote itself is recognized by the file's modification
//! time (and, failing that, by its text), so nothing reloads in a loop.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::code::{read_text, stamp_of};
use super::*;
use crate::workflow::watch::{Batch, Change, DirWatcher};
use ccl::stdctrls::Label;

/// The folder watch and what it keeps between bursts.
#[derive(Default)]
pub struct DiskWatch {
    watcher: Option<DirWatcher>,
    /// The other roots of a workspace, each watched the same way (the active root has `watcher`).
    extra: Vec<(PathBuf, DirWatcher)>,
    /// The folder watched.
    root: Option<PathBuf>,
    /// Bursts handed over by the watching thread, not taken in yet (taken
    /// in at once, or at the next idle tick when a dialog was up).
    inbox: Arc<Mutex<Vec<(u64, Batch)>>>,
    /// Counts the watchers started; a burst of an older one is dropped.
    generation: u64,
    /// The form's unit and its handlers as last read, to follow a handler
    /// renamed in another editor.
    unit_handlers: Option<(PathBuf, Vec<String>)>,
    /// Bursts taken in so far, and when the last one was (tests and
    /// latency measurements).
    pub batches: usize,
    pub last_batch: Option<Instant>,
}

/// A button of the changed-on-disk bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskAction {
    /// Take the text on disk (the edits made here can be undone).
    Reload,
    /// Keep the text here; saving overwrites the file.
    KeepMine,
    /// The text on disk beside the text here, in a diff tab.
    Compare,
    /// Close the tab of a file deleted on disk.
    Close,
}

impl Ide {
    /// Watches the project folder (after it changed); `None` stops.
    pub fn watch_project_folder(&mut self, app: &App) {
        let root = self.project_root.clone();
        if root == self.disk.root && root.is_some() == self.disk.watcher.is_some() {
            return;
        }
        self.disk.watcher = None;
        self.disk.root = root.clone();
        self.disk.generation += 1;
        self.disk.unit_handlers = None;
        // Without it the idle check of the open files (watch_docs) still
        // notices their changes, only later.
        self.disk.watcher = root.and_then(|r| self.start_watcher(app, &r));
    }

    /// A watcher of the folder `root` that hands its bursts to [`take_disk_batches`](Self::take_disk_batches).
    fn start_watcher(&self, app: &App, root: &Path) -> Option<DirWatcher> {
        let (generation, inbox, sender, me) = (
            self.disk.generation,
            self.disk.inbox.clone(),
            app.sender(),
            self.me(),
        );
        DirWatcher::start(root, move |batch| {
            if let Ok(mut q) = inbox.lock() {
                q.push((generation, batch));
            }
            sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.take_disk_batches(app));
            });
        })
        .ok()
    }

    /// Another root of the workspace became the active one: its watcher and the old one's change places, so
    /// each root stays watched once and no folder is walked again.
    pub fn watch_active_root(&mut self, app: &App) {
        let Some(root) = self.project_root.clone() else {
            return;
        };
        let old = self
            .disk
            .root
            .replace(root.clone())
            .zip(self.disk.watcher.take());
        let at = self
            .disk
            .extra
            .iter()
            .position(|(r, _)| crate::designer::workspace::same_path(r, &root));
        self.disk.watcher = match at {
            Some(i) => Some(self.disk.extra.swap_remove(i).1),
            None => self.start_watcher(app, &root),
        };
        self.disk.extra.extend(old);
    }

    /// Watches the workspace's other roots (the active root is `watch_project_folder`'s); none for a single
    /// root.  Started again whenever the roots change.
    pub fn watch_extra_roots(&mut self, app: &App) {
        self.disk.extra.clear();
        if !self.workspace.is_multi() {
            return;
        }
        let others = self.workspace.roots.iter().filter(|r| {
            !r.is_missing()
                && !self
                    .project_root
                    .as_deref()
                    .is_some_and(|a| crate::designer::workspace::same_path(a, &r.path))
        });
        let extra = others
            .filter_map(|r| Some((r.path.clone(), self.start_watcher(app, &r.path)?)))
            .collect();
        self.disk.extra = extra;
    }

    /// Which mechanism watches the project folder (`None`: none).
    pub fn disk_watch_mechanism(&self) -> Option<&'static str> {
        self.disk.watcher.as_ref().map(|w| w.mechanism)
    }

    /// How many bursts of outside changes were taken in.
    pub fn disk_batches(&self) -> usize {
        self.disk.batches
    }

    /// Takes in the bursts the watching thread handed over.
    pub fn take_disk_batches(&mut self, app: &mut App) {
        let batches = self
            .disk
            .inbox
            .lock()
            .map(|mut q| std::mem::take(&mut *q))
            .unwrap_or_default();
        for (generation, batch) in batches {
            if generation == self.disk.generation {
                self.disk_changed(app, &batch);
            }
        }
    }

    /// Takes in one burst of changes made outside the IDE.
    pub fn disk_changed(&mut self, app: &mut App, batch: &Batch) {
        let _busy = crate::perf::busy("disk_changed");
        let _span = crate::perf::span("disk_changed");
        // Quick Open's list of the project's files is out of date.
        if batch.adds_or_removes() {
            crate::perf::index::invalidate();
        }
        self.disk.batches += 1;
        // The TODO window rescans the files that changed.
        self.with_feature::<features::todo::TodoFeature, _>(app, |f, ide, app| {
            f.disk_changed(ide, app, batch)
        });
        self.disk.last_batch = Some(Instant::now());
        // The open documents.
        let created: Vec<PathBuf> = batch
            .changes
            .iter()
            .filter(|(p, c)| *c == Change::Created && p.is_file())
            .map(|(p, _)| p.clone())
            .collect();
        let removed: Vec<&PathBuf> = batch
            .changes
            .iter()
            .filter(|(_, c)| *c == Change::Removed)
            .map(|(p, _)| p)
            .collect();
        for i in (0..self.docs.len()).rev() {
            let path = self.docs[i].path.clone();
            let touched = batch.rescan
                || batch.change_of(&path).is_some()
                || removed.iter().any(|r| path.starts_with(r));
            if !touched {
                continue;
            }
            if path.exists() {
                self.doc_changed_on_disk(app, i);
            } else if let Some(new) = self.renamed_to(app, i, &created) {
                self.retarget_doc(app, i, &new);
            } else {
                self.doc_deleted_on_disk(app, i);
            }
        }
        // The form in the designer, and the handlers in its code.
        let form = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .map(PathBuf::from);
        if let Some(form) = form {
            if batch.rescan || batch.change_of(&form).is_some() {
                self.check_form_on_disk(app);
            }
            let unit = crate::lang::form_units_for(&form).unit_path(&form);
            if batch.rescan || batch.change_of(&unit).is_some() {
                self.form_unit_changed(app, &unit);
            }
        }
        if batch.adds_or_removes() {
            self.refresh_explorer_soon(app);
        }
        let changes: Vec<(PathBuf, lsp_types::FileChangeType)> = batch
            .changes
            .iter()
            .map(|(p, c)| {
                let t = match c {
                    Change::Created => lsp_types::FileChangeType::CREATED,
                    Change::Modified => lsp_types::FileChangeType::CHANGED,
                    Change::Removed => lsp_types::FileChangeType::DELETED,
                };
                (p.clone(), t)
            })
            .collect();
        self.lsp_files_changed(&changes);
    }

    /// Document `i`'s file changed on disk: reloaded when it has no
    /// unsaved edits, else the bar asks.  A file the IDE wrote itself (the
    /// same modification time) or with the same text is left alone.
    pub fn doc_changed_on_disk(&mut self, app: &mut App, i: usize) {
        let path = self.docs[i].path.clone();
        let stamp = stamp_of(&path);
        if stamp.is_none() || stamp == self.docs[i].stamp {
            return;
        }
        let Ok(text) = self.read_as_doc(i).map(|d| d.text) else {
            return;
        };
        let editor = self.docs[i].editor;
        self.docs[i].stamp = stamp;
        let was_deleted = std::mem::take(&mut self.docs[i].deleted);
        let clean = was_deleted && std::mem::take(&mut self.docs[i].clean_when_deleted);
        if clean {
            app[editor].set_modified(false);
        }
        if text == app[editor].text() {
            if was_deleted {
                app[editor].set_modified(false);
                self.update_doc_caption(app, i);
            }
            self.hide_disk_bar(app, i);
            return;
        }
        if !app[editor].modified() {
            if !self.reload_doc(app, &path) {
                self.set_status(
                    app,
                    format!("Could not read {}; nothing was reloaded.", path.display()),
                );
                return;
            }
            // On disk now: the server checks it as saved.
            self.doc_saved(app, i);
            self.set_status(
                app,
                format!("Reloaded {} (changed outside the IDE).", path.display()),
            );
            return;
        }
        self.show_disk_bar(app, i, false);
        self.set_status(
            app,
            format!(
                "{} changed on disk and has unsaved changes here: Reload, Keep Mine or Compare.",
                self.docs[i].name()
            ),
        );
    }

    /// Whether a folder watcher reports changes of `path` (the polling skips it).
    pub(super) fn watcher_covers(&self, path: &Path) -> bool {
        let extra = self.disk.extra.iter().map(|(_, w)| w);
        self.disk
            .watcher
            .iter()
            .chain(extra)
            .any(|w| w.covers(path))
    }

    /// Document `i`'s file was deleted: its text stays (as unsaved, so it
    /// is not lost when the tab closes) and the bar offers to close it.
    pub fn doc_deleted_on_disk(&mut self, app: &mut App, i: usize) {
        if self.docs[i].deleted {
            return;
        }
        self.docs[i].deleted = true;
        self.docs[i].stamp = None;
        let editor = self.docs[i].editor;
        self.docs[i].clean_when_deleted = !app[editor].modified();
        app[editor].set_modified(true);
        self.update_doc_caption(app, i);
        self.show_disk_bar(app, i, true);
        self.set_status(
            app,
            format!(
                "{} was deleted on disk; Save writes it again.",
                self.docs[i].path.display()
            ),
        );
    }

    /// A file of the burst document `i` was renamed to: the one created
    /// with the document's text (when exactly one was).
    pub fn renamed_to(&self, app: &App, i: usize, created: &[PathBuf]) -> Option<PathBuf> {
        if app[self.docs[i].editor].modified() {
            return None;
        }
        let text = app[self.docs[i].editor].text();
        let open = |p: &Path| self.doc_index(p).is_some();
        let mut hits = created
            .iter()
            .filter(|p| !open(p) && read_text(p).is_ok_and(|(t, _)| t == text));
        let first = hits.next()?;
        hits.next().is_none().then(|| first.clone())
    }

    /// Document `i`'s file is at `new` now: the tab follows it.
    pub fn retarget_doc(&mut self, app: &mut App, i: usize, new: &Path) {
        let old = self.docs[i].path.clone();
        self.retarget_doc_quiet(app, i, new);
        self.set_status(
            app,
            format!(
                "{} was renamed to {} outside the IDE; its tab follows it.",
                old.display(),
                new.display()
            ),
        );
    }

    /// [`Ide::retarget_doc`] without the status line (the Projects tree's own renames).
    pub fn retarget_doc_quiet(&mut self, app: &mut App, i: usize, new: &Path) {
        self.features_doc_closing(app, i);
        self.doc_closing(app, i);
        self.docs[i].path = new.to_path_buf();
        self.docs[i].stamp = stamp_of(new);
        self.docs[i].deleted = false;
        self.hide_disk_bar(app, i);
        let (page, editor) = (self.docs[i].page, self.docs[i].editor);
        app[page].set_caption(self.docs[i].name());
        self.refresh_doc_image(app, i);
        app[editor].set_language(language_for(new));
        app[editor].set_highlighter(crate::lang::custom_highlighter(new));
        self.docs[i].shown_modified = false;
        self.update_doc_caption(app, i);
        self.doc_opened(app, i);
        self.features_doc_opened(app, i);
    }

    // ---- the bar --------------------------------------------------------------------

    /// Shows the changed-on-disk (or deleted) bar over document `i`.
    pub fn show_disk_bar(&mut self, app: &mut App, i: usize, deleted: bool) {
        if deleted {
            self.show_tab_disk_bar(app, i, true);
            return;
        }
        for tab in self.doc_tabs_of(&self.docs[i].path) {
            self.docs[tab].stamp = self.docs[i].stamp;
            self.docs[tab].deleted = false;
            self.show_tab_disk_bar(app, tab, false);
        }
    }

    pub(super) fn show_tab_disk_bar(&mut self, app: &mut App, i: usize, deleted: bool) {
        self.hide_disk_bar(app, i);
        let me = self.me();
        let page = self.docs[i].page;
        let bar = app.create_control::<Panel>(Some(me), page.id());
        {
            let p = &mut app[bar];
            p.set_bounds(0, 0, 600, 30);
            p.set_align(Align::Top);
            p.bevel_outer = BevelKind::None;
            p.ctl.set_color(Color::Rgb(255, 244, 206));
        }
        let buttons: &[(&str, DiskAction, &str)] = if deleted {
            &[
                ("&Close", DiskAction::Close, "Close the tab"),
                (
                    "&Keep",
                    DiskAction::KeepMine,
                    "Keep the text; Save writes the file again",
                ),
            ]
        } else {
            &[
                (
                    "&Reload",
                    DiskAction::Reload,
                    "Take the text on disk (Undo brings the edits made here back)",
                ),
                (
                    "&Keep Mine",
                    DiskAction::KeepMine,
                    "Keep the text here; Save overwrites the file",
                ),
                (
                    "Co&mpare",
                    DiskAction::Compare,
                    "Show the text on disk beside the text here",
                ),
            ]
        };
        let mut x = 4;
        let path = self.docs[i].path.clone();
        for &(caption, action, hint) in buttons {
            let b = app.create_control::<Button>(Some(me), bar.id());
            let w = 16 + 7 * caption.len() as i32;
            app[b].ctl.set_caption(caption);
            app[b].ctl.set_bounds(x, 4, w, 22);
            app[b].ctl.set_hint(hint);
            app[b].ctl.set_show_hint(true);
            let p = path.clone();
            app[b].ctl.on_click.set(move |app, _, _| {
                let p = p.clone();
                app.with_taken_as::<Ide, _>(me, |app, ide| ide.disk_bar_action(app, &p, action));
            });
            x += w + 4;
        }
        let label = app.create_control::<Label>(Some(me), bar.id());
        let name = self.docs[i].name();
        let text = if deleted {
            format!("{name} was deleted on disk.")
        } else {
            format!("{name} changed on disk, and has unsaved changes here.")
        };
        app[label].ctl.set_caption(text.clone());
        app[label].ctl.set_position(x + 8, 8);
        self.docs[i].disk_bar = Some((bar, text));
    }

    pub fn hide_disk_bar(&mut self, app: &mut App, i: usize) {
        if let Some((bar, _)) = self.docs[i].disk_bar.take()
            && app.exists(bar.id())
        {
            app.destroy(bar);
        }
    }

    /// What the bar over `path`'s tab says (`None`: there is no bar).
    pub fn disk_bar_text(&self, path: &Path) -> Option<String> {
        self.doc_index(path)
            .and_then(|i| self.docs[i].disk_bar.as_ref())
            .map(|(_, t)| t.clone())
    }

    /// A button of the bar over `path`'s tab.
    pub fn disk_bar_action(&mut self, app: &mut App, path: &Path, action: DiskAction) {
        let Some(i) = self.doc_index(path) else {
            return;
        };
        match action {
            DiskAction::Reload => {
                if !self.reload_doc(app, path) {
                    self.set_status(
                        app,
                        format!("Could not read {}; nothing was reloaded.", path.display()),
                    );
                    return;
                }
                self.doc_saved(app, i);
                self.set_status(
                    app,
                    format!(
                        "Reloaded {} from disk (Undo brings your edits back).",
                        path.display()
                    ),
                );
            }
            DiskAction::KeepMine => {
                for j in self.doc_tabs_of(path) {
                    self.hide_disk_bar(app, j);
                }
                self.set_status(
                    app,
                    format!("Kept the text here; saving overwrites {}.", path.display()),
                );
            }
            DiskAction::Compare => {
                let disk = match self.read_as_doc(i) {
                    Ok(d) => d.text,
                    Err(e) => {
                        self.set_status(app, format!("Could not read {}: {e}", path.display()));
                        return;
                    }
                };
                let mine = app[self.docs[i].editor].text();
                let title = format!("{} (disk \u{2194} editor)", self.docs[i].name());
                let shown = self
                    .with_feature::<features::scm::ScmFeature, _>(app, |f, ide, app| {
                        f.open_diff(ide, app, path, &title, disk, mine)
                    });
                if shown.is_none() {
                    self.set_status(app, "The diff view is not available.");
                }
            }
            DiskAction::Close => {
                self.close_doc(app, i, true);
            }
        }
    }

    // ---- the form's code ----------------------------------------------------------------

    /// The form's unit changed on disk: a handler renamed there (one the
    /// form's events use went, one no event uses came) is renamed in the
    /// events too, and the inspector shows the handlers as they are now.
    pub fn form_unit_changed(&mut self, app: &mut App, unit: &Path) {
        let Ok(text) = std::fs::read_to_string(unit) else {
            return;
        };
        let now: Vec<String> = crate::lang::form_units_for(unit)
            .handlers(&text)
            .into_iter()
            .map(|h| h.method)
            .collect();
        let before = match self.disk.unit_handlers.take() {
            Some((u, h)) if workspace_same(&u, unit) => Some(h),
            _ => None,
        };
        self.disk.unit_handlers = Some((unit.to_path_buf(), now.clone()));
        let Some(before) = before else { return };
        let used: Vec<String> = self.form_handlers(app).into_iter().map(|h| h.0).collect();
        let gone: Vec<&String> = used
            .iter()
            .filter(|h| before.contains(h) && !now.contains(h))
            .collect();
        let came: Vec<&String> = now
            .iter()
            .filter(|h| !before.contains(h) && !used.contains(h))
            .collect();
        if let ([old], [new]) = (gone.as_slice(), came.as_slice()) {
            let n = self.rename_form_handler(app, old, new);
            if n > 0 {
                self.set_status(app, format!("{old} was renamed to {new} in {}; the form's events follow (save the form to keep it).", unit.display()));
            }
        }
        self.refresh(app);
    }

    /// Remembers the handlers of the form's unit as they are (the form was
    /// loaded or saved).
    pub fn remember_unit_handlers(&mut self, unit: &Path) {
        let text = std::fs::read_to_string(unit).unwrap_or_default();
        let now = crate::lang::form_units_for(unit)
            .handlers(&text)
            .into_iter()
            .map(|h| h.method)
            .collect();
        self.disk.unit_handlers = Some((unit.to_path_buf(), now));
    }

    /// Every event of the designed form set to `old` is set to `new`;
    /// returns how many.
    pub fn rename_form_handler(&mut self, app: &mut App, old: &str, new: &str) -> usize {
        let Some(root) = self.design_root else {
            return 0;
        };
        let mut ids = vec![root];
        ids.extend(app.registry.owned_by(root));
        let mut n = 0;
        for id in ids {
            for r in inspector::rows(app, id, true) {
                if r.value == old && inspector::apply(app, root, id, &r.name, new).is_ok() {
                    n += 1;
                }
            }
        }
        if n > 0 {
            self.with_surface(app, |_, s| s.designer.touch());
        }
        n
    }
}

pub fn workspace_same(a: &Path, b: &Path) -> bool {
    crate::designer::workspace::same_path(a, b)
}
