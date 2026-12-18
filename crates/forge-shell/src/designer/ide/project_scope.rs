//! One mechanism for "the project changed": everything bound to the old project closes or
//! resets in one place, so no window keeps showing (or writing to) the previous project.
//!
//! * [`Ide::project_leaving`] is the *guard* the entry points call before they start
//!   (File > Open Project, Open Folder, Recent, New, Close Project): unsaved code tabs of the
//!   old project and whatever the features hold ([`IdeFeature::project_closing`]: a data
//!   viewer's edits, a query not saved) are asked about once ("Save changes?"); Cancel stops the
//!   switch.
//! * [`Ide::project_scope_closed`] is the *reset*, called from the single switch path
//!   ([`Ide::set_project_root`]) while the old root is still current, and when the same folder is
//!   opened again ([`ProjectChange::Reloaded`]).  It closes the built-in tabs (Bindings Designer,
//!   Data Diagram), the old project's code tabs, the build and run jobs, the Messages and Search
//!   Results lists, the file-operation undo stack and the registered modeless windows, then lets
//!   every feature do the same for its own windows ([`IdeFeature::project_closed`]).
//!
//! What stays (global, not the project's): the Output text, the Tools > Options, the Remote
//! hosts, the AI assistant conversation, the tour and help state, the layout of the tool windows.
//! Every dialog of the IDE is modal, so none can be open while the project changes; a modeless
//! window registers with [`Ide::bind_window_to_project`] and goes with the project.

use std::path::{Path, PathBuf};

use super::features::ProjectChange;
use super::*;
use crate::designer::workspace;

/// Whether `p` is inside `root` (any depth).
pub fn inside(p: &Path, root: &Path) -> bool {
    crate::debug::adapters::is_inside(p, root)
}

impl Ide {
    /// Registers a modeless window (a dialog that is not modal) as bound to the open project: it is
    /// destroyed when the project changes.
    pub fn bind_window_to_project(&mut self, window: ComponentId) {
        if !self.features.project_windows.contains(&window) {
            self.features.project_windows.push(window);
        }
    }

    /// The open code tabs of the old project that the new folder `next` does not contain.
    pub fn docs_leaving(&self, next: Option<&Path>) -> Vec<usize> {
        let Some(old) = self.project_root.as_deref() else {
            return Vec::new();
        };
        (0..self.docs.len())
            .filter(|&i| {
                !self.docs[i].view
                    && inside(&self.docs[i].path, old)
                    && !next.is_some_and(|n| inside(&self.docs[i].path, n))
            })
            .collect()
    }

    /// The guard: may the project change to `next` (`None`: close it)?  Asks once about the old
    /// project's unsaved code tabs, then every feature ([`IdeFeature::project_closing`]).  `false`:
    /// the user canceled, nothing changed.
    pub fn project_leaving(&mut self, app: &mut App, next: Option<&Path>) -> bool {
        self.discard_on_switch.clear();
        let ok = self.project_leaving_asked(app, next);
        if !ok {
            self.discard_on_switch.clear();
        }
        ok
    }

    fn project_leaving_asked(&mut self, app: &mut App, next: Option<&Path>) -> bool {
        if let (Some(n), Some(old)) = (next, self.project_root.as_deref())
            && workspace::same_path(n, old)
        {
            return true;
        }
        let dirty: Vec<usize> = self
            .docs_leaving(next)
            .into_iter()
            .filter(|&i| app[self.docs[i].editor].modified())
            .collect();
        if !dirty.is_empty() {
            let names: Vec<String> = dirty.iter().map(|&i| self.docs[i].name()).collect();
            match app.message_dlg(
                "Final Forge",
                &format!("Save changes to {}?", super::code::modified_list(&names)),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
            ) {
                ModalResult::Yes => {
                    for &i in &dirty {
                        if !self.save_doc(app, i) {
                            return false;
                        }
                    }
                }
                // Given up: the tabs close without asking again, when the switch happens (the
                // edits are not marked as saved before that: the switch can still fail).
                ModalResult::No => {
                    for &i in &dirty {
                        self.discard_on_switch.push(self.docs[i].path.clone());
                    }
                }
                _ => return false,
            }
        }
        let next = next.map(Path::to_path_buf);
        let mut ok = true;
        self.each_feature(app, |f, ide, app| {
            if ok {
                ok = f.project_closing(ide, app, next.as_deref());
            }
        });
        ok
    }

    /// The reset.  `next` is the folder that replaces the project (`None`: none; `Some` equal to the
    /// current one: the same folder again, [`ProjectChange::Reloaded`]).  Runs while the old root is
    /// still the current one.
    pub fn project_scope_closed(
        &mut self,
        app: &mut App,
        next: Option<&Path>,
        change: ProjectChange,
    ) {
        // A form saved into its project (the scratch folder, or no folder, becomes the project) is
        // adopted, not left: its tabs and the features' state stay.
        let adopted = change == ProjectChange::Switched
            && self
                .project_root
                .as_deref()
                .is_none_or(|r| workspace::same_path(r, &Self::scratch_dir()));
        // Another project's windows never stay (the form loaded for it moved them on already, or
        // not); a form saved into its project, or the same folder again, keeps its own.
        self.scope_form_tabs(
            app,
            next,
            change,
            adopted || change == ProjectChange::Reloaded,
        );
        if adopted {
            return;
        }
        if change == ProjectChange::Switched {
            for job in [self.build_job.take(), self.run_job.take()]
                .into_iter()
                .flatten()
            {
                job.kill();
            }
            // A tab with edits still unsaved (an entry point that did not ask) stays open.
            let given_up = std::mem::take(&mut self.discard_on_switch);
            for i in self.docs_leaving(next).into_iter().rev() {
                if !app[self.docs[i].editor].modified()
                    || given_up
                        .iter()
                        .any(|p| workspace::same_path(p, &self.docs[i].path))
                {
                    self.close_doc(app, i, false);
                }
            }
            // What Delete took out of the old project goes to the system's recycle bin.
            self.trash_to_system();
            self.project_undo.clear();
            self.project_redo.clear();
            self.last_table_pick = None;
            self.clear_messages(app);
            self.search_targets.clear();
            if let Some(lb) = self.search_results {
                app[lb].items_mut().clear();
                app[lb].set_item_index(-1);
            }
            for w in std::mem::take(&mut self.features.project_windows) {
                if app.exists(w) {
                    app.destroy(w);
                }
            }
        }
        self.each_feature(app, |f, ide, app| f.project_closed(ide, app, change));
    }

    /// The Bindings Designer and Data Diagram tabs belong to the form shown in the designer: they
    /// stay (`may_keep`: a form adopted by its project, or the same folder again) only when that form is still shown and lives in the folder that becomes the project
    /// (they read the new project's layout again); else their layout is saved and they close.
    pub fn scope_form_tabs(
        &mut self,
        app: &mut App,
        next: Option<&Path>,
        change: ProjectChange,
        may_keep: bool,
    ) {
        let form_file = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()
            .map(PathBuf::from);
        let shown = self
            .design_root
            .filter(|r| !self.form_closed && app.exists(*r));
        let belongs = match change {
            ProjectChange::Reloaded => true,
            ProjectChange::Switched => match (&form_file, next) {
                (Some(f), Some(n)) => inside(f, n),
                // A form never saved has no project but the one it is made in.
                (None, _) => {
                    self.project_root.is_none()
                        || self
                            .project_root
                            .as_deref()
                            .is_some_and(|r| workspace::same_path(r, &Self::scratch_dir()))
                }
                _ => false,
            },
        };
        let mut closed = false;
        if let Some(t) = self.bindings_designer.as_ref() {
            let keep = may_keep && belongs && shown == Some(t.root) && app.exists(t.page.id());
            if keep {
                // The layout now belongs to the new project.
                let path = self.bindings_layout_path_for(app, next);
                if let Some(t) = self.bindings_designer.as_mut() {
                    t.path = path;
                }
                self.bindings_designer_refresh(app);
            } else {
                self.save_bindings_layout(app);
                if let Some(t) = self.bindings_designer.take()
                    && app.exists(t.page.id())
                {
                    app.destroy(t.page);
                }
                closed = true;
            }
        }
        if let Some(t) = self.data_diagram.as_ref() {
            let keep = may_keep && belongs && shown == Some(t.root) && app.exists(t.page.id());
            if keep {
                self.data_diagram_refresh(app);
            } else {
                self.save_erd_layout(app);
                if let Some(t) = self.data_diagram.take()
                    && app.exists(t.page.id())
                {
                    app.destroy(t.page);
                }
                closed = true;
            }
        }
        self.erd_unsaved
            .retain(|root, _| app.exists(*root) && may_keep && belongs && shown == Some(*root));
        if closed {
            if self.form_closed {
                self.editor_page_changed(app);
            } else {
                self.show_design_page(app);
            }
        }
    }

    /// Where the Bindings Designer keeps the shown form's layout when `next` is the project.
    pub fn bindings_layout_path_for(&self, app: &mut App, next: Option<&Path>) -> Option<PathBuf> {
        let file = self
            .with_surface(app, |_, s| s.designer.file_name.clone())
            .flatten()?;
        crate::designer::binding_designer::layout_path(next, Some(Path::new(&file)))
    }
}
