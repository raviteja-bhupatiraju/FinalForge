//! Python4Rust: Python embedded in CCL programs, after Python4Delphi.
//! The components go on the Python page of Final Forge's palette:
//!
//! * `TPythonEngine` loads the Python installed on the machine (none is
//!   bundled: `DllPath`/`DllName`, or the `python` on the PATH, or the
//!   `py` launcher's) when the form loads (`AutoLoad`), redirects
//!   `sys.stdout`/`stderr`/`stdin` to its `IO`, sets up the modules and
//!   runs its `InitScript`.
//!   A load that fails (Python missing or too old) fires `OnLoadError`
//!   and sets `LastError`; with `AutoLoad`, when no handler sets
//!   `handled`, the message also goes to the `IO` (a Windows program has
//!   no console for stderr).
//! * `TPythonInputOutput` hands Python's output to `OnSendData` (line by
//!   line) and asks `OnReceiveData` for `input()`; `TPythonGUIInputOutput`
//!   writes it into a memo or list box (`Output`) and asks with a dialog.
//! * `TPythonModule` is a module Python imports (`ModuleName`); its
//!   `TPythonFunction`s are functions written in Rust (`OnExecute`), its
//!   `TPythonRustVar`s variables whose `Value` is the program's
//!   (`OnGetData`/`OnSetData`/`OnChange`), and a `TPyRustWrapper` puts the
//!   form in it (`MainForm`): Python then reads and sets the controls'
//!   properties, binds Python functions to their events and makes new
//!   controls.
//! * `TPythonScript` is Python kept in the form (`Script`), run on load or
//!   by `run_script`.
//!
//! From Rust, `exec_string(app, code)` and `eval_string(app, expr)` run
//! Python in the running engine; errors are [`PyError`]s whose
//! traceback also goes to the IO, as Python prints it.

pub mod detect;
mod ffi;
mod interp;
mod wrap;

use std::rc::Rc;

use ccl::component::{Component, ComponentBase, ComponentId};
use ccl::prelude::*;

pub use interp::{PyError, PyValue};

// ---- event arguments -----------------------------------------------------------

/// `OnSendData` (a line of Python's output) and `OnReceiveData` (what
/// `input()` gets: set `data` and `handled`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PyIoArgs {
    pub data: String,
    /// Written to `sys.stderr` (a traceback, a warning).
    pub error: bool,
    pub handled: bool,
}

/// `OnLoadError`: why Python could not be loaded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PyLoadErrorArgs {
    pub message: String,
    pub handled: bool,
}

/// `TPythonFunction.OnExecute`: Python called the function.  Set `result`,
/// or `error` to raise a `RuntimeError` in Python.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PyCallArgs {
    pub args: Vec<PyValue>,
    pub kwargs: Vec<(String, PyValue)>,
    pub result: Option<PyValue>,
    pub error: Option<String>,
}

impl PyCallArgs {
    /// Argument `i` (a keyword argument `name` if given so).
    pub fn arg(&self, i: usize, name: &str) -> Option<&PyValue> {
        self.kwargs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v)
            .or_else(|| self.args.get(i))
    }
}

/// `TPythonRustVar.OnGetData` (set `value`) and `OnSetData` (the value
/// Python sets).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PyVarArgs {
    pub value: Option<PyValue>,
}

/// `TPythonEngine.OnSysPathInit`: `sys.path`, to add folders to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PyPathArgs {
    pub paths: Vec<String>,
}

// ---- TPythonEngine -------------------------------------------------------------

/// `PythonEngine` (`TPythonEngine`): the interpreter (one per program, as CPython is).
#[derive(Debug, ccl::Component)]
#[ccl(class = "PythonEngine", own_component)]
pub struct PythonEngine {
    #[ccl(base)]
    base: ComponentBase,
    /// `DllName`: the library (`python3.dll`, `libpython3.12.so`); empty:
    /// the stable-ABI library, or the newest found.
    #[ccl(
        property,
        editor = "file",
        filter = "Python libraries (*.dll;*.so*;*.dylib)|*.dll;*.so;*.so.*;*.dylib|All files (*.*)|*.*"
    )]
    dll_name: String,
    /// `DllPath`: the folder of the library (or the library itself); empty:
    /// beside the interpreter on the PATH (or `PythonExecutable`).
    #[ccl(
        property,
        editor = "file_or_folder",
        filter = "Python libraries (*.dll;*.so*;*.dylib)|*.dll;*.so;*.so.*;*.dylib|All files (*.*)|*.*"
    )]
    dll_path: String,
    /// `PythonExecutable`: a `python.exe` (a virtual environment's, say)
    /// whose library is used and whose `site-packages` Python sees.
    #[ccl(property, key, editor = "exe")]
    python_executable: String,
    /// `AutoLoad`: load Python when the form has loaded.
    #[ccl(property, key, default = true)]
    auto_load: bool,
    /// `RedirectIO`: `sys.stdout`, `stderr` and `stdin` go to `IO`.
    #[ccl(property, default = true)]
    redirect_io: bool,
    /// `IO`: the `TPythonInputOutput` (or GUI one) for the console.
    #[ccl(property)]
    io: Option<ComponentId>,
    /// `PythonPath`: folders added to `sys.path`.
    #[ccl(property)]
    python_path: Vec<String>,
    /// `InitScript`: Python run once everything is set up.
    #[ccl(property)]
    init_script: Vec<String>,
    /// `OnBeforeLoad`, `OnAfterLoad`, `OnAfterInit`.
    #[ccl(event, name = "OnBeforeLoad")]
    pub on_before_load: Event<()>,
    #[ccl(event, name = "OnAfterLoad")]
    pub on_after_load: Event<()>,
    /// `OnSysPathInit`: change `sys.path` before the modules are made.
    #[ccl(event, name = "OnSysPathInit")]
    pub on_sys_path_init: Event<PyPathArgs>,
    #[ccl(event, name = "OnAfterInit")]
    pub on_after_init: Event<()>,
    /// `OnLoadError`: loading Python failed (not installed, too old...);
    /// set `handled` to keep the engine from writing the message to `IO`.
    #[ccl(event, name = "OnLoadError")]
    pub on_load_error: Event<PyLoadErrorArgs>,
    /// `LastError`: why loading failed, if it did (read it; not stored).
    #[ccl(property, nostore)]
    pub last_error: String,
    /// A handler of `OnLoadError` took the last failure.
    load_error_handled: bool,
}

impl PythonEngine {
    /// Whether Python runs.
    pub fn is_loaded(&self) -> bool {
        interp::interp().is_some()
    }
    /// `sys.version` of the running Python.
    pub fn version(&self) -> String {
        interp::interp()
            .map(|i| i.version.borrow().clone())
            .unwrap_or_default()
    }
}

impl Component for PythonEngine {
    /// "Auto-detect Python...": finds the installed Pythons (see [`detect`]).
    fn design_verbs(&self) -> Vec<(String, String)> {
        vec![("AutoDetect".into(), "Auto-detect Python...".into())]
    }
    fn design_verb(&mut self, id: &str, choice: &str) -> Option<ccl::component::DesignVerbReply> {
        (id == "AutoDetect").then(|| detect::run_verb(choice))
    }
    /// `AutoLoad`: after the form (and its references) loaded.
    fn loaded(&mut self, app: &mut App) {
        if self.auto_load
            && !self.base.is_designing()
            && let Err(e) = load_engine(app, self)
            && !self.load_error_handled
        {
            host_write(app, &format!("Python4Rust: {}\n", e.message), true);
        }
    }
}

/// Tells `OnLoadError` (EXT-12) and remembers whether a handler took it.
fn fire_load_error(app: &mut App, engine: &mut PythonEngine, message: &str) {
    let mut a = PyLoadErrorArgs {
        message: message.to_string(),
        handled: false,
    };
    ccl::fire!(engine.on_load_error, app, engine, &mut a);
    engine.load_error_handled = a.handled;
}

/// Loads Python for `engine` (taken out of the registry): the events, the
/// IO, `sys.path`, the modules and the `InitScript`.  A setup that failed
/// is tried again by the next load (which fails as long as it does).
fn load_engine(app: &mut App, engine: &mut PythonEngine) -> Result<(), PyError> {
    if READY.with(|r| r.get()) {
        return Ok(());
    }
    set_io(engine.io);
    let first = interp::interp().is_none();
    if first {
        ccl::fire!(engine.on_before_load, app, engine, &mut ());
    }
    let candidates = ffi::find_library(
        &engine.dll_path,
        &engine.dll_name,
        &engine.python_executable,
    );
    let it = match interp::start(&candidates) {
        Ok(i) => i,
        Err(e) => {
            engine.last_error = e.clone();
            eprintln!("Python4Rust: {e}");
            fire_load_error(app, engine, &e);
            return Err(PyError::new(e));
        }
    };
    interp::set_host(Rc::new(Host));
    if first {
        ccl::fire!(engine.on_after_load, app, engine, &mut ());
    }
    // Code the setup runs (module events) reaches Python as it is.
    LOADING.with(|l| l.set(true));
    let r = set_up(app, engine, &it);
    LOADING.with(|l| l.set(false));
    if let Err(e) = &r {
        engine.last_error = e.to_string();
        eprintln!("Python4Rust: {e}");
        fire_load_error(app, engine, &e.to_string());
    }
    r?;
    engine.last_error.clear();
    READY.with(|r| r.set(true));
    if !engine.init_script.is_empty() {
        let script = engine.init_script.join("\n");
        if let Err(e) = it.exec(app, Some(engine), &script, "<InitScript>") {
            host_error(app, &e);
        }
    }
    ccl::fire!(engine.on_after_init, app, engine, &mut ());
    // The form's scripts that run on load.
    for s in all_of::<PythonScript>(app) {
        if app.get::<PythonScript>(s).is_some_and(|s| s.run_on_load) {
            let _ = run_script(app, s);
        }
    }
    Ok(())
}

/// The redirected IO, `sys.path` and the modules (each step safe to run
/// again after a failure).
fn set_up(app: &mut App, engine: &mut PythonEngine, it: &interp::Interp) -> Result<(), PyError> {
    if engine.redirect_io && engine.io.is_some() {
        it.exec(
            app,
            Some(engine),
            "import _python4rust\n_python4rust.redirect()\n",
            "<redirect>",
        )?;
    }
    // sys.path: PythonPath, a virtual environment's site-packages, then
    // OnSysPathInit's say.
    let mut code = String::from("import sys, site\n");
    for p in &engine.python_path {
        let p = interp::py_str(p);
        code.push_str(&format!(
            "if {p} not in sys.path:\n    sys.path.append({p})\n"
        ));
    }
    if !engine.python_executable.trim().is_empty() {
        let exe = std::path::Path::new(engine.python_executable.trim());
        if let Some(venv) = exe
            .parent()
            .and_then(|d| {
                if d.join("pyvenv.cfg").exists() {
                    Some(d)
                } else {
                    d.parent()
                }
            })
            .filter(|d| d.join("pyvenv.cfg").exists())
        {
            for site in [venv.join("Lib").join("site-packages")].into_iter().chain(
                std::fs::read_dir(venv.join("lib"))
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path().join("site-packages")),
            ) {
                if site.is_dir() {
                    code.push_str(&format!(
                        "site.addsitedir({})\n",
                        interp::py_str(&site.display().to_string())
                    ));
                }
            }
        }
    }
    it.exec(app, Some(engine), &code, "<sys.path>")?;
    if engine.on_sys_path_init.is_assigned() {
        let paths = match it.eval(app, Some(engine), "list(__import__('sys').path)")? {
            PyValue::List(l) => l.into_iter().map(|p| p.text()).collect(),
            _ => Vec::new(),
        };
        let mut args = PyPathArgs { paths };
        ccl::fire!(engine.on_sys_path_init, app, engine, &mut args);
        let list: Vec<String> = args.paths.iter().map(|p| interp::py_str(p)).collect();
        it.exec(
            app,
            Some(engine),
            &format!("import sys\nsys.path[:] = [{}]\n", list.join(", ")),
            "<sys.path>",
        )?;
    }
    init_modules(app, it)
}

thread_local! {
    /// The loaded engine's IO (the engine is out of the registry while it
    /// loads, and may be gone later).
    static IO: std::cell::Cell<Option<ComponentId>> = const { std::cell::Cell::new(None) };
    /// Python is set up (not only running): until then a load sets it up.
    static READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// A load is setting Python up.
    static LOADING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn set_io(io: Option<ComponentId>) {
    IO.with(|e| e.set(io));
}

fn engine_io() -> Option<ComponentId> {
    IO.with(|e| e.get())
}

/// Components of class `T` in the program.
fn all_of<T: Component>(app: &App) -> Vec<ComponentId> {
    app.registry
        .ids()
        .into_iter()
        .filter(|c| app.get::<T>(*c).is_some())
        .collect()
}

/// Makes every `TPythonModule` with its functions, variables and form
/// wrappers.
/// EXT-15: `s` can be pasted into generated Python as a name.
fn is_py_identifier(s: &str) -> bool {
    const KEYWORDS: [&str; 35] = [
        "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
        "continue", "def", "del", "elif", "else", "except", "finally", "for", "from", "global",
        "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return",
        "try", "while", "with", "yield",
    ];
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && cs.all(|c| c.is_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&s)
}

fn init_modules(app: &mut App, it: &interp::Interp) -> Result<(), PyError> {
    for m in all_of::<PythonModule>(app) {
        let Some((name, doc)) = app
            .get::<PythonModule>(m)
            .map(|m| (m.module_name.clone(), m.doc_string.join("\n")))
        else {
            continue;
        };
        if name.trim().is_empty() {
            continue;
        }
        it.module(&name, &doc)?;
        app.with_taken_as::<PythonModule, _>(m, |app, module| {
            ccl::fire!(module.on_initialization, app, module, &mut ())
        });
        // Its functions: `def f(*args, **kwargs)` calling the Rust handler.
        let mut code = String::from("import _python4rust as _n\n");
        for f in all_of::<PythonFunction>(app) {
            let Some(pf) = app.get::<PythonFunction>(f).filter(|f| f.module == Some(m)) else {
                continue;
            };
            let fname = if pf.function_name.trim().is_empty() {
                pf.base.name().to_string()
            } else {
                pf.function_name.trim().to_string()
            };
            if !is_py_identifier(&fname) {
                host_write(
                    app,
                    &format!(
                        "Python4Rust: '{fname}' is not a Python name; the function was not defined\n"
                    ),
                    true,
                );
                continue;
            }
            let n = interp::component_number(f);
            code.push_str(&format!("def {fname}(*args, **kwargs):\n    return _n.call({n}, list(args), kwargs)\n{fname}.__doc__ = {}\n", interp::py_str(&pf.doc_string.join("\n"))));
        }
        for v in all_of::<PythonRustVar>(app) {
            let Some(pv) = app.get::<PythonRustVar>(v).filter(|v| v.module == Some(m)) else {
                continue;
            };
            let vname = if pv.var_name.trim().is_empty() {
                pv.base.name().to_string()
            } else {
                pv.var_name.trim().to_string()
            };
            if !is_py_identifier(&vname) {
                host_write(
                    app,
                    &format!(
                        "Python4Rust: '{vname}' is not a Python name; the variable was not defined\n"
                    ),
                    true,
                );
                continue;
            }
            code.push_str(&format!(
                "{vname} = _n.PythonRustVar({})\n",
                interp::component_number(v)
            ));
        }
        let wraps = all_of::<PyRustWrapper>(app)
            .into_iter()
            .filter(|w| {
                app.get::<PyRustWrapper>(*w)
                    .is_some_and(|w| w.module == Some(m))
            })
            .collect::<Vec<_>>();
        if !wraps.is_empty() {
            code.push_str("VarParameter = _n.VarParameter\nBindMethodsToEvents = _n.BindMethodsToEvents\nComponent = _n.Component\n");
            code.push_str("def CreateComponent(class_name, Owner, name='', **props):\n    \"\"\"A new component (a control inside Owner when Owner is one).\"\"\"\n    return _n.create(class_name, name, Owner).SetProps(**props)\n");
        }
        it.run_in_module(&name, &code)?;
        for w in wraps {
            let Some((var, form)) = app.get::<PyRustWrapper>(w).map(|x| {
                (
                    if x.var_name.trim().is_empty() {
                        "MainForm".to_string()
                    } else {
                        x.var_name.trim().to_string()
                    },
                    x.base.owner(),
                )
            }) else {
                continue;
            };
            let form = form.map(|f| app.owning_form(f).unwrap_or(f));
            if let Some(f) = form {
                it.set_module_attr(&name, &var, &PyValue::Component(f))?;
            }
        }
        app.with_taken_as::<PythonModule, _>(m, |app, module| {
            ccl::fire!(module.on_after_initialization, app, module, &mut ())
        });
    }
    Ok(())
}

// ---- TPythonInputOutput ---------------------------------------------------------

/// `TPythonInputOutput`: Python's console, for code to take.
#[derive(Debug, ccl::Component)]
#[ccl(class = "PythonInputOutput")]
pub struct PythonInputOutput {
    #[ccl(base)]
    base: ComponentBase,
    /// `MaxLines`: the most lines a GUI output keeps.
    #[ccl(property, default = 1000)]
    max_lines: i32,
    /// `MaxLineLength`: longer lines are broken.
    #[ccl(property, default = 256)]
    max_line_length: i32,
    /// `RawOutput`: every write as it comes, not split into lines.
    #[ccl(property)]
    raw_output: bool,
    /// `OnSendData`: a line Python printed.
    #[ccl(event, name = "OnSendData")]
    pub on_send_data: Event<PyIoArgs>,
    /// `OnReceiveData`: Python's `input()` (set `data`, `handled`).
    #[ccl(event, name = "OnReceiveData")]
    pub on_receive_data: Event<PyIoArgs>,
    pending: String,
}

/// `TPythonGUIInputOutput`: Python's console in a memo (or list box) of
/// the form, `input()` with a dialog.
#[derive(Debug, ccl::Component)]
#[ccl(class = "PythonGUIInputOutput")]
pub struct PythonGUIInputOutput {
    #[ccl(base)]
    base: ComponentBase,
    /// `Output`: the memo (`Lines`) or list box (`Items`) that shows it.
    #[ccl(property)]
    output: Option<ComponentId>,
    #[ccl(property, default = 1000)]
    max_lines: i32,
    #[ccl(property, default = 256)]
    max_line_length: i32,
    #[ccl(property)]
    raw_output: bool,
    #[ccl(event, name = "OnSendData")]
    pub on_send_data: Event<PyIoArgs>,
    #[ccl(event, name = "OnReceiveData")]
    pub on_receive_data: Event<PyIoArgs>,
    pending: String,
}

/// Splits `text` (after what is `pending`) into whole lines, broken at
/// `max` characters; the rest stays pending.
fn split_lines(pending: &mut String, text: &str, max: usize) -> Vec<String> {
    pending.push_str(text);
    let mut out = Vec::new();
    // The whole lines, then one drain (not one per line).
    let mut start = 0;
    while let Some(i) = pending[start..].find('\n') {
        let line: String = pending[start..start + i]
            .trim_end_matches('\r')
            .chars()
            .filter(|c| *c == '\t' || !c.is_control())
            .collect();
        start += i + 1;
        out.extend(break_line(&line, max));
    }
    pending.drain(..start);
    out
}

fn break_line(line: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    if max == 0 || chars.len() <= max {
        return vec![line.to_string()];
    }
    chars.chunks(max).map(|c| c.iter().collect()).collect()
}

/// Appends `lines` to `target`'s `Lines` (a memo) or `Items` (a list box),
/// keeping `max` lines.
fn append_lines(app: &mut App, target: ComponentId, lines: &[String], max: usize) {
    let Some(c) = app.get_dyn_mut(target) else {
        return;
    };
    for prop in ["Lines", "Items"] {
        if let Some(ccl::reflect::Value::List(mut all)) = c.get_path(prop) {
            all.extend(lines.iter().cloned());
            if max > 0 && all.len() > max {
                all.drain(..all.len() - max);
            }
            let _ = c.set_path(prop, ccl::reflect::Value::List(all));
            break;
        }
    }
}

/// Output of Python for the engine's IO (the stdout of the program when
/// there is none).
pub(crate) fn host_write(app: &mut App, text: &str, error: bool) {
    let io = engine_io();
    let Some(io) = io else {
        if error {
            eprint!("{text}")
        } else {
            print!("{text}")
        }
        return;
    };
    if app.get::<PythonInputOutput>(io).is_some() {
        app.with_taken_as::<PythonInputOutput, _>(io, |app, o| {
            let lines = if o.raw_output {
                vec![text.to_string()]
            } else {
                split_lines(&mut o.pending, text, o.max_line_length.max(0) as usize)
            };
            for l in lines {
                let mut a = PyIoArgs {
                    data: l,
                    error,
                    handled: false,
                };
                ccl::fire!(o.on_send_data, app, o, &mut a);
            }
        });
    } else if app.get::<PythonGUIInputOutput>(io).is_some() {
        app.with_taken_as::<PythonGUIInputOutput, _>(io, |app, o| {
            let lines = if o.raw_output {
                vec![text.trim_end_matches('\n').to_string()]
            } else {
                split_lines(&mut o.pending, text, o.max_line_length.max(0) as usize)
            };
            if lines.is_empty() {
                return;
            }
            if o.on_send_data.is_assigned() {
                for l in lines {
                    let mut a = PyIoArgs {
                        data: l,
                        error,
                        handled: false,
                    };
                    ccl::fire!(o.on_send_data, app, o, &mut a);
                }
            } else if let Some(t) = o.output {
                append_lines(app, t, &lines, o.max_lines.max(0) as usize);
            }
        });
    }
}

fn host_error(app: &mut App, e: &PyError) {
    let text = if e.traceback.is_empty() {
        format!("{e}\n")
    } else {
        e.traceback.clone()
    };
    host_write(app, &text, true);
}

// ---- TPythonModule, TPythonFunction, TPythonRustVar, TPyRustWrapper -----------

/// `TPythonModule`: a module Python imports.
#[derive(Debug, ccl::Component)]
#[ccl(class = "PythonModule")]
pub struct PythonModule {
    #[ccl(base)]
    base: ComponentBase,
    /// `ModuleName`: `import <ModuleName>`.
    #[ccl(property)]
    module_name: String,
    /// `DocString`: the module's `__doc__`.
    #[ccl(property)]
    doc_string: Vec<String>,
    /// `OnInitialization`: the module is made (before its functions).
    #[ccl(event, name = "OnInitialization")]
    pub on_initialization: Event<()>,
    /// `OnAfterInitialization`: its functions, variables and form are in.
    #[ccl(event, name = "OnAfterInitialization")]
    pub on_after_initialization: Event<()>,
}

/// `TPythonFunction` (an item of Python4Delphi's `TPythonModule.Events`):
/// a function of a module, written in Rust (`OnExecute`).
#[derive(Debug, ccl::Component)]
#[ccl(class = "PythonFunction")]
pub struct PythonFunction {
    #[ccl(base)]
    base: ComponentBase,
    /// `Module`: the `TPythonModule` it belongs to.
    #[ccl(property)]
    module: Option<ComponentId>,
    /// `FunctionName`: its Python name (empty: the component's name).
    #[ccl(property)]
    function_name: String,
    #[ccl(property)]
    doc_string: Vec<String>,
    /// `OnExecute`: Python called it.
    #[ccl(event, name = "OnExecute")]
    pub on_execute: Event<PyCallArgs>,
}

/// `TPythonRustVar` (Python4Delphi's `TPythonDelphiVar`): a variable of a
/// module whose `Value` is the program's.
#[derive(Debug, ccl::Component)]
#[ccl(class = "PythonRustVar")]
pub struct PythonRustVar {
    #[ccl(base)]
    base: ComponentBase,
    #[ccl(property)]
    module: Option<ComponentId>,
    /// `VarName`: its Python name (empty: the component's name).
    #[ccl(property)]
    var_name: String,
    /// `Value`: as text, when no `OnGetData` gives it.
    #[ccl(property)]
    value: String,
    /// `OnGetData`: Python reads `Value` (set the args' value).
    #[ccl(event, name = "OnGetData")]
    pub on_get_data: Event<PyVarArgs>,
    /// `OnSetData`: Python sets `Value`.
    #[ccl(event, name = "OnSetData")]
    pub on_set_data: Event<PyVarArgs>,
    #[ccl(event, name = "OnChange")]
    pub on_change: Event<()>,
    /// The value Python last set (or the program, with `set_data`).
    pub data: Option<PyValue>,
}

impl PythonRustVar {
    /// The value Python sees (when no `OnGetData` gives one).
    pub fn set_data(&mut self, v: PyValue) {
        self.value = v.text();
        self.data = Some(v);
    }
}

/// `TPyRustWrapper` (Python4Delphi's `TPyDelphiWrapper`): puts the form in
/// its module as `VarName`, with `CreateComponent`, `BindMethodsToEvents`
/// and `VarParameter` beside it.
#[derive(Debug, ccl::Component)]
#[ccl(class = "PyRustWrapper")]
pub struct PyRustWrapper {
    #[ccl(base)]
    base: ComponentBase,
    #[ccl(property)]
    module: Option<ComponentId>,
    /// `VarName`: the form's name in the module (empty: `MainForm`).
    #[ccl(property)]
    var_name: String,
}

// ---- TPythonScript -----------------------------------------------------------------

/// `TPythonScript`: Python kept in the form.
#[derive(Debug, ccl::Component)]
#[ccl(class = "PythonScript")]
pub struct PythonScript {
    #[ccl(base)]
    base: ComponentBase,
    /// `Script`: the code.
    #[ccl(property)]
    script: Vec<String>,
    /// `RunOnLoad`: run once Python is set up.
    #[ccl(property)]
    run_on_load: bool,
    /// `OnError`: the script raised (the args' data is the traceback).
    #[ccl(event, name = "OnError")]
    pub on_error: Event<PyIoArgs>,
}

// ---- the host: Python's calls into the program -----------------------------------

struct Host;

impl interp::Host for Host {
    fn write(&self, app: &mut App, text: &str, error: bool) {
        host_write(app, text, error);
    }

    fn readline(&self, app: &mut App, prompt: &str) -> Option<String> {
        let io = engine_io()?;
        let mut a = PyIoArgs {
            data: String::new(),
            error: false,
            handled: false,
        };
        if app.get::<PythonInputOutput>(io).is_some() {
            app.with_taken_as::<PythonInputOutput, _>(io, |app, o| {
                ccl::fire!(o.on_receive_data, app, o, &mut a)
            });
            return a.handled.then_some(a.data);
        }
        let assigned = app
            .get::<PythonGUIInputOutput>(io)
            .is_some_and(|o| o.on_receive_data.is_assigned());
        if assigned {
            app.with_taken_as::<PythonGUIInputOutput, _>(io, |app, o| {
                ccl::fire!(o.on_receive_data, app, o, &mut a)
            });
            return a.handled.then_some(a.data);
        }
        let prompt = if prompt.is_empty() {
            "Python asks for input:"
        } else {
            prompt
        };
        let mut value = String::new();
        ccl::dialogs::input_query(app, "Python", prompt, &mut value).then_some(value)
    }

    fn call(
        &self,
        app: &mut App,
        function: i64,
        args: Vec<PyValue>,
        kwargs: Vec<(String, PyValue)>,
    ) -> Result<PyValue, String> {
        let id = interp::component_from_number(function).ok_or("the function is gone")?;
        let mut a = PyCallArgs {
            args,
            kwargs,
            result: None,
            error: None,
        };
        app.with_taken_as::<PythonFunction, _>(id, |app, f| {
            ccl::fire!(f.on_execute, app, f, &mut a)
        })
        .ok_or("the function is busy")?;
        match a.error {
            Some(e) => Err(e),
            None => Ok(a.result.unwrap_or(PyValue::None)),
        }
    }

    fn var_get(&self, app: &mut App, var: i64) -> PyValue {
        let Some(id) = interp::component_from_number(var) else {
            return PyValue::None;
        };
        app.with_taken_as::<PythonRustVar, _>(id, |app, v| {
            let mut a = PyVarArgs { value: None };
            ccl::fire!(v.on_get_data, app, v, &mut a);
            a.value
                .or_else(|| v.data.clone())
                .unwrap_or_else(|| PyValue::Str(v.value.clone()))
        })
        .unwrap_or(PyValue::None)
    }

    fn var_set(&self, app: &mut App, var: i64, value: PyValue) -> Result<(), String> {
        let id = interp::component_from_number(var).ok_or("the variable is gone")?;
        app.with_taken_as::<PythonRustVar, _>(id, |app, v| {
            let mut a = PyVarArgs {
                value: Some(value.clone()),
            };
            ccl::fire!(v.on_set_data, app, v, &mut a);
            v.set_data(a.value.unwrap_or(value));
            ccl::fire!(v.on_change, app, v, &mut ());
        })
        .ok_or_else(|| "the variable is busy".to_string())
    }
}

// ---- the Rust API ---------------------------------------------------------------------

/// Loads Python through the program's first `TPythonEngine` (if no engine
/// did yet, as `AutoLoad` does).
pub fn load(app: &mut App) -> Result<(), PyError> {
    // While a load sets Python up, its code runs Python as it is.
    if READY.with(|r| r.get()) || (LOADING.with(|l| l.get()) && interp::interp().is_some()) {
        return Ok(());
    }
    let engine = all_of::<PythonEngine>(app)
        .into_iter()
        .next()
        .ok_or_else(|| PyError::new("there is no TPythonEngine"))?;
    app.with_taken_as::<PythonEngine, _>(engine, load_engine)
        .unwrap_or_else(|| Err(PyError::new("the engine is busy")))
}

fn running(app: &mut App) -> Result<Rc<interp::Interp>, PyError> {
    load(app)?;
    interp::interp().ok_or_else(|| PyError::new("Python is not loaded"))
}

/// `ExecString`: runs Python code (its traceback goes to the IO too).
pub fn exec_string(app: &mut App, code: &str) -> Result<(), PyError> {
    let it = running(app)?;
    it.exec(app, None, code, "<string>")
        .inspect_err(|e| host_error(app, e))
}

/// `exec_string` from an event of `sender`, which Python can then reach
/// too (it is out of the registry while its event runs).
pub fn exec_string_from(
    app: &mut App,
    sender: &mut dyn Component,
    code: &str,
) -> Result<(), PyError> {
    let it = running(app)?;
    it.exec(app, Some(sender), code, "<string>")
        .inspect_err(|e| host_error(app, e))
}

/// `EvalString`: the value of a Python expression.
pub fn eval_string(app: &mut App, expr: &str) -> Result<PyValue, PyError> {
    let it = running(app)?;
    it.eval(app, None, expr).inspect_err(|e| host_error(app, e))
}

/// `eval_string` from an event of `sender`.
pub fn eval_string_from(
    app: &mut App,
    sender: &mut dyn Component,
    expr: &str,
) -> Result<PyValue, PyError> {
    let it = running(app)?;
    it.eval(app, Some(sender), expr)
        .inspect_err(|e| host_error(app, e))
}

/// `TPythonScript.Execute`: runs the script (its `OnError` hears an
/// exception).
pub fn run_script(app: &mut App, script: impl Into<ComponentId>) -> Result<(), PyError> {
    let id = script.into();
    let code = app
        .get::<PythonScript>(id)
        .map(|s| s.script.join("\n"))
        .ok_or_else(|| PyError::new("not a TPythonScript"))?;
    let name = app
        .get_dyn(id)
        .map(|c| format!("<{}>", c.name()))
        .unwrap_or_default();
    let it = running(app)?;
    let r = it.exec(app, None, &code, &name);
    if let Err(e) = &r {
        host_error(app, e);
        let mut a = PyIoArgs {
            data: e.traceback.clone(),
            error: true,
            handled: false,
        };
        app.with_taken_as::<PythonScript, _>(id, |app, s| ccl::fire!(s.on_error, app, s, &mut a));
    }
    r
}

/// `sys.version` of the running Python (empty when none runs).
pub fn version() -> String {
    interp::interp()
        .map(|i| i.version.borrow().clone())
        .unwrap_or_default()
}

/// The Python library loaded (`None`: none yet).
pub fn library() -> Option<std::path::PathBuf> {
    interp::interp().map(|i| i.api.path.clone())
}

/// Writes to the engine's IO, as Python's `print` would.
pub fn write(app: &mut App, text: &str) {
    host_write(app, text, false);
}

/// The package's classes (Final Forge and programs register them).
pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register::<PythonEngine>();
    classes.register::<PythonInputOutput>();
    classes.register::<PythonGUIInputOutput>();
    classes.register::<PythonModule>();
    classes.register::<PythonFunction>();
    classes.register::<PythonRustVar>();
    classes.register::<PyRustWrapper>();
    classes.register::<PythonScript>();
    // The handlers Final Forge writes for their events get these.
    ccl::event::register_args_type::<PyIoArgs>("python4rust::PyIoArgs");
    ccl::event::register_args_type::<PyCallArgs>("python4rust::PyCallArgs");
    ccl::event::register_args_type::<PyVarArgs>("python4rust::PyVarArgs");
    ccl::event::register_args_type::<PyPathArgs>("python4rust::PyPathArgs");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_names_are_checked() {
        for ok in ["add", "_x1", "Größe"] {
            assert!(is_py_identifier(ok), "{ok}");
        }
        for bad in ["", "a b", "1a", "class", "a-b"] {
            assert!(!is_py_identifier(bad), "{bad}");
        }
    }

    #[test]
    fn output_splits_into_lines_and_keeps_the_rest() {
        let mut p = String::new();
        assert_eq!(split_lines(&mut p, "a\nb", 256), vec!["a"]);
        assert_eq!(split_lines(&mut p, "c\r\n", 256), vec!["bc"]);
        assert_eq!(split_lines(&mut p, "abcdef\n", 4), vec!["abcd", "ef"]);
        assert!(p.is_empty());
    }

    #[test]
    fn a_failed_load_fires_on_load_error() {
        // EXT-12
        use ccl::widgetsets::text::TextWidgetset;
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        register_classes(&mut app.classes);
        let form = app.create_form::<Form>();
        let engine = app.create_named::<PythonEngine>(Some(form.id()), "PythonEngine1");
        app[engine].dll_path = "/nonexistent-python4rust-folder".into();
        app[engine].dll_name = "nope.dll".into();
        app[engine].python_executable = "/nonexistent/python".into();
        let seen = Rc::new(std::cell::RefCell::new(String::new()));
        let s2 = seen.clone();
        app[engine]
            .on_load_error
            .set(move |_, _, a: &mut PyLoadErrorArgs| *s2.borrow_mut() = a.message.clone());
        let r = load(&mut app);
        if interp::interp().is_some() {
            // A system Python was found through the bare-name fallback.
            return;
        }
        assert!(r.is_err());
        assert!(
            seen.borrow().contains("no Python library loaded"),
            "{}",
            seen.borrow()
        );
        assert!(app[engine].last_error.contains("no Python library loaded"));
    }
}
