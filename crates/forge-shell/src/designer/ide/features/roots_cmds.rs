//! File > Workspace: the commands of a window with several folders (`docs/multi-root-design.md`).  Add Folder,
//! Remove Folder, Open Workspace, Save Workspace As and Close Workspace; the model and the work are in
//! `workspace_roots.rs`, these ask for the folder or file and call it.  Open Project and Open Folder keep opening
//! one root.

use std::path::PathBuf;

use super::*;
use crate::designer::roots;

pub const ADD: &str = "Workspace.AddFolder";
pub const REMOVE: &str = "Workspace.RemoveFolder";
pub const OPEN: &str = "Workspace.Open";
pub const SAVE_AS: &str = "Workspace.SaveAs";
pub const CLOSE: &str = "Workspace.Close";
pub const SET_ACTIVE: &str = "Workspace.SetActiveRoot";
pub const SWITCH_REPO: &str = "Workspace.SwitchRepository";
pub const NEW_PROJECT: &str = "Workspace.NewProject";
/// The status bar panel naming the active root (only with two or more roots).
const STATUS: &str = "root";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(ADD, "Workspace: Add Folder to Workspace..."),
    CommandSpec::new(REMOVE, "Workspace: Remove Folder from Workspace..."),
    CommandSpec::new(OPEN, "Workspace: Open Workspace..."),
    CommandSpec::new(SAVE_AS, "Workspace: Save Workspace As..."),
    CommandSpec::new(CLOSE, "Workspace: Close Workspace"),
    CommandSpec::new(SET_ACTIVE, "Workspace: Set Active Root..."),
    CommandSpec::new(NEW_PROJECT, "Workspace: New Project in Workspace..."),
    CommandSpec::new(SWITCH_REPO, "Git: Switch Repository..."),
];

#[derive(Default)]
pub struct RootsFeature;

impl IdeFeature for RootsFeature {
    fn id(&self) -> &'static str {
        "workspace"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn status_items(&self) -> Vec<StatusSpec> {
        vec![StatusSpec {
            id: STATUS,
            width: 100,
        }]
    }

    /// The root the Projects tree, Build, Run and Test act on follows the active tab.
    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::ActiveFileChanged(Some(path)) => {
                let path = path.to_path_buf();
                ide.follow_path_into_root(app, &path);
                self.show_root(ide, app);
            }
            IdeEvent::ProjectOpened(_)
            | IdeEvent::ActiveRootChanged(_)
            | IdeEvent::ProjectClosed(_)
            | IdeEvent::SettingsChanged => self.show_root(ide, app),
            _ => {}
        }
    }

    fn status_clicked(&mut self, ide: &mut Ide, app: &mut App, _id: &str) {
        self.execute(ide, app, SET_ACTIVE);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            ADD => {
                if let Some(dir) = choose_folder(ide, app, "Add Folder to Workspace")
                    && !ide.add_root_folder(app, &dir)
                {
                    ide.set_status(
                        app,
                        format!(
                            "{} is not a folder, or is in the workspace already.",
                            dir.display()
                        ),
                    );
                }
            }
            REMOVE => {
                let roots: Vec<(String, PathBuf)> = ide
                    .roots()
                    .iter()
                    .map(|r| (r.display_name(), r.path.clone()))
                    .collect();
                if roots.len() < 2 {
                    return ide.set_status(
                        app,
                        "The workspace has one folder: use Close Project to close it.",
                    );
                }
                let names: Vec<String> = roots
                    .iter()
                    .map(|(n, p)| format!("{n}  ({})", p.display()))
                    .collect();
                if let Some(i) = quick_pick_dialog(
                    app,
                    "Remove Folder from Workspace",
                    "Choose the folder to remove",
                    names,
                    false,
                ) {
                    ide.remove_root_folder(app, &roots[i].1);
                }
            }
            OPEN => {
                let me = ide.me();
                let dlg = app.create::<ccl::dialogs::OpenDialog>(Some(me));
                {
                    let d = &mut app[dlg].dlg;
                    d.title = "Open Workspace".into();
                    d.filter = format!(
                        "Workspace files (*.{ext})|*.{ext}|All files (*.*)|*.*",
                        ext = roots::EXTENSION
                    );
                    d.default_ext = roots::EXTENSION.into();
                }
                let chosen = app
                    .with_taken_as::<ccl::dialogs::OpenDialog, _>(dlg, |app, d| {
                        d.execute(app).then(|| d.dlg.file_name.clone())
                    })
                    .flatten();
                app.destroy(dlg);
                if let Some(f) = chosen.filter(|f| !f.is_empty()) {
                    ide.open_workspace_file(app, std::path::Path::new(&f));
                }
            }
            SAVE_AS => {
                let me = ide.me();
                let dlg = app.create::<ccl::dialogs::SaveDialog>(Some(me));
                {
                    let name = ide
                        .active_root()
                        .map(|r| r.display_name())
                        .unwrap_or_else(|| "workspace".into());
                    let start = ide.workspace().file.clone();
                    let root = ide.project_root.clone();
                    let d = &mut app[dlg].dlg;
                    d.title = "Save Workspace As".into();
                    d.filter = format!("Workspace files (*.{ext})|*.{ext}", ext = roots::EXTENSION);
                    d.default_ext = roots::EXTENSION.into();
                    d.file_name = start.map_or(format!("{name}.{}", roots::EXTENSION), |f| {
                        f.to_string_lossy().to_string()
                    });
                    if let Some(r) = root.and_then(|r| r.parent().map(|p| p.to_path_buf())) {
                        d.initial_dir = r.display().to_string();
                    }
                    d.options = d.options.with(ccl::dialogs::OpenOption::OverwritePrompt);
                }
                let chosen = app
                    .with_taken_as::<ccl::dialogs::SaveDialog, _>(dlg, |app, d| {
                        d.execute(app).then(|| d.dlg.file_name.clone())
                    })
                    .flatten();
                app.destroy(dlg);
                if let Some(f) = chosen.filter(|f| !f.is_empty()) {
                    ide.save_workspace_as(app, std::path::Path::new(&f));
                }
            }
            CLOSE => ide.close_workspace(app),
            NEW_PROJECT => {
                // The template from New Items, then the (empty or new) folder it goes in: it is added as a root.
                let Some(kind) = crate::designer::ide::wizards_ui::new_items_dialog(app) else {
                    return;
                };
                if !kind.makes_project() {
                    return ide.set_status(
                        app,
                        "That item is added to a project: choose a project template.",
                    );
                }
                let Some(dir) = choose_folder(
                    ide,
                    app,
                    "Folder of the new project (it joins the workspace)",
                ) else {
                    return;
                };
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    return ide.set_status(app, format!("Could not make {}: {e}", dir.display()));
                }
                match ide.make_project_in_workspace(app, kind, &dir) {
                    Ok(m) => ide.set_status(app, m),
                    Err(e) => ide.set_status(app, e),
                }
            }
            SWITCH_REPO => {
                // The Source Control pane shows the active root's repository: this picks another one (roots in the same
                // repository count once).
                let Some(git) = crate::vcs::git::Git::find() else {
                    return ide.set_status(app, "Git was not found.");
                };
                let mut repos: Vec<(PathBuf, Vec<(String, PathBuf)>)> = Vec::new();
                for r in ide.roots().iter().filter(|r| !r.is_missing()) {
                    let git = git.clone().restricted(!ide.path_trusted(&r.path));
                    let Some(repo) = git.repo_root(&r.path) else {
                        continue;
                    };
                    match repos
                        .iter_mut()
                        .find(|(p, _)| crate::designer::workspace::same_path(p, &repo))
                    {
                        Some((_, v)) => v.push((r.display_name(), r.path.clone())),
                        None => repos.push((repo, vec![(r.display_name(), r.path.clone())])),
                    }
                }
                if repos.is_empty() {
                    return ide.set_status(app, "No root of the workspace is in a Git repository.");
                }
                let rows: Vec<String> = repos
                    .iter()
                    .map(|(repo, roots)| {
                        let branch = git
                            .status(repo)
                            .map(|s| s.branch_text())
                            .unwrap_or_default();
                        format!(
                            "{}  {branch}  ({})",
                            repo.file_name()
                                .map(|n| n.to_string_lossy().to_string())
                                .unwrap_or_default(),
                            roots
                                .iter()
                                .map(|(n, _)| n.as_str())
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    })
                    .collect();
                if let Some(i) = quick_pick_dialog(
                    app,
                    "Switch Repository",
                    "Source Control, commit and branch actions use the repository of the active root",
                    rows,
                    false,
                ) {
                    ide.set_active_root(app, &repos[i].1[0].1);
                }
            }
            SET_ACTIVE => {
                let roots: Vec<(String, PathBuf)> = ide
                    .roots()
                    .iter()
                    .map(|r| (r.display_name(), r.path.clone()))
                    .collect();
                if roots.len() < 2 {
                    return ide.set_status(app, "The window has one root.");
                }
                let names: Vec<String> = roots
                    .iter()
                    .map(|(n, p)| format!("{n}  ({})", p.display()))
                    .collect();
                if let Some(i) = quick_pick_dialog(
                    app,
                    "Set Active Root",
                    "Build, Run, Test and the terminal use the active root",
                    names,
                    false,
                ) {
                    ide.set_active_root(app, &roots[i].1);
                }
            }
            _ => {}
        }
    }
}

impl RootsFeature {
    /// The status panel: the active root's name with two or more roots, nothing (no panel) with one.
    fn show_root(&self, ide: &mut Ide, app: &mut App) {
        ide.show_root_indicator(app);
    }
}

pub fn choose_folder(ide: &mut Ide, app: &mut App, title: &str) -> Option<PathBuf> {
    let dlg = ide.folder_dialog(app, "workspace-folder", title);
    let chosen = app
        .with_taken_as::<ccl::dialogs::SelectDirectoryDialog, _>(dlg, |app, d| {
            d.execute(app).then(|| d.file_name.clone())
        })
        .flatten();
    app.destroy(dlg);
    chosen.filter(|d| !d.is_empty()).map(PathBuf::from)
}
