//! Python projects, managed by uv or Pixi: a folder with `pyproject.toml`
//! (and `uv.lock`) is a uv project, one with `pixi.toml` (or a
//! `pyproject.toml` with `[tool.pixi]`, or `pixi.lock`) a Pixi project.
//!
//! * The managers are found where Tools > Options > Python says, else on
//!   the PATH, else in the folders their installers use
//!   ([`locate_uv`], [`locate_pixi`]).
//! * The build ([`start_build`]) brings the project's environment up to
//!   date (`uv sync`, `pixi install`), then compiles every source file of
//!   the project with the environment's Python, so a syntax error is a
//!   message like any compiler's.
//! * Run ([`run_command`]): the project's entry point through its manager
//!   (`uv run <script>`, `pixi run start`), else the file in the editor;
//!   a traceback in its output becomes clickable messages
//!   ([`TracebackReader`]).
//! * The environment ([`env_python`]: `.venv` for uv, `.pixi/envs/default`
//!   for Pixi) is what the language server analyses with, and where it is
//!   looked for first.
//! * The templates: a uv application (`uv init`'s packaged layout) and a
//!   Pixi one (conda-forge), each with pytest and basedpyright as
//!   development dependencies.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use super::BuildMessage;
use crate::designer::build::{BuildEvent, BuildStep, Job, LineKind};

/// What manages a Python project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Manager {
    Uv,
    Pixi,
}

impl Manager {
    /// The program's name (`uv`).
    pub fn name(self) -> &'static str {
        match self {
            Manager::Uv => "uv",
            Manager::Pixi => "pixi",
        }
    }
    /// Where it is (Options, the PATH, its installer's folder).
    pub fn locate(self) -> Option<PathBuf> {
        match self {
            Manager::Uv => locate_uv(),
            Manager::Pixi => locate_pixi(),
        }
    }
    /// The command that brings the environment up to date.
    pub fn sync_args(self) -> &'static [&'static str] {
        match self {
            Manager::Uv => &["sync"],
            Manager::Pixi => &["install"],
        }
    }
    pub fn install_hint(self) -> &'static str {
        match self {
            Manager::Uv => {
                "Install uv from https://docs.astral.sh/uv/ (PowerShell: irm https://astral.sh/uv/install.ps1 | iex)."
            }
            Manager::Pixi => {
                "Install Pixi from https://pixi.sh (PowerShell: irm https://pixi.sh/install.ps1 | iex)."
            }
        }
    }
    /// The command that adds a development dependency (`uv add --dev x`).
    pub fn add_dev_args(self, package: &str) -> Vec<String> {
        match self {
            Manager::Uv => vec!["add".into(), "--dev".into(), package.into()],
            Manager::Pixi => vec!["add".into(), package.into()],
        }
    }
}

// ---- finding uv and pixi -----------------------------------------------------------

/// Tools > Options > Python's uv and pixi (empty: as found).
static MANAGER_PATHS: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

/// Sets the uv and pixi programs Tools > Options > Python names.
pub fn set_manager_paths(uv: &str, pixi: &str) {
    *MANAGER_PATHS.lock().unwrap_or_else(|e| e.into_inner()) =
        (uv.trim().to_string(), pixi.trim().to_string());
}

fn manager_paths() -> (String, String) {
    MANAGER_PATHS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

fn env_dir(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// uv: as set in Options, else on the PATH, else where its installer puts
/// it (`UV_INSTALL_DIR`, `XDG_BIN_HOME`, `~/.local/bin`, `~/.cargo/bin`).
pub fn locate_uv() -> Option<PathBuf> {
    let home = super::home_dir();
    let mut dirs: Vec<PathBuf> = [env_dir("UV_INSTALL_DIR"), env_dir("XDG_BIN_HOME")]
        .into_iter()
        .flatten()
        .collect();
    dirs.extend(
        home.iter()
            .flat_map(|h| [h.join(".local").join("bin"), h.join(".cargo").join("bin")]),
    );
    super::locate_program(&manager_paths().0, "uv", &dirs)
}

/// pixi: as set in Options, else on the PATH, else where its installer
/// puts it (`PIXI_HOME/bin`, `~/.pixi/bin`).
pub fn locate_pixi() -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = env_dir("PIXI_HOME")
        .map(|h| h.join("bin"))
        .into_iter()
        .collect();
    dirs.extend(super::home_dir().map(|h| h.join(".pixi").join("bin")));
    super::locate_program(&manager_paths().1, "pixi", &dirs)
}

// ---- the project -------------------------------------------------------------------

/// The manager of the project in `dir` (`None`: not a Python project).
pub fn manager_of(dir: &Path) -> Option<Manager> {
    if dir.join("pixi.toml").is_file() || dir.join("pixi.lock").is_file() {
        return Some(Manager::Pixi);
    }
    let pyproject = dir.join("pyproject.toml");
    if pyproject.is_file() {
        let text = std::fs::read_to_string(&pyproject).unwrap_or_default();
        return Some(if text.contains("[tool.pixi") {
            Manager::Pixi
        } else {
            Manager::Uv
        });
    }
    dir.join("uv.lock").is_file().then_some(Manager::Uv)
}

/// Whether `dir` is set up for uv: a `uv.lock`, a `[tool.uv` table, or a `[project]` table
/// that no other manager's table claims.  Poetry, PDM, Hatch and maturin projects have a
/// `pyproject.toml` too, but `uv sync` would create `.venv` and `uv.lock` in them (LANG-20).
pub fn is_uv_native(dir: &Path) -> bool {
    if dir.join("uv.lock").is_file() {
        return true;
    }
    let text = std::fs::read_to_string(dir.join("pyproject.toml")).unwrap_or_default();
    if text.contains("[tool.uv") {
        return true;
    }
    text.contains("[project]")
        && ![
            "[tool.poetry",
            "[tool.pdm",
            "[tool.hatch.envs",
            "[tool.maturin",
        ]
        .iter()
        .any(|t| text.contains(t))
}

/// The project's manifest: `pixi.toml`, else `pyproject.toml`.
pub fn manifest(dir: &Path) -> PathBuf {
    let pixi = dir.join("pixi.toml");
    if pixi.is_file() {
        pixi
    } else {
        dir.join("pyproject.toml")
    }
}

/// The folder of the project's environment (`.venv`, `.pixi/envs/default`).
pub fn env_root(dir: &Path) -> PathBuf {
    match manager_of(dir) {
        Some(Manager::Pixi) => dir.join(".pixi").join("envs").join("default"),
        _ => dir.join(".venv"),
    }
}

/// The folders of an environment where programs are: a virtual
/// environment's `Scripts` (`bin`), a conda one's root, `Scripts` and
/// `Library\bin` (`bin`).
fn env_bin_dirs(env: &Path) -> Vec<PathBuf> {
    if cfg!(windows) {
        vec![
            env.join("Scripts"),
            env.to_path_buf(),
            env.join("Library").join("bin"),
        ]
    } else {
        vec![env.join("bin")]
    }
}

/// Program `name` of the project's environment, when it has one.
pub fn env_program(dir: &Path, name: &str) -> Option<PathBuf> {
    let env = env_root(dir);
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    env_bin_dirs(&env)
        .into_iter()
        .flat_map(|d| exts.iter().map(move |e| d.join(format!("{name}{e}"))))
        .find(|p| p.is_file())
}

/// The Python of the project's environment, once it is made (`uv sync`,
/// `pixi install`).
pub fn env_python(dir: &Path) -> Option<PathBuf> {
    manager_of(dir)?;
    env_program(dir, "python").or_else(|| env_program(dir, "python3"))
}

/// The development dependencies a manifest names (lower case), to tell
/// whether a language server comes with the environment.
pub fn declares(dir: &Path, package: &str) -> bool {
    let text = std::fs::read_to_string(manifest(dir))
        .unwrap_or_default()
        .to_ascii_lowercase();
    text.contains(&format!("\"{package}"))
        || text.lines().any(|l| {
            l.trim_start().starts_with(&format!("{package} "))
                || l.trim_start().starts_with(&format!("{package}="))
        })
}

pub(super) fn read_toml(path: &Path) -> Option<toml_edit::DocumentMut> {
    std::fs::read_to_string(path).ok()?.parse().ok()
}

/// The first `[project.scripts]` entry of `pyproject.toml`.
pub fn first_script(dir: &Path) -> Option<String> {
    let doc = read_toml(&dir.join("pyproject.toml"))?;
    let scripts = doc.get("project")?.get("scripts")?.as_table_like()?;
    scripts.iter().next().map(|(k, _)| k.to_string())
}

/// The Pixi task F9 runs: `start`, `run`, `main`, `dev` or `serve`, from
/// `[tasks]` (`[tool.pixi.tasks]`).
pub fn run_task(dir: &Path) -> Option<String> {
    let (doc, tasks) = if dir.join("pixi.toml").is_file() {
        (read_toml(&dir.join("pixi.toml"))?, vec!["tasks"])
    } else {
        (
            read_toml(&dir.join("pyproject.toml"))?,
            vec!["tool", "pixi", "tasks"],
        )
    };
    let mut item = doc.as_item();
    for k in tasks {
        item = item.get(k)?;
    }
    let table = item.as_table_like()?;
    ["start", "run", "main", "dev", "serve"]
        .iter()
        .find(|t| table.contains_key(t))
        .map(|t| t.to_string())
}

/// The package of a `src` layout with a `__main__.py` (`python -m` runs it).
fn main_package(dir: &Path) -> Option<String> {
    std::fs::read_dir(dir.join("src"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.join("__main__.py").is_file())
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
}

/// What F9 runs in the project in `dir`: its manager and the arguments
/// (`uv run app`, `pixi run start`, `uv run main.py`), from its entry
/// point, else `active` (the `.py` file in the editor).  `None`: nothing
/// to run.
pub fn run_command(dir: &Path, active: Option<&Path>) -> Option<(Manager, Vec<String>)> {
    let (manager, target) = run_target(dir, active)?;
    let mut args = vec!["run".to_string()];
    match target {
        RunTarget::Task(name) | RunTarget::Script(name) => args.push(name),
        RunTarget::Module(module) => {
            args.extend(["python".into(), "-u".into(), "-m".into(), module])
        }
        RunTarget::File(path) => args.extend([
            "python".into(),
            "-u".into(),
            path.strip_prefix(dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned(),
        ]),
    }
    Some((manager, args))
}

pub(super) enum RunTarget {
    Task(String),
    Script(String),
    File(PathBuf),
    Module(String),
}

pub(super) fn run_target(dir: &Path, active: Option<&Path>) -> Option<(Manager, RunTarget)> {
    let manager = manager_of(dir)?;
    let target = if manager == Manager::Pixi
        && let Some(task) = run_task(dir)
    {
        RunTarget::Task(task)
    } else if let Some(script) = first_script(dir) {
        RunTarget::Script(script)
    } else if dir.join("main.py").is_file() {
        RunTarget::File(dir.join("main.py"))
    } else if let Some(pkg) = main_package(dir) {
        RunTarget::Module(pkg)
    } else {
        RunTarget::File(
            active
                .filter(|f| super::python::is_python(f) && f.starts_with(dir))?
                .into(),
        )
    };
    Some((manager, target))
}

// ---- building ----------------------------------------------------------------------

/// Compiles each `.py` file of the project (not its environments) and
/// prints a syntax error the way compilers do (`file:line:col: error:`).
const CHECK_SCRIPT: &str = r#"import os, sys
bad = 0
for root, dirs, files in os.walk('.'):
    dirs[:] = [d for d in dirs if not d.startswith('.') and d not in ('__pycache__', 'node_modules', 'build', 'dist', 'site-packages')]
    for f in files:
        if f.endswith('.py'):
            p = os.path.join(root, f)
            try:
                with open(p, 'rb') as fh:
                    compile(fh.read(), p, 'exec', dont_inherit=True)
            except SyntaxError as e:
                bad += 1
                print(f"{e.filename}:{e.lineno or 1}:{e.offset or 1}: error: {type(e).__name__}: {e.msg}")
            except ValueError as e:
                bad += 1
                print(f"{p}:1:1: error: {e}")
print(f"Checked the Python sources: {bad} with syntax errors." if bad else "Checked the Python sources: no syntax errors.")
sys.exit(1 if bad else 0)
"#;

/// Without colors and progress bars (the Messages pane is no terminal).
fn quiet_env() -> Vec<(String, String)> {
    [
        ("NO_COLOR", "1"),
        ("UV_NO_PROGRESS", "1"),
        ("PIXI_NO_PROGRESS", "true"),
        ("PYTHONUTF8", "1"),
        ("PYTHONDONTWRITEBYTECODE", "1"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

/// A step that runs `program args` in `dir`, its lines read by `parse`.
fn step(
    program: &Path,
    args: Vec<String>,
    dir: &Path,
    parse: fn(&Path, &str) -> Option<BuildMessage>,
) -> BuildStep {
    BuildStep::Run {
        program: program.to_path_buf(),
        args,
        dir: dir.to_path_buf(),
        env: quiet_env(),
        read: Box::new(move |root, line| {
            let line = strip_ansi(line);
            match parse(root, &line) {
                Some(m) => LineKind::Message(m),
                None => LineKind::Status(line.trim_start().to_string()),
            }
        }),
        on_line: None,
    }
}

/// A step that fails with `why`.
fn fail(why: String) -> BuildStep {
    BuildStep::Work {
        status: String::new(),
        work: Box::new(move || Err(why)),
    }
}

/// Starts building the Python project in `dir`: its environment brought
/// up to date by its manager, then its sources compiled.  The build's
/// "program" is the manifest: Run reads the entry point from it
/// ([`run_command`]).
pub fn start_build(dir: &Path, on_event: super::BuildCallback) -> Job {
    let manager = manager_of(dir).unwrap_or(Manager::Uv);
    let mut steps = Vec::new();
    match manager.locate() {
        Some(program) => {
            steps.push(BuildStep::Work { status: format!("{} {}", manager.name(), manager.sync_args().join(" ")), work: Box::new(|| Ok(())) });
            steps.push(step(&program, manager.sync_args().iter().map(|s| s.to_string()).collect(), dir, parse_manager_line));
        }
        None => steps.push(fail(format!("{} was not found, so the {} environment cannot be made. {} Or set it in Tools > Options > Python.", manager.name(), manager.name(), manager.install_hint()))),
    }
    let d = dir.to_path_buf();
    steps.push(BuildStep::Later(Box::new(move || match env_python(&d) {
        Some(py) => step(
            &py,
            vec!["-c".into(), CHECK_SCRIPT.into()],
            &d,
            super::parse_build_line,
        ),
        None => fail(format!(
            "The project's environment has no Python ({} is missing).",
            env_root(&d).display()
        )),
    })));
    crate::designer::build::start_steps(steps, Some(manifest(dir)), on_event)
}

/// `text` without ANSI color codes.
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// One line of `uv sync` or `pixi install` as a message: `error: ...`,
/// `× No solution found ...`, a manifest's `TOML parse error at line 3,
/// column 8` (pointing into it), `warning: ...`.
pub fn parse_manager_line(dir: &Path, line: &str) -> Option<BuildMessage> {
    let t = line.trim();
    let msg = |level: &str, text: &str| BuildMessage {
        level: level.into(),
        text: text.trim().to_string(),
        file: None,
        line: 0,
        column: 0,
        detail: String::new(),
    };
    if let Some(rest) = t.split("TOML parse error at line ").nth(1) {
        let mut nums = rest
            .split(|c: char| !c.is_ascii_digit())
            .filter(|s| !s.is_empty())
            .map(|n| n.parse::<usize>().unwrap_or(1));
        let (ln, col) = (nums.next().unwrap_or(1), nums.next().unwrap_or(1));
        return Some(BuildMessage {
            file: Some(manifest(dir)),
            line: ln,
            column: col,
            ..msg("error", t)
        });
    }
    // Pixi's `Error:   × failed to solve`, uv's `× No solution found`.
    if let Some(rest) = t.strip_prefix("Error:") {
        return Some(msg("error", rest.trim_start().trim_start_matches('×')));
    }
    if let Some(rest) = t.strip_prefix('×') {
        return Some(msg("error", rest));
    }
    if let Some(rest) = t.strip_prefix("WARN ") {
        return Some(msg("warning", rest));
    }
    super::parse_build_line(dir, t)
}

// ---- tracebacks --------------------------------------------------------------------

/// Reads a Python program's output, line by line, for tracebacks: each
/// one becomes messages (the exception at the innermost frame in the
/// project, notes at the frames that called it).
#[derive(Default)]
pub struct TracebackReader {
    /// The frames so far: file, line, function.
    frames: Vec<(PathBuf, usize, String)>,
    active: bool,
}

impl TracebackReader {
    /// One line of output; the messages of a traceback it ends.
    pub fn line(&mut self, dir: &Path, line: &str) -> Vec<BuildMessage> {
        let t = line.trim_end();
        if t.starts_with("Traceback (most recent call last)") {
            self.active = true;
            self.frames.clear();
            return Vec::new();
        }
        if let Some(frame) = parse_frame(dir, t) {
            // A SyntaxError's frame comes without "Traceback".
            self.active = true;
            self.frames.push(frame);
            return Vec::new();
        }
        if !self.active
            || t.is_empty()
            || t.starts_with(char::is_whitespace)
            || t.starts_with("During handling")
            || t.starts_with("The above exception")
        {
            return Vec::new();
        }
        if !is_exception_line(t) {
            return Vec::new();
        }
        self.active = false;
        let frames = std::mem::take(&mut self.frames);
        traceback_messages(dir, &frames, t)
    }
}

/// `  File "C:\p\main.py", line 12, in main` as (file, line, function).
fn parse_frame(dir: &Path, line: &str) -> Option<(PathBuf, usize, String)> {
    let rest = line.trim_start().strip_prefix("File \"")?;
    let (file, rest) = rest.split_once('"')?;
    let rest = rest.trim_start().strip_prefix(", line ")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    let ln = digits.parse().ok()?;
    let func = rest
        .split_once(", in ")
        .map(|(_, f)| f.trim().to_string())
        .unwrap_or_default();
    let p = Path::new(file);
    Some((
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            dir.join(p)
        },
        ln,
        func,
    ))
}

/// `ValueError: bad`, `KeyboardInterrupt`, `mod.CustomError: x`.
fn is_exception_line(t: &str) -> bool {
    let name = t.split(':').next().unwrap_or(t);
    name.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '.')
}

/// Whether `file` is the project's own (not its environment's or the
/// standard library's).
fn in_project(dir: &Path, file: &Path) -> bool {
    // Canonical paths: Python may name a file by its long name where the
    // folder was given by its short (8.3) one.
    let norm = |p: &Path| {
        crate::designer::workspace::plain_canonical(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .replace('\\', "/")
            .to_ascii_lowercase()
    };
    let (d, f) = (norm(dir), norm(file));
    f.starts_with(&format!("{}/", d.trim_end_matches('/')))
        && !f.contains("/.venv/")
        && !f.contains("/.pixi/")
        && !f.contains("/site-packages/")
        && !f.starts_with("<")
}

fn traceback_messages(
    dir: &Path,
    frames: &[(PathBuf, usize, String)],
    exception: &str,
) -> Vec<BuildMessage> {
    let own: Vec<&(PathBuf, usize, String)> =
        frames.iter().filter(|f| in_project(dir, &f.0)).collect();
    // The innermost frame of the project's own (else the innermost).
    let Some(at) = own.last().copied().or(frames.last()) else {
        return vec![BuildMessage {
            level: "error".into(),
            text: exception.to_string(),
            file: None,
            line: 0,
            column: 0,
            detail: String::new(),
        }];
    };
    let mut out = vec![BuildMessage {
        level: "error".into(),
        text: exception.to_string(),
        file: Some(at.0.clone()),
        line: at.1,
        column: 1,
        detail: String::new(),
    }];
    for f in own.iter().rev().filter(|f| !std::ptr::eq(**f, at)) {
        let text = if f.2.is_empty() {
            "called from here".to_string()
        } else {
            format!("called from {}", f.2)
        };
        out.push(BuildMessage {
            level: "note".into(),
            text,
            file: Some(f.0.clone()),
            line: f.1,
            column: 1,
            detail: String::new(),
        });
    }
    out
}

/// The build events a run's output gives (for the Messages pane).
pub fn traceback_events(reader: &mut TracebackReader, dir: &Path, line: &str) -> Vec<BuildEvent> {
    reader
        .line(dir, line)
        .into_iter()
        .map(BuildEvent::Message)
        .collect()
}

// ---- templates ---------------------------------------------------------------------

/// The `major.minor` of the Python new projects ask for: the configured
/// or found interpreter's, else 3.12.
pub(crate) fn python_version(interpreter: Option<&Path>) -> String {
    let exe = interpreter
        .map(Path::to_path_buf)
        .or_else(super::python::detect_interpreter);
    exe.and_then(|e| super::program_version(&e, &["--version"]))
        .and_then(|v| {
            let mut parts = v.trim_start_matches("Python").trim().split('.');
            Some(format!("{}.{}", parts.next()?, parts.next()?))
        })
        .filter(|v| v.starts_with("3."))
        .unwrap_or_else(|| "3.12".into())
}

/// The Python identifier of a project name (`my-app` → `my_app`).
pub fn module_name(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if s.chars().next().is_none_or(|c| c.is_ascii_digit()) {
        s.insert(0, 'p');
    }
    s
}

/// The `uv_build` requirement for the uv found (`>=0.12.7,<0.13.0`, as
/// `uv init` writes it).
fn uv_build_requirement() -> String {
    let version = locate_uv().and_then(|uv| super::program_version(&uv, &["--version"]));
    let v = version
        .as_deref()
        .and_then(|v| v.split_whitespace().nth(1))
        .map(str::to_string);
    match v.as_deref().map(|v| {
        v.split('.')
            .map(|p| p.parse::<u32>().unwrap_or(0))
            .collect::<Vec<_>>()
    }) {
        Some(p) if p.len() >= 2 && p[0] == 0 => {
            format!("uv_build>={},<0.{}.0", v.unwrap_or_default(), p[1] + 1)
        }
        _ => "uv_build>=0.9,<1".into(),
    }
}

const GITIGNORE_UV: &str = "# Python-generated files\n__pycache__/\n*.py[oc]\nbuild/\ndist/\nwheels/\n*.egg-info\n\n# Virtual environments\n.venv\n";

/// Makes a uv application in `dir`: `uv init`'s packaged layout
/// (`src/<module>/__init__.py` with `main`, a `[project.scripts]` entry),
/// `.python-version`, pytest and basedpyright as development dependencies
/// and a test.  Returns the file to open.
pub fn create_uv_app(dir: &Path, interpreter: Option<&Path>) -> std::io::Result<PathBuf> {
    let name = crate::designer::codegen::package_name(dir);
    let module = module_name(&name);
    let version = python_version(interpreter);
    let src = dir.join("src").join(&module);
    std::fs::create_dir_all(&src)?;
    std::fs::create_dir_all(dir.join("tests"))?;
    std::fs::write(
        dir.join("pyproject.toml"),
        format!(
            "[project]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"A Python application made with Final Forge\"\nreadme = \"README.md\"\nrequires-python = \">={version}\"\ndependencies = []\n\n[project.scripts]\n{name} = \"{module}:main\"\n\n[build-system]\nrequires = [\"{}\"]\nbuild-backend = \"uv_build\"\n\n[dependency-groups]\n# The language server Final Forge uses, and the test runner.\ndev = [\n    \"basedpyright>=1.20\",\n    \"pytest>=8\",\n]\n\n[tool.basedpyright]\ntypeCheckingMode = \"standard\"\n\n[tool.pytest.ini_options]\ntestpaths = [\"tests\"]\n",
            uv_build_requirement()
        ),
    )?;
    std::fs::write(dir.join(".python-version"), format!("{version}\n"))?;
    std::fs::write(dir.join(".gitignore"), GITIGNORE_UV)?;
    std::fs::write(
        dir.join("README.md"),
        format!(
            "# {name}\n\nA Python application managed by [uv](https://docs.astral.sh/uv/).\n\n- `uv sync` makes the environment (`.venv`); Ctrl+F9 in Final Forge does it.\n- `uv run {name}` runs the program (F9).\n- `uv run pytest` runs the tests (the Test Explorer).\n- `uv add <package>` adds a dependency.\n"
        ),
    )?;
    let init = src.join("__init__.py");
    std::fs::write(
        &init,
        format!(
            "\"\"\"{name}: a Python application made with Final Forge.\"\"\"\n\n\ndef greet(name: str) -> str:\n    \"\"\"The greeting for `name`.\"\"\"\n    return f\"Hello, {{name}}!\"\n\n\ndef main() -> int:\n    \"\"\"The first argument is who to greet; the return value is the exit code.\"\"\"\n    import sys\n\n    print(greet(sys.argv[1] if len(sys.argv) > 1 else \"{name}\"))\n    return 0\n"
        ),
    )?;
    std::fs::write(
        src.join("__main__.py"),
        format!("import sys\n\nfrom {module} import main\n\nsys.exit(main())\n"),
    )?;
    std::fs::write(
        dir.join("tests").join(format!("test_{module}.py")),
        format!(
            "from {module} import greet\n\n\ndef test_greet() -> None:\n    assert greet(\"Ada\") == \"Hello, Ada!\"\n"
        ),
    )?;
    Ok(init)
}

/// The non-visual components of a Python form application, added to the common form: the interpreter, the module `app` and
/// the form as `app.form` (Python4Rust).
const PYTHON_PARTS: &str = "  object PythonEngine1: PythonEngine\n  end\n  object AppModule: PythonModule\n    ModuleName = 'app'\n  end\n  object FormWrapper: PyRustWrapper\n    Module = AppModule\n    VarName = 'form'\n  end\n";

const PY_HANDLERS_EMPTY: &str = "\"\"\"Event handlers of Form1, written in Python (Python4Rust).\n\n`app.form` is the form: its components are attributes (`app.form.button1`), their properties and events have CCL's names\n(`Caption`, `OnClick`).  A handler is a function that takes the sender; src/unit1.rs calls it from the form's event.\n\"\"\"\nimport app\n\n\ndef form_create(Sender):\n    \"\"\"Handles OnCreate of Form1.\"\"\"\n    # Runs when the form is created: sets the form's own caption.\n    # This is how a property is set in Python: assign it by its CCL name.\n    app.form.Caption = \"Form1 - set by OnCreate\"\n";

const PY_HANDLERS_DEMO: &str = "\"\"\"Event handlers of Form1, written in Python (Python4Rust).\n\n`app.form` is the form: its components are attributes (`app.form.button1`), their properties and events have CCL's names\n(`Caption`, `OnClick`).  A handler is a function that takes the sender; src/unit1.rs calls it from the form's event.\n\"\"\"\nimport app\n\nclicks = 0\n\n\ndef form_create(Sender):\n    \"\"\"Handles OnCreate of Form1.\"\"\"\n    # Runs when the form is created: sets the label's caption.\n    # This is how a property is set in Python: assign it by its CCL name.\n    app.form.label1.Caption = \"Set by OnCreate\"\n\n\ndef button1_click(Sender):\n    \"\"\"Handles OnClick of button1.\"\"\"\n    global clicks\n    clicks += 1\n    app.form.label1.Caption = \"Clicked %d time%s\" % (clicks, \"\" if clicks == 1 else \"s\")\n";

/// Python's Rust-side handlers: they load handlers.py once, then call `form_create` (OnCreate) and `button1_click` (the demo's
/// click) with the sender.
fn fill_python_unit(text: &str, demo: bool) -> String {
    let glue = |py: &str, arg: &str, report: &str| {
        format!(
            "if !LOADED.replace(true) && let Err(e) = python4rust::exec_string(self, HANDLERS) {{\n    {report}(format!(\"Python: {{e}}\"));\n    return;\n}}\n// The handler is Python: {py} in handlers.py.\nif let Err(e) = python4rust::exec_string_from(self, sender, \"{py}({arg})\") {{\n    {report}(format!(\"Python: {{e}}\"));\n}}"
        )
    };
    let mut t = super::common::fill_rust_method(
        text,
        "form_create",
        &glue("form_create", "app.form", "sender.set_caption"),
    );
    if demo {
        t = super::common::fill_rust_method(
            &t,
            "button1_click",
            &glue(
                "button1_click",
                "app.form.button1",
                "self.label1().set_caption",
            ),
        );
    }
    t.push_str("\n/// The Python handlers, run before the first event.\nconst HANDLERS: &str = include_str!(\"handlers.py\");\n\nthread_local! {\n    static LOADED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };\n}\n");
    t
}

/// The Python4Rust components of a form (`PYTHON_PARTS`) as the unit's fields.
fn python_fields() -> [(String, String); 3] {
    [
        ("PythonEngine1", "python4rust::PythonEngine"),
        ("AppModule", "python4rust::PythonModule"),
        ("FormWrapper", "python4rust::PyRustWrapper"),
    ]
    .map(|(n, t)| (n.to_string(), t.to_string()))
}

/// Python4Rust: the dependency and the registration of its classes in a project made by the Rust units.
fn add_python4rust(dir: &Path) -> std::io::Result<()> {
    let ccl = crate::designer::codegen::ccl_path();
    let python = Path::new(&ccl)
        .join("packages")
        .join("python")
        .display()
        .to_string()
        .replace('\\', "/");
    let manifest = std::fs::read_to_string(dir.join("Cargo.toml"))?;
    if !manifest.contains("python4rust") {
        let at = manifest
            .find("[dependencies]\n")
            .map(|i| i + "[dependencies]\n".len());
        let manifest = match at {
            Some(i) => format!(
                "{}python4rust = {{ path = \"{python}\" }}\n{}",
                &manifest[..i],
                &manifest[i..]
            ),
            None => {
                format!("{manifest}\n[dependencies]\npython4rust = {{ path = \"{python}\" }}\n")
            }
        };
        std::fs::write(dir.join("Cargo.toml"), manifest)?;
    }
    let main_path = dir.join("src").join("main.rs");
    let main = std::fs::read_to_string(&main_path)?;
    if !main.contains("python4rust::register_classes") {
        let marker = "let mut app = App::lean(ccl::widgetsets::default_widgetset(Vec::new()));\n";
        if let Some(i) = main.find(marker).map(|i| i + marker.len()) {
            std::fs::write(
                &main_path,
                format!(
                    "{}    // The Python4Rust components (PythonEngine, PythonModule, PyRustWrapper).\n    python4rust::register_classes(&mut app.classes);\n{}",
                    &main[..i],
                    &main[i..]
                ),
            )?;
        }
    }
    Ok(())
}

/// The Python form application: a CCL program (a Rust crate) whose form Python4Rust makes scriptable, with the handlers in
/// `src/handlers.py`.  `demo`: the Button and Event Demo.  Returns the form's path.
pub fn create_form_app(dir: &Path, demo: bool) -> std::io::Result<PathBuf> {
    // A Python form app is a Rust project that embeds the interpreter: it needs the Rust language.
    let units = super::by_id("rust")
        .and_then(|l| l.form_units())
        .ok_or_else(|| std::io::Error::other("The Rust language is not available"))?;
    let rfm = units.create_project(dir, "Form1")?;
    let base = if demo {
        super::common::button_demo_rfm(true)
    } else {
        super::NEW_FORM_RFM.to_string()
    };
    // OnCreate of the form, bound as the designer writes it (after the Caption line).
    let base = base.replacen(
        "  Caption = 'Form1'\n",
        "  Caption = 'Form1'\n  OnCreate = FormCreate\n",
        1,
    );
    let text = format!(
        "{}{PYTHON_PARTS}end\n",
        base.strip_suffix("end\n").unwrap_or(&base)
    );
    std::fs::write(&rfm, text)?;
    let unit = units.unit_path(&rfm);
    let mut fields = if demo {
        super::common::demo_components(true)
    } else {
        Vec::new()
    };
    fields.extend(python_fields());
    units.sync_components(&unit, "Form1", &fields)?;
    units.add_handler(&unit, "Form1", "FormCreate", "OnCreate", "()", "Form")?;
    if demo {
        units.add_handler(&unit, "Form1", "button1Click", "OnClick", "()", "Button")?;
    }
    let code = std::fs::read_to_string(&unit)?;
    std::fs::write(&unit, fill_python_unit(&code, demo))?;
    units.ensure_project_files(dir, &rfm, "Form1")?;
    std::fs::write(
        dir.join("src").join("handlers.py"),
        if demo {
            PY_HANDLERS_DEMO
        } else {
            PY_HANDLERS_EMPTY
        },
    )?;
    // `import app` exists only while the program runs: the stub (src/app.pyi) and the server settings (pyrightconfig.json) give the editor its IntelliSense.
    super::python_stub::sync_project(dir)?;
    add_python4rust(dir)?;
    let name = crate::designer::codegen::package_name(dir);
    let what = if demo {
        "a Button and Event Demo whose click handler is Python (`src/handlers.py`)"
    } else {
        "an empty main form, `Form1`, that Python can script (`app.form` in `src/handlers.py`)"
    };
    std::fs::write(
        dir.join("README.md"),
        format!(
            "# {name}\n\nAn CCL application with Python as its scripting language (Python4Rust): {what}.\n\n- `src/unit1.rfm` is the form (open it in the designer); `src/unit1.rs` is its Rust unit; `src/handlers.py` holds the Python handlers; `src/app.pyi` describes the `app` module to the editor (IntelliSense; kept in step with the form).\n- F9 builds and runs it (`cargo run`). It needs a Python 3.10 or newer on this computer; Python4Rust loads its library when the program starts.\n"
        ),
    )?;
    std::fs::write(dir.join(".gitignore"), "/target\n__pycache__/\n")?;
    Ok(rfm)
}

const PY_HANDLERS_GALLERY: &str = "\"\"\"Event handlers of the Skia / Material Gallery, written in Python (Python4Rust).\n\n`app.form` is the form: its components are attributes (`app.form.AppBar`), their properties and events have CCL's names\n(`Caption`, `On`).  A handler is a function that takes the sender; src/unit1.rs calls it from the form's event.\n\"\"\"\nimport app\n\nPAGES = [__PAGES__]\nclicks = 0\n\n\ndef filled_button_click(Sender):\n    \"\"\"Handles OnClick of FilledButton: counts the clicks in the app bar's title.\"\"\"\n    global clicks\n    clicks += 1\n    app.form.AppBar.Caption = \"Filled clicked %dx\" % clicks\n\n\ndef dark_switch_change(Sender):\n    \"\"\"Handles OnChange of DarkSwitch: src/unit1.rs switches the Material look to what the switch says.\"\"\"\n    return bool(app.form.DarkSwitch.On)\n\n\ndef nav_select(Sender, index):\n    \"\"\"Handles OnSelect of Nav: shows the page's name in the app bar.\"\"\"\n    app.form.AppBar.Caption = PAGES[index]\n";

/// Python's Rust-side handlers of the gallery: each calls its function in handlers.py (`dark_switch_change` answers whether the
/// switch is on, and the unit installs the Material look for it; `nav_select` gets the page's index).
fn fill_python_gallery(text: &str) -> String {
    let call = |py: &str, arg: &str, apply: &str| {
        format!(
            "if !LOADED.replace(true) && let Err(e) = python4rust::exec_string(self, HANDLERS) {{\n    eprintln!(\"Python: {{e}}\");\n    return;\n}}\n// The handler is Python: {py} in handlers.py.\nmatch python4rust::eval_string_from(self, sender, &format!({arg})) {{\n{apply}\n}}"
        )
    };
    let report = "    Err(e) => eprintln!(\"Python: {e}\"),";
    let plain = format!("    Ok(_) => {{}}\n{report}");
    let dark =
        format!("    Ok(on) => ccl::material::install(self, on.as_i64() == Some(1)),\n{report}");
    // The Rust units name the Material classes and the index argument bare; they live in `ccl::material` and are a `usize`.
    let mut t = text
        .replace("&mut MdButton", "&mut ccl::material::MdButton")
        .replace("&mut MdSwitch", "&mut ccl::material::MdSwitch")
        .replace("&mut MdNavBar", "&mut ccl::material::MdNavBar")
        .replace("&mut IndexArgs", "&mut usize");
    for (name, arg, apply) in [
        (
            "filled_button_click",
            "\"filled_button_click(app.form.FilledButton)\"",
            plain.as_str(),
        ),
        (
            "dark_switch_change",
            "\"dark_switch_change(app.form.DarkSwitch)\"",
            dark.as_str(),
        ),
        (
            "nav_select",
            "\"nav_select(app.form.Nav, {})\", *args",
            plain.as_str(),
        ),
    ] {
        t = super::common::fill_rust_method(&t, name, &call(name, arg, apply));
    }
    t.push_str("\n/// The Python handlers, run before the first event.\nconst HANDLERS: &str = include_str!(\"handlers.py\");\n\nthread_local! {\n    static LOADED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };\n}\n");
    t
}

/// Gives the project's `ccl` dependency (the first `[dependencies]` entry with features) CCL's `skia` feature, so the Run target
/// (Skia window) is offered and the program can draw the Material controls.
fn add_skia_feature(dir: &Path) -> std::io::Result<()> {
    let path = dir.join("Cargo.toml");
    let text = std::fs::read_to_string(&path)?;
    let mut done = false;
    let out: Vec<String> = text
        .lines()
        .map(|l| match l.trim_start() {
            t if !done && t.starts_with("ccl =") && t.contains("features = [") => {
                done = true;
                l.replacen("features = [", "features = [\"skia\", ", 1)
            }
            _ => l.to_string(),
        })
        .collect();
    std::fs::write(path, out.join("\n") + "\n")
}

/// The Python Skia / Material Gallery: the designed form of every language's gallery, a CCL program (a Rust crate) with the
/// Python4Rust parts, the handlers in `src/handlers.py`, and the Skia widgetset (`ccl-widgetset`, the `skia` and `material`
/// features).  Returns the form's path.
pub fn create_gallery_app(dir: &Path) -> std::io::Result<PathBuf> {
    let units = super::by_id("rust")
        .and_then(|l| l.form_units())
        .ok_or_else(|| std::io::Error::other("The Rust language is not available"))?;
    let rfm = units.create_project(dir, "Form1")?;
    let base = super::common::GALLERY_RFM;
    std::fs::write(
        &rfm,
        format!(
            "{}{PYTHON_PARTS}end\n",
            base.strip_suffix("end\n").unwrap_or(base)
        ),
    )?;
    let unit = units.unit_path(&rfm);
    let mut fields = super::common::gallery_components(false);
    fields.extend(python_fields());
    units.sync_components(&unit, "Form1", &fields)?;
    for (m, ev, args, sender) in super::common::GALLERY_HANDLERS {
        units.add_handler(&unit, "Form1", m, ev, args, sender)?;
    }
    let code = std::fs::read_to_string(&unit)?;
    std::fs::write(&unit, fill_python_gallery(&code))?;
    units.ensure_project_files(dir, &rfm, "Form1")?;
    let pages = super::common::GALLERY_PAGES
        .map(|p| format!("\"{p}\""))
        .join(", ");
    std::fs::write(
        dir.join("src").join("handlers.py"),
        PY_HANDLERS_GALLERY.replace("__PAGES__", &pages),
    )?;
    super::python_stub::sync_project(dir)?;
    add_python4rust(dir)?;
    add_skia_feature(dir)?;
    std::fs::write(dir.join("ccl-widgetset"), "skia\n")?;
    let name = crate::designer::codegen::package_name(dir);
    std::fs::write(
        dir.join("README.md"),
        format!(
            "# {name}\n\nThe Skia / Material Gallery with Python as its scripting language (Python4Rust): `src/unit1.rfm` is a designed form (open it in the designer) with the full control set; `src/handlers.py` holds the handlers.\n\n- F9 builds it with cargo and runs it in a Skia window (`ccl-widgetset` says so; the Run target is Skia window). It needs Rust and a Python 3.10 or newer on this computer.\n- Headless (no display): `CCL_WIDGETSET=skia-headless CCL_SKIA_SIZE=900x700 cargo run`; see docs/src/ccl/guides/skia-languages.markdown.\n"
        ),
    )?;
    std::fs::write(dir.join(".gitignore"), "/target\n__pycache__/\n")?;
    Ok(rfm)
}

/// Makes a uv library in `dir`: `pyproject.toml` (no scripts), `src/<name>/__init__.py` and `py.typed`, and a pytest test.  Returns
/// the file to open.
pub fn create_uv_library(dir: &Path, interpreter: Option<&Path>) -> std::io::Result<PathBuf> {
    let name = crate::designer::codegen::package_name(dir);
    let module = module_name(&name);
    let version = python_version(interpreter);
    let src = dir.join("src").join(&module);
    std::fs::create_dir_all(&src)?;
    std::fs::create_dir_all(dir.join("tests"))?;
    std::fs::write(
        dir.join("pyproject.toml"),
        format!(
            "[project]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"A Python library made with Final Forge\"\nreadme = \"README.md\"\nrequires-python = \">={version}\"\ndependencies = []\n\n[build-system]\nrequires = [\"{}\"]\nbuild-backend = \"uv_build\"\n\n[dependency-groups]\n# The language server Final Forge uses, and the test runner.\ndev = [\n    \"basedpyright>=1.20\",\n    \"pytest>=8\",\n]\n\n[tool.basedpyright]\ntypeCheckingMode = \"standard\"\n\n[tool.pytest.ini_options]\ntestpaths = [\"tests\"]\n",
            uv_build_requirement()
        ),
    )?;
    std::fs::write(dir.join(".python-version"), format!("{version}\n"))?;
    std::fs::write(dir.join(".gitignore"), GITIGNORE_UV)?;
    std::fs::write(
        dir.join("README.md"),
        format!(
            "# {name}\n\nA Python library managed by [uv](https://docs.astral.sh/uv/).\n\n- `uv sync` makes the environment (`.venv`); Ctrl+F9 in Final Forge does it.\n- `uv run pytest` runs the tests (the Test Explorer).\n- `uv build` makes the wheel in dist/.\n"
        ),
    )?;
    std::fs::write(src.join("py.typed"), "")?;
    let init = src.join("__init__.py");
    std::fs::write(
        &init,
        format!(
            "\"\"\"{name}: a Python library made with Final Forge.\"\"\"\n\n\ndef add(a: int, b: int) -> int:\n    \"\"\"The sum of `a` and `b`.\"\"\"\n    return a + b\n"
        ),
    )?;
    std::fs::write(
        dir.join("tests").join(format!("test_{module}.py")),
        format!(
            "from {module} import add\n\n\ndef test_add() -> None:\n    assert add(2, 3) == 5\n    assert add(-1, 1) == 0\n"
        ),
    )?;
    Ok(init)
}

/// Pixi's name of this platform.
fn pixi_platform() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "aarch64") => "win-arm64",
        ("windows", _) => "win-64",
        ("macos", "aarch64") => "osx-arm64",
        ("macos", _) => "osx-64",
        ("linux", "aarch64") => "linux-aarch64",
        _ => "linux-64",
    }
}

/// Makes a Pixi application in `dir`: `pixi.toml` (conda-forge's Python,
/// pytest and basedpyright; `start` and `test` tasks), `main.py` and a
/// test.  Returns the file to open.
pub fn create_pixi_app(dir: &Path, interpreter: Option<&Path>) -> std::io::Result<PathBuf> {
    let name = crate::designer::codegen::package_name(dir);
    let version = python_version(interpreter);
    std::fs::create_dir_all(dir.join("tests"))?;
    std::fs::write(
        dir.join("pixi.toml"),
        format!(
            "[workspace]\nname = \"{name}\"\nversion = \"0.1.0\"\ndescription = \"A Python application made with Final Forge\"\nchannels = [\"conda-forge\"]\nplatforms = [\"{}\"]\n\n[tasks]\n# F9 in Final Forge runs `start`.\nstart = \"python main.py\"\ntest = \"python -m pytest\"\n\n[dependencies]\npython = \"{version}.*\"\n# The test runner, and the language server Final Forge uses.\npytest = \">=8\"\nbasedpyright = \"*\"\n",
            pixi_platform()
        ),
    )?;
    std::fs::write(
        dir.join(".gitignore"),
        "# pixi environments\n.pixi/*\n!.pixi/config.toml\n__pycache__/\n",
    )?;
    std::fs::write(
        dir.join(".gitattributes"),
        "# SCM syntax highlighting & preventing 3-way merges\npixi.lock merge=binary linguist-language=YAML linguist-generated=true -diff\n",
    )?;
    std::fs::write(
        dir.join("README.md"),
        format!(
            "# {name}\n\nA Python application managed by [Pixi](https://pixi.sh) (packages from conda-forge).\n\n- `pixi install` makes the environment (`.pixi/envs/default`); Ctrl+F9 in Final Forge does it.\n- `pixi run start` runs the program (F9).\n- `pixi run test` runs the tests (the Test Explorer).\n- `pixi add <package>` adds a conda package, `pixi add --pypi <package>` one from PyPI.\n"
        ),
    )?;
    let main = dir.join("main.py");
    std::fs::write(
        &main,
        format!(
            "\"\"\"{name}: a Python application made with Final Forge.\"\"\"\n\n\ndef greet(name: str) -> str:\n    \"\"\"The greeting for `name`.\"\"\"\n    return f\"Hello, {{name}}!\"\n\n\ndef main() -> None:\n    print(greet(\"{name}\"))\n\n\nif __name__ == \"__main__\":\n    main()\n"
        ),
    )?;
    std::fs::write(
        dir.join("tests").join("test_main.py"),
        "from main import greet\n\n\ndef test_greet() -> None:\n    assert greet(\"Ada\") == \"Hello, Ada!\"\n",
    )?;
    Ok(main)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_poetry_project_is_not_uv_native() {
        let d = std::env::temp_dir().join(format!("py-poetry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("pyproject.toml"), "[tool.poetry]\nname = \"x\"\n").unwrap();
        assert!(!is_uv_native(&d));
        std::fs::write(
            d.join("pyproject.toml"),
            "[project]\nname = \"x\"\n[tool.poetry]\n",
        )
        .unwrap();
        assert!(!is_uv_native(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_uv_template_is_uv_native() {
        let d = std::env::temp_dir().join(format!("py-uvnative-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        assert!(is_uv_native(&d));
        std::fs::write(d.join("pyproject.toml"), "[tool.ruff]\nline-length = 100\n").unwrap();
        assert!(!is_uv_native(&d));
        std::fs::write(d.join("uv.lock"), "").unwrap();
        assert!(is_uv_native(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_python_demo_uses_lower_case_component_names() {
        assert!(
            PY_HANDLERS_DEMO.contains("app.form.label1.Caption")
                && !PY_HANDLERS_DEMO.contains("Button1")
        );
        let stub = "    fn form_create(&mut self, sender: &mut Form) {
        todo!()
    }
    fn button1_click(&mut self, sender: &mut Button) {
        todo!()
    }
";
        let unit = fill_python_unit(stub, true);
        assert!(unit.contains("self.label1()"));
        assert!(unit.contains("\"form_create(app.form)\""), "{unit}");
        assert!(crate::lang::common::button_demo_rfm(true).contains("object button1: Button"));
    }

    #[test]
    fn the_handlers_set_a_property_in_on_create() {
        assert!(
            PY_HANDLERS_DEMO.contains("def form_create(Sender):")
                && PY_HANDLERS_DEMO.contains("app.form.label1.Caption = \"Set by OnCreate\"")
        );
        assert!(
            PY_HANDLERS_EMPTY.contains("def form_create(Sender):")
                && PY_HANDLERS_EMPTY.contains("app.form.Caption = \"Form1 - set by OnCreate\"")
        );
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-pyproj-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn projects_are_told_apart_by_their_files() {
        crate::register();
        let d = temp("kind");
        assert_eq!(manager_of(&d), None);
        std::fs::write(d.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        assert_eq!(manager_of(&d), Some(Manager::Uv));
        std::fs::write(
            d.join("pyproject.toml"),
            "[project]\nname = \"x\"\n[tool.pixi.workspace]\nchannels = []\n",
        )
        .unwrap();
        assert_eq!(manager_of(&d), Some(Manager::Pixi));
        std::fs::remove_file(d.join("pyproject.toml")).unwrap();
        std::fs::write(d.join("pixi.toml"), "[workspace]\n").unwrap();
        assert_eq!(manager_of(&d), Some(Manager::Pixi));
        assert_eq!(env_root(&d), d.join(".pixi").join("envs").join("default"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn templates_make_runnable_projects() {
        crate::register();
        let d = temp("uv-app");
        let open = create_uv_app(&d, None).unwrap();
        let name = crate::designer::codegen::package_name(&d);
        let module = module_name(&name);
        assert_eq!(open, d.join("src").join(&module).join("__init__.py"));
        assert!(
            d.join(".python-version").is_file()
                && d.join("tests").join(format!("test_{module}.py")).is_file()
        );
        assert_eq!(manager_of(&d), Some(Manager::Uv));
        assert_eq!(first_script(&d).as_deref(), Some(name.as_str()));
        assert_eq!(
            run_command(&d, None),
            Some((Manager::Uv, vec!["run".to_string(), name.clone()]))
        );
        assert!(declares(&d, "basedpyright"));

        let p = temp("pixi-app");
        let main = create_pixi_app(&p, None).unwrap();
        assert_eq!(main, p.join("main.py"));
        assert_eq!(manager_of(&p), Some(Manager::Pixi));
        assert_eq!(run_task(&p).as_deref(), Some("start"));
        assert_eq!(
            run_command(&p, None),
            Some((Manager::Pixi, vec!["run".to_string(), "start".to_string()]))
        );
        assert!(declares(&p, "basedpyright"));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn the_active_file_runs_when_there_is_no_entry_point() {
        crate::register();
        let d = temp("noentry");
        std::fs::write(
            d.join("pyproject.toml"),
            "[project]\nname = \"x\"\nversion = \"0\"\n",
        )
        .unwrap();
        assert_eq!(run_command(&d, None), None);
        let f = d.join("tool.py");
        assert_eq!(
            run_command(&d, Some(&f)),
            Some((
                Manager::Uv,
                vec!["run".into(), "python".into(), "-u".into(), "tool.py".into()]
            ))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn manager_errors_are_messages() {
        crate::register();
        let d = Path::new("proj");
        let m = parse_manager_line(d, "  Caused by: TOML parse error at line 3, column 8").unwrap();
        assert_eq!(
            (m.line, m.column, m.file.unwrap()),
            (3, 8, d.join("pyproject.toml"))
        );
        assert!(
            parse_manager_line(d, "  × No solution found when resolving dependencies:")
                .unwrap()
                .is_error()
        );
        assert!(
            parse_manager_line(d, "Error:   × failed to solve the environment")
                .unwrap()
                .is_error()
        );
        assert!(
            parse_manager_line(d, "error: Failed to parse `pyproject.toml`")
                .unwrap()
                .is_error()
        );
        assert!(parse_manager_line(d, "Resolved 5 packages in 12ms").is_none());
        assert_eq!(
            strip_ansi("\u{1b}[1m\u{1b}[31merror\u{1b}[0m: x"),
            "error: x"
        );
    }

    #[test]
    fn tracebacks_become_messages_at_the_projects_frames() {
        crate::register();
        let dir = if cfg!(windows) {
            PathBuf::from("C:\\p")
        } else {
            PathBuf::from("/p")
        };
        let f = |name: &str| dir.join(name).to_string_lossy().to_string();
        let lib = if cfg!(windows) {
            "C:\\py\\Lib\\json\\__init__.py"
        } else {
            "/usr/lib/python3/json/__init__.py"
        };
        let out = [
            "Hello".to_string(),
            "Traceback (most recent call last):".into(),
            format!("  File \"{}\", line 14, in <module>", f("main.py")),
            "    main()".into(),
            format!("  File \"{}\", line 9, in main", f("main.py")),
            "    load(\"x\")".into(),
            format!("  File \"{lib}\", line 346, in loads"),
            "    return _default_decoder.decode(s)".into(),
            "json.decoder.JSONDecodeError: Expecting value: line 1 column 1 (char 0)".into(),
        ];
        let mut r = TracebackReader::default();
        let msgs: Vec<BuildMessage> = out.iter().flat_map(|l| r.line(&dir, l)).collect();
        assert_eq!(msgs.len(), 2);
        assert!(
            msgs[0].is_error()
                && msgs[0].text.starts_with("json.decoder.JSONDecodeError")
                && msgs[0].line == 9
        );
        assert_eq!(msgs[0].file.as_deref(), Some(dir.join("main.py").as_path()));
        assert_eq!(
            (msgs[1].level.as_str(), msgs[1].line, msgs[1].text.as_str()),
            ("note", 14, "called from <module>")
        );
        // A syntax error: a frame without "Traceback".
        let mut r = TracebackReader::default();
        let lines = [
            format!("  File \"{}\", line 3", f("main.py")),
            "    print(\"x\"".into(),
            "         ^".into(),
            "SyntaxError: '(' was never closed".into(),
        ];
        let msgs: Vec<BuildMessage> = lines.iter().flat_map(|l| r.line(&dir, l)).collect();
        assert_eq!((msgs.len(), msgs[0].line), (1, 3));
    }

    /// Writes a form app's Python side and the direct project into `$RS_PY_SAMPLES`, for checking with a language server by hand (`--ignored`).
    #[test]
    #[ignore = "tool: writes the Python sample projects into $RS_PY_SAMPLES"]
    fn write_samples() {
        crate::register();
        let out = std::env::var_os("RS_PY_SAMPLES").expect("RS_PY_SAMPLES is not set");
        let out = PathBuf::from(out);
        let f = out.join("formapp");
        std::fs::create_dir_all(f.join("src")).unwrap();
        let base = super::super::common::button_demo_rfm(true);
        std::fs::write(
            f.join("src").join("unit1.rfm"),
            format!(
                "{}{PYTHON_PARTS}end
",
                base.strip_suffix(
                    "end
"
                )
                .unwrap()
            ),
        )
        .unwrap();
        std::fs::write(f.join("src").join("handlers.py"), PY_HANDLERS_DEMO).unwrap();
        super::super::python_stub::sync_project(&f).unwrap();
        let d = out.join("direct");
        std::fs::create_dir_all(&d).unwrap();
        super::super::python_direct::create(&d).unwrap();
    }
}
