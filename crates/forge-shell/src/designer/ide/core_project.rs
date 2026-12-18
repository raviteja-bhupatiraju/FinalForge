use super::*;

/// Keeps the lock of this instance's scratch folder open.
static SCRATCH_LOCK: std::sync::OnceLock<std::fs::File> = std::sync::OnceLock::new();

/// Takes the first scratch folder of `base` that no running instance holds: `project1` (kept
/// between sessions, so the next build is quick), else `project-<pid>`.  Held means the lock file
/// `<name>.lock` is locked by an open file of another process; the system drops the lock when
/// that process ends, however it ends.  The returned file keeps the lock while it is open.
fn claim_scratch_in(
    base: &std::path::Path,
    pid: u32,
) -> (std::path::PathBuf, Option<std::fs::File>) {
    for name in ["project1".to_string(), format!("project-{pid}")] {
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(base.join(format!("{name}.lock")));
        if let Ok(f) = lock
            && f.try_lock().is_ok()
        {
            return (base.join(name), Some(f));
        }
    }
    // No lock could be taken (a file system without locks): still a folder of its own.
    (base.join(format!("project-{pid}")), None)
}

/// Removes the `project-<pid>` folders of instances that are gone (best effort, on a worker):
/// those whose lock is free and was last touched over a minute ago.
fn clean_dead_instances(base: &std::path::Path) {
    let base = base.to_path_buf();
    std::thread::spawn(move || {
        for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(stem) = name
                .strip_suffix(".lock")
                .filter(|s| s.starts_with("project-"))
            else {
                continue;
            };
            let old = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d > std::time::Duration::from_secs(60));
            let Ok(f) = std::fs::OpenOptions::new().write(true).open(e.path()) else {
                continue;
            };
            if old && f.try_lock().is_ok() {
                let _ = std::fs::remove_dir_all(base.join(stem));
                drop(f);
                let _ = std::fs::remove_file(e.path());
            }
        }
    });
}

impl Ide {
    /// The form's file, asking for one (Save As) if it has none yet.
    pub fn ensure_saved(&mut self, app: &mut App) -> Option<String> {
        if let Some(p) = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
        {
            let modified = self
                .with_surface(app, |_, s| s.designer.modified)
                .unwrap_or(false);
            // A failed save is not "saved" (SHELL-01): callers must not go on and drop the form.
            if modified && !self.save(app, &p) {
                return None;
            }
            return Some(p);
        }
        self.execute(app, IdeCommand::SaveAs);
        self.with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
    }

    /// Asks whether unsaved changes may be dropped (saving them on Yes).
    pub fn confirm_discard(&mut self, app: &mut App) -> bool {
        self.apply_rfm_text(app);
        if self.rfm_text_edited(app) {
            // The text tab still holds text that does not load.
            let r = app.message_dlg("Final Forge", "The form text has an error, so your edits to it are not in the form. Discard them?", MsgDlgType::Warning, MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::Cancel]));
            if r != ModalResult::Yes {
                return false;
            }
            self.rfm_shown = None;
        }
        let modified = self
            .with_surface(app, |_, s| s.designer.modified)
            .unwrap_or(false);
        // Work in the scratch project is not saved anywhere yet (the next
        // new project empties the folder).
        let scratch = self.in_scratch_project(app) && self.scratch_changed(app);
        if !modified && !scratch {
            return true;
        }
        let name = self
            .design_root
            .and_then(|r| app.get_dyn(r))
            .map(|c| c.name().to_string())
            .unwrap_or_default();
        let text = if scratch {
            "The project is in a temporary folder, which the next new project empties. Save the project in a folder of your choice?".to_string()
        } else {
            format!("Save changes to {name}?")
        };
        match app.message_dlg(
            "Final Forge",
            &text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
        ) {
            ModalResult::Yes if scratch => self.save_scratch_project(app),
            ModalResult::Yes => self.ensure_saved(app).is_some(),
            ModalResult::No => true,
            _ => false,
        }
    }

    /// Brings the unit's component list (Rust: its `ccl::form!`) up to
    /// date with the designer.
    pub fn sync_form_struct(&mut self, app: &mut App, unit: &std::path::Path) -> bool {
        let (Some(root), form) = (
            self.design_root,
            self.design_root
                .and_then(|r| app.get_dyn(r))
                .map(|c| c.name().to_string())
                .unwrap_or_default(),
        ) else {
            return true;
        };
        let fields = super::super::form_fields(app, root);
        let units = crate::lang::form_units_for(unit);
        let generated = units.generated_files(unit);
        if !self.flush_doc(app, unit) || generated.iter().any(|path| !self.flush_doc(app, path)) {
            return false;
        }
        if let Err(e) = units.sync_components(unit, &form, &fields) {
            self.set_status(app, format!("Could not update {}: {e}", unit.display()));
            return false;
        }
        // Nim and Zig keep the component list in a generated module: an
        // open tab of it shows the new text.
        for generated in generated {
            self.reload_doc(app, &generated);
        }
        true
    }

    /// The `(handler, event, argument type, sender type)` the designed form
    /// uses.
    pub fn form_handlers(&self, app: &App) -> Vec<(String, String, &'static str, String)> {
        self.design_root
            .map(|r| super::super::form_handlers(app, r))
            .unwrap_or_default()
    }

    /// A Cargo project in a chosen folder, with the form saved in it (Save
    /// All and Run of a form not in a project yet, and Save of one in the
    /// scratch project).
    pub fn new_project(&mut self, app: &mut App) {
        self.choose_new_project(app);
    }

    pub(super) fn choose_new_project(&mut self, app: &mut App) -> bool {
        let Some(language) = self.choose_form_language(app) else {
            return false;
        };
        let dlg = self.folder_dialog(
            app,
            "new-project",
            "Choose (or make) a folder for the project; the form is saved in it",
        );
        let chosen = app
            .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(dir) = chosen.filter(|d| !d.is_empty()) else {
            return false;
        };
        let dir = std::path::PathBuf::from(dir);
        if let Some(warning) = self.make_project_in(app, &dir, Some(language.id())) {
            let ok = warning.is_none();
            let text = warning.unwrap_or_else(|| {
                format!(
                    "Project {} in {}. F9 builds and runs it.",
                    super::super::codegen::package_name(&dir),
                    dir.display()
                )
            });
            self.set_status(app, text);
            return ok;
        }
        false
    }

    /// Makes the project in `dir` with the form saved in it (its code
    /// carried along from where the form was), in `language` (else the
    /// project's already there, else Rust); `false` when that failed.
    pub fn new_project_in(
        &mut self,
        app: &mut App,
        dir: &std::path::Path,
        language: Option<&str>,
    ) -> bool {
        match self.make_project_in(app, dir, language) {
            Some(warning) => {
                if let Some(w) = warning {
                    self.set_status(app, w);
                    return false;
                }
                true
            }
            None => false,
        }
    }

    /// `new_project_in`, telling apart: `None` failed, `Some(None)` made,
    /// `Some(Some(text))` made and opened but some project file could not be written (SHELL-26).
    fn make_project_in(
        &mut self,
        app: &mut App,
        dir: &std::path::Path,
        language: Option<&str>,
    ) -> Option<Option<String>> {
        let form = self
            .design_root
            .and_then(|r| app.get_dyn(r))
            .map_or_else(|| "Form1".into(), |c| c.name().to_string());
        // TRUST-27: only a folder that was empty is trusted as made by the IDE.
        let was_empty = super::features::trust::folder_is_empty(dir);
        let units = crate::lang::units_for_new_project(dir, language);
        let rfm = match units.create_project(dir, &form) {
            Ok(l) => l,
            Err(e) => {
                self.set_status(app, format!("Could not create the project: {e}"));
                return None;
            }
        };
        let path = rfm.to_string_lossy().to_string();
        if rfm.exists() && self.in_scratch_project(app) {
            self.set_status(
                app,
                format!(
                    "{} already holds a project: choose an empty folder for this one.",
                    dir.display()
                ),
            );
            return None;
        }
        if rfm.exists() {
            // An existing project: open its form (after the current one is
            // saved or given up).
            if !self.confirm_discard(app) || !self.load(app, &path) {
                return None;
            }
        } else {
            let old = self
                .with_surface(app, |_, s| s.designer.file_name.clone())
                .flatten();
            // A project the IDE just made in an empty folder is trusted.
            if was_empty {
                self.trust_created_folder(app, dir);
            }
            if !self.save(app, &path) {
                return None;
            }
            if let Some(old) = old {
                self.carry_code(app, std::path::Path::new(&old), &rfm);
            }
        }
        let handlers = self.form_handlers(app);
        let unit = units.unit_path(&rfm);
        if !self.sync_form_struct(app, &unit) {
            return None;
        }
        let mut failed = None;
        if let Err(e) = units.sync_handlers(&unit, &form, &handlers) {
            failed = Some(format!("the form's unit ({e})"));
        }
        if let Err(e) = units.ensure_project_files(dir, &rfm, &form) {
            failed = Some(format!("the project files ({e})"));
        }
        features::appearance::apply_default_style(self, dir);
        self.scratch_project = None;
        // The project shows in the Projects tree and rust-analyzer starts on
        // it (no hand-off to VS Code any more).
        self.folder_opened = false;
        self.set_project_root(app, Some(dir.to_path_buf()));
        if failed.is_none() {
            self.reload_doc(app, &unit);
        }
        Some(failed.map(|what| {
            format!(
                "The project was created in {}, but {what} could not be written.",
                dir.display()
            )
        }))
    }

    /// Where a new project (File > New Items) and a form that was never
    /// saved are made, built and run, as Lazarus does in its temporary
    /// `project1`: one folder, emptied for each new project (only what
    /// cargo built is kept, so the next build is quick).  Save puts the
    /// project in a folder of your choice.
    ///
    /// The folder is private to the user and, while another running instance
    /// holds `project1`, this instance has its own `project-<pid>` (XCUT-01,
    /// TRUST-07, TRUST-08).  It is chosen once and stays the same for the
    /// life of the process.
    pub fn scratch_dir() -> std::path::PathBuf {
        static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
        DIR.get_or_init(|| {
            let base = Self::scratch_base();
            let (dir, lock) = claim_scratch_in(&base, std::process::id());
            // The lock stays held until the process ends (the system releases it).
            if let Some(f) = lock {
                SCRATCH_LOCK.get_or_init(|| f);
            }
            clean_dead_instances(&base);
            dir
        })
        .clone()
    }

    /// The per-user private folder that holds the scratch projects, the shared
    /// `target` of cleanup and the locks (never directly in the shared temp folder).
    pub fn scratch_base() -> std::path::PathBuf {
        crate::tempdirs::private_subdir("scratch")
    }

    /// Empties the scratch folder (but for cargo's `target`) for a new
    /// project: its path.
    pub fn clear_scratch() -> std::io::Result<std::path::PathBuf> {
        // Callers (New Items, the welcome page, Run of an unsaved form) have
        // already asked `confirm_discard` about unsaved work, so no second prompt here.
        let dir = Self::scratch_dir();
        std::fs::create_dir_all(&dir)?;
        let clear = || -> std::io::Result<()> {
            for e in std::fs::read_dir(&dir)? {
                let e = e?;
                if e.file_name() == "target" {
                    continue;
                }
                let p = e.path();
                if e.file_type()?.is_dir() {
                    std::fs::remove_dir_all(&p)
                } else {
                    std::fs::remove_file(&p)
                }?;
            }
            Ok(())
        };
        if clear().is_err() {
            // The last project's language server may still be stopping in
            // the folder.
            // NOTE: this blocks the UI thread for up to half a second (XCUT-10).
            crate::lsp::reap_servers(std::time::Duration::from_millis(500));
            clear().map_err(|e| {
                std::io::Error::new(
                    e.kind(),
                    format!(
                        "The last project's language server is still stopping; try again ({e})"
                    ),
                )
            })?;
        }
        Ok(dir)
    }

    /// The open project (or the designed form) is in the scratch folder.
    pub fn in_scratch_project(&self, app: &mut App) -> bool {
        let Some(dir) = self.scratch_project.clone() else {
            return false;
        };
        if self.project_root.as_deref() == Some(dir.as_path()) {
            return true;
        }
        let form = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten();
        form.is_some_and(|f| crate::debug::adapters::is_inside(std::path::Path::new(&f), &dir))
    }

    /// Whether the scratch project holds work that would be lost: always
    /// for a form put there to run, else any edit since New Items made it.
    pub fn scratch_changed(&self, app: &mut App) -> bool {
        let Some(dir) = self.scratch_project.clone() else {
            return false;
        };
        let Some(made) = self.scratch_made else {
            return true;
        };
        if self
            .with_surface(app, |_, s| s.designer.modified)
            .unwrap_or(false)
            || self.docs.iter().any(|d| app[d.editor].modified())
        {
            return true;
        }
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if d == dir && (e.file_name() == "target" || e.file_name() == "Cargo.lock") {
                    continue;
                }
                if p.is_dir() {
                    stack.push(p);
                } else if e
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t > made)
                {
                    return true;
                }
            }
        }
        false
    }

    /// Puts the unsaved form in the scratch project.
    pub fn make_scratch_project(&mut self, app: &mut App) -> bool {
        let dir = match Self::clear_scratch() {
            Ok(d) => d,
            Err(e) => {
                self.set_status(
                    app,
                    format!(
                        "Could not empty the temporary project folder {}: {e}",
                        Self::scratch_dir().display()
                    ),
                );
                return false;
            }
        };
        // The scratch project (Run of an unsaved form) is Rust's.
        if !self.new_project_in(app, &dir, None) {
            return false;
        }
        self.scratch_project = Some(dir);
        self.scratch_made = None;
        true
    }

    /// Save of the scratch project: all of it, into an empty folder of
    /// your choice, renamed after that folder; the IDE goes on there.
    pub fn save_scratch_project(&mut self, app: &mut App) -> bool {
        let Some(scratch) = self.scratch_project.clone() else {
            return false;
        };
        let dlg = self.folder_dialog(
            app,
            "new-project",
            "Choose (or make) an empty folder for the project",
        );
        let chosen = app
            .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(dlg, |app, d| {
                d.execute(app).then(|| d.file_name.clone())
            })
            .flatten();
        app.destroy(dlg);
        let Some(dir) = chosen
            .filter(|d| !d.is_empty())
            .map(std::path::PathBuf::from)
        else {
            return false;
        };
        if crate::debug::adapters::is_inside(&dir, &scratch)
            || crate::debug::adapters::is_inside(&scratch, &dir)
            || std::fs::read_dir(&dir).is_ok_and(|mut d| d.next().is_some())
        {
            self.set_status(
                app,
                format!(
                    "{} is not empty: choose an empty folder for the project.",
                    dir.display()
                ),
            );
            return false;
        }
        // Everything goes to disk in the scratch folder first.
        // A tab that could not be saved would be lost when the project closes below.
        if !self.save_modified_docs(app) {
            return false;
        }
        if !self.apply_rfm_text(app) {
            return false;
        }
        let form = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .filter(|f| {
                !self.form_closed
                    && crate::debug::adapters::is_inside(std::path::Path::new(f), &scratch)
            });
        if let Some(rfm) = &form {
            if !self.save(app, rfm) {
                return false;
            }
            let name = self
                .design_root
                .and_then(|r| app.get_dyn(r))
                .map(|c| c.name().to_string())
                .unwrap_or_default();
            let units = crate::lang::form_units_for(std::path::Path::new(rfm));
            let unit = units.unit_path(std::path::Path::new(rfm));
            let handlers = self.form_handlers(app);
            if !self.sync_form_struct(app, &unit) {
                return false;
            }
            let written = units.sync_handlers(&unit, &name, &handlers).and_then(|()| {
                units
                    .ensure_project_files(&scratch, std::path::Path::new(rfm), &name)
                    .map(|_| ())
            });
            if let Err(e) = written {
                self.set_status(
                    app,
                    format!(
                        "Could not write the project files, so nothing was saved in {}: {e}",
                        dir.display()
                    ),
                );
                return false;
            }
        }
        let moved = match super::super::codegen::copy_project(&scratch, &dir) {
            Ok(m) => m,
            Err(e) => {
                self.set_status(
                    app,
                    format!("Could not save the project in {}: {e}", dir.display()),
                );
                return false;
            }
        };
        // The same form and files open again, from their new place.
        let new_path = |p: &std::path::Path| {
            moved
                .iter()
                .find(|(old, _)| old == p)
                .map(|(_, new)| new.clone())
        };
        let form = form.and_then(|f| new_path(std::path::Path::new(&f)));
        let docs: Vec<std::path::PathBuf> =
            self.docs.iter().filter_map(|d| new_path(&d.path)).collect();
        self.close_project_now(app);
        if let Some(f) = &form {
            self.open_file(app, f, None);
        }
        self.folder_opened = false;
        self.set_project_root(app, Some(dir.clone()));
        self.remember_project(app, &dir);
        for d in &docs {
            self.open_file(app, d, None);
        }
        self.set_status(
            app,
            format!(
                "Saved the project {} in {}.",
                super::super::codegen::package_name(&dir),
                dir.display()
            ),
        );
        true
    }

    /// Replaces the designed form with a fresh `Form1`.
    pub fn new_form(&mut self, app: &mut App) {
        self.features_form_leave(app);
        let me = self.me();
        if let Some(s) = self.surface.take() {
            if let Some(m) = app.control(s).and_then(|c| c.ctl().popup_menu) {
                app.destroy(m);
            }
            // DESIGN-14: the preview form goes with the surface.
            app.with_taken_as::<DesignSurface, _>(s, |app, sf| sf.close_preview(app));
            app.destroy(s);
        }
        if let Some(r) = self.design_root.take() {
            app.destroy(r);
        }
        let host = self.host.unwrap();
        let root = app.create::<Form>(None);
        {
            let o = Self::design_origin();
            let f = ui_mut::<Form>(app, root);
            f.form.ctl.base.set_name("Form1");
            f.form.set_caption("Form1");
            f.form.ctl.set_bounds(o.x, o.y, 480, 360);
        }
        app.embed_form(root.id(), host.id());
        let surface = app.create::<DesignSurface>(Some(me));
        app.set_parent(surface.id(), Some(host.id()));
        DesignSurface::attach(app, surface, root.id());
        self.hook_surface(app, surface);
        self.surface = Some(surface);
        self.design_root = Some(root.id());
        self.rfm_shown = None;
        self.form.set_caption("Final Forge - Form1");
        self.set_form_shown(app, true);
        self.refresh_rfm_page(app);
        self.refresh(app);
        app.set_focus(surface.id());
    }

    /// Draws a loaded form at the top left (it keeps its own position).
    pub fn place_root(&mut self, app: &mut App) {
        self.with_surface(app, |app, s| s.pin_root(app));
    }

    /// Notices when the open `.rfm` was changed by another program (VS
    /// Code) and reloads it; with unsaved designer changes it asks first.
    pub fn check_form_on_disk(&mut self, app: &mut App) {
        let Some(path) = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
        else {
            return;
        };
        let Ok(stamp) = std::fs::metadata(&path).and_then(|m| m.modified()) else {
            return;
        };
        if self.file_stamp.is_none() || self.file_stamp == Some(stamp) {
            self.file_stamp = Some(stamp);
            return;
        }
        // Seen once, whatever happens next: a file that does not load is
        // not retried every second.
        self.file_stamp = Some(stamp);
        let modified = self
            .with_surface(app, |_, s| s.designer.modified)
            .unwrap_or(false)
            || self.rfm_text_edited(app);
        if modified {
            // Both changed: ask, as Delphi does ("File has been modified
            // outside the IDE. Reload it?").
            let r = app.message_dlg(
                "Final Forge",
                &format!("{path} was changed outside the IDE, and the form has unsaved changes here.\n\nReload it from disk and lose the changes made here?"),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r != ModalResult::Yes {
                self.set_status(app, format!("Kept the changes made here; saving will overwrite the changes made to {path} outside the IDE."));
                return;
            }
        }
        if self.load(app, &path) {
            self.set_status(app, format!("Reloaded {path} (changed outside the IDE)."));
        }
    }

    /// Loads an `.rfm` file into the designer; returns whether it loaded.
    /// A file that does not load leaves the current form as it was.
    pub fn load(&mut self, app: &mut App, path: &str) -> bool {
        if let Some(loaded) = self.features_form_load(app, path) {
            return loaded;
        }
        self.features_form_leave(app);
        // A frame or a data module is designed on a root of its own class.
        let head = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| {
                t.lines()
                    .map(str::trim)
                    .find(|l| !l.is_empty())
                    .map(str::to_string)
            })
            .unwrap_or_default();
        if let Some((name, class)) = head
            .strip_prefix("object ")
            .and_then(|r| r.split_once(':'))
            .map(|(n, c)| (n.trim().to_string(), c.trim().to_string()))
            && !ccl::component::same_class(&class, self.design_root_class(app))
            && app
                .classes
                .construct(&class)
                .is_some_and(|c| c.as_form().is_some())
        {
            self.reset_design_root(app, &class, &name);
        }
        let stand_ins = self.missing_classes_before_load(app, path);
        self.live_data_before_load(app, path);
        let result = self.with_surface(app, |app, s| s.load_from_file(app, path));
        let ok = matches!(result, Some(Ok(_)));
        match result {
            Some(Ok(report)) => {
                self.set_form_shown(app, true);
                self.file_stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                self.remember_unit_handlers(
                    &crate::lang::form_units_for(std::path::Path::new(path))
                        .unit_path(std::path::Path::new(path)),
                );
                self.sync_project_root(app);
                self.restore_preview(app);
                self.place_root(app);
                let name = app
                    .get_dyn(self.design_root.unwrap())
                    .map(|c| c.name().to_string())
                    .unwrap_or_default();
                self.form.set_caption(format!("Final Forge - {name}"));
                let msg = if report.warnings.is_empty() {
                    format!("Loaded {path}.")
                } else {
                    format!(
                        "Loaded {path} with {} warning(s): {}",
                        report.warnings.len(),
                        report.warnings.join("; ")
                    )
                };
                self.set_status(app, msg);
                // DESIGN-02: say what a save would drop.
                let lost: Vec<String> = self
                    .with_surface(app, |_, s| {
                        s.lossy_load_warnings()
                            .into_iter()
                            .take(10)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default();
                if !lost.is_empty() {
                    app.message_dlg(
                        "Final Forge",
                        &format!(
                            "{path} was loaded, but some of it could not be read and will be lost if you save the form:\n\n{}",
                            lost.join("\n")
                        ),
                        MsgDlgType::Warning,
                        MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                    );
                }
                let file = std::path::Path::new(path)
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_default();
                if let Some(p) = self.rfm_page.and_then(|p| app.get_mut::<TabSheet>(p)) {
                    p.set_caption(file);
                }
                if stand_ins.is_empty() {
                    self.missing_classes_clear(app);
                } else {
                    self.missing_classes_after_load(app, &stand_ins);
                }
            }
            Some(Err(e)) => {
                self.set_status(app, format!("Could not load {path}: {e}"));
                app.message_dlg("Final Forge", &format!("Could not load {path}:\n\n{e}\n\nThe form in the designer was left as it was."), MsgDlgType::Error, MsgDlgButtons::of(&[MsgDlgBtn::Ok]));
            }
            None => {}
        }
        if ok {
            self.uses_after_load(app, path);
            self.rfm_shown = None;
            self.refresh_rfm_page(app);
        }
        self.refresh(app);
        ok
    }

    /// Shows the current form in the text tab when that tab is open.
    pub fn refresh_rfm_page(&mut self, app: &mut App) {
        let active = self
            .rfm_group(app)
            .and_then(|p| app.get::<PageControl>(p))
            .and_then(|p| p.active_page());
        if active.is_some() && active == self.rfm_page.map(|p| p.id()) {
            self.editor_page_changed(app);
        }
    }

    /// Makes `text` the designed form, as an edit of the text tab does (one undo step); text that
    /// does not load stays in the tab.  Whether it loaded.
    pub fn put_form_text(&mut self, app: &mut App, text: &str) -> bool {
        let Some(m) = self
            .rfm_memo
            .and_then(|m| app.get_mut::<ccl::extra::CodeEdit>(m))
        else {
            return false;
        };
        m.set_text(text);
        self.rfm_shown = Some(String::new());
        let ok = self.apply_rfm_text(app);
        if ok {
            self.with_surface(app, |_, s| s.designer.touch());
            self.refresh_rfm_page(app);
            self.refresh(app);
        }
        ok
    }

    /// Whether the text tab holds edits that are not in the form.
    pub fn rfm_text_edited(&self, app: &App) -> bool {
        let Some(shown) = &self.rfm_shown else {
            return false;
        };
        let text = self
            .rfm_memo
            .and_then(|m| app.get::<ccl::extra::CodeEdit>(m))
            .map(|m| m.text())
            .unwrap_or_default();
        text.trim() != shown.trim()
    }

    /// After the form moved from `old` to `new` (Save As, a new project for it):
    /// brings its code file along when the new place has none, so the
    /// handlers written so far are not left behind.
    pub fn carry_code(&mut self, app: &mut App, old: &std::path::Path, new: &std::path::Path) {
        let (from, to) = (
            crate::lang::form_units_for(old).unit_path(old),
            crate::lang::form_units_for(new).unit_path(new),
        );
        if from == to || !from.exists() || to.exists() {
            return;
        }
        let r = std::fs::read_to_string(&from).and_then(|t| {
            let (a, b) = (
                old.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
                new.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string(),
            );
            std::fs::write(&to, t.replace(&format!("({a})"), &format!("({b})")))
        });
        match r {
            Ok(()) => self.set_status(
                app,
                format!(
                    "Copied the handlers of {} to {}.",
                    from.display(),
                    to.display()
                ),
            ),
            Err(e) => {
                let msg = io_message("copy the handlers to", &to, &e);
                self.set_status(app, msg);
            }
        }
    }

    /// Saves the form to `path`; returns whether it was written.
    pub fn save(&mut self, app: &mut App, path: &str) -> bool {
        if !self.apply_rfm_text(app) {
            return false;
        }
        let file = std::path::Path::new(path);
        let same = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .is_some_and(|f| super::super::workspace::same_path(std::path::Path::new(&f), file));
        let now = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        if same && now.is_some() && self.file_stamp.is_some() && now != self.file_stamp {
            let r = ccl::dialogs::message_dlg_def(
                app,
                "Final Forge",
                &format!(
                    "{path} was changed on disk by another program since it was opened here.\n\nOverwrite it with the form in the designer?"
                ),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                MsgDlgBtn::No,
            );
            if r != ModalResult::Yes {
                self.set_status(
                    app,
                    format!("{path} changed on disk; the form was not saved."),
                );
                return false;
            }
        }
        // DESIGN-02: what the load could not read is dropped by a save; ask once.
        let lost = self
            .with_surface(app, |_, s| s.lossy_load_items())
            .unwrap_or(0);
        if lost > 0 {
            let r = ccl::dialogs::message_dlg_def(
                app,
                "Final Forge",
                &format!(
                    "Saving {path} will remove what could not be loaded ({lost} item(s)). Save anyway?"
                ),
                MsgDlgType::Warning,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
                MsgDlgBtn::No,
            );
            if r != ModalResult::Yes {
                return false;
            }
            self.with_surface(app, |_, s| s.designer.load_warnings.clear());
        }
        self.uses_before_save(app);
        features::history::keep_first(self, file);
        if let Some(saved) = self.features_form_save(app, path) {
            if saved {
                self.feature_event(app, &IdeEvent::FileSaved(file));
            }
            return saved;
        }
        let r = self.with_surface(app, |app, s| s.save_to_file(app, path));
        match r {
            Some(Ok(())) => {
                self.file_stamp = std::fs::metadata(path).and_then(|m| m.modified()).ok();
                self.sync_project_root(app);
                self.set_status(app, format!("Saved {path}."));
                self.uses_after_save(app, path);
                self.feature_event(app, &IdeEvent::FileSaved(file));
                true
            }
            Some(Err(e)) => {
                let msg = io_message("save", std::path::Path::new(path), &e);
                self.set_status(app, msg.clone());
                app.message_dlg(
                    "Final Forge",
                    &msg,
                    MsgDlgType::Error,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
                false
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod scratch_tests {
    use super::*;

    #[test]
    fn scratch_dir_is_per_user_and_not_world_shared() {
        // XCUT-01 / TRUST-08
        let dir = Ide::scratch_dir();
        assert_ne!(
            dir,
            std::env::temp_dir().join("FinalForge").join("project1")
        );
        assert!(!dir.starts_with(std::env::temp_dir().join("FinalForge")));
        assert_eq!(
            dir,
            Ide::scratch_dir(),
            "stable for the life of the process"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let base = Ide::scratch_base();
            let mode = std::fs::metadata(&base).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
    }

    #[test]
    fn second_instance_gets_its_own_scratch_folder() {
        // XCUT-01: while the first instance holds its lock the second takes another folder.
        let base = std::env::temp_dir().join(format!("ff_scratch_claim_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let (first, lock) = claim_scratch_in(&base, 111);
        assert_eq!(first, base.join("project1"));
        let (second, lock2) = claim_scratch_in(&base, 222);
        assert_eq!(second, base.join("project-222"));
        assert!(lock.is_some() && lock2.is_some());
        let (third, _) = claim_scratch_in(&base, 333);
        assert_eq!(third, base.join("project-333"));
        // The first instance ends: its folder is free again.
        drop(lock);
        let (again, _) = claim_scratch_in(&base, 444);
        assert_eq!(again, base.join("project1"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn clear_scratch_only_touches_own_folder() {
        // TRUST-07: another instance's folder keeps its files.
        let other = Ide::scratch_base().join("project-999999");
        std::fs::create_dir_all(other.join("src")).unwrap();
        std::fs::write(other.join("src").join("main.rs"), "fn main() {}").unwrap();
        let own = Ide::clear_scratch().unwrap();
        assert_ne!(own, other);
        assert!(other.join("src").join("main.rs").is_file());
        let _ = std::fs::remove_dir_all(&other);
    }

    fn project(name: &str, cargo: bool) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ff_scratch_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("target").join("debug")).unwrap();
        std::fs::write(d.join("target").join("debug").join("old.bin"), "x").unwrap();
        if cargo {
            std::fs::write(d.join("Cargo.toml"), "[package]\n").unwrap();
        }
        d
    }

    #[test]
    fn a_target_left_by_an_earlier_cargo_project_goes_when_the_new_project_is_not_cargo() {
        let ocaml = project("ocaml", false);
        Ide::drop_foreign_target(&ocaml);
        assert!(
            !ocaml.join("target").exists(),
            "the old Rust build output must leave an OCaml project's folder"
        );
        let rust = project("rust", true);
        Ide::drop_foreign_target(&rust);
        assert!(
            rust.join("target").join("debug").join("old.bin").exists(),
            "a Cargo project keeps its cache"
        );
        let _ = std::fs::remove_dir_all(&ocaml);
        let _ = std::fs::remove_dir_all(&rust);
    }
}
