//! Python in the IDE.  A uv or Pixi project ([`crate::lang::python_project`])
//! builds like any project (Ctrl+F9 syncs its environment and checks its
//! sources) and F9 runs its entry point through its manager (`uv run`,
//! `pixi run`), a traceback in the program's output landing in the
//! Messages pane as clickable rows.  A loose `.py` file runs with the
//! interpreter set in Tools > Options > Python (none is bundled).  A
//! Python language server ([`crate::lang::python::PythonServer`]:
//! basedpyright, pyright, pylsp or jedi-language-server, from the
//! project's environment, beside the interpreter or on the PATH, or the
//! command set in Options) gives `.py` files the same completion, hover,
//! diagnostics and navigation as Rust files, in a session of its own (see
//! `lsp`), analyzing with the project's environment.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::*;
use crate::lang::python_project::{self as project, Manager, TracebackReader};

pub use crate::lang::python::{PYTHON_SERVERS, detect_interpreter, is_python};

/// The uv or Pixi project folder above `path` (`path` itself when it is
/// one).
pub fn python_project_of(path: &Path) -> Option<PathBuf> {
    let mut dir = if path.is_dir() { path } else { path.parent()? };
    loop {
        if project::manager_of(dir).is_some() {
            return Some(dir.to_path_buf());
        }
        dir = dir.parent()?;
    }
}

/// What the Python crate adds to the IDE window (`Ide` is the shell's type: its Python methods are this trait's).
pub trait PythonIde {
    fn python_interpreter(&self) -> Option<PathBuf>;
    fn python_options_changed(&mut self);
    fn python_server_running(&self) -> bool;
    fn restart_python_server(&mut self, app: &mut App);
    fn run_python_file(&mut self, app: &mut App, path: &Path);
    fn run_python_project(&mut self, app: &mut App, dir: &Path, built: &Path) -> bool;
    fn start_python_run(&mut self, app: &mut App, program: &Path, dir: &Path, args: &[String]);
    fn run_python_manager(&mut self, app: &mut App, dir: &Path, args: Vec<String>);
    fn set_python_interpreter(&mut self, path: &str);
    fn set_python_managers(&mut self, uv: &str, pixi: &str);
}

impl PythonIde for Ide {
    /// The configured interpreter (`None`: Python is off).
    fn python_interpreter(&self) -> Option<PathBuf> {
        Some(PathBuf::from(
            self.settings.tool_paths("python").toolchain.trim(),
        ))
        .filter(|p| !p.as_os_str().is_empty())
    }

    /// The options changed: the Python server starts again when next
    /// needed (with the new interpreter, command or environment).
    fn python_options_changed(&mut self) {
        project::set_manager_paths(
            self.feature_setting("python.uv").unwrap_or_default(),
            self.feature_setting("python.pixi").unwrap_or_default(),
        );
        for s in std::iter::once(&mut self.lsp)
            .chain(self.lsp_parked.iter_mut())
            .filter(|s| s.lang == "python")
        {
            s.shutdown();
            s.tried = false;
        }
    }

    /// Whether a Python language server is running (in either session).
    fn python_server_running(&self) -> bool {
        std::iter::once(&self.lsp)
            .chain(self.lsp_parked.iter())
            .any(|s| s.lang == "python" && s.client.as_ref().is_some_and(|c| c.is_running()))
    }

    /// The Python server starts again now (the environment changed: a
    /// sync made it, a server was added to it).
    fn restart_python_server(&mut self, app: &mut App) {
        self.python_options_changed();
        if self.lsp.lang == "python" {
            self.project_changed(app);
        } else if let Some(path) = self
            .docs
            .iter()
            .map(|d| d.path.clone())
            .find(|p| is_python(p))
        {
            // A parked session: started again for an open Python file (it
            // announces every open one).
            self.with_session(app, &crate::lang::python::Python, &path, |_, _| {});
        }
    }

    /// F9 on a `.py` file: in a uv or Pixi project (with its manager
    /// installed), the project's build and run; else the file, with the
    /// interpreter (the Output pane shows what it prints).
    fn run_python_file(&mut self, app: &mut App, path: &Path) {
        // Running a Python file runs what the folder holds (LANG-01).
        let home = python_project_of(path)
            .or_else(|| path.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        if !self.require_trust_for(app, &home, "Running the Python project") {
            return;
        }
        if let Some(dir) = python_project_of(path)
            .filter(|d| project::manager_of(d).and_then(Manager::locate).is_some())
        {
            if !self.save_modified_docs(app) {
                return;
            }
            self.launch_build(app, dir, &crate::lang::python::Python, true);
            return;
        }
        let Some(py) = self.python_interpreter() else {
            self.set_status(
                app,
                "Set a Python interpreter in Tools > Options > Python to run Python files.",
            );
            return;
        };
        if !self.save_modified_docs(app) {
            return;
        }
        if let Some(job) = self.run_job.take() {
            job.kill();
        }
        if let Some(lb) = self.output {
            app[lb].items_mut().clear();
        }
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        self.add_output(app, format!("Running {} {}", py.display(), path.display()));
        self.show_bottom_page(app, self.output_page);
        let mut args = vec!["-u".to_string(), path.display().to_string()];
        args.extend(split_args(&self.settings.run_parameters));
        self.start_python_run(app, &py, &dir, &args);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        self.set_status(
            app,
            format!("Running {name} with Python. Ctrl+F2 stops it."),
        );
    }

    /// After a Python project's build: runs what F9 runs in it (`uv run
    /// <script>`, `pixi run start`, else the `.py` file in the editor).
    /// `false`: `dir` is no Python project (the build's program runs as
    /// usual).
    fn run_python_project(&mut self, app: &mut App, dir: &Path, built: &Path) -> bool {
        if project::manager_of(dir).is_none() || built.extension().is_none_or(|e| e != "toml") {
            return false;
        }
        // "Handled": the refusal is the answer, the manifest is not run as a program (LANG-01).
        if !self.require_trust_for(app, dir, "Running the Python project") {
            return true;
        }
        let active = self.active_path(app);
        let Some((manager, mut args)) = project::run_command(dir, active.as_deref()) else {
            self.set_status(app, "Nothing to run: give the project an entry point ([project.scripts] in pyproject.toml, a start task in pixi.toml, or main.py), or open the .py file to run.");
            return true;
        };
        let Some(program) = manager.locate() else {
            self.set_status(
                app,
                format!(
                    "{} was not found. {}",
                    manager.name(),
                    manager.install_hint()
                ),
            );
            return true;
        };
        if let Some(job) = self.run_job.take() {
            job.kill();
        }
        args.extend(split_args(&self.settings.run_parameters));
        if let Some(lb) = self.output {
            app[lb].items_mut().clear();
        }
        self.add_output(
            app,
            format!(
                "Running {}",
                crate::workflow::command_line(manager.name(), &args)
            ),
        );
        self.show_bottom_page(app, self.output_page);
        self.start_python_run(app, &program, dir, &args);
        self.set_status(
            app,
            format!(
                "Running {} with {}. Ctrl+F2 stops it.",
                crate::designer::codegen::package_name(dir),
                manager.name()
            ),
        );
        true
    }

    /// Runs a Python program (`program args` in `dir`, unbuffered): its
    /// output in the Output pane, a traceback's frames in the Messages
    /// pane.
    fn start_python_run(&mut self, app: &mut App, program: &Path, dir: &Path, args: &[String]) {
        if !self.require_trust_for(app, dir, "Running the Python project") {
            return;
        }
        use crate::lang::Language;
        let env = crate::lang::python::Python.run_env("", dir);
        let (sender, me) = (app.sender(), self.me());
        let reader = Arc::new(Mutex::new(TracebackReader::default()));
        let root = python_project_of(dir).unwrap_or_else(|| dir.to_path_buf());
        let first = Arc::new(Mutex::new(true));
        let exception: Arc<Mutex<Option<String>>> = Arc::default();
        self.run_job = Some(crate::designer::build::start_run_with_env(
            program,
            dir,
            args,
            &env,
            move |ev| {
                use crate::designer::build::RunEvent;
                let msgs = match &ev {
                    RunEvent::Stdout(l) | RunEvent::Stderr(l) => reader
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .line(&root, l),
                    RunEvent::Exited(_) => Vec::new(),
                };
                let (first, exception) = (first.clone(), exception.clone());
                sender.queue(move |app| {
                app.with_taken_as::<Ide, _>(me, |app, ide| {
                    let exited = matches!(ev, RunEvent::Exited(Some(c)) if c != 0);
                    ide.run_event(app, ev);
                    for m in msgs {
                        // The first traceback of the run replaces the build's rows.
                        if std::mem::take(&mut *first.lock().unwrap_or_else(std::sync::PoisonError::into_inner)) {
                            ide.clear_messages(app);
                        }
                        if m.is_error() {
                            *exception.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(m.text.clone());
                        }
                        let text = delphi_message(&m).replacen("[rustc ", "[Python ", 1);
                        ide.add_message(app, text, Some(m));
                    }
                    if exited && let Some(e) = exception.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take() {
                        let row = ide.build_messages.iter().position(|m| m.as_ref().is_some_and(|m| m.is_error()));
                        if let (Some(i), Some(lb)) = (row, ide.messages) {
                            app[lb].set_item_index(i as i32);
                        }
                        ide.show_bottom_page(app, ide.messages_page);
                        ide.set_status(app, format!("The program stopped with {e} (Messages: double-click to go to the line)."));
                    }
                });
            });
            },
        ));
    }

    /// Runs `args` of the manager of the Python project in `dir` as a
    /// build (its output in the Messages pane): `uv sync`, `uv add --dev
    /// basedpyright`.  When it ends, the Python server starts again.
    fn run_python_manager(&mut self, app: &mut App, dir: &Path, args: Vec<String>) {
        // `uv sync` builds the project and its source distributions: project code (LANG-01).
        if !self.require_trust_for(app, dir, "Running the Python project") {
            return;
        }
        let Some(manager) = project::manager_of(dir) else {
            self.set_status(
                app,
                format!("{} is not a uv or Pixi project.", dir.display()),
            );
            return;
        };
        let Some(program) = manager.locate() else {
            self.set_status(
                app,
                format!(
                    "{} was not found. {}",
                    manager.name(),
                    manager.install_hint()
                ),
            );
            return;
        };
        if self.building {
            self.set_status(app, "A build is already running (Ctrl+F2 stops it).");
            return;
        }
        self.clear_messages(app);
        let line = crate::workflow::command_line(manager.name(), &args);
        self.add_message(app, format!("{line} in {}", dir.display()), None);
        self.show_bottom_page(app, self.messages_page);
        self.building = true;
        self.run_after_build = false;
        self.build_dir = Some(dir.to_path_buf());
        self.build_tool = manager.name();
        self.set_status(app, format!("{line}..."));
        let (sender, me) = (app.sender(), self.me());
        let step = crate::designer::build::BuildStep::Run {
            program,
            args,
            dir: dir.to_path_buf(),
            env: vec![
                ("NO_COLOR".into(), "1".into()),
                ("UV_NO_PROGRESS".into(), "1".into()),
            ],
            read: Box::new(|root, line| {
                let line = project::strip_ansi(line);
                match project::parse_manager_line(root, &line) {
                    Some(m) => crate::designer::build::LineKind::Message(m),
                    None => crate::designer::build::LineKind::Status(line.trim_start().to_string()),
                }
            }),
            on_line: None,
        };
        self.build_job = Some(crate::designer::build::start_steps(
            vec![step],
            None,
            move |ev| {
                sender.queue(move |app| {
                    app.with_taken_as::<Ide, _>(me, |app, ide| ide.build_event(app, ev));
                });
            },
        ));
        self.feature_event(app, &IdeEvent::BuildStarted(dir));
    }

    /// Tools > Options > Python's interpreter, set from code (tests, the
    /// command line): empty turns Python off.
    fn set_python_interpreter(&mut self, path: &str) {
        self.settings.features.set("python.toolchain", path);
        self.python_options_changed();
    }

    /// Tools > Options > Python's uv and pixi, set from code (tests): empty
    /// finds them.
    fn set_python_managers(&mut self, uv: &str, pixi: &str) {
        self.settings.features.set("python.uv", uv);
        self.settings.features.set("python.pixi", pixi);
        self.python_options_changed();
    }
}
