//! VS Code beside the IDE: the visual design and the project's setup here,
//! the code there whenever wanted, and back (`disk_watch.rs` takes in what
//! VS Code saves).
//!
//! * File > VS Code > Open Project in VS Code (Shift+Ctrl+Alt+V, also on
//!   the tool bar): the project folder; a VS Code window already showing
//!   it comes forward.
//! * File > VS Code > Open File in VS Code (Shift+Alt+V): the active file
//!   at the caret's line and column (`code <project> -g file:line:col`),
//!   else the form's code.
//! * File > VS Code > Open Form Text in VS Code: the `.rfm`.
//! * Open in VS Code in the Projects tree's menu: the selected file.
//!
//! Unsaved files are saved first, so VS Code sees what the IDE shows.  A
//! project without a `.vscode` folder is offered a starter one, once.
//! VS Code is found by [`crate::workflow::vscode::locate`]; tests give the
//! IDE their own places to look and a launcher that records instead of
//! starting anything.

use std::path::{Path, PathBuf};

use super::*;
use crate::workflow::vscode::{self, Launch, VsCode};

/// Starts VS Code with a command line (tests record it instead).
pub type Launcher = Box<dyn FnMut(&Launch) -> std::io::Result<()>>;

/// Opens a web page (tests record it instead).
pub type UrlOpener = Box<dyn FnMut(&str) -> bool>;

#[derive(Default)]
pub struct VsCodeState {
    /// `None`: [`vscode::spawn`].
    launcher: Option<Launcher>,
    /// `None`: the system's browser.
    url_opener: Option<UrlOpener>,
    /// Where to look for VS Code (`None`: this process's environment).
    env: Option<vscode::Env>,
    /// The last command line VS Code was started with.
    pub last_launch: Option<Launch>,
}

impl Ide {
    /// Starts VS Code through `launcher` instead of running it (tests).
    pub fn set_vscode_launcher(
        &mut self,
        launcher: impl FnMut(&Launch) -> std::io::Result<()> + 'static,
    ) {
        self.vscode.launcher = Some(Box::new(launcher));
    }

    /// Opens web pages through `opener` instead of the browser (tests).
    pub fn set_url_opener(&mut self, opener: impl FnMut(&str) -> bool + 'static) {
        self.vscode.url_opener = Some(Box::new(opener));
    }

    /// Looks for VS Code in `env` instead of this process's environment.
    pub fn set_vscode_env(&mut self, env: vscode::Env) {
        self.vscode.env = Some(env);
    }

    /// The command line VS Code was last started with.
    pub fn last_vscode_launch(&self) -> Option<&Launch> {
        self.vscode.last_launch.as_ref()
    }

    /// VS Code as the IDE finds it: the External editor setting when it
    /// names an editor of the family, else VS Code, Insiders or VSCodium.
    pub fn locate_vscode(&self) -> Option<VsCode> {
        let env = self.vscode.env.clone().unwrap_or_else(vscode::Env::current);
        vscode::locate(&env, &super::super::codegen::editor_command())
    }

    /// The project VS Code opens: the Projects tree's folder, else the
    /// form's project, else the active file's.
    pub fn vscode_project(&self, app: &App) -> Option<PathBuf> {
        if let Some(r) = &self.project_root {
            return Some(r.clone());
        }
        let form = self.with_surface_ref(app).map(PathBuf::from);
        let active = self.active_doc(app).map(|i| self.docs[i].path.clone());
        form.or(active)
            .and_then(|p| crate::lang::find_project(&p).map(|(d, _)| d))
    }

    pub fn with_surface_ref(&self, app: &App) -> Option<String> {
        let s = self.surface.and_then(|s| app.get::<DesignSurface>(s))?;
        s.designer.file_name.clone().filter(|_| !self.form_closed)
    }

    /// File > VS Code > Open Project in VS Code.
    pub fn open_project_in_vscode(&mut self, app: &mut App) {
        let Some(dir) = self.vscode_project(app) else {
            self.set_status(app, "No project is open: File > Open Project (or save the form in one), then open it in VS Code.");
            return;
        };
        if !self.save_for_vscode(app) {
            return;
        }
        let Some(code) = self.vscode_or_offer(app) else {
            return;
        };
        self.offer_starter_files(app, &dir);
        let done = format!(
            "Opened {} in {}. Changes saved there show here at once. {TRUST_HINT}",
            dir.display(),
            code.flavor.name()
        );
        self.launch_vscode(app, &code, vscode::project_args(&dir), done);
    }

    /// File > VS Code > Open File in VS Code: the active file at the caret
    /// (else the form's code), in its project's window.
    pub fn open_file_in_vscode(&mut self, app: &mut App) {
        let (file, line, col) = match self.active_doc(app) {
            Some(i) => {
                let caret = app[self.docs[i].editor].caret();
                (self.docs[i].path.clone(), caret.line + 1, caret.col + 1)
            }
            None => {
                let Some(rfm) = self.with_surface_ref(app) else {
                    self.set_status(app, "Open a file (or save the form) first.");
                    return;
                };
                let rfm = Path::new(&rfm);
                (crate::lang::form_units_for(rfm).unit_path(rfm), 1, 1)
            }
        };
        self.open_path_in_vscode(app, &file, line, col);
    }

    /// File > VS Code > Open Form Text in VS Code.
    pub fn open_form_text_in_vscode(&mut self, app: &mut App) {
        match self.ensure_saved(app) {
            Some(p) => self.open_path_in_vscode(app, Path::new(&p), 1, 1),
            None => self.set_status(app, "Save the form first (File > Save As)."),
        }
    }

    /// Open in VS Code in the Projects tree's menu: the selected file (a
    /// folder, or nothing selected: the project).
    pub fn explorer_open_in_vscode(&mut self, app: &mut App) {
        let entry = self
            .explorer
            .and_then(|tv| {
                app[tv]
                    .selected()
                    .and_then(|n| app[tv].items().get(n))
                    .map(|n| n.data)
            })
            .and_then(|d| self.explorer_entries.get(d as usize))
            .cloned();
        match entry {
            Some(e) if !e.is_dir => self.open_path_in_vscode(app, &e.path, 1, 1),
            _ => self.open_project_in_vscode(app),
        }
    }

    /// Opens `file` at `line`:`col` in the window of its project.
    pub fn open_path_in_vscode(&mut self, app: &mut App, file: &Path, line: usize, col: usize) {
        if !self.save_for_vscode(app) {
            return;
        }
        let Some(code) = self.vscode_or_offer(app) else {
            return;
        };
        let project = crate::lang::find_project(file)
            .map(|(d, _)| d)
            .or_else(|| self.project_root.clone().filter(|r| file.starts_with(r)));
        if let Some(p) = &project {
            self.offer_starter_files(app, p);
        }
        let done = format!(
            "Opened {} at line {line} in {}. Changes saved there show here at once.",
            file.display(),
            code.flavor.name()
        );
        self.launch_vscode(
            app,
            &code,
            vscode::file_args(project.as_deref(), file, line, col),
            done,
        );
    }

    /// Saves what VS Code should see: the modified code tabs and the form
    /// (as Run does, without asking).
    pub fn save_for_vscode(&mut self, app: &mut App) -> bool {
        if !self.apply_rfm_text(app) || !self.save_modified_docs(app) {
            return false;
        }
        if let Some(p) = self.with_surface_ref(app) {
            let modified = self
                .with_surface(app, |_, s| s.designer.modified)
                .unwrap_or(false);
            if modified {
                return self.save(app, &p);
            }
        }
        true
    }

    /// VS Code, or (when it is not found) the offer to download it.
    pub fn vscode_or_offer(&mut self, app: &mut App) -> Option<VsCode> {
        if let Some(c) = self.locate_vscode() {
            return Some(c);
        }
        self.set_status(app, "Visual Studio Code was not found.");
        let text = "Visual Studio Code was not found (no `code` command on PATH, and not where its installers put it).\n\n\
                    Install it from code.visualstudio.com, or in VS Code run \"Shell Command: Install 'code' command in PATH\". \
                    Tools > Options > Environment > External editor can name its command line (or VSCodium's).\n\n\
                    Open the download page now?";
        if app.message_dlg(
            "Final Forge",
            text,
            MsgDlgType::Information,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        ) == ModalResult::Yes
        {
            match self.vscode.url_opener.as_mut() {
                Some(open) => {
                    open(vscode::DOWNLOAD_URL);
                }
                None => {
                    ccl::utils::open_url(vscode::DOWNLOAD_URL);
                }
            }
        }
        None
    }

    /// Starts VS Code with `args`; `done` goes to the status bar.
    pub fn launch_vscode(&mut self, app: &mut App, code: &VsCode, args: Vec<String>, done: String) {
        let launch = vscode::launch_for(code, args);
        let r = match self.vscode.launcher.as_mut() {
            Some(l) => l(&launch),
            None => vscode::spawn(&launch),
        };
        self.vscode.last_launch = Some(launch);
        match r {
            Ok(()) => self.set_status(app, done),
            Err(e) => {
                let text = format!(
                    "Could not start {} ({}):\n\n{e}",
                    code.flavor.name(),
                    code.cli.display()
                );
                self.set_status(app, text.lines().next().unwrap_or_default().to_string());
                app.message_dlg(
                    "Final Forge",
                    &text,
                    MsgDlgType::Warning,
                    MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                );
            }
        }
    }

    /// A project without a `.vscode` folder is offered a starter one
    /// (recommended extensions; for Cargo, build and debug tasks), once:
    /// declining is remembered.  Existing files are never touched.
    pub fn offer_starter_files(&mut self, app: &mut App, dir: &Path) {
        if dir.join(".vscode").exists()
            || self
                .settings
                .vscode_declined
                .iter()
                .any(|d| super::super::workspace::same_path(d, dir))
        {
            return;
        }
        let Some(language) = crate::lang::of_project(dir) else {
            return;
        };
        let files = vscode::starter_files(language.id(), "");
        if files.is_empty() {
            return;
        }
        let names = files.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ");
        let text = format!(
            "{} has no .vscode folder.\n\nAdd one with {names} (the extensions VS Code should recommend{})?\n\nNothing else in the project changes, and you are not asked again for it.",
            dir.display(),
            if language.id() == "rust" {
                ", and cargo build, run, test and debug tasks"
            } else {
                ""
            }
        );
        let r = app.message_dlg(
            "Final Forge",
            &text,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if r != ModalResult::Yes {
            self.settings.vscode_declined.push(dir.to_path_buf());
            self.save_settings(app);
            return;
        }
        let package =
            cargo_package(dir).unwrap_or_else(|| super::super::codegen::package_name(dir));
        match vscode::write_starter_files(dir, language.id(), &package) {
            Ok(written) if !written.is_empty() => self.set_status(
                app,
                format!("Added {} to {}.", names, dir.join(".vscode").display()),
            ),
            Ok(_) => {}
            Err(e) => self.set_status(
                app,
                format!("Could not write {}: {e}", dir.join(".vscode").display()),
            ),
        }
    }
}

/// The `[package] name` of the Cargo project in `dir`.
pub fn cargo_package(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    let doc: toml_edit::DocumentMut = text.parse().ok()?;
    doc.get("package")?
        .get("name")?
        .as_str()
        .map(str::to_string)
}
