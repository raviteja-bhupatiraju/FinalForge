//! Python projects' environments (uv and Pixi, `crate::lang::python_project`):
//!
//! * A Python project opened without its environment (`.venv`,
//!   `.pixi/envs/default`) gets it made at once (`uv sync`, `pixi
//!   install`: what F9 would do first), so its language server, which
//!   usually comes with it, starts with its dependencies installed.
//! * After a build or a manager command of a Python project, the Python
//!   language server starts again when the environment changed.
//! * When the project's environment has no language server and none is
//!   found elsewhere, adding basedpyright to it, or running it with
//!   `uvx`, is offered (once per project).
//! * Project > Sync Python Environment and Add Python Language Server.

use super::*;
use crate::designer::ide::python::{self, PythonIde};
use crate::lang::install::Part;
use crate::lang::python_project::{self as project, Manager};

pub const SYNC: &str = "Python.Sync";
pub const ADD_SERVER: &str = "Python.AddServer";

/// The projects whose language server offer was declined (`|` between).
const DECLINED: &str = "python.server_offer_declined";
/// The projects whose uv environment offer was declined (`|` between).
const UV_DECLINED: &str = "python.uv_offer_declined";

#[derive(Default)]
pub struct PythonEnvFeature {
    /// The Python project of the build running, and what it was before
    /// it: its environment's Python and language server there, its lock
    /// file's time.
    building: Option<(PathBuf, bool, bool, Option<std::time::SystemTime>)>,
    /// Projects offered a language server in this session.
    offered: Vec<PathBuf>,
}

impl PythonEnvFeature {
    /// The Python project in hand: the open folder's, else the active
    /// file's.
    fn project(ide: &Ide, app: &App) -> Option<PathBuf> {
        ide.project_root
            .as_deref()
            .filter(|r| project::manager_of(r).is_some())
            .map(Path::to_path_buf)
            .or_else(|| {
                ide.active_path(app)
                    .and_then(|p| super::super::python::python_project_of(&p))
            })
    }

    fn has_server(ide: &Ide, dir: &Path) -> bool {
        use crate::lang::LanguageServer;
        crate::lang::python::PythonServer
            .command_for(&ide.settings.tool_paths("python"), dir)
            .is_some()
    }

    /// Notes the project's state before a build (a feature does not get
    /// the events of the builds it starts itself).
    fn note_build(&mut self, ide: &Ide, dir: &Path) {
        self.building = Some((
            dir.to_path_buf(),
            project::env_python(dir).is_some(),
            Self::has_server(ide, dir),
            lock_time(dir),
        ));
    }

    /// A Python project is shown (or trusted): its environment is made at once when it has none.
    /// Nothing runs in an untrusted folder (an automatic action never pops the refusal), and a
    /// `pyproject.toml` that belongs to another tool is not turned into a uv project
    /// uninvited (LANG-20).
    fn project_opened(&mut self, ide: &mut Ide, app: &mut App, dir: &Path) {
        if !ide.path_trusted(dir) {
            return;
        }
        let python = crate::lang::of_project(dir).is_some_and(|l| l.id() == "python");
        let uv_ready =
            project::manager_of(dir) == Some(Manager::Pixi) || project::is_uv_native(dir);
        // No environment yet: made now (its server comes with it).
        if python
            && uv_ready
            && project::env_python(dir).is_none()
            && project::manager_of(dir).and_then(Manager::locate).is_some()
            && !ide.building
        {
            self.sync(ide, app, dir);
        } else if python && !uv_ready && project::env_python(dir).is_none() {
            self.ask_uv_environment(ide, app, dir);
        } else {
            self.maybe_offer(ide, app, dir);
        }
    }

    /// A `pyproject.toml` that is not set up for uv: asked once per project whether uv makes its
    /// environment (`uv sync` writes `.venv` and `uv.lock`).
    fn ask_uv_environment(&mut self, ide: &mut Ide, app: &mut App, dir: &Path) {
        if ide.settings_file.is_none()
            || self.offered.iter().any(|d| d == dir)
            || ide.building
            || project::manager_of(dir).and_then(Manager::locate).is_none()
        {
            return;
        }
        let key = dir.to_string_lossy().to_string();
        if ide
            .feature_setting(UV_DECLINED)
            .is_some_and(|v| v.split('|').any(|d| d == key))
        {
            return;
        }
        self.offered.push(dir.to_path_buf());
        let items = vec![
            "Create the environment with uv".to_string(),
            "Not now".to_string(),
            "Never for this project".to_string(),
        ];
        let pick = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Python Environment",
            "This project has a pyproject.toml but is not set up for uv. Create its environment with uv (`uv sync` writes .venv and uv.lock)?",
            items.clone(),
            false,
        );
        match pick.map(|i| items[i].as_str()) {
            Some(s) if s.starts_with("Create") => self.sync(ide, app, dir),
            Some(s) if s.starts_with("Never") => {
                let old = ide.feature_setting(UV_DECLINED).unwrap_or("").to_string();
                let new = if old.is_empty() {
                    key
                } else {
                    format!("{old}|{key}")
                };
                ide.set_feature_setting(app, UV_DECLINED, new);
            }
            _ => {}
        }
    }

    fn sync(&mut self, ide: &mut Ide, app: &mut App, dir: &Path) {
        let Some(manager) = project::manager_of(dir) else {
            return;
        };
        // Debian ships `python3 -m venv` in a package of its own (python3-venv): offered, not a bare failure.
        if cfg!(target_os = "linux")
            && manager.locate().is_none()
            && crate::sysdeps::detect::present(
                crate::sysdeps::Dep::Python3,
                &crate::sysdeps::detect::SystemProbe,
            )
        {
            ide.install_missing_tools(app, &[crate::sysdeps::Dep::PythonVenv, crate::sysdeps::Dep::PythonPip], &format!("{} was not found, so the environment is made with python3's venv, which this system lacks.", manager.name()));
        }
        self.note_build(ide, dir);
        ide.run_python_manager(
            app,
            dir,
            manager.sync_args().iter().map(|s| s.to_string()).collect(),
        );
    }

    /// Adds basedpyright to the project's development dependencies.
    fn add_server(&mut self, ide: &mut Ide, app: &mut App, dir: &Path) {
        let Some(manager) = project::manager_of(dir) else {
            return;
        };
        self.note_build(ide, dir);
        ide.run_python_manager(app, dir, manager.add_dev_args("basedpyright"));
    }

    /// No language server for the project: adding one is offered (a real
    /// session only; once per project, and never again when declined).
    fn maybe_offer(&mut self, ide: &mut Ide, app: &mut App, dir: &Path) {
        if ide.settings_file.is_none()
            || self.offered.iter().any(|d| d == dir)
            || Self::has_server(ide, dir)
            || ide.building
        {
            return;
        }
        let key = dir.to_string_lossy().to_string();
        if ide
            .feature_setting(DECLINED)
            .is_some_and(|v| v.split('|').any(|d| d == key))
        {
            return;
        }
        let Some(manager) = project::manager_of(dir) else {
            return;
        };
        if manager.locate().is_none() {
            return;
        }
        self.offered.push(dir.to_path_buf());
        let add =
            crate::workflow::command_line(manager.name(), &manager.add_dev_args("basedpyright"));
        let mut items = vec![format!("Add basedpyright to the project ({add})")];
        let uvx = Manager::Uv
            .locate()
            .map(|uv| uv.with_file_name(format!("uvx{}", std::env::consts::EXE_SUFFIX)))
            .filter(|p| p.is_file());
        if uvx.is_some() {
            items.push("Run basedpyright with uvx, without adding it to the project".into());
        }
        items.push("Not now".into());
        items.push("Never for this project".into());
        let pick = crate::designer::ide::code::quick_pick_dialog(
            app,
            "Python Language Server",
            "No Python language server was found for this project: completion, hover and diagnostics need one.",
            items.clone(),
            false,
        );
        match pick.map(|i| items[i].as_str()) {
            Some(s) if s.starts_with("Add ") => self.add_server(ide, app, dir),
            Some(s) if s.starts_with("Run ") => {
                let exe = uvx
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| "uvx".into());
                let quoted = if exe.contains(' ') {
                    format!("\"{exe}\"")
                } else {
                    exe
                };
                ide.settings.features.set(
                    "python.server",
                    format!("{quoted} --from basedpyright basedpyright-langserver --stdio"),
                );
                ide.save_settings(app);
                ide.restart_python_server(app);
                ide.set_status(
                    app,
                    "basedpyright runs with uvx (Tools > Options > Python > Language server).",
                );
            }
            Some(s) if s.starts_with("Never") => {
                let old = ide.feature_setting(DECLINED).unwrap_or("").to_string();
                let new = if old.is_empty() {
                    key
                } else {
                    format!("{old}|{key}")
                };
                ide.set_feature_setting(app, DECLINED, new);
            }
            _ => {}
        }
    }
}

impl PythonEnvFeature {
    fn enable_commands(ide: &mut Ide, app: &mut App, on: bool) {
        for id in [SYNC, ADD_SERVER] {
            ide.set_command_enabled(app, IdeCommand::Ext(ExtCommand(id)), on);
        }
    }
}

impl IdeFeature for PythonEnvFeature {
    fn id(&self) -> &'static str {
        "python"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        vec![
            CommandSpec::new(SYNC, "Sync &Python Environment (uv sync, pixi install)")
                .menu("&Project")
                .group(12),
            CommandSpec::new(ADD_SERVER, "Add Python &Language Server to Project")
                .menu("&Project")
                .group(12),
        ]
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(PythonOptions::default())]
    }

    /// F9 on a `.py` file runs it: through the project's manager in a uv or Pixi project, else with the interpreter.
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        if cmd != IdeCommand::RunApp {
            return false;
        }
        let Some(path) = ide.active_path(app).filter(|p| python::is_python(p)) else {
            return false;
        };
        ide.run_python_file(app, &path);
        true
    }

    /// After a Python project's build: runs what F9 runs in it (`uv run`, `pixi run`).
    fn start_program(&mut self, ide: &mut Ide, app: &mut App, dir: &Path, exe: &Path) -> bool {
        ide.run_python_project(app, dir, exe)
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        project::set_manager_paths(
            ide.feature_setting("python.uv").unwrap_or_default(),
            ide.feature_setting("python.pixi").unwrap_or_default(),
        );
        let python = ide
            .project_root
            .as_deref()
            .is_some_and(|d| project::manager_of(d).is_some());
        Self::enable_commands(ide, app, python);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        let Some(dir) = Self::project(ide, app) else {
            ide.set_status(
                app,
                "Open a uv or Pixi project first (a folder with pyproject.toml or pixi.toml).",
            );
            return;
        };
        match cmd {
            SYNC => self.sync(ide, app, &dir),
            ADD_SERVER => self.add_server(ide, app, &dir),
            _ => {}
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        // The Project menu's two Python items work in a uv or Pixi project only: gray elsewhere.
        match ev {
            IdeEvent::ProjectOpened(dir) | IdeEvent::ActiveRootChanged(dir) => {
                Self::enable_commands(ide, app, project::manager_of(dir).is_some())
            }
            IdeEvent::ProjectClosed(_) => Self::enable_commands(ide, app, false),
            _ => {}
        }
        match ev {
            IdeEvent::SettingsChanged => ide.python_options_changed(),
            IdeEvent::ProjectOpened(dir) | IdeEvent::ActiveRootChanged(dir)
                if project::manager_of(dir).is_some() =>
            {
                self.project_opened(ide, app, dir);
            }
            // The folder was trusted: what was held back in Restricted Mode now happens (LANG-01).
            IdeEvent::TrustChanged => {
                if let Some(dir) = ide.project_root.clone()
                    && project::manager_of(&dir).is_some()
                {
                    self.project_opened(ide, app, &dir);
                }
            }
            IdeEvent::BuildStarted(dir) if project::manager_of(dir).is_some() => {
                self.note_build(ide, dir);
            }
            IdeEvent::BuildFinished { success } => {
                let Some((dir, had_env, had_server, lock)) = self.building.take() else {
                    return;
                };
                // The environment (or its server) is new, or its
                // dependencies changed: the server starts again with it.
                // So does one that could not start before.
                let changed = project::env_python(&dir).is_some()
                    && (!had_env
                        || !had_server
                        || lock_time(&dir) != lock
                        || (!ide.python_server_running() && Self::has_server(ide, &dir)));
                if *success && changed {
                    ide.restart_python_server(app);
                }
                if *success {
                    self.maybe_offer(ide, app, &dir);
                }
            }
            _ => {}
        }
    }
}

/// When the project's lock file (`uv.lock`, `pixi.lock`) last changed.
fn lock_time(dir: &Path) -> Option<std::time::SystemTime> {
    ["uv.lock", "pixi.lock"].iter().find_map(|f| {
        std::fs::metadata(dir.join(f))
            .and_then(|m| m.modified())
            .ok()
    })
}

/// Tools > Options > Python.  Values live in the feature settings (`python.toolchain` is the interpreter, `python.server` the
/// language server command, `python.uv` and `python.pixi` the project managers).
#[derive(Default)]
struct PythonOptions {
    interpreter: Option<Handle<Edit>>,
    server: Option<Handle<Edit>>,
    uv: Option<Handle<Edit>>,
    pixi: Option<Handle<Edit>>,
}

impl OptionsPage for PythonOptions {
    fn caption(&self) -> &str {
        "Python"
    }

    fn build(&mut self, app: &mut App, p: &mut OptionsPageBuilder, values: &FeatureSettings) {
        let get = |k: &str| values.get(k).unwrap_or_default().to_string();
        p.text(app, "Python support is on when an interpreter is set or uv or Pixi is found (none comes with Final Forge).");
        p.group(app, "Interpreter");
        let interpreter = p.path(app, "&Interpreter:", &get("python.toolchain"), "python.exe (empty: no Python)", |text| {
            let p = std::path::PathBuf::from(text);
            if p.as_os_str().is_empty() {
                return Status::found("Python is off.");
            }
            if !p.is_file() {
                return Status::missing(format!("{} is not a file.", p.display()));
            }
            let servers: Vec<&str> = python::PYTHON_SERVERS.iter().filter(|(n, _)| {
                let f = format!("{n}{}", std::env::consts::EXE_SUFFIX);
                p.parent().is_some_and(|d| d.join("Scripts").join(&f).is_file() || d.join(&f).is_file()) || std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|d| d.join(&f).is_file()))
            }).map(|(n, _)| *n).collect();
            if servers.is_empty() { Status::missing("No language server found: pip install basedpyright (or python-lsp-server).") } else { Status::found(format!("Language servers found: {}", servers.join(", "))) }
        });
        let detect = p.button_beside(app, "&Detect");
        let server_hook = p.install_hook("python", Part::Server);
        let server = p.path_with_install(
            app,
            "Language &server:",
            &get("python.server"),
            "Automatic",
            |text| {
                if !text.is_empty() {
                    return Status::of(Some(std::path::Path::new(text)).filter(|p| p.is_file() || crate::lang::locate_program(text, "", &[]).is_some()), "Not a file or a command on the PATH.");
                }
                match python::PYTHON_SERVERS.iter().find_map(|(n, _)| crate::lang::find_on_path(n)) {
                    Some(p) => Status::found(format!("Empty: basedpyright, pyright, pylsp or jedi-language-server, as found (now {}; a uv or Pixi project's own comes first).", p.display())),
                    None => Status::missing("Empty: none of basedpyright, pyright, pylsp or jedi-language-server is on the PATH (a uv or Pixi project's own environment is used first)."),
                }
            },
            server_hook,
        );
        p.group(app, "Project managers");
        let tool_status = |locate: fn() -> Option<std::path::PathBuf>, url: &'static str| {
            move |text: &str| {
                if text.is_empty() {
                    Status::of(locate().as_deref(), url)
                } else {
                    Status::of(
                        Some(std::path::Path::new(text)).filter(|p| p.is_file()),
                        "This file does not exist.",
                    )
                }
            }
        };
        let uv_hook = p.install_hook("python", Part::Toolchain);
        let uv = p.path_with_install(
            app,
            "&uv:",
            &get("python.uv"),
            "Automatic",
            tool_status(project::locate_uv, "Install uv: https://docs.astral.sh/uv/"),
            uv_hook,
        );
        let pixi = p.path(
            app,
            "&pixi:",
            &get("python.pixi"),
            "Automatic",
            tool_status(project::locate_pixi, "Install Pixi: https://pixi.sh"),
        );
        p.group(app, "Running");
        p.text(app, "In a uv or Pixi project F9 runs it through uv or pixi, with the project's environment. F9 in a loose .py file runs it with the interpreter (Run > Parameters gives it arguments).");
        p.text(
            app,
            "The Python4Rust components (palette page Python) embed this interpreter in programs.",
        );
        app[detect]
            .ctl
            .on_click
            .set(move |app, _, _| match python::detect_interpreter() {
                Some(p) => app[interpreter].set_text(p.display().to_string()),
                None => {
                    app.message_dlg(
                        "Python",
                        "No Python interpreter was found on the PATH (or through the py launcher).",
                        MsgDlgType::Information,
                        MsgDlgButtons::of(&[MsgDlgBtn::Ok]),
                    );
                }
            });
        (self.interpreter, self.server, self.uv, self.pixi) =
            (Some(interpreter), Some(server), Some(uv), Some(pixi));
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        for (handle, key) in [
            (self.interpreter, "python.toolchain"),
            (self.server, "python.server"),
            (self.uv, "python.uv"),
            (self.pixi, "python.pixi"),
        ] {
            if let Some(h) = handle {
                values.set(key, app[h].text().trim().to_string());
            }
        }
    }
}
