//! Adding and removing things in the Projects tree: New File, New
//! Folder, Add Existing File, Rename and Delete, each undoable (Ctrl+Z in
//! the tree, or Edit > Undo while it has the focus) and redoable.
//!
//! Every operation is a list of moves.  Delete moves the item into the
//! IDE's trash folder, so undoing it moves it back; New File is as if the
//! new file had come out of the trash, so undoing it puts it there.

use std::path::{Path, PathBuf};

use super::*;

/// One undoable change of the project's files.
#[derive(Clone, Debug, PartialEq)]
pub struct FileOp {
    /// `Delete src/old.rs`.
    pub label: String,
    /// What doing it moves, `(from, to)`, in order.
    pub moves: Vec<(PathBuf, PathBuf)>,
}

/// Where deleted items wait for an undo: removed when the IDE closes (`Ide::shutdown_jobs`),
/// after the items still there went to the system's recycle bin (`Ide::trash_to_system`).
pub fn trash_dir() -> PathBuf {
    trash_base().join(std::process::id().to_string())
}

/// The folder of every instance's trash folder (`<pid>` inside).
fn trash_base() -> PathBuf {
    std::env::temp_dir().join("FinalForge").join("trash")
}

/// A fresh place in the trash for `name`.
pub fn trash_slot(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    trash_dir().join(n.to_string()).join(name)
}

/// Removes the trash folders in `base` that other instances left (a crash: nothing points at
/// them any more) and that were last touched more than `older_than` ago.  `keep` is this
/// instance's.
pub fn sweep_old_trash_in(base: &Path, keep: &str, older_than: std::time::Duration) {
    for e in std::fs::read_dir(base).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy() == keep {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= older_than);
        if old {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// At start-up: the trash of crashed instances older than a week goes (on a worker thread).
pub fn sweep_old_trash_soon() {
    std::thread::spawn(|| {
        sweep_old_trash_in(
            &trash_base(),
            &std::process::id().to_string(),
            std::time::Duration::from_secs(7 * 24 * 3600),
        );
    });
}

/// Whether `e` is the error of a move between file systems, the one case a copy and a delete
/// replaces the rename.
fn crosses_devices(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::CrossesDevices
        || (cfg!(windows) && e.raw_os_error() == Some(17))
        || (cfg!(unix) && e.raw_os_error() == Some(18))
}

/// `p` relative to `root`, the way the file system compares them (case-insensitively on Windows):
/// `Some("")` for `root` itself, `None` when `p` is not inside it.
pub fn strip_root(p: &Path, root: &Path) -> Option<PathBuf> {
    p.ancestors()
        .find(|a| crate::designer::workspace::same_path(a, root))
        .and_then(|a| p.strip_prefix(a).ok().map(Path::to_path_buf))
}

fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

fn remove_any(p: &Path) -> std::io::Result<()> {
    if p.is_dir() && !is_link(p) {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p).or_else(|e| std::fs::remove_dir(p).map_err(|_| e))
    }
}

/// Copies back into `original` everything of `copy` that is not there any more (a removal that
/// stopped half way).
fn restore_missing(copy: &Path, original: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(original).is_err() {
        return copy_path(copy, original);
    }
    if copy.is_dir() && !is_link(copy) && original.is_dir() {
        for e in std::fs::read_dir(copy)? {
            let e = e?;
            restore_missing(&e.path(), &original.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// Moves `from` to `to` (a file or a whole folder).  Between drives it is a copy and a removal;
/// every other failure of the rename (a file of the folder in use, no rights) changes nothing.
pub fn move_path(from: &Path, to: &Path) -> std::io::Result<()> {
    // Only the spelling differs (`readme.md` to `README.md` on a case-insensitive drive): the
    // same file, a plain rename.
    let same_file = from != to
        && from.parent() == to.parent()
        && crate::designer::workspace::same_path(from, to)
        && std::fs::canonicalize(from)
            .ok()
            .is_some_and(|f| Some(f) == std::fs::canonicalize(to).ok());
    if same_file {
        return std::fs::rename(from, to);
    }
    if to.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{} exists", to.display()),
        ));
    }
    // A folder into itself: the copy below would never end (and the rename cannot do it).
    if to.starts_with(from) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("{} cannot be moved into itself", from.display()),
        ));
    }
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    let e = match std::fs::rename(from, to) {
        Ok(()) => return Ok(()),
        Err(e) => e,
    };
    if !crosses_devices(&e) {
        return Err(std::io::Error::new(
            e.kind(),
            format!("{e}. Nothing was changed."),
        ));
    }
    if let Err(copy_err) = copy_path(from, to) {
        let _ = remove_any(to);
        return Err(copy_err);
    }
    match remove_any(from) {
        Ok(()) => Ok(()),
        Err(e) => {
            // Some of the files are gone from `from` and exist only in the copy: bring them back.
            match restore_missing(to, from) {
                Ok(()) => {
                    let _ = remove_any(to);
                    Err(std::io::Error::other(format!(
                        "{} could not be removed ({e}); a file in it may be in use by another program. Nothing was changed.",
                        from.display()
                    )))
                }
                Err(e2) => Err(std::io::Error::other(format!(
                    "{} was only partly moved to {}: {e2}",
                    from.display(),
                    to.display()
                ))),
            }
        }
    }
}

pub fn copy_path(from: &Path, to: &Path) -> std::io::Result<()> {
    // A link is copied as a link: following one could copy a whole tree outside the project, or loop for good.
    #[cfg(unix)]
    {
        if std::fs::symlink_metadata(from).is_ok_and(|m| m.file_type().is_symlink()) {
            return std::os::unix::fs::symlink(std::fs::read_link(from)?, to);
        }
    }
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_path(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

impl FileOp {
    /// `path` was just made (a new file or folder): undoing it moves it to
    /// the trash.
    pub fn created(label: String, path: &Path) -> FileOp {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        FileOp {
            label,
            moves: vec![(trash_slot(&name), path.to_path_buf())],
        }
    }

    /// Does the moves (redo); on a failure the ones done are undone.
    pub fn apply(&self) -> std::io::Result<()> {
        Self::run(&self.moves)
    }

    /// Undoes the moves.
    pub fn revert(&self) -> std::io::Result<()> {
        let back: Vec<(PathBuf, PathBuf)> = self
            .moves
            .iter()
            .rev()
            .map(|(a, b)| (b.clone(), a.clone()))
            .collect();
        Self::run(&back)
    }

    fn run(moves: &[(PathBuf, PathBuf)]) -> std::io::Result<()> {
        for (i, (from, to)) in moves.iter().enumerate() {
            if let Err(e) = move_path(from, to) {
                for (f, t) in moves[..i].iter().rev() {
                    let _ = move_path(t, f);
                }
                return Err(e);
            }
        }
        Ok(())
    }
}

impl Ide {
    /// The Projects tree's selected entry: `(path, is_dir)`; the project's
    /// folder for its root.
    pub fn explorer_selection(&self, app: &App) -> Option<(PathBuf, bool)> {
        let tv = self.explorer?;
        let data = app[tv]
            .selected()
            .and_then(|n| app[tv].items().get(n))
            .map(|n| n.data);
        match data {
            Some(d) if d < ROOT_NODE_BASE => self
                .explorer_entries
                .get(d as usize)
                .map(|e| (e.path.clone(), e.is_dir)),
            // A workspace's root node: that root's folder.
            Some(d) if d != u64::MAX => self
                .workspace
                .roots
                .get((d - ROOT_NODE_BASE) as usize)
                .map(|r| (r.path.clone(), true)),
            _ => self.project_root.clone().map(|r| (r, true)),
        }
    }

    /// The file selected in the Projects tree (`None`: a folder, or nothing).
    pub fn explorer_selected_file(&self, app: &App) -> Option<PathBuf> {
        self.explorer_selection(app)
            .filter(|(_, dir)| !dir)
            .map(|(p, _)| p)
    }

    /// The folder new items go into: the selected folder, or the selected
    /// file's.
    pub fn explorer_target_dir(&self, app: &App) -> Option<PathBuf> {
        let (p, dir) = self.explorer_selection(app)?;
        if dir {
            Some(p)
        } else {
            p.parent().map(Path::to_path_buf)
        }
    }

    /// Does `op` (already done when `done`), records it for Undo, and
    /// shows the result.
    pub fn project_op(&mut self, app: &mut App, op: FileOp, done: bool) -> bool {
        if !done && let Err(e) = op.apply() {
            self.set_status(app, format!("Could not {}: {e}", op.label.to_lowercase()));
            return false;
        }
        self.files_moved(app, &op.moves);
        self.set_status(
            app,
            format!("{}. Ctrl+Z in the Projects tree undoes it.", op.label),
        );
        self.project_undo.push(op);
        self.project_redo.clear();
        self.refresh_explorer_after_op(app);
        true
    }

    /// The tree after a file operation: read at once (the user expects the new node), but on a
    /// worker when the project is big (a synchronous walk would freeze the window).
    fn refresh_explorer_after_op(&mut self, app: &mut App) {
        if self.explorer_entries.len() > 20_000 {
            self.refresh_explorer_soon(app);
        } else {
            self.refresh_explorer(app);
        }
    }

    /// Edit > Undo with the Projects tree focused.
    pub fn project_undo(&mut self, app: &mut App) {
        let Some(op) = self.project_undo.pop() else {
            self.set_status(app, "Nothing to undo in the Projects tree.");
            return;
        };
        match op.revert() {
            Ok(()) => {
                let back: Vec<(PathBuf, PathBuf)> = op
                    .moves
                    .iter()
                    .rev()
                    .map(|(a, b)| (b.clone(), a.clone()))
                    .collect();
                self.files_moved(app, &back);
                self.set_status(app, format!("Undid: {}.", op.label));
                self.project_redo.push(op);
            }
            Err(e) => {
                self.set_status(app, format!("Could not undo {}: {e}", op.label));
                self.project_undo.push(op);
            }
        }
        self.refresh_explorer_after_op(app);
    }

    /// Edit > Redo with the Projects tree focused.
    pub fn project_redo(&mut self, app: &mut App) {
        let Some(op) = self.project_redo.pop() else {
            self.set_status(app, "Nothing to redo in the Projects tree.");
            return;
        };
        match op.apply() {
            Ok(()) => {
                self.files_moved(app, &op.moves);
                self.set_status(app, format!("Redid: {}.", op.label));
                self.project_undo.push(op);
            }
            Err(e) => {
                self.set_status(app, format!("Could not redo {}: {e}", op.label));
                self.project_redo.push(op);
            }
        }
        self.refresh_explorer_after_op(app);
    }

    /// Code tabs (and the form in the designer) follow their files: moved into the trash, a tab
    /// closes; renamed, it takes the new name.
    pub fn files_moved(&mut self, app: &mut App, moves: &[(PathBuf, PathBuf)]) {
        let trash = trash_dir();
        for (from, to) in moves {
            let away = to.starts_with(&trash);
            for i in (0..self.docs.len()).rev() {
                let Some(rel) = strip_root(&self.docs[i].path, from) else {
                    continue;
                };
                if away {
                    self.close_doc(app, i, false);
                } else {
                    let new = if rel.as_os_str().is_empty() {
                        to.clone()
                    } else {
                        to.join(rel)
                    };
                    // As an outside rename: the language server and the features follow, the
                    // language and highlighting come from the new name.
                    self.retarget_doc_quiet(app, i, &new);
                }
            }
            self.form_file_moved(app, from, to, away);
        }
    }

    /// The form shown in the designer lives at `from` or inside it, and the file moved to `to`
    /// (`away`: into the trash): the designer must not go on pointing at the old place.
    fn form_file_moved(&mut self, app: &mut App, from: &Path, to: &Path, away: bool) {
        let Some(form) = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
        else {
            return;
        };
        let Some(rel) = strip_root(Path::new(&form), from) else {
            return;
        };
        let name = Path::new(&form)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        if away {
            let modified = self
                .with_surface(app, |_, s| s.designer.modified)
                .unwrap_or(false);
            if modified {
                // The edits are the user's: the form stays, as a form without a file.
                self.with_surface(app, |_, s| s.designer.file_name = None);
                self.set_status(
                    app,
                    format!("{name} was deleted; the form is still open here and unsaved."),
                );
            } else {
                self.new_form(app);
                self.set_form_shown(app, false);
            }
            self.file_stamp = None;
        } else {
            let new = if rel.as_os_str().is_empty() {
                to.to_path_buf()
            } else {
                to.join(rel)
            };
            let text = new.to_string_lossy().to_string();
            self.with_surface(app, |_, s| s.designer.file_name = Some(text));
            self.file_stamp = std::fs::metadata(&new).and_then(|m| m.modified()).ok();
            let file = new
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            if let Some(p) = self.rfm_page.and_then(|p| app.get_mut::<TabSheet>(p)) {
                p.set_caption(file);
            }
            self.remember_unit_handlers(&crate::lang::form_units_for(&new).unit_path(&new));
        }
    }

    /// Puts what Delete moved to the temporary trash into the system's recycle bin: each item goes
    /// back to its place first (so the bin can restore it there) and is then recycled.  What
    /// cannot be recycled stays in the temporary trash (a later start sweeps it after a week).
    /// Called when the undo stack is dropped (the project changes) and when the IDE closes.
    pub fn trash_to_system(&mut self) {
        let trash = trash_dir();
        for op in std::mem::take(&mut self.project_undo) {
            for (from, to) in &op.moves {
                if !to.starts_with(&trash)
                    || !to.exists()
                    || std::fs::symlink_metadata(from).is_ok()
                {
                    continue;
                }
                if move_path(to, from).is_ok()
                    && super::systrash::move_to_system_trash(from).is_err()
                {
                    // The bin refused: keep the item where Undo found it.
                    let _ = move_path(from, to);
                }
            }
        }
        // Items of "new file" operations that were undone: made by the user, then taken back.
        for op in std::mem::take(&mut self.project_redo) {
            for (from, _) in &op.moves {
                if from.starts_with(&trash)
                    && let Some(slot) = from.parent()
                    && slot.parent() == Some(trash.as_path())
                {
                    let _ = std::fs::remove_dir_all(slot);
                }
            }
        }
        // Empty slot folders and the folder of this instance go; anything left stays for the sweep.
        for e in std::fs::read_dir(&trash).into_iter().flatten().flatten() {
            let _ = std::fs::remove_dir(e.path());
        }
        let _ = std::fs::remove_dir(&trash);
    }

    /// Projects > New File (or New Folder) in the selected folder.
    pub fn explorer_new(&mut self, app: &mut App, folder: bool) {
        let Some(dir) = self.explorer_target_dir(app) else {
            self.set_status(app, "Open a project first.");
            return;
        };
        let what = if folder { "folder" } else { "file" };
        let Some(name) = input_dialog(
            app,
            if folder { "New Folder" } else { "New File" },
            &format!("Name of the new {what} in {}:", dir.display()),
            "",
        ) else {
            return;
        };
        let name = name.trim();
        if name.is_empty() || name.contains(['/', '\\', ':']) {
            self.set_status(app, format!("\"{name}\" is not a {what} name."));
            return;
        }
        let path = dir.join(name);
        if path.exists() {
            self.set_status(app, format!("{} exists already.", path.display()));
            return;
        }
        let made = if folder {
            std::fs::create_dir_all(&path)
        } else {
            std::fs::write(&path, "")
        };
        if let Err(e) = made {
            self.set_status(app, format!("Could not make {}: {e}", path.display()));
            return;
        }
        let label = format!("New {what} {}", self.relative_to_project(&path));
        if self.project_op(app, FileOp::created(label, &path), true) && !folder {
            self.open_file(app, &path, None);
        }
    }

    /// Projects > Add Existing File: a copy of a file into the selected
    /// folder.
    pub fn explorer_add_existing(&mut self, app: &mut App) {
        let Some(dir) = self.explorer_target_dir(app) else {
            self.set_status(app, "Open a project first.");
            return;
        };
        let dlg = app.create::<ccl::dialogs::OpenDialog>(Some(self.me()));
        app[dlg].dlg.title = format!("Add a copy of a file to {}", dir.display());
        let chosen = app
            .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.dlg.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(file) = chosen.map(PathBuf::from) else {
            return;
        };
        let Some(name) = file.file_name() else { return };
        let to = dir.join(name);
        if to.exists() {
            self.set_status(app, format!("{} exists already.", to.display()));
            return;
        }
        if let Err(e) = std::fs::copy(&file, &to) {
            self.set_status(app, format!("Could not copy {}: {e}", file.display()));
            return;
        }
        let label = format!("Add {}", self.relative_to_project(&to));
        self.project_op(app, FileOp::created(label, &to), true);
    }

    /// The tree's Reveal in File Manager: the selected entry (the project's folder for the root).
    pub fn explorer_reveal(&mut self, app: &mut App) {
        let Some((path, _)) = self.explorer_selection(app) else {
            self.set_status(app, "Open a project first.");
            return;
        };
        match super::features::files::reveal_in_file_manager(&path) {
            Ok(()) => self.set_status(
                app,
                format!("Showing {} in the file manager.", path.display()),
            ),
            Err(e) => self.set_status(app, format!("Could not open the file manager: {e}")),
        }
    }

    /// The tree's Copy Path: the selected entry's full path to the clipboard.
    pub fn explorer_copy_path(&mut self, app: &mut App) {
        let Some((path, _)) = self.explorer_selection(app) else {
            self.set_status(app, "Open a project first.");
            return;
        };
        let text = path.display().to_string();
        app.set_clipboard_text(&text);
        self.set_status(app, format!("Copied {text}"));
    }

    /// Projects > Rename (F2 in the tree).
    pub fn explorer_rename(&mut self, app: &mut App) {
        let Some((path, dir)) = self
            .explorer_selection(app)
            .filter(|(p, _)| !self.is_root_folder(p))
        else {
            self.set_status(app, "Select a file or folder of the project to rename.");
            return;
        };
        let old = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let Some(name) = input_dialog(app, "Rename", &format!("New name of {old}:"), &old) else {
            return;
        };
        let name = name.trim();
        if name.is_empty() || name == old || name.contains(['/', '\\', ':']) {
            return;
        }
        let to = path.with_file_name(name);
        if let Some(i) = self.doc_index(&path)
            && app[self.docs[i].editor].modified()
        {
            self.save_doc(app, i);
        }
        let label = format!("Rename {} to {name}", self.relative_to_project(&path));
        let mut moves = vec![(path.clone(), to.clone())];
        // A form's code file goes with it, so the pair stays a pair.
        if !dir
            && (rfm_edit::is_rfm(&path) || self.features_form_file(&path))
            && path.extension() == to.extension()
        {
            let unit = crate::lang::form_units_for(&path).unit_path(&path);
            let new_unit = crate::lang::form_units_for(&to).unit_path(&to);
            if unit != path && unit.is_file() && new_unit != unit && !new_unit.exists() {
                if let Some(i) = self.doc_index(&unit)
                    && app[self.docs[i].editor].modified()
                {
                    self.save_doc(app, i);
                }
                moves.push((unit, new_unit));
            }
        }
        let with_unit = moves.len() > 1;
        if self.project_op(app, FileOp { label, moves }, false) && with_unit {
            self.set_status(
                app,
                "Renamed the form and its code file. References to the old module name (in main.rs) are not updated.",
            );
        }
    }

    /// Projects > Delete (Del in the tree): into the trash, undoable; the system's recycle bin
    /// gets it when the project or the IDE closes.
    pub fn explorer_delete(&mut self, app: &mut App) {
        let Some((path, dir)) = self
            .explorer_selection(app)
            .filter(|(p, _)| !self.is_root_folder(p))
        else {
            self.set_status(app, "Select a file or folder of the project to delete.");
            return;
        };
        let rel = self.relative_to_project(&path);
        let what = if dir { "the folder" } else { "" };
        let warn = self
            .uses_delete_warning(app, &path)
            .map(|w| format!("\n\n{w}"))
            .unwrap_or_default();
        let r = app.message_dlg("Final Forge", &format!("Delete {what} {rel}?{warn}\n\nCtrl+Z in the Projects tree (Edit > Undo) brings it back until this project or Final Forge is closed. After that it is in the system's recycle bin."), MsgDlgType::Confirmation, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]));
        if r != ModalResult::Yes {
            return;
        }
        // Unsaved edits go with it (and come back with an undo): when they cannot be saved
        // the file stays.
        for i in 0..self.docs.len() {
            if super::project_scope::inside(&self.docs[i].path, &path)
                && app[self.docs[i].editor].modified()
                && !self.save_doc(app, i)
            {
                let name = self.docs[i].name();
                self.set_status(
                    app,
                    format!(
                        "{rel} was not deleted: {name} has unsaved changes that could not be saved."
                    ),
                );
                return;
            }
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let op = FileOp {
            label: format!("Delete {rel}"),
            moves: vec![(path, trash_slot(&name))],
        };
        self.project_op(app, op, false);
    }

    pub fn relative_to_project(&self, path: &Path) -> String {
        match self
            .root_of(path)
            .map(|r| &r.path)
            .or(self.project_root.as_ref())
        {
            Some(r) => crate::designer::workspace::relative(r, path),
            None => path.display().to_string(),
        }
    }

    /// The Projects tree's context menu and keys.
    pub fn hook_explorer(&mut self, app: &mut App, tv: Handle<TreeView>) {
        let me = self.me();
        let popup = app.create::<PopupMenu>(Some(me));
        type MenuEntry = (&'static str, fn(&mut Ide, &mut App));
        let items: [MenuEntry; 15] = [
            ("New &File...", |ide, app| ide.explorer_new(app, false)),
            ("New F&older...", |ide, app| ide.explorer_new(app, true)),
            ("&Add Existing File...", |ide, app| {
                ide.explorer_add_existing(app)
            }),
            ("-", |_, _| {}),
            ("Open in &VS Code", |ide, app| {
                ide.explorer_open_in_vscode(app)
            }),
            ("Re&veal in File Manager", |ide, app| {
                ide.explorer_reveal(app)
            }),
            ("Cop&y Path", |ide, app| ide.explorer_copy_path(app)),
            ("-", |_, _| {}),
            ("Select for Co&mpare", |ide, app| {
                ide.execute(app, IdeCommand::Ext(ExtCommand("History.SelectForCompare")))
            }),
            ("Compare with Se&lected", |ide, app| {
                ide.execute(
                    app,
                    IdeCommand::Ext(ExtCommand("History.CompareWithSelected")),
                )
            }),
            ("-", |_, _| {}),
            ("&Rename...\tF2", |ide, app| ide.explorer_rename(app)),
            ("&Delete\tDel", |ide, app| ide.explorer_delete(app)),
            ("-", |_, _| {}),
            ("&Undo\tCtrl+Z", |ide, app| ide.project_undo(app)),
        ];
        for (caption, f) in items.into_iter().chain(std::iter::once((
            "R&edo\tCtrl+Y",
            (|ide: &mut Ide, app: &mut App| ide.project_redo(app)) as fn(&mut Ide, &mut App),
        ))) {
            let mi = app.create_menu_item(Some(me), popup.id(), caption);
            if caption != "-" {
                app[mi].on_click.set(move |app, _, _| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| f(ide, app));
                });
            }
        }
        app[tv].popup_menu = Some(popup.id());
    }

    /// A key in the Projects tree: Del, F2, Ctrl+Z, Ctrl+Y (`true`: it was
    /// one of them).
    pub fn explorer_key(&mut self, app: &mut App, key: VirtualKey, shift: ShiftState) -> bool {
        let ctrl = shift.contains(ShiftKey::Ctrl) && !shift.contains(ShiftKey::Alt);
        match key {
            VirtualKey::DELETE if shift.is_empty() => self.explorer_delete(app),
            k if k == VirtualKey(0x71) && shift.is_empty() => self.explorer_rename(app),
            k if ctrl && k == VirtualKey::from_char('z') && !shift.contains(ShiftKey::Shift) => {
                self.project_undo(app)
            }
            k if ctrl
                && (k == VirtualKey::from_char('y')
                    || (k == VirtualKey::from_char('z') && shift.contains(ShiftKey::Shift))) =>
            {
                self.project_redo(app)
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_moves_into_the_trash_and_back() {
        let dir = std::env::temp_dir().join(format!("ccl-project-op-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let file = dir.join("src").join("a.rs");
        std::fs::write(&file, "fn a() {}").unwrap();
        let op = FileOp {
            label: "Delete".into(),
            moves: vec![(file.clone(), trash_slot("a.rs"))],
        };
        op.apply().unwrap();
        assert!(!file.exists());
        op.revert().unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "fn a() {}");
        // A new file undone goes to the trash, redone comes back.
        let new = dir.join("b.rs");
        std::fs::write(&new, "b").unwrap();
        let made = FileOp::created("New".into(), &new);
        made.revert().unwrap();
        assert!(!new.exists());
        made.apply().unwrap();
        assert!(new.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_cannot_move_into_itself() {
        let dir = std::env::temp_dir().join(format!("ccl-project-self-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        let r = move_path(&dir.join("a"), &dir.join("a").join("b"));
        assert!(r.is_err());
        assert!(dir.join("a").is_dir() && !dir.join("a").join("b").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ff-ptree-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_rename_on_the_same_drive_changes_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let d = scratch("norename");
        let parent = d.join("p");
        std::fs::create_dir_all(parent.join("from")).unwrap();
        std::fs::write(parent.join("from/a.txt"), "a").unwrap();
        // A folder that takes no new entries: the rename fails with PermissionDenied.
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o555)).unwrap();
        let r = move_path(&parent.join("from"), &parent.join("to"));
        std::fs::set_permissions(&parent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let e = r.expect_err("the rename cannot work here");
        // (Running as root nothing is refused: then the move simply worked.)
        assert_eq!(e.kind(), std::io::ErrorKind::PermissionDenied);
        assert!(e.to_string().contains("Nothing was changed"), "{e}");
        assert!(parent.join("from/a.txt").exists() && !parent.join("to").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_half_removed_original_gets_its_missing_files_back() {
        let d = scratch("restore");
        let (copy, original) = (d.join("copy"), d.join("orig"));
        std::fs::create_dir_all(copy.join("sub")).unwrap();
        std::fs::create_dir_all(original.join("sub")).unwrap();
        for f in ["a.txt", "sub/b.txt", "sub/c.txt"] {
            std::fs::write(copy.join(f), f).unwrap();
        }
        // Only `a.txt` and `sub/b.txt` are still in the original.
        std::fs::write(original.join("a.txt"), "kept").unwrap();
        std::fs::write(original.join("sub/b.txt"), "kept").unwrap();
        restore_missing(&copy, &original).unwrap();
        assert_eq!(
            std::fs::read_to_string(original.join("sub/c.txt")).unwrap(),
            "sub/c.txt"
        );
        // What was there is not overwritten.
        assert_eq!(
            std::fs::read_to_string(original.join("a.txt")).unwrap(),
            "kept"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_a_move_between_drives_falls_back_to_a_copy() {
        assert!(crosses_devices(&std::io::Error::from(
            std::io::ErrorKind::CrossesDevices
        )));
        assert!(!crosses_devices(&std::io::Error::from(
            std::io::ErrorKind::PermissionDenied
        )));
    }

    #[test]
    fn two_files_differing_only_in_case_are_two_files_off_windows() {
        let d = scratch("case");
        std::fs::write(d.join("a.txt"), "1").unwrap();
        std::fs::write(d.join("A.txt"), "2").unwrap();
        if cfg!(windows) {
            let _ = std::fs::remove_dir_all(&d);
            return;
        }
        let e = move_path(&d.join("a.txt"), &d.join("A.txt")).expect_err("A.txt exists");
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn a_case_only_rename_works() {
        let d = scratch("caserename");
        std::fs::write(d.join("readme.md"), "x").unwrap();
        move_path(&d.join("readme.md"), &d.join("README.md")).unwrap();
        let names: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(names, vec!["README.md"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn old_trash_of_dead_processes_is_removed() {
        let base = scratch("sweep");
        std::fs::create_dir_all(base.join("999999/0")).unwrap();
        std::fs::write(base.join("999999/0/x"), "x").unwrap();
        std::fs::create_dir_all(base.join("4242/0")).unwrap();
        // Everything counts as old with a zero age; this instance's folder is kept.
        sweep_old_trash_in(&base, "4242", std::time::Duration::ZERO);
        assert!(!base.join("999999").exists());
        assert!(base.join("4242").exists());
        // A young folder is not touched.
        std::fs::create_dir_all(base.join("777")).unwrap();
        sweep_old_trash_in(&base, "4242", std::time::Duration::from_secs(3600));
        assert!(base.join("777").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_path_is_found_inside_a_folder_whatever_the_case_rules() {
        let root = Path::new("/p/src");
        assert_eq!(
            strip_root(Path::new("/p/src/a/b.rs"), root),
            Some(PathBuf::from("a/b.rs"))
        );
        assert_eq!(strip_root(Path::new("/p/src"), root), Some(PathBuf::new()));
        assert_eq!(strip_root(Path::new("/p/other/b.rs"), root), None);
    }
}
