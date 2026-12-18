//! Files and folders dragged from the desktop onto the IDE window.
//!
//! * A file opens in an editor tab, in the editor group under the pointer when it was dropped over one.
//! * Several files all open; more than [`CONFIRM_ABOVE`] ask first.
//! * A folder asks what to do when a project is open (open it as the project, or add it to the workspace
//!   as another folder); without a project it simply opens.  Opening goes the same way as File > Open Folder,
//!   so unsaved work of the project being left is asked about first.
//! * A `.code-workspace` file opens as the workspace.
//!
//! The platform part is the widgetset's: GTK's `drag-data-received` (a `text/uri-list`, see
//! `ccl::fileuri`) and Windows' `WM_DROPFILES` both end in the form's `OnDropFiles`.  A drop on the form
//! designer is not special: the designer has no file target.

use std::path::{Path, PathBuf};

use super::*;
use crate::designer::roots;

/// More files than this in one drop ask before they all open.
pub const CONFIRM_ABOVE: usize = 20;

/// What a drop holds, by kind (each in the order dropped, without repeats).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct DropPlan {
    pub files: Vec<PathBuf>,
    pub folders: Vec<PathBuf>,
    pub workspaces: Vec<PathBuf>,
    /// Names that are not there (any more).
    pub missing: usize,
}

/// Sorts the dropped `names`.
pub fn plan_drop(names: &[String]) -> DropPlan {
    let mut plan = DropPlan::default();
    let mut seen: Vec<PathBuf> = Vec::new();
    for n in names {
        let p = PathBuf::from(n);
        if seen.contains(&p) {
            continue;
        }
        seen.push(p.clone());
        if p.is_dir() {
            plan.folders.push(p);
        } else if p.is_file() {
            if p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(roots::EXTENSION))
            {
                plan.workspaces.push(p);
            } else {
                plan.files.push(p);
            }
        } else {
            plan.missing += 1;
        }
    }
    plan
}

impl Ide {
    /// Files or folders were dropped on the window at `pos` (the form's client coordinates).
    pub fn handle_drop(&mut self, app: &mut App, names: &[String], pos: Point) {
        let plan = plan_drop(names);
        if plan.files.is_empty() && plan.folders.is_empty() && plan.workspaces.is_empty() {
            self.set_status(
                app,
                if plan.missing > 0 {
                    "The dropped items are not there any more.".to_string()
                } else {
                    "Nothing to open in what was dropped.".to_string()
                },
            );
            return;
        }
        if let Some(ws) = plan.workspaces.first() {
            self.open_workspace_file(app, ws);
        }
        if !plan.folders.is_empty() {
            self.drop_folders(app, &plan.folders);
        }
        if plan.files.is_empty() {
            return;
        }
        if plan.files.len() > CONFIRM_ABOVE {
            let r = app.message_dlg(
                "Open Dropped Files",
                &format!(
                    "Open all {} dropped files in editor tabs?",
                    plan.files.len()
                ),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if r != ModalResult::Yes {
                return;
            }
        }
        // Over an editor group: the files open there.
        if let Some(g) = self.group_at(app, pos) {
            self.force_group(g);
        }
        let mut opened = 0;
        for f in &plan.files {
            if self.open_file(app, f, None) {
                opened += 1;
            }
        }
        if opened > 1 {
            self.set_status(app, format!("Opened {opened} dropped files."));
        }
    }

    /// Dropped folders: the first becomes the project or is added to the workspace, as asked.
    fn drop_folders(&mut self, app: &mut App, folders: &[PathBuf]) {
        let first = &folders[0];
        let as_project = if self.project_root.is_none() {
            // Nothing to choose: there is no project to leave or to join.
            true
        } else {
            let name = first.file_name().map_or_else(
                || first.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            );
            let more = match folders.len() {
                1 => String::new(),
                n => format!(" ({} more folders dropped with it are added)", n - 1),
            };
            match app.message_dlg(
                "Open Dropped Folder",
                &format!(
                    "Open \"{name}\" as the project{more}?\n\nYes: open it as the project (the open project closes).\nNo: add it to the workspace, next to the folders that are open.\nCancel: do nothing."
                ),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No, MsgDlgBtn::Cancel]),
            ) {
                ModalResult::Yes => true,
                ModalResult::No => false,
                _ => return,
            }
        };
        let rest = if as_project {
            if !self.drop_open_as_project(app, first) {
                return;
            }
            &folders[1..]
        } else {
            folders
        };
        let mut added = 0;
        for d in rest {
            if self.add_root_folder(app, d) {
                added += 1;
            }
        }
        if added > 1 {
            self.set_status(app, format!("Added {added} folders to the workspace."));
        }
    }

    /// A project folder opens as a project, any other folder as File > Open Folder does.
    fn drop_open_as_project(&mut self, app: &mut App, dir: &Path) -> bool {
        if crate::lang::of_project(dir).is_some() {
            self.open_project_dir(app, dir)
        } else {
            self.open_folder_dir(app, dir)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_is_sorted_by_kind() {
        let dir = std::env::temp_dir().join(format!("ff_drop_plan_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.rs"), "").unwrap();
        std::fs::write(dir.join(format!("w.{}", roots::EXTENSION)), "").unwrap();
        let s = |p: &str| dir.join(p).display().to_string();
        let plan = plan_drop(&[
            s("a.rs"),
            s("sub"),
            s("a.rs"),
            s("gone.txt"),
            s(&format!("w.{}", roots::EXTENSION)),
        ]);
        assert_eq!(plan.files, vec![dir.join("a.rs")]);
        assert_eq!(plan.folders, vec![dir.join("sub")]);
        assert_eq!(plan.workspaces.len(), 1);
        assert_eq!(plan.missing, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
