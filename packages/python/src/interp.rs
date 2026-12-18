//! The embedded interpreter: one per process (CPython is), started by the
//! first `TPythonEngine` that loads, kept until the program ends.  Code
//! runs on the UI thread holding the GIL; Python threads run between.
//!
//! While Python runs, the [`App`] it was called with is reachable from
//! the native functions (the `_python4rust` module) through a context
//! stack, so Python can read and set the form's properties and call back
//! into Rust handlers, which may run Python again.

use std::cell::RefCell;
use std::ffi::CString;
use std::rc::Rc;

use ccl::component::{Component, ComponentId};
use ccl::prelude::App;

use crate::ffi::{self, Api, PyMethodDef, PyObj};

/// A Python value, as Rust sees it.
#[derive(Clone, Debug, PartialEq)]
pub enum PyValue {
    None,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    List(Vec<PyValue>),
    Dict(Vec<(String, PyValue)>),
    /// A component of the form (a wrapped one, in Python).
    Component(ComponentId),
    /// Anything else: its `repr`.
    Other(String),
}

impl PyValue {
    /// The value as text (`str()` of it, more or less).
    pub fn text(&self) -> String {
        match self {
            PyValue::None => "None".into(),
            PyValue::Bool(b) => {
                if *b {
                    "True".into()
                } else {
                    "False".into()
                }
            }
            PyValue::Int(i) => i.to_string(),
            PyValue::Float(f) => f.to_string(),
            PyValue::Str(s) | PyValue::Other(s) => s.clone(),
            PyValue::List(l) => format!(
                "[{}]",
                l.iter().map(PyValue::repr).collect::<Vec<_>>().join(", ")
            ),
            PyValue::Dict(d) => format!(
                "{{{}}}",
                d.iter()
                    .map(|(k, v)| format!("{k:?}: {}", v.repr()))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            PyValue::Component(id) => format!("<component {id:?}>"),
        }
    }
    fn repr(&self) -> String {
        match self {
            PyValue::Str(s) => format!("{s:?}"),
            v => v.text(),
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            PyValue::Int(i) => Some(*i),
            PyValue::Bool(b) => Some(*b as i64),
            PyValue::Float(f) => Some(*f as i64),
            PyValue::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            PyValue::Int(i) => Some(*i as f64),
            PyValue::Float(f) => Some(*f),
            PyValue::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
    pub fn type_name(&self) -> &'static str {
        match self {
            PyValue::None => "NoneType",
            PyValue::Bool(_) => "bool",
            PyValue::Int(_) => "int",
            PyValue::Float(_) => "float",
            PyValue::Str(_) => "str",
            PyValue::List(_) => "list",
            PyValue::Dict(_) => "dict",
            PyValue::Component(_) => "Component",
            PyValue::Other(_) => "object",
        }
    }
}

impl From<&str> for PyValue {
    fn from(s: &str) -> Self {
        PyValue::Str(s.into())
    }
}
impl From<String> for PyValue {
    fn from(s: String) -> Self {
        PyValue::Str(s)
    }
}
impl From<i64> for PyValue {
    fn from(i: i64) -> Self {
        PyValue::Int(i)
    }
}
impl From<f64> for PyValue {
    fn from(f: f64) -> Self {
        PyValue::Float(f)
    }
}
impl From<bool> for PyValue {
    fn from(b: bool) -> Self {
        PyValue::Bool(b)
    }
}

/// A Python exception, as Rust sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct PyError {
    /// `ZeroDivisionError`.
    pub kind: String,
    pub message: String,
    /// The traceback, as Python prints it.
    pub traceback: String,
}

impl std::fmt::Display for PyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.kind.is_empty() {
            write!(f, "{}", self.message)
        } else {
            write!(f, "{}: {}", self.kind, self.message)
        }
    }
}

impl std::error::Error for PyError {}

impl PyError {
    pub fn new(message: impl Into<String>) -> Self {
        PyError {
            kind: String::new(),
            message: message.into(),
            traceback: String::new(),
        }
    }
}

/// What Python's callbacks reach while code runs.
pub(crate) struct Ctx {
    pub app: *mut App,
    /// The component whose event is running (taken out of the registry
    /// meanwhile): Python still reaches it through this.
    pub sender: Option<(ComponentId, *mut dyn Component)>,
}

/// The native side: callbacks Python makes into the program.
pub(crate) trait Host {
    fn write(&self, app: &mut App, text: &str, error: bool);
    fn readline(&self, app: &mut App, prompt: &str) -> Option<String>;
    fn call(
        &self,
        app: &mut App,
        function: i64,
        args: Vec<PyValue>,
        kwargs: Vec<(String, PyValue)>,
    ) -> Result<PyValue, String>;
    fn var_get(&self, app: &mut App, var: i64) -> PyValue;
    fn var_set(&self, app: &mut App, var: i64, value: PyValue) -> Result<(), String>;
}

thread_local! {
    static INTERP: RefCell<Option<Rc<Interp>>> = const { RefCell::new(None) };
    static CTX: RefCell<Vec<Ctx>> = const { RefCell::new(Vec::new()) };
    static HOST: RefCell<Option<Rc<dyn Host>>> = const { RefCell::new(None) };
    /// The number of the next Python callable bound to an event.
    static NEXT_CALLABLE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn set_host(h: Rc<dyn Host>) {
    HOST.with(|c| *c.borrow_mut() = Some(h));
}

fn host() -> Option<Rc<dyn Host>> {
    HOST.with(|c| c.borrow().clone())
}

/// `PyErr_SetString` and `RuntimeError` of the Python started first,
/// process-wide: a native function called where no interpreter is
/// registered still raises (see `raise_unbound`).  Valid for good: the
/// library is never unloaded.
static RAISE: std::sync::OnceLock<(unsafe extern "C" fn(PyObj, *const std::ffi::c_char), usize)> =
    std::sync::OnceLock::new();

/// The running interpreter, if one was started.
pub fn interp() -> Option<Rc<Interp>> {
    INTERP.with(|i| i.borrow().clone())
}

/// The started interpreter.
pub struct Interp {
    pub api: Api,
    /// `sys.version`.
    pub version: RefCell<String>,
    main_dict: PyObj,
    native: PyObj,
}

/// Holds the GIL while alive.
struct Gil<'a>(&'a Api, i32);
impl<'a> Gil<'a> {
    fn new(api: &'a Api) -> Self {
        Gil(api, unsafe { (api.PyGILState_Ensure)() })
    }
}
impl Drop for Gil<'_> {
    fn drop(&mut self) {
        unsafe { (self.0.PyGILState_Release)(self.1) }
    }
}

/// Starts Python from the first library of `candidates` that loads (or
/// returns the one running).  `init` is Python run once, after the
/// bootstrap.
pub fn start(candidates: &[std::path::PathBuf]) -> Result<Rc<Interp>, String> {
    if let Some(i) = interp() {
        return Ok(i);
    }
    let mut errors = Vec::new();
    let api = candidates.iter().find_map(|p| match Api::load(p) {
        Ok(a) => Some(a),
        Err(e) => {
            errors.push(e);
            None
        }
    });
    let Some(api) = api else {
        let last = errors.last().cloned().unwrap_or_default();
        let hint = if cfg!(windows) && last.contains("lacks") {
            " (python3XY.dll was not found next to python3.dll)"
        } else {
            ""
        };
        return Err(format!(
            "no Python library loaded (Python 3.10 or newer is needed; set the engine's DllPath, or install Python): {last}{hint}"
        ));
    };
    unsafe {
        if (api.Py_IsInitialized)() == 0 {
            (api.Py_InitializeEx)(0);
            // The GIL is taken when code runs (Python threads run between).
            (api.PyEval_SaveThread)();
        }
    }
    let _ = RAISE.set((api.PyErr_SetString, api.exc_runtime as usize));
    let made = {
        let _gil = Gil::new(&api);
        unsafe {
            let main = (api.PyImport_AddModule)(c"__main__".as_ptr());
            let main_dict = (api.PyModule_GetDict)(main);
            make_native_module(&api).map(|native| (main_dict, native))
        }
    };
    let (main_dict, native) = match made {
        Ok(m) => m,
        Err(e) => {
            // Python is initialized: its library stays loaded (unloading
            // it would leave Python's threads and hooks in freed code).
            std::mem::forget(api);
            return Err(e);
        }
    };
    let interp = Interp {
        version: RefCell::new(String::new()),
        main_dict,
        native,
        api,
    };
    let interp = Rc::new(interp);
    INTERP.with(|i| *i.borrow_mut() = Some(interp.clone()));
    // The helper classes (components, variables, the redirected streams).
    let r = unsafe { interp.run_raw(BOOTSTRAP, ffi::FILE_INPUT, "<python4rust>") };
    if let Err(e) = r {
        INTERP.with(|i| *i.borrow_mut() = None);
        // Kept loaded, as above (the next load tries the bootstrap again).
        std::mem::forget(interp);
        return Err(format!("the bootstrap failed: {e}\n{}", e.traceback));
    }
    *interp.version.borrow_mut() = interp
        .eval_plain("__import__('sys').version")
        .map(|v| v.text())
        .unwrap_or_default();
    Ok(interp)
}

impl Interp {
    /// Runs `code` (`FILE_INPUT`) or evaluates it (`EVAL_INPUT`) in
    /// `__main__`, with the GIL held.
    unsafe fn run_raw(&self, code: &str, mode: i32, file: &str) -> Result<PyValue, PyError> {
        let api = &self.api;
        let _gil = Gil::new(api);
        let src = CString::new(code.replace("\r\n", "\n"))
            .map_err(|_| PyError::new("the code holds a NUL character"))?;
        let name = CString::new(file).unwrap_or_default();
        unsafe {
            let compiled = (api.Py_CompileString)(src.as_ptr(), name.as_ptr(), mode);
            if compiled.is_null() {
                return Err(self.fetch_error());
            }
            let r = (api.PyEval_EvalCode)(compiled, self.main_dict, self.main_dict);
            (api.Py_DecRef)(compiled);
            if r.is_null() {
                return Err(self.fetch_error());
            }
            let v = self.to_value(r);
            (api.Py_DecRef)(r);
            Ok(v)
        }
    }

    /// Writes what Python threads printed meanwhile (EXT-11); the GIL is
    /// taken here.  Errors are dropped: output is not worth a failure.
    unsafe fn flush_io(&self) {
        let api = &self.api;
        let _gil = Gil::new(api);
        unsafe {
            let f = (api.PyObject_GetAttrString)(self.native, c"flush_io".as_ptr());
            if f.is_null() {
                (api.PyErr_Clear)();
                return;
            }
            let args = (api.PyTuple_New)(0);
            let r = (api.PyObject_CallObject)(f, args);
            (api.Py_DecRef)(args);
            (api.Py_DecRef)(f);
            if r.is_null() {
                (api.PyErr_Clear)();
            } else {
                (api.Py_DecRef)(r);
            }
        }
    }

    fn eval_plain(&self, expr: &str) -> Result<PyValue, PyError> {
        unsafe { self.run_raw(expr, ffi::EVAL_INPUT, "<eval>") }
    }

    /// Runs `code` with `app` reachable from Python (`sender`: the
    /// component whose event runs, taken out of the registry).
    pub fn exec(
        &self,
        app: &mut App,
        sender: Option<&mut dyn Component>,
        code: &str,
        file: &str,
    ) -> Result<(), PyError> {
        with_ctx(app, sender, || unsafe {
            let r = self.run_raw(code, ffi::FILE_INPUT, file);
            self.flush_io();
            r
        })
        .map(|_| ())
    }

    /// Evaluates an expression.
    pub fn eval(
        &self,
        app: &mut App,
        sender: Option<&mut dyn Component>,
        expr: &str,
    ) -> Result<PyValue, PyError> {
        with_ctx(app, sender, || unsafe {
            let r = self.run_raw(expr, ffi::EVAL_INPUT, "<eval>");
            self.flush_io();
            r
        })
    }

    /// The pending exception as a [`PyError`] (and clears it).
    unsafe fn fetch_error(&self) -> PyError {
        let api = &self.api;
        unsafe {
            let (mut t, mut v, mut tb) = (
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            (api.PyErr_Fetch)(&mut t, &mut v, &mut tb);
            if t.is_null() {
                return PyError::new("unknown Python error");
            }
            (api.PyErr_NormalizeException)(&mut t, &mut v, &mut tb);
            let kind = {
                let n = (api.PyObject_GetAttrString)(t, c"__name__".as_ptr());
                let s = api.text(n).unwrap_or_default();
                if !n.is_null() {
                    (api.Py_DecRef)(n);
                }
                s
            };
            let message = if v.is_null() {
                String::new()
            } else {
                api.to_text(v)
            };
            // traceback.format_exception(t, v, tb)
            let mut traceback = String::new();
            let m = (api.PyImport_ImportModule)(c"traceback".as_ptr());
            if !m.is_null() {
                let f = (api.PyObject_GetAttrString)(m, c"format_exception".as_ptr());
                if !f.is_null() {
                    let args = (api.PyTuple_New)(3);
                    for (i, o) in [t, v, tb].into_iter().enumerate() {
                        let o = if o.is_null() { api.none } else { o };
                        (api.Py_IncRef)(o);
                        (api.PyTuple_SetItem)(args, i as isize, o);
                    }
                    let lines = (api.PyObject_CallObject)(f, args);
                    (api.Py_DecRef)(args);
                    if !lines.is_null() {
                        for i in 0..(api.PyList_Size)(lines) {
                            traceback.push_str(
                                &api.text((api.PyList_GetItem)(lines, i)).unwrap_or_default(),
                            );
                        }
                        (api.Py_DecRef)(lines);
                    }
                    (api.Py_DecRef)(f);
                }
                (api.Py_DecRef)(m);
            }
            (api.PyErr_Clear)();
            for o in [t, v, tb] {
                if !o.is_null() {
                    (api.Py_DecRef)(o);
                }
            }
            PyError {
                kind,
                message,
                traceback,
            }
        }
    }

    /// A Python object as a [`PyValue`] (borrowed reference).
    pub(crate) unsafe fn to_value(&self, o: PyObj) -> PyValue {
        unsafe { self.to_value_at(o, 0) }
    }

    /// [`to_value`](Self::to_value) at nesting `depth`: deeper containers
    /// (a list holding itself) are their `repr`, not endless recursion.
    unsafe fn to_value_at(&self, o: PyObj, depth: usize) -> PyValue {
        const MAX_DEPTH: usize = 64;
        let api = &self.api;
        unsafe {
            if o.is_null() || o == api.none {
                return PyValue::None;
            }
            if api.is(o, api.type_bool) {
                return PyValue::Bool((api.PyObject_IsTrue)(o) == 1);
            }
            if api.is(o, api.type_long) {
                let i = (api.PyLong_AsLongLong)(o);
                if !(api.PyErr_Occurred)().is_null() {
                    (api.PyErr_Clear)();
                    return PyValue::Other(api.to_text(o));
                }
                return PyValue::Int(i);
            }
            if api.is(o, api.type_float) {
                return PyValue::Float((api.PyFloat_AsDouble)(o));
            }
            if let Some(s) = api.text(o) {
                return PyValue::Str(s);
            }
            if depth < MAX_DEPTH {
                if api.is(o, api.type_list) {
                    return PyValue::List(
                        (0..(api.PyList_Size)(o))
                            .map(|i| self.to_value_at((api.PyList_GetItem)(o, i), depth + 1))
                            .collect(),
                    );
                }
                if api.is(o, api.type_tuple) {
                    return PyValue::List(
                        (0..(api.PyTuple_Size)(o))
                            .map(|i| self.to_value_at((api.PyTuple_GetItem)(o, i), depth + 1))
                            .collect(),
                    );
                }
                if api.is(o, api.type_dict) {
                    let mut out = Vec::new();
                    let (mut pos, mut k, mut v) =
                        (0isize, std::ptr::null_mut(), std::ptr::null_mut());
                    while (api.PyDict_Next)(o, &mut pos, &mut k, &mut v) != 0 {
                        out.push((api.to_text(k), self.to_value_at(v, depth + 1)));
                    }
                    return PyValue::Dict(out);
                }
            }
            // A wrapped component: its `_id`.
            let id = (api.PyObject_GetAttrString)(o, c"_ccl_id".as_ptr());
            if !id.is_null() {
                let n = (api.PyLong_AsLongLong)(id);
                (api.Py_DecRef)(id);
                if (api.PyErr_Occurred)().is_null()
                    && let Some(c) = component_from_number(n)
                {
                    return PyValue::Component(c);
                }
            }
            (api.PyErr_Clear)();
            let r = (api.PyObject_Repr)(o);
            let t = api.text(r).unwrap_or_default();
            if !r.is_null() {
                (api.Py_DecRef)(r);
            }
            PyValue::Other(t)
        }
    }

    /// A [`PyValue`] as a new Python object.
    pub(crate) unsafe fn value_to_py(&self, v: &PyValue) -> PyObj {
        let api = &self.api;
        unsafe {
            match v {
                PyValue::None | PyValue::Other(_) => api.new_none(),
                PyValue::Bool(b) => (api.PyBool_FromLong)(*b as _),
                PyValue::Int(i) => (api.PyLong_FromLongLong)(*i),
                PyValue::Float(f) => (api.PyFloat_FromDouble)(*f),
                PyValue::Str(s) => api.str(s),
                PyValue::List(l) => {
                    let list = (api.PyList_New)(0);
                    for x in l {
                        let o = self.value_to_py(x);
                        (api.PyList_Append)(list, o);
                        (api.Py_DecRef)(o);
                    }
                    list
                }
                PyValue::Dict(d) => {
                    let dict = (api.PyDict_New)();
                    for (k, x) in d {
                        let o = self.value_to_py(x);
                        let key = CString::new(k.as_str()).unwrap_or_default();
                        (api.PyDict_SetItemString)(dict, key.as_ptr(), o);
                        (api.Py_DecRef)(o);
                    }
                    dict
                }
                // `_python4rust.Component(n)`.
                PyValue::Component(c) => {
                    let class = (api.PyObject_GetAttrString)(self.native, c"Component".as_ptr());
                    if class.is_null() {
                        (api.PyErr_Clear)();
                        return api.new_none();
                    }
                    let args = (api.PyTuple_New)(1);
                    (api.PyTuple_SetItem)(args, 0, (api.PyLong_FromLongLong)(component_number(*c)));
                    let o = (api.PyObject_CallObject)(class, args);
                    (api.Py_DecRef)(args);
                    (api.Py_DecRef)(class);
                    if o.is_null() {
                        (api.PyErr_Clear)();
                        return api.new_none();
                    }
                    o
                }
            }
        }
    }

    /// Makes (or finds) module `name` (`import name` works): new module
    /// objects are registered in `sys.modules`.
    pub fn module(&self, name: &str, doc: &str) -> Result<(), PyError> {
        let (name, doc) = (py_str(name), py_str(doc));
        let code = format!(
            "import sys, types\nif {name} not in sys.modules:\n    sys.modules[{name}] = types.ModuleType({name}, {doc})\n"
        );
        unsafe { self.run_raw(&code, ffi::FILE_INPUT, "<module>") }.map(|_| ())
    }

    /// Sets `module.attr` to `value` (the module made by [`module`]).
    pub fn set_module_attr(
        &self,
        module: &str,
        attr: &str,
        value: &PyValue,
    ) -> Result<(), PyError> {
        let api = &self.api;
        let _gil = Gil::new(api);
        unsafe {
            let mods = (api.PyImport_GetModuleDict)();
            let m_name = CString::new(module).unwrap_or_default();
            let m = (api.PyDict_GetItemString)(mods, m_name.as_ptr());
            if m.is_null() {
                return Err(PyError::new(format!("no module {module}")));
            }
            let o = self.value_to_py(value);
            let a = CString::new(attr).unwrap_or_default();
            let r = (api.PyObject_SetAttrString)(m, a.as_ptr(), o);
            (api.Py_DecRef)(o);
            if r != 0 {
                Err(self.fetch_error())
            } else {
                Ok(())
            }
        }
    }

    /// Runs helper code inside module `module` (its functions and
    /// variables are defined this way).
    pub fn run_in_module(&self, module: &str, code: &str) -> Result<(), PyError> {
        let wrapped = format!(
            "import sys as _s\nexec({}, _s.modules[{}].__dict__)\ndel _s\n",
            py_str(code),
            py_str(module)
        );
        unsafe { self.run_raw(&wrapped, ffi::FILE_INPUT, "<module code>") }.map(|_| ())
    }

    /// Calls Python callable `bound` (bound to an event):
    /// `f(Sender, *plain, *VarParameters)`; the var arguments' values after
    /// the call.
    pub(crate) fn call_bound(
        &self,
        app: &mut App,
        sender: &mut dyn Component,
        bound: &Bound,
        plain: &[PyValue],
        var: &[PyValue],
    ) -> Result<Vec<PyValue>, PyError> {
        let f = bound.f;
        let sender_value = PyValue::Component(sender.base().id());
        with_ctx(app, Some(sender), || unsafe {
            let api = &self.api;
            let _gil = Gil::new(api);
            let helper = (api.PyObject_GetAttrString)(self.native, c"call_handler".as_ptr());
            if helper.is_null() {
                return Err(self.fetch_error());
            }
            let tuple = (api.PyTuple_New)(4);
            (api.Py_IncRef)(f);
            (api.PyTuple_SetItem)(tuple, 0, f);
            (api.PyTuple_SetItem)(tuple, 1, self.value_to_py(&sender_value));
            (api.PyTuple_SetItem)(tuple, 2, self.value_to_py(&PyValue::List(plain.to_vec())));
            (api.PyTuple_SetItem)(tuple, 3, self.value_to_py(&PyValue::List(var.to_vec())));
            let r = (api.PyObject_CallObject)(helper, tuple);
            (api.Py_DecRef)(tuple);
            (api.Py_DecRef)(helper);
            if r.is_null() {
                return Err(self.fetch_error());
            }
            let v = self.to_value(r);
            (api.Py_DecRef)(r);
            self.flush_io();
            Ok(match v {
                PyValue::List(l) => l,
                _ => Vec::new(),
            })
        })
    }
}

/// `s` as a Python string literal (Rust's `{:?}` is not one: it writes
/// `\u{1b}`, and escapes combining marks so).
pub(crate) fn py_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\U{:08x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Runs `f` with `app` (and `sender`) reachable from Python's callbacks.
fn with_ctx<R>(app: &mut App, sender: Option<&mut dyn Component>, f: impl FnOnce() -> R) -> R {
    let sender = sender.map(|s| (s.base().id(), s as *mut dyn Component));
    // The App stays borrowed by our caller; Python's callbacks use it only
    // through this pointer, while the caller waits for Python.
    CTX.with(|c| {
        c.borrow_mut().push(Ctx {
            app: app as *mut App,
            sender,
        })
    });
    // Popped on a panic too: no stale App pointer stays on the stack.
    struct Pop;
    impl Drop for Pop {
        fn drop(&mut self) {
            CTX.with(|c| c.borrow_mut().pop());
        }
    }
    let _pop = Pop;
    f()
}

/// The App of the innermost Python call (and the component of the event
/// that runs, if any).
pub(crate) fn with_app<R>(
    f: impl FnOnce(&mut App, Option<(ComponentId, *mut dyn Component)>) -> R,
) -> Option<R> {
    let (app, sender) = CTX.with(|c| c.borrow().last().map(|x| (x.app, x.sender)))?;
    // SAFETY: the pointer is the `&mut App` of a call that is waiting for
    // Python to return (see `with_ctx`), and this is its thread.
    Some(f(unsafe { &mut *app }, sender))
}

// ---- component numbers -------------------------------------------------------

thread_local! {
    /// The components by number, and their numbers.
    static IDS: RefCell<(Vec<ComponentId>, std::collections::HashMap<ComponentId, i64>)> = RefCell::default();
}

/// The number Python knows component `id` by.
pub(crate) fn component_number(id: ComponentId) -> i64 {
    IDS.with(|ids| {
        let mut ids = ids.borrow_mut();
        let (list, numbers) = &mut *ids;
        *numbers.entry(id).or_insert_with(|| {
            list.push(id);
            (list.len() - 1) as i64
        })
    })
}

pub(crate) fn component_from_number(n: i64) -> Option<ComponentId> {
    IDS.with(|ids| {
        usize::try_from(n)
            .ok()
            .and_then(|i| ids.borrow().0.get(i).copied())
    })
}

/// A Python callable bound to an event: a reference kept while the
/// handlers holding this live, released when the last goes (the event is
/// re-bound or cleared, or its component destroyed).
pub(crate) struct Bound {
    f: PyObj,
    /// Its number (the handler's name).
    pub n: usize,
}

impl Drop for Bound {
    fn drop(&mut self) {
        // No interpreter (the thread is ending): nothing to release into.
        if let Some(i) = INTERP.try_with(|i| i.borrow().clone()).ok().flatten() {
            let _gil = Gil::new(&i.api);
            unsafe { (i.api.Py_DecRef)(self.f) };
        }
    }
}

/// Keeps a Python callable (bound to an event).
pub(crate) unsafe fn keep_callable(api: &Api, f: PyObj) -> Rc<Bound> {
    unsafe { (api.Py_IncRef)(f) };
    let n = NEXT_CALLABLE.with(|c| c.replace(c.get() + 1));
    Rc::new(Bound { f, n })
}

// ---- the native module ---------------------------------------------------------

/// The arguments of a native call as values.
unsafe fn args_of(interp: &Interp, args: PyObj) -> Vec<PyValue> {
    let api = &interp.api;
    unsafe {
        (0..(api.PyTuple_Size)(args))
            .map(|i| interp.to_value((api.PyTuple_GetItem)(args, i)))
            .collect()
    }
}

/// Raises `RuntimeError(message)` and returns NULL.
unsafe fn raise(api: &Api, message: &str) -> PyObj {
    let m = CString::new(message.replace('\0', " ")).unwrap_or_default();
    unsafe { (api.PyErr_SetString)(api.exc_runtime, m.as_ptr()) };
    std::ptr::null_mut()
}

/// Raises `RuntimeError` for a native function called with no interpreter
/// on this thread (a Python thread the script started, or this thread
/// ending), and returns NULL.  Python holds the GIL while it calls one, and
/// `RAISE` is set before any can be called, so the exception always lands.
unsafe fn raise_unbound() -> PyObj {
    if let Some(&(set, exc)) = RAISE.get() {
        unsafe {
            set(
                exc as PyObj,
                c"the program can be used only from the thread that started Python".as_ptr(),
            )
        };
    }
    std::ptr::null_mut()
}

/// A native function: `f` gets the interpreter and the arguments, and
/// gives a value or an error message.
macro_rules! native {
    ($name:ident, |$interp:ident, $args:ident, $raw:ident| $body:expr) => {
        unsafe extern "C" fn $name(_self: PyObj, $raw: PyObj) -> PyObj {
            // `try_with`: the thread may be ending (a panic here would abort).
            let Some($interp) = INTERP.try_with(|i| i.borrow().clone()).ok().flatten() else {
                return unsafe { raise_unbound() };
            };
            let $args = unsafe { args_of(&$interp, $raw) };
            // A panic must not unwind into Python (it would abort): it
            // becomes a RuntimeError.
            let r: Result<PyValue, String> = std::panic::catch_unwind(
                std::panic::AssertUnwindSafe(|| -> Result<PyValue, String> { $body }),
            )
            .unwrap_or_else(|p| {
                let what = p
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| p.downcast_ref::<String>().cloned())
                    .unwrap_or_default();
                Err(format!("the program panicked: {what}"))
            });
            match r {
                Ok(v) => unsafe { $interp.value_to_py(&v) },
                Err(e) => unsafe { raise(&$interp.api, &e) },
            }
        }
    };
}

fn arg_i64(a: &[PyValue], i: usize) -> Result<i64, String> {
    a.get(i)
        .and_then(PyValue::as_i64)
        .ok_or_else(|| format!("argument {} must be a number", i + 1))
}
fn arg_str(a: &[PyValue], i: usize) -> Result<String, String> {
    match a.get(i) {
        Some(PyValue::Str(s)) => Ok(s.clone()),
        Some(v) => Ok(v.text()),
        None => Err(format!("argument {} is missing", i + 1)),
    }
}

native!(n_write, |it, a, _r| {
    let text = arg_str(&a, 0)?;
    let error = matches!(a.get(1), Some(PyValue::Bool(true)));
    if let Some(h) = host() {
        with_app(|app, _| h.write(app, &text, error));
    }
    Ok(PyValue::None)
});

native!(n_readline, |it, a, _r| {
    let prompt = arg_str(&a, 0).unwrap_or_default();
    let line = host().and_then(|h| with_app(|app, _| h.readline(app, &prompt)).flatten());
    Ok(PyValue::Str(
        line.map(|l| format!("{l}\n")).unwrap_or_default(),
    ))
});

native!(n_call, |it, a, _r| {
    let f = arg_i64(&a, 0)?;
    let args = match a.get(1) {
        Some(PyValue::List(l)) => l.clone(),
        _ => Vec::new(),
    };
    let kwargs = match a.get(2) {
        Some(PyValue::Dict(d)) => d.clone(),
        _ => Vec::new(),
    };
    let h = host().ok_or("no host")?;
    with_app(|app, _| h.call(app, f, args, kwargs)).ok_or("Python4Rust is not running code now")?
});

native!(n_var_get, |it, a, _r| {
    let v = arg_i64(&a, 0)?;
    let h = host().ok_or("no host")?;
    with_app(|app, _| h.var_get(app, v)).ok_or_else(|| "no program".to_string())
});

native!(n_var_set, |it, a, _r| {
    let v = arg_i64(&a, 0)?;
    let value = a.get(1).cloned().unwrap_or(PyValue::None);
    let h = host().ok_or("no host")?;
    with_app(|app, _| h.var_set(app, v, value)).ok_or("no program")??;
    Ok(PyValue::None)
});

native!(n_get, |it, a, _r| {
    let (c, name) = (comp(&a)?, arg_str(&a, 1)?);
    with_app(|app, s| crate::wrap::get(app, s, c, &name)).ok_or("no program")?
});

native!(n_set, |it, a, raw| {
    let (c, name) = (comp(&a)?, arg_str(&a, 1)?);
    // A callable goes to an event (kept on the Python side's word).
    // Only when there is one: `PyTuple_GetItem` out of range leaves an IndexError set, and a value returned
    // with an exception pending is Python's SystemError.
    let value_obj = if a.len() > 2 {
        unsafe { (it.api.PyTuple_GetItem)(raw, 2) }
    } else {
        std::ptr::null_mut()
    };
    if !value_obj.is_null()
        && unsafe { (it.api.PyCallable_Check)(value_obj) } == 1
        && !matches!(a.get(2), Some(PyValue::Component(_)))
    {
        let f = unsafe { keep_callable(&it.api, value_obj) };
        with_app(|app, s| crate::wrap::bind(app, s, c, &name, f)).ok_or("no program")??;
        return Ok(PyValue::None);
    }
    let value = a.get(2).cloned().unwrap_or(PyValue::None);
    with_app(|app, s| crate::wrap::set(app, s, c, &name, value)).ok_or("no program")??;
    Ok(PyValue::None)
});

native!(n_props, |it, a, _r| {
    let c = comp(&a)?;
    with_app(|app, s| crate::wrap::props(app, s, c)).ok_or_else(|| "no program".to_string())
});

native!(n_children, |it, a, _r| {
    let c = comp(&a)?;
    with_app(|app, _| crate::wrap::children(app, c)).ok_or_else(|| "no program".to_string())
});

native!(n_class, |it, a, _r| {
    let c = comp(&a)?;
    with_app(|app, s| crate::wrap::class_name(app, s, c)).ok_or_else(|| "no program".to_string())
});

native!(n_method, |it, a, _r| {
    let (c, name) = (comp(&a)?, arg_str(&a, 1)?);
    let rest = a.get(2..).map(<[PyValue]>::to_vec).unwrap_or_default();
    with_app(|app, s| crate::wrap::method(app, s, c, &name, &rest)).ok_or("no program")?
});

native!(n_create, |it, a, _r| {
    let class = arg_str(&a, 0)?;
    let name = arg_str(&a, 1).unwrap_or_default();
    let parent = match a.get(2) {
        Some(PyValue::Component(p)) => Some(*p),
        Some(PyValue::Int(n)) => component_from_number(*n),
        _ => None,
    };
    with_app(|app, _| crate::wrap::create(app, &class, &name, parent)).ok_or("no program")?
});

fn comp(a: &[PyValue]) -> Result<ComponentId, String> {
    match a.first() {
        Some(PyValue::Component(c)) => Ok(*c),
        Some(PyValue::Int(n)) => {
            component_from_number(*n).ok_or_else(|| "a component that is gone".to_string())
        }
        _ => Err("argument 1 must be a component".into()),
    }
}

/// `_python4rust`: the native functions, in `sys.modules`.
unsafe fn make_native_module(api: &Api) -> Result<PyObj, String> {
    static mut DEFS: [PyMethodDef; 12] = unsafe { std::mem::zeroed() };
    let list: [(&std::ffi::CStr, unsafe extern "C" fn(PyObj, PyObj) -> PyObj); 12] = [
        (c"write", n_write),
        (c"readline", n_readline),
        (c"call", n_call),
        (c"var_get", n_var_get),
        (c"var_set", n_var_set),
        (c"get", n_get),
        (c"set", n_set),
        (c"props", n_props),
        (c"children", n_children),
        (c"class_name", n_class),
        (c"method", n_method),
        (c"create", n_create),
    ];
    unsafe {
        let m = (api.PyModule_New)(c"_python4rust".as_ptr());
        if m.is_null() {
            return Err("could not make the _python4rust module".into());
        }
        let defs = &raw mut DEFS;
        for (i, (name, f)) in list.iter().enumerate() {
            (*defs)[i] = PyMethodDef {
                name: name.as_ptr(),
                meth: Some(*f),
                flags: ffi::METH_VARARGS,
                doc: std::ptr::null(),
            };
            let func = (api.PyCFunction_NewEx)(
                &mut (*defs)[i],
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            (api.PyObject_SetAttrString)(m, name.as_ptr(), func);
            (api.Py_DecRef)(func);
        }
        let mods = (api.PyImport_GetModuleDict)();
        (api.PyDict_SetItemString)(mods, c"_python4rust".as_ptr(), m);
        Ok(m)
    }
}

/// Run once after the interpreter starts: the classes Python sees (named
/// as Python4Delphi's WrapDelphi names them).
const BOOTSTRAP: &str = r#"
import sys, threading, _python4rust as _n

class Component:
    """A component of the program, as WrapDelphi shows a Delphi one: its
    published properties are attributes (MainForm.Edit1.Text = 'Hi'), so
    are the components it owns (MainForm.Panel1), events take Python
    callables (MainForm.Button1.OnClick = lambda Sender: print(Sender.Name)),
    and it iterates over its components."""
    __slots__ = ('_ccl_id',)
    def __init__(self, n):
        object.__setattr__(self, '_ccl_id', n)
    def __getattr__(self, name):
        if name.startswith('__'):
            raise AttributeError(name)
        return _n.get(self, name)
    def __setattr__(self, name, value):
        _n.set(self, name, value)
    def __getitem__(self, name):
        if isinstance(name, int):
            return self.Components[name]
        return _n.get(self, name)
    def __iter__(self):
        return iter(self.Components)
    def __len__(self):
        return len(self.Components)
    def __dir__(self):
        return sorted(set(list(_n.props(self)) + [c.Name for c in self.Components] + ['ClassName', 'Components', 'ComponentCount', 'Owner', 'Parent', 'SetProps', 'Free', 'Show', 'Hide', 'SetFocus', 'Invalidate', 'CreateComponent', 'InheritsFrom']))
    def __eq__(self, other):
        return isinstance(other, Component) and other._ccl_id == self._ccl_id
    def __hash__(self):
        return hash(self._ccl_id)
    def __repr__(self):
        return '<%s %s>' % (self.ClassName, _n.get(self, 'Name'))
    @property
    def ClassName(self):
        return _n.class_name(self)
    def InheritsFrom(self, class_name):
        return _n.method(self, 'inherits_from', class_name)
    @property
    def Components(self):
        """The components this one owns (a form's components)."""
        return _n.children(self)
    @property
    def ComponentCount(self):
        return len(_n.children(self))
    @property
    def Owner(self):
        return _n.method(self, 'owner')
    @property
    def Parent(self):
        return _n.method(self, 'parent')
    def SetProps(self, **props):
        """Sets several properties: Button1.SetProps(Left=10, Caption='Go')."""
        for k, v in props.items():
            setattr(self, k, v)
        return self
    def Free(self): _n.method(self, 'free')
    def Show(self): _n.method(self, 'show')
    def Hide(self): _n.method(self, 'hide')
    def SetFocus(self): _n.method(self, 'set_focus')
    def Invalidate(self): _n.method(self, 'invalidate')
    def CreateComponent(self, class_name, name='', **props):
        """A new component owned by (and, for a control, inside) this one:
        MainForm.Panel1.CreateComponent('Button', 'Go', Caption='Go')."""
        return _n.create(class_name, name, self).SetProps(**props)

class VarParameter:
    """An event's var argument (Key, CanClose): set .Value to change it."""
    def __init__(self, value):
        self.Value = value
    def __repr__(self):
        return 'VarParameter(%r)' % (self.Value,)

def _call_handler(f, sender, plain, var):
    vs = [VarParameter(v) for v in var]
    f(sender, *plain, *vs)
    return [v.Value for v in vs]

def BindMethodsToEvents(target, obj, prefix='handle_'):
    """Binds obj's methods named handle_<Component>_<Event> (Self: the
    form itself) to those events of target's components."""
    done = []
    for name in dir(obj):
        if not name.startswith(prefix):
            continue
        comp, _, event = name[len(prefix):].rpartition('_')
        c = target if comp == 'Self' else target[comp]
        setattr(c, event, getattr(obj, name))
        done.append((c, event, getattr(obj, name)))
    return done

class PythonRustVar:
    """A PythonRustVar (TPythonDelphiVar): its Value is the program's (read and set live)."""
    __slots__ = ('_v',)
    def __init__(self, n):
        object.__setattr__(self, '_v', n)
    @property
    def Value(self):
        return _n.var_get(self._v)
    @Value.setter
    def Value(self, value):
        _n.var_set(self._v, value)
    def __repr__(self):
        return repr(self.Value)
    def __str__(self):
        return str(self.Value)

class DebugOutput:
    """sys.stdout, sys.stderr and sys.stdin when RedirectIO is on."""
    encoding = 'utf-8'
    softspace = 0
    # Output of other Python threads waits here until the thread that
    # started Python runs Python again (the program is touched only there).
    _lock = threading.Lock()
    _pending = []
    _main = threading.get_ident()
    def __init__(self, error):
        self.error = error
    @staticmethod
    def _flush():
        with DebugOutput._lock:
            items = DebugOutput._pending[:]
            del DebugOutput._pending[:]
        for error, message in items:
            _n.write(message, error)
    def write(self, message):
        if threading.get_ident() == DebugOutput._main:
            DebugOutput._flush()
            _n.write(message, self.error)
        else:
            with DebugOutput._lock:
                DebugOutput._pending.append((self.error, message))
        return len(message)
    def readline(self, size=None):
        if threading.get_ident() != DebugOutput._main:
            raise RuntimeError('input() works only on the thread that started Python')
        return _n.readline('')
    def read(self, size=None):
        return self.readline(size)
    def flush(self):
        pass
    def isatty(self):
        return False

def _redirect():
    if not hasattr(sys, 'old_stdout'):
        sys.old_stdin, sys.old_stdout, sys.old_stderr = sys.stdin, sys.stdout, sys.stderr
    sys.stdout = DebugOutput(False)
    sys.stderr = DebugOutput(True)
    sys.stdin = DebugOutput(False)

for _k, _v in list(globals().items()):
    if _k in ('Component', 'VarParameter', 'BindMethodsToEvents', 'PythonRustVar', 'DebugOutput'):
        setattr(_n, _k, _v)
_n.call_handler = _call_handler
_n.flush_io = DebugOutput._flush
_n.redirect = _redirect
del _k, _v
"#;
