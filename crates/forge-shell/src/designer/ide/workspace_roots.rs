//! The window's roots (`docs/multi-root-design.md`).  `Ide::project_root` is the ACTIVE root; the
//! [`Workspace`] beside it lists them all.  While one project is open it holds exactly that project as an
//! implicit root, so every single-root path is unchanged.

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::roots::{Root, Workspace};

/// The Projects tree's root nodes of a workspace carry `ROOT_NODE_BASE + root index` as their data (a single
/// root keeps `u64::MAX`); entries are numbered below it.
pub(super) const ROOT_NODE_BASE: u64 = u64::MAX - 4096;

impl Ide {
    /// Whether `path` is one of the roots' folders themselves (those cannot be renamed or deleted from the tree).
    pub fn is_root_folder(&self, path: &Path) -> bool {
        self.project_root
            .as_deref()
            .is_some_and(|r| crate::designer::workspace::same_path(r, path))
            || self.workspace.position(path).is_some()
    }

    /// The folder the open tabs are remembered under (`session.<hash>` in the settings): the project folder; with
    /// a workspace its first root, whichever root is active, so a switch of the active root never splits it.
    pub fn session_root(&self) -> Option<PathBuf> {
        if self.workspace.is_multi() {
            self.workspace.roots.first().map(|r| r.path.clone())
        } else {
            self.project_root.clone()
        }
    }

    /// `path` as a window with several roots shows it: `root name/relative path` (`None` with one root, or outside them all).
    pub fn root_qualified(&self, path: &Path) -> Option<String> {
        if !self.workspace.is_multi() {
            return None;
        }
        let r = self.root_of(path)?;
        Some(format!(
            "{}/{}",
            r.display_name(),
            crate::designer::workspace::relative(&r.path, path).replace('\\', "/")
        ))
    }

    /// The file a `root name/relative path` (see [`Ide::root_qualified`]) names.
    pub fn resolve_qualified(&self, text: &str) -> Option<PathBuf> {
        let (name, rest) = text.split_once('/')?;
        self.workspace
            .roots
            .iter()
            .find(|r| r.display_name() == name)
            .map(|r| r.path.join(rest))
    }

    /// The workspace's override of `key` for `path`: its root's own setting, else the workspace's (the `.code-workspace`
    /// `settings`; VS Code's key names, e.g. `editor.tabSize`, `editor.formatOnSave`).  `None`: use the user's setting.
    pub fn root_setting(&self, path: &Path, key: &str) -> Option<&serde_json::Value> {
        let i = self
            .workspace
            .root_of(path)
            .or(if self.workspace.roots.len() == 1 {
                Some(0)
            } else {
                None
            })?;
        self.workspace.setting(i, key)
    }

    /// The tool paths of language `lang` for files under `path`: the user's, with the workspace's overrides
    /// `finalForge.server.<lang>` and `finalForge.toolchain.<lang>` (a Rust root with its own toolchain, say);
    /// Rust Studio's `rustStudio.*` spelling is still read. // legacy-name-ok
    pub fn tool_paths_for(&self, lang: &str, path: &Path) -> crate::lang::ToolPaths {
        use forge_core::designer::roots::{EXTRAS_KEY, LEGACY_EXTRAS_KEY};
        let mut p = self.settings.tool_paths(lang);
        let find = |what: &str| {
            self.root_setting(path, &format!("{EXTRAS_KEY}.{what}.{lang}"))
                .or_else(|| self.root_setting(path, &format!("{LEGACY_EXTRAS_KEY}.{what}.{lang}")))
                .and_then(|v| v.as_str())
                .map(str::to_string)
        };
        let (server, toolchain) = (find("server"), find("toolchain"));
        if server.is_none() && toolchain.is_none() {
            return p;
        }
        // A workspace file is project content: what it names runs only in a trusted folder (TRUST-03).
        let home = self
            .root_of(path)
            .map_or_else(|| path.to_path_buf(), |r| r.path.clone());
        if !self.path_trusted(&home) {
            return p;
        }
        if let Some(s) = server {
            p.server = s;
        }
        if let Some(s) = toolchain {
            p.toolchain = s;
        }
        p
    }

    /// The window's workspace: its roots, the active one and the saved file, if any.
    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    /// A folder dialog for `purpose` (what Windows and the in-app picker remember the last folder by): the
    /// workspace's roots and the recent projects are its navigation pane places and favorites.  Choosing is
    /// recorded in the dialog's recents by CCL.
    pub fn folder_dialog(
        &self,
        app: &mut App,
        purpose: &str,
        title: &str,
    ) -> Handle<ccl::dialogs::SelectDirectoryDialog> {
        let mut places: Vec<PathBuf> = Vec::new();
        for p in self
            .roots()
            .iter()
            .map(|r| &r.path)
            .chain(&self.settings.recent_projects)
        {
            if p.is_dir() && !places.contains(p) {
                places.push(p.clone());
            }
        }
        places.truncate(12);
        let dlg = app.create::<ccl::dialogs::SelectDirectoryDialog>(Some(self.me()));
        app[dlg].title = title.into();
        app[dlg].set_purpose(purpose.to_string());
        app[dlg].set_places(
            places
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
        );
        dlg
    }

    /// Every root of the window, in the order the Projects tree shows them (one while a single project is
    /// open, none with nothing open).  Features that scan "the project" (the TODO list, search) loop over this.
    pub fn roots(&self) -> &[Root] {
        &self.workspace.roots
    }

    /// The active root: the one `project_root` names.
    pub fn active_root(&self) -> Option<&Root> {
        self.workspace.active_root()
    }

    /// The root that contains `path` (the innermost when roots nest).
    pub fn root_of(&self, path: &Path) -> Option<&Root> {
        self.workspace
            .root_of(path)
            .map(|i| &self.workspace.roots[i])
    }

    /// Adds `dir` to the window as another root (File > Add Folder to Workspace): the Projects tree shows it, it
    /// is watched, and the window is a workspace from now on (not saved until Save Workspace As).  A window
    /// that has no root takes it as its project.  `false` when it is not a folder or is a root already.
    pub fn add_root_folder(&mut self, app: &mut App, dir: &Path) -> bool {
        if !dir.is_dir() || self.workspace.position(dir).is_some() {
            return false;
        }
        if self.project_root.is_none() {
            self.set_project_root(app, Some(dir.to_path_buf()));
            return true;
        }
        self.workspace.add_root(dir.to_path_buf());
        self.roots_changed(app);
        self.set_status(app, format!("Added {} to the workspace.", dir.display()));
        true
    }

    /// File > Remove Folder from Workspace: `dir` leaves the window (its files stay on disk).  The last root
    /// closes the project; the active root hands over to a neighbor.
    pub fn remove_root_folder(&mut self, app: &mut App, dir: &Path) -> bool {
        let Some(i) = self.workspace.position(dir) else {
            return false;
        };
        if self.workspace.roots.len() == 1 {
            self.close_project(app);
            return true;
        }
        let mut ws = self.workspace.clone();
        let removing_active = i == ws.active;
        let next_path = if removing_active {
            ws.roots[if i + 1 < ws.roots.len() { i + 1 } else { i - 1 }]
                .path
                .clone()
        } else {
            ws.roots[ws.active].path.clone()
        };
        ws.remove_root(i);
        ws.active = ws.position(&next_path).unwrap_or(0);
        if removing_active {
            // The old project's tabs close (asked about first); the others' stay.
            if !self.project_leaving(app, Some(&next_path)) {
                return false;
            }
            self.set_project_root(app, Some(next_path));
        } else {
            for d in (0..self.docs.len()).rev() {
                let inside = self.docs[d]
                    .path
                    .ancestors()
                    .any(|a| crate::designer::workspace::same_path(a, dir));
                if inside && !self.docs[d].view && !app[self.docs[d].editor].modified() {
                    self.close_doc(app, d, false);
                }
            }
        }
        self.workspace = ws;
        self.drop_root_sessions(app, dir);
        self.roots_changed(app);
        self.set_status(
            app,
            format!("Removed {} from the workspace.", dir.display()),
        );
        true
    }

    /// File > Save Workspace As: writes the roots to `file` (a `.code-workspace`, VS Code's format).
    pub fn save_workspace_as(&mut self, app: &mut App, file: &Path) -> bool {
        let mut file = file.to_path_buf();
        if file.extension().is_none() {
            file.set_extension(crate::designer::roots::EXTENSION);
        }
        if self.workspace.is_empty() {
            self.set_status(app, "Open a folder first: there is nothing to save.");
            return false;
        }
        match self.workspace.save(&file) {
            Ok(()) => {
                self.settings.note_workspace(&file);
                self.save_settings(app);
                self.rebuild_reopen_menu(app);
                self.note_workspace_last(app);
                self.set_status(app, format!("Saved the workspace to {}.", file.display()));
                true
            }
            Err(e) => {
                self.set_status(app, format!("Could not save the workspace: {e}"));
                false
            }
        }
    }

    /// File > Open Workspace: the folders of the `.code-workspace` file `file` replace what is open.
    pub fn open_workspace_file(&mut self, app: &mut App, file: &Path) -> bool {
        match Workspace::load(file) {
            Ok(ws) => self.open_workspace(app, ws).is_some(),
            Err(e) => {
                self.set_status(app, format!("Could not open the workspace: {e}"));
                false
            }
        }
    }

    /// Opens `ws` as the window's roots: its active root opens the way Open Project / Open Folder open a
    /// folder, then the others join it.  The active root's folder.
    pub fn open_workspace(&mut self, app: &mut App, mut ws: Workspace) -> Option<PathBuf> {
        let Some(i) = ws.startup_root() else {
            self.set_status(app, "None of the workspace's folders exists.");
            return None;
        };
        ws.active = i;
        let dir = ws.roots[i].path.clone();
        if crate::lang::of_project(&dir).is_some() {
            if !self.open_project_dir(app, &dir) {
                return None;
            }
        } else {
            if !self.project_leaving(app, Some(&dir)) {
                return None;
            }
            self.folder_opened = true;
            self.set_project_root(app, Some(dir.clone()));
            self.hide_unused_form(app);
        }
        if let Some(f) = ws.file.clone() {
            self.settings.note_workspace(&f);
            self.save_settings(app);
            self.rebuild_reopen_menu(app);
        }
        self.workspace = ws;
        self.roots_changed(app);
        let name = self
            .workspace
            .file
            .as_deref()
            .and_then(|f| f.file_stem())
            .map(|n| n.to_string_lossy().to_string());
        self.set_status(
            app,
            format!(
                "Opened workspace {} ({} folders).",
                name.unwrap_or_else(|| "(unsaved)".into()),
                self.workspace.roots.len()
            ),
        );
        Some(dir)
    }

    /// File > Close Workspace: every root closes (the same as Close Project).
    pub fn close_workspace(&mut self, app: &mut App) {
        self.close_project(app);
    }

    /// Makes root `dir` the active one: `project_root` becomes it, the features that follow the project folder
    /// rebind (they hear `ActiveRootChanged`), and nothing closes: the other roots' tabs, builds and
    /// language sessions stay (that is what separates it from [`Ide::set_project_root`]).  `false` when `dir`
    /// is not a root.
    pub fn set_active_root(&mut self, app: &mut App, dir: &Path) -> bool {
        let Some(i) = self.workspace.position(dir) else {
            return false;
        };
        let path = self.workspace.roots[i].path.clone();
        if self.workspace.active == i && self.project_root.as_deref() == Some(path.as_path()) {
            return true;
        }
        self.workspace.active = i;
        self.project_root = Some(path.clone());
        if path.join("Cargo.toml").exists() {
            self.remember_project(app, &path);
        }
        self.show_project_options(app);
        self.watch_active_root(app);
        self.feature_event(app, &IdeEvent::ActiveRootChanged(&path));
        self.note_workspace_last(app);
        self.show_root_indicator(app);
        self.set_status(
            app,
            format!("Active root: {}.", self.workspace.roots[i].display_name()),
        );
        true
    }

    /// The active file moved into another root of the workspace (or the Projects tree was clicked there): that
    /// root becomes the active one.  A file in no root, and a window with one root, change nothing.
    pub fn follow_path_into_root(&mut self, app: &mut App, path: &Path) {
        if !self.workspace.is_multi() {
            return;
        }
        if let Some(i) = self.workspace.root_of(path)
            && i != self.workspace.active
        {
            let dir = self.workspace.roots[i].path.clone();
            self.set_active_root(app, &dir);
        }
    }

    /// Open Project / Open Folder replaced the project: whatever workspace was open ends (one implicit root).
    pub fn leave_workspace(&mut self, app: &mut App) {
        if self.workspace.is_multi() || !self.workspace.implicit {
            self.workspace = match &self.project_root {
                Some(r) => Workspace::single(r.clone()),
                None => Workspace::empty(),
            };
            self.roots_changed(app);
        }
    }

    /// The status bar panel names the active root with two or more roots; with one it has no text (no panel).
    pub fn show_root_indicator(&mut self, app: &mut App) {
        let text = if self.workspace.is_multi() {
            self.active_root()
                .map(|r| r.display_name())
                .unwrap_or_default()
        } else {
            String::new()
        };
        self.set_status_item(app, "root", text);
    }

    /// The roots changed: the tree, the folder watches and the next start's memory follow.
    pub fn roots_changed(&mut self, app: &mut App) {
        self.refresh_explorer(app);
        self.watch_extra_roots(app);
        self.note_workspace_last(app);
        self.show_root_indicator(app);
    }

    /// Remembers what the next start opens when it is a workspace (`workspace.last`), or forgets it when the
    /// window is a single project again.
    pub fn note_workspace_last(&mut self, app: &mut App) {
        let text = self.workspace.last_session_text();
        if self.feature_setting("workspace.last").unwrap_or_default() != text {
            self.set_feature_setting(app, "workspace.last", text);
        }
    }

    /// `project_root` changed through the single-project path: the workspace is that one implicit root.
    pub fn sync_single_workspace(&mut self) {
        let same = self.workspace.implicit
            && self.workspace.roots.len() == 1
            && self.project_root.as_deref().is_some_and(|r| {
                crate::designer::workspace::same_path(&self.workspace.roots[0].path, r)
            });
        if same {
            return;
        }
        self.workspace = match &self.project_root {
            Some(r) => Workspace::single(r.clone()),
            None => Workspace::empty(),
        };
    }
}
