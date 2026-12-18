//! Python: no forms of its own (Python4Rust embeds it in CCL programs),
//! but projects managed by uv or Pixi ([`super::python_project`]: made
//! from the templates here, built by syncing their environment, run
//! through their manager, tested with pytest), and `.py` files get a
//! language server (basedpyright, pyright, pylsp or jedi-language-server:
//! the command set in Tools > Options > Python, else the one in the
//! project's environment, beside the interpreter or on the PATH) that
//! analyses with the project's environment.  A loose `.py` file runs with
//! the interpreter set in Options.  Python is on when an interpreter is
//! set ([`ToolPaths::toolchain`]) or uv or Pixi is found; none is bundled.

use std::path::{Path, PathBuf};

use ccl::extra::CodeLanguage;
use serde_json::json;

use super::python_project::{self as project, Manager};
use super::{
    BuildCallback, Comments, Language, LanguageServer, ProjectTemplate, ToolPaths, Toolchain,
};
use crate::designer::build::Job;

/// Python.
pub struct Python;

const TEMPLATES: &[ProjectTemplate] = &[
    ProjectTemplate {
        lang: "python",
        key: "python_application",
        title: "Python: Application",
        description: "An empty main form (Form1, 480 x 360, centered) with its paired unit and the program that shows it. Python cannot make CCL forms by itself, so this is Python4Rust's way: a CCL program (a Rust crate, F9 builds it with cargo) whose form Python scripts, with the Python in src/handlers.py (app.form is the form). Needs Rust and a Python 3.10 or newer.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "python",
        key: "python_button_demo",
        title: "Python: Button and Event Demo",
        description: "The empty form plus button1 (Click me) and label1 (Ready); the OnClick handler is already written, in Python, in src/handlers.py and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working at once. Needs Rust and a Python 3.10 or newer, like Python: Application.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "python",
        key: "python_skia_gallery",
        title: "Python: Skia / Material Gallery",
        description: "The full control set in a form designed here (src/unit1.rfm): a Material app bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls, with handlers written in Python (src/handlers.py, Python4Rust). A CCL program (a Rust crate) that runs in a Skia window (Run target: Skia window; ccl-widgetset says so). Needs Rust (CCL is built with Skia and Material once for the project) and a Python 3.10 or newer. No Android target (CPython cannot be packaged in an NDK app without a packager).",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "python",
        key: "python_ccl_direct",
        title: "Python: CCL Direct (no Rust)",
        description: "A script-like sample: CCL used straight from Python through its precompiled C library, no Rust and no cargo. The folder holds ccl.dll / libccl.so (copied from the runtime), a small typed pure-Python ccl package (ctypes; Form, Button, Label, Edit ... with properties, events and py.typed, so IntelliSense works) and main.py: a window with button1 and label1, an OnCreate step that sets the label (Set by OnCreate) and a click counter. A uv project: F9 runs uv run python main.py. Needs uv.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "python",
        key: "python_uv_app",
        title: "Python: Console Application",
        description: "A program without a window: hello world, its command-line arguments (sys.argv) and an exit code. A Python application managed by uv: pyproject.toml with a [project.scripts] entry, .python-version, src/<name>/__init__.py and a pytest test; pytest and basedpyright are development dependencies, so the language server comes with the environment (.venv). Ctrl+F9 runs uv sync, F9 uv run <name>; the Test Explorer runs pytest. Needs uv.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "python",
        key: "python_library",
        title: "Python: Library",
        description: "A reusable library with one documented function and a test. A uv package without a program: pyproject.toml (uv_build), src/<name>/__init__.py with py.typed, and a pytest test the Test Explorer runs. Ctrl+F9 runs uv sync; uv build makes the wheel. Needs uv.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "python",
        key: "python_pixi_app",
        title: "Python: Console Application (Pixi)",
        description: "A Python application managed by Pixi with packages from conda-forge: pixi.toml (Python, pytest and basedpyright; start and test tasks), main.py and a pytest test. Ctrl+F9 runs pixi install (the environment is .pixi/envs/default), F9 pixi run start; the Test Explorer runs pytest. Needs Pixi.",
        runs: true,
        form: false,
    },
];

impl Language for Python {
    fn debug(&self) -> Option<&'static dyn super::debug::DebugSupport> {
        Some(&super::python_debug::PythonDebug)
    }
    fn run_env(&self, _toolchain: &str, _dir: &Path) -> Vec<(String, String)> {
        [
            ("PYTHONUNBUFFERED", "1"),
            ("PYTHONUTF8", "1"),
            ("UV_NO_PROGRESS", "1"),
            ("NO_COLOR", "1"),
        ]
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .collect()
    }
    fn runs_files_directly(&self) -> bool {
        true
    }
    fn has_options_page(&self) -> bool {
        true
    }
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "uv" => super::python_project::locate_uv().is_some(),
            "python-server" => {
                PythonServer.command(paths).is_some()
                    || PYTHON_SERVERS
                        .iter()
                        .any(|(n, _)| super::find_on_path(n).is_some())
            }
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        "python"
    }
    fn name(&self) -> &'static str {
        "Python"
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        crate::model::symbols::frontend("python")
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["py", "pyi", "pyw"]
    }
    /// A uv or Pixi project (a Python file in any other folder is served
    /// too: its project is the open project folder, else its own folder).
    fn project_markers(&self) -> &'static [&'static str] {
        &["pyproject.toml", "uv.lock", "pixi.toml", "pixi.lock"]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "#",
            block: None,
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Python
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&PythonServer)
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&PythonManagers)
    }
    fn build_command_line(&self, _profile: &str) -> String {
        "uv sync or pixi install, then a syntax check".into()
    }
    fn build(
        &self,
        dir: &Path,
        _profile: &str,
        _program: &Path,
        on_event: BuildCallback,
    ) -> Option<Job> {
        Some(project::start_build(dir, on_event))
    }
    fn templates(&self) -> &'static [ProjectTemplate] {
        TEMPLATES
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        match key {
            "python_uv_app" => project::create_uv_app(dir, None),
            "python_pixi_app" => project::create_pixi_app(dir, None),
            "python_library" => project::create_uv_library(dir, None),
            "python_application" => project::create_form_app(dir, false),
            "python_button_demo" => project::create_form_app(dir, true),
            "python_skia_gallery" => project::create_gallery_app(dir),
            "python_ccl_direct" => super::python_direct::create(dir),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("Python has no template {key}"),
            )),
        }
    }
    fn tests(&self) -> Option<&'static dyn super::testing::TestSupport> {
        Some(&super::python_tests::PythonTests)
    }
}

/// uv or Pixi, whichever is found (uv first): the build uses the one the
/// project is managed by ([`project::manager_of`]).
pub struct PythonManagers;

impl Toolchain for PythonManagers {
    fn program(&self) -> &'static str {
        "uv"
    }
    /// `configured` is Python's interpreter: the managers' paths are set
    /// apart ([`project::set_manager_paths`]).
    fn locate(&self, _configured: &str) -> Option<PathBuf> {
        Manager::Uv.locate().or_else(|| Manager::Pixi.locate())
    }
    fn install_hint(&self) -> &'static str {
        "Install uv (https://docs.astral.sh/uv/) or Pixi (https://pixi.sh)."
    }
}

/// A Python source file.
pub fn is_python(path: &Path) -> bool {
    Python.owns(path)
}

/// The language servers tried, with their arguments.
pub const PYTHON_SERVERS: &[(&str, &[&str])] = &[
    ("basedpyright-langserver", &["--stdio"]),
    ("pyright-langserver", &["--stdio"]),
    ("pylsp", &[]),
    ("jedi-language-server", &[]),
];

/// `name` beside the interpreter (its `Scripts` or `bin` folder), else on
/// the PATH.
pub fn find_tool(interpreter: &Path, name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let dir = interpreter.parent()?;
    for d in [dir.join("Scripts"), dir.to_path_buf(), dir.join("bin")] {
        let p = d.join(&file);
        if p.is_file() {
            return Some(p);
        }
    }
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|d| d.join(&file))
        .find(|p| p.is_file())
}

/// A Python interpreter on this machine: `python` on the PATH (not the
/// Windows Store alias), else what the `py` launcher picks.
pub fn detect_interpreter() -> Option<PathBuf> {
    let ask = |cmd: &str, args: &[&str]| -> Option<PathBuf> {
        let mut c = std::process::Command::new(cmd);
        c.args(args)
            .arg("-c")
            .arg("import sys; print(sys.executable)")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        crate::workflow::hide_console(&mut c);
        let out = c.output().ok().filter(|o| o.status.success())?;
        let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        p.is_file().then_some(p)
    };
    ask("python", &[])
        .or_else(|| ask("python3", &[]))
        .or_else(|| {
            if cfg!(windows) {
                ask("py", &["-3"])
            } else {
                None
            }
        })
}

/// The Python language server.
pub struct PythonServer;

impl LanguageServer for PythonServer {
    fn name(&self) -> &'static str {
        "Python"
    }
    fn enabled(&self, paths: &ToolPaths) -> bool {
        !paths.toolchain.trim().is_empty()
            || Manager::Uv.locate().is_some()
            || Manager::Pixi.locate().is_some()
    }
    /// The command set in Options, else the first server found.
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        let py =
            Some(PathBuf::from(paths.toolchain.trim())).filter(|p| !p.as_os_str().is_empty())?;
        let custom = paths.server.trim();
        if !custom.is_empty() {
            let mut parts = crate::designer::shared::split_args(custom).into_iter();
            let cmd = PathBuf::from(parts.next()?);
            let cmd = if cmd.is_file() {
                cmd
            } else {
                find_tool(&py, &cmd.to_string_lossy()).unwrap_or(cmd)
            };
            return Some((cmd, parts.collect()));
        }
        PYTHON_SERVERS.iter().find_map(|(name, args)| {
            find_tool(&py, name).map(|p| (p, args.iter().map(|a| a.to_string()).collect()))
        })
    }
    /// In a uv or Pixi project: the command set in Options (its program
    /// looked for in the project's environment first), else the first
    /// server of the environment, else as [`command`](Self::command), else
    /// on the PATH.
    fn command_for(&self, paths: &ToolPaths, root: &Path) -> Option<(PathBuf, Vec<String>)> {
        // Restricted Mode: nothing found inside the folder is started (LANG-02).
        if project::manager_of(root).is_none() || crate::workflow::trust::restricted() {
            return self.command(paths).or_else(|| path_server(paths));
        }
        let custom = paths.server.trim();
        if !custom.is_empty() {
            let mut parts = crate::designer::shared::split_args(custom).into_iter();
            let cmd = parts.next()?;
            let exe = project::env_program(root, &cmd)
                .or_else(|| super::find_on_path(&cmd))
                .unwrap_or_else(|| PathBuf::from(&cmd));
            return Some((exe, parts.collect()));
        }
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        PYTHON_SERVERS
            .iter()
            .find_map(|(name, a)| project::env_program(root, name).map(|p| (p, args(a))))
            .or_else(|| self.command(paths))
            .or_else(|| path_server(paths))
    }
    /// The environment the server analyses with: the project's (its
    /// Python as `python.pythonPath`, pyright's and basedpyright's
    /// setting; pylsp's jedi environment; jedi-language-server's
    /// `environmentPath`), else the interpreter set in Options.
    fn settings_for(&self, paths: &ToolPaths, root: &Path) -> crate::lsp::ServerSettings {
        // A Python form app: its `app` module's stub follows the form (components added since the last start).
        if super::python_stub::is_form_app(root) {
            let _ = super::python_stub::sync_project(root);
        }
        let python = project::env_python(root)
            .filter(|_| !crate::workflow::trust::restricted())
            .or_else(|| Some(PathBuf::from(paths.toolchain.trim())).filter(|p| p.is_file()));
        let Some(python) = python.map(|p| p.to_string_lossy().to_string()) else {
            return crate::lsp::ServerSettings::default();
        };
        let server = self
            .command_for(paths, root)
            .map(|(p, _)| {
                p.file_stem()
                    .map(|s| s.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default()
            })
            .unwrap_or_default();
        if server.starts_with("pylsp") {
            return crate::lsp::ServerSettings {
                initialization_options: serde_json::Value::Null,
                section: "pylsp".into(),
                configuration: json!({ "plugins": { "jedi": { "environment": python } } }),
            };
        }
        if server.starts_with("jedi") {
            return crate::lsp::ServerSettings {
                initialization_options: json!({ "workspace": { "environmentPath": python } }),
                ..Default::default()
            };
        }
        let env = project::env_root(root);
        crate::lsp::ServerSettings {
            initialization_options: serde_json::Value::Null,
            section: "python".into(),
            configuration: json!({
                "pythonPath": python,
                "venvPath": env.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default(),
                "venv": env.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                "analysis": { "autoSearchPaths": true, "useLibraryCodeForTypes": true, "diagnosticMode": "openFilesOnly" },
            }),
        }
    }
    fn needs_project(&self) -> bool {
        false
    }
    fn not_found(&self) -> (String, String) {
        ("Python: no language server".into(), "No Python language server was found: a uv or Pixi project gets one with its environment (Project > Add Python Language Server); otherwise pip install basedpyright, or set one in Tools > Options > Python.".into())
    }
}

/// A server on the PATH (no interpreter set).
fn path_server(paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
    if !paths.server.trim().is_empty() {
        return None;
    }
    PYTHON_SERVERS.iter().find_map(|(name, a)| {
        super::find_on_path(name).map(|p| (p, a.iter().map(|s| s.to_string()).collect()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_files_are_recognised() {
        crate::register();
        assert!(
            is_python(Path::new("a/b.py"))
                && is_python(Path::new("x.PYI"))
                && !is_python(Path::new("main.rs"))
        );
    }

    #[test]
    fn python_is_off_without_an_interpreter_or_a_manager() {
        crate::register();
        let off = ToolPaths::default();
        let managed = Manager::Uv.locate().is_some() || Manager::Pixi.locate().is_some();
        assert_eq!(PythonServer.enabled(&off), managed);
        assert!(PythonServer.command(&off).is_none());
    }

    /// LANG-02: a language server found inside the folder is not the one started in Restricted Mode.
    #[test]
    fn python_server_ignores_the_projects_venv_when_restricted() {
        crate::register();
        let d = std::env::temp_dir().join(format!("rs-py-restricted-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let scripts = if cfg!(windows) {
            d.join(".venv").join("Scripts")
        } else {
            d.join(".venv").join("bin")
        };
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(d.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        let exe = |n: &str| scripts.join(format!("{n}{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(exe("python"), "").unwrap();
        std::fs::write(exe("pylsp"), "").unwrap();
        let paths = ToolPaths::default();
        crate::workflow::trust::set_restricted(true);
        let found = PythonServer.command_for(&paths, &d);
        let settings = PythonServer.settings_for(&paths, &d);
        crate::workflow::trust::set_restricted(false);
        assert!(
            found.is_none_or(|(p, _)| !p.starts_with(&d)),
            "the restricted folder's own server must not start"
        );
        assert!(
            settings.configuration.is_null() && settings.initialization_options.is_null(),
            "the project's Python is not handed to the server"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_server_analyses_with_the_projects_environment() {
        crate::register();
        let d = std::env::temp_dir().join(format!("rs-py-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let scripts = if cfg!(windows) {
            d.join(".venv").join("Scripts")
        } else {
            d.join(".venv").join("bin")
        };
        std::fs::create_dir_all(&scripts).unwrap();
        std::fs::write(d.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        let exe = |n: &str| scripts.join(format!("{n}{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(exe("python"), "").unwrap();
        std::fs::write(exe("basedpyright-langserver"), "").unwrap();
        let paths = ToolPaths::default();
        assert_eq!(
            PythonServer.command_for(&paths, &d),
            Some((exe("basedpyright-langserver"), vec!["--stdio".to_string()]))
        );
        let s = PythonServer.settings_for(&paths, &d);
        assert_eq!(s.section, "python");
        assert_eq!(
            s.configuration["pythonPath"],
            exe("python").to_string_lossy().as_ref()
        );
        assert_eq!(s.configuration["venv"], ".venv");
        let _ = std::fs::remove_dir_all(&d);
    }
}
