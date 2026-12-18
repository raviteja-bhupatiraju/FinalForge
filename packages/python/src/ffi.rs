//! The CPython C API, loaded at run time from the user's own Python (no
//! Python is bundled or linked): only the stable ABI (`python3.dll`, or
//! `libpython3.x`), so any Python 3.10+ works without a rebuild.

use std::ffi::{CString, c_char, c_int, c_long, c_void};
use std::path::{Path, PathBuf};

pub type PyObj = *mut c_void;

/// `PyMethodDef` (`ml_name`, `ml_meth`, `ml_flags`, `ml_doc`).
#[repr(C)]
pub struct PyMethodDef {
    pub name: *const c_char,
    pub meth: Option<unsafe extern "C" fn(PyObj, PyObj) -> PyObj>,
    pub flags: c_int,
    pub doc: *const c_char,
}

pub const METH_VARARGS: c_int = 0x0001;
pub const FILE_INPUT: c_int = 257;
pub const EVAL_INPUT: c_int = 258;

/// The versioned library (`python312.dll`) among `names` that the stable
/// ABI stub `python3.dll` forwards to: the one with the highest version
/// (EXT-10).
#[cfg_attr(not(windows), allow(dead_code))]
pub fn versioned_python_dll<S: AsRef<str>>(names: &[S]) -> Option<String> {
    names
        .iter()
        .filter_map(|n| {
            let n = n.as_ref();
            let lower = n.to_ascii_lowercase();
            let digits = lower.strip_prefix("python3")?.strip_suffix(".dll")?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            Some((digits.parse::<u32>().ok()?, n.to_string()))
        })
        .max_by_key(|(v, _)| *v)
        .map(|(_, n)| n)
}

/// Opens the library.  On Windows the stub `python3.dll` only forwards its
/// exports to `python3XY.dll`, which the loader looks for with the
/// process's search order, not in the stub's folder: the versioned DLL
/// beside the stub is loaded first (with its own folder searched), so the
/// forwarders resolve even when Python is not on the PATH (EXT-10; not
/// tested on Windows).
fn open_library(path: &Path) -> Result<libloading::Library, String> {
    let fail = |e: libloading::Error| format!("{}: {e}", path.display());
    #[cfg(windows)]
    if path.is_absolute() {
        use libloading::os::windows::{LOAD_WITH_ALTERED_SEARCH_PATH, Library as WinLibrary};
        let is_stub = path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("python3.dll"));
        if is_stub && let Some(dir) = path.parent() {
            let names: Vec<String> = std::fs::read_dir(dir)
                .map(|rd| {
                    rd.flatten()
                        .filter_map(|e| e.file_name().into_string().ok())
                        .collect()
                })
                .unwrap_or_default();
            if let Some(v) = versioned_python_dll(&names) {
                // SAFETY: as for the stub itself; kept loaded for good.
                if let Ok(lib) = unsafe {
                    WinLibrary::load_with_flags(dir.join(v), LOAD_WITH_ALTERED_SEARCH_PATH)
                } {
                    std::mem::forget(lib);
                }
            }
        }
        // SAFETY: loading a Python library runs its initializers.
        return unsafe { WinLibrary::load_with_flags(path, LOAD_WITH_ALTERED_SEARCH_PATH) }
            .map(Into::into)
            .map_err(fail);
    }
    // EXT-14: a bare name is never handed to the loader (its default search order includes the
    // current directory): it is looked for in the absolute entries of the PATH only.
    #[cfg(windows)]
    if !path.is_absolute() {
        let found = std::env::var_os("PATH").and_then(|p| {
            std::env::split_paths(&p)
                .filter(|d| d.is_absolute())
                .map(|d| d.join(path))
                .find(|c| c.is_file())
        });
        return match found {
            Some(abs) => open_library(&abs),
            None => Err(format!(
                "{}: not found in the folders of the PATH",
                path.display()
            )),
        };
    }
    // The C extension modules of the standard library (`_decimal`, `_contextvars`...) resolve the interpreter's
    // symbols (`PyExc_ValueError`...) from the global scope, so the library is opened RTLD_GLOBAL on Unix.
    #[cfg(unix)]
    {
        use libloading::os::unix::{Library as UnixLibrary, RTLD_GLOBAL, RTLD_NOW};
        // SAFETY: loading a Python library runs its initializers, which is what it is for.
        unsafe { UnixLibrary::open(Some(path), RTLD_NOW | RTLD_GLOBAL) }
            .map(Into::into)
            .map_err(fail)
    }
    #[cfg(not(unix))]
    // SAFETY: loading a Python library runs its initializers, which is what it is for.
    unsafe { libloading::Library::new(path) }.map_err(fail)
}

macro_rules! api {
    ($( $name:ident : fn($($arg:ty),*) $(-> $ret:ty)? ; )*) => {
        /// The functions used, looked up once.
        #[allow(non_snake_case)]
        pub struct Api {
            /// Never unloaded: CPython keeps thread-state/TLS destructors and
            /// atexit hooks pointing into its own code, so `dlclose` crashes.
            _lib: std::mem::ManuallyDrop<libloading::Library>,
            /// The library loaded.
            pub path: PathBuf,
            $( pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?, )*
            pub none: PyObj,
            pub type_long: PyObj,
            pub type_float: PyObj,
            pub type_unicode: PyObj,
            pub type_bool: PyObj,
            pub type_list: PyObj,
            pub type_tuple: PyObj,
            pub type_dict: PyObj,
            pub exc_runtime: PyObj,
        }

        impl Api {
            /// Loads the library at `path` and looks up what is needed.
            #[allow(non_snake_case)]
            pub fn load(path: &Path) -> Result<Api, String> {
                // SAFETY: loading a Python library runs its initializers,
                // which is what it is for.
                let lib = open_library(path)?;
                unsafe {
                    $( let $name = *lib.get::<unsafe extern "C" fn($($arg),*) $(-> $ret)?>(concat!(stringify!($name), "\0").as_bytes()).map_err(|e| format!("{} lacks {}: {e}", path.display(), stringify!($name)))?; )*
                    let data = |name: &str| -> Result<PyObj, String> {
                        let n = CString::new(name).unwrap();
                        lib.get::<*mut c_void>(n.as_bytes_with_nul()).map(|s| *s).map_err(|e| format!("{} lacks {name}: {e}", path.display()))
                    };
                    let none = data("_Py_NoneStruct")?;
                    let type_long = data("PyLong_Type")?;
                    let type_float = data("PyFloat_Type")?;
                    let type_unicode = data("PyUnicode_Type")?;
                    let type_bool = data("PyBool_Type")?;
                    let type_list = data("PyList_Type")?;
                    let type_tuple = data("PyTuple_Type")?;
                    let type_dict = data("PyDict_Type")?;
                    // An exception type is a pointer to the type object.
                    let exc_runtime = *(data("PyExc_RuntimeError")? as *mut PyObj);
                    Ok(Api { $( $name, )* none, type_long, type_float, type_unicode, type_bool, type_list, type_tuple, type_dict, exc_runtime, path: path.to_path_buf(), _lib: std::mem::ManuallyDrop::new(lib) })
                }
            }
        }
    };
}

api! {
    Py_InitializeEx: fn(c_int);
    Py_IsInitialized: fn() -> c_int;
    PyEval_SaveThread: fn() -> *mut c_void;
    PyGILState_Ensure: fn() -> c_int;
    PyGILState_Release: fn(c_int);
    Py_IncRef: fn(PyObj);
    Py_DecRef: fn(PyObj);
    Py_CompileString: fn(*const c_char, *const c_char, c_int) -> PyObj;
    PyEval_EvalCode: fn(PyObj, PyObj, PyObj) -> PyObj;
    PyImport_AddModule: fn(*const c_char) -> PyObj;
    PyImport_ImportModule: fn(*const c_char) -> PyObj;
    PyImport_GetModuleDict: fn() -> PyObj;
    PyModule_New: fn(*const c_char) -> PyObj;
    PyModule_GetDict: fn(PyObj) -> PyObj;
    PyDict_New: fn() -> PyObj;
    PyDict_SetItemString: fn(PyObj, *const c_char, PyObj) -> c_int;
    PyDict_GetItemString: fn(PyObj, *const c_char) -> PyObj;
    PyDict_Next: fn(PyObj, *mut isize, *mut PyObj, *mut PyObj) -> c_int;
    PyObject_GetAttrString: fn(PyObj, *const c_char) -> PyObj;
    PyObject_SetAttrString: fn(PyObj, *const c_char, PyObj) -> c_int;
    PyObject_CallObject: fn(PyObj, PyObj) -> PyObj;
    PyObject_Str: fn(PyObj) -> PyObj;
    PyObject_Repr: fn(PyObj) -> PyObj;
    PyObject_IsTrue: fn(PyObj) -> c_int;
    PyObject_IsInstance: fn(PyObj, PyObj) -> c_int;
    PyCallable_Check: fn(PyObj) -> c_int;
    PyTuple_New: fn(isize) -> PyObj;
    PyTuple_SetItem: fn(PyObj, isize, PyObj) -> c_int;
    PyTuple_Size: fn(PyObj) -> isize;
    PyTuple_GetItem: fn(PyObj, isize) -> PyObj;
    PyList_New: fn(isize) -> PyObj;
    PyList_Append: fn(PyObj, PyObj) -> c_int;
    PyList_Size: fn(PyObj) -> isize;
    PyList_GetItem: fn(PyObj, isize) -> PyObj;
    PyUnicode_FromStringAndSize: fn(*const c_char, isize) -> PyObj;
    PyUnicode_AsUTF8AndSize: fn(PyObj, *mut isize) -> *const c_char;
    PyLong_FromLongLong: fn(i64) -> PyObj;
    PyLong_AsLongLong: fn(PyObj) -> i64;
    PyFloat_FromDouble: fn(f64) -> PyObj;
    PyFloat_AsDouble: fn(PyObj) -> f64;
    PyBool_FromLong: fn(c_long) -> PyObj;
    PyErr_Occurred: fn() -> PyObj;
    PyErr_Fetch: fn(*mut PyObj, *mut PyObj, *mut PyObj);
    PyErr_NormalizeException: fn(*mut PyObj, *mut PyObj, *mut PyObj);
    PyErr_Clear: fn();
    PyErr_SetString: fn(PyObj, *const c_char);
    PyCFunction_NewEx: fn(*mut PyMethodDef, PyObj, PyObj) -> PyObj;
}

impl Api {
    /// A new Python `str`.
    pub unsafe fn str(&self, s: &str) -> PyObj {
        unsafe { (self.PyUnicode_FromStringAndSize)(s.as_ptr() as *const c_char, s.len() as isize) }
    }

    /// A `str`'s text (`None` for another type).
    pub unsafe fn text(&self, o: PyObj) -> Option<String> {
        unsafe {
            if o.is_null() {
                return None;
            }
            match (self.PyObject_IsInstance)(o, self.type_unicode) {
                1 => {}
                // -1: the check raised; not a `str`, and no error left set.
                r => {
                    if r < 0 {
                        (self.PyErr_Clear)();
                    }
                    return None;
                }
            }
            let mut n = 0isize;
            let p = (self.PyUnicode_AsUTF8AndSize)(o, &mut n);
            if p.is_null() {
                (self.PyErr_Clear)();
                return None;
            }
            Some(
                String::from_utf8_lossy(std::slice::from_raw_parts(p as *const u8, n as usize))
                    .into_owned(),
            )
        }
    }

    /// `str(o)`.
    pub unsafe fn to_text(&self, o: PyObj) -> String {
        unsafe {
            let s = (self.PyObject_Str)(o);
            if s.is_null() {
                (self.PyErr_Clear)();
                return String::new();
            }
            let t = self.text(s).unwrap_or_default();
            (self.Py_DecRef)(s);
            t
        }
    }

    /// `None`, with a new reference.
    pub unsafe fn new_none(&self) -> PyObj {
        unsafe { (self.Py_IncRef)(self.none) };
        self.none
    }

    pub unsafe fn is(&self, o: PyObj, ty: PyObj) -> bool {
        !o.is_null() && unsafe { (self.PyObject_IsInstance)(o, ty) } == 1
    }
}

/// The library file names tried, newest first.
fn library_names() -> Vec<String> {
    if cfg!(windows) {
        vec!["python3.dll".into()]
    } else if cfg!(target_os = "macos") {
        (10..=20)
            .rev()
            .map(|m| format!("libpython3.{m}.dylib"))
            .chain(["libpython3.dylib".to_string()])
            .collect()
    } else {
        (10..=20)
            .rev()
            .map(|m| format!("libpython3.{m}.so.1.0"))
            .chain((10..=20).rev().map(|m| format!("libpython3.{m}.so")))
            .chain(["libpython3.so".to_string()])
            .collect()
    }
}

/// An interpreter on the PATH (or the `py` launcher's choice): its folder
/// and `sys` paths, asked of the interpreter itself.
fn ask_interpreter(cmd: &str, args: &[&str]) -> Option<(PathBuf, String)> {
    let mut c = std::process::Command::new(cmd);
    c.args(args).arg("-c").arg("import sys, sysconfig; print(sys.executable); print(sysconfig.get_config_var('LIBDIR') or '')").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().ok().filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let mut lines = text.lines();
    let exe = PathBuf::from(lines.next()?.trim());
    Some((exe, lines.next().unwrap_or_default().trim().to_string()))
}

/// Where the Python library is: `dll_path`/`dll_name` when given (a file,
/// or a folder holding it), else beside `interpreter` (or the one on the
/// PATH, or the `py` launcher's), else the system's search.
pub fn find_library(dll_path: &str, dll_name: &str, interpreter: &str) -> Vec<PathBuf> {
    let names: Vec<String> = if dll_name.trim().is_empty() {
        library_names()
    } else {
        vec![dll_name.trim().to_string()]
    };
    let mut tries: Vec<PathBuf> = Vec::new();
    let in_dir = |dir: &Path, tries: &mut Vec<PathBuf>| {
        for n in &names {
            tries.push(dir.join(n));
        }
    };
    let p = Path::new(dll_path.trim());
    if !dll_path.trim().is_empty() {
        if p.is_file() {
            tries.push(p.to_path_buf());
        } else {
            in_dir(p, &mut tries);
        }
    }
    let mut interpreters: Vec<(PathBuf, String)> = Vec::new();
    if !interpreter.trim().is_empty() {
        interpreters.extend(ask_interpreter(interpreter.trim(), &[]));
    }
    if interpreters.is_empty() {
        interpreters.extend(
            ask_interpreter("python", &[])
                .or_else(|| ask_interpreter("python3", &[]))
                .or_else(|| {
                    if cfg!(windows) {
                        ask_interpreter("py", &["-3"])
                    } else {
                        None
                    }
                }),
        );
    }
    for (exe, libdir) in &interpreters {
        // A virtual environment's python.exe lives in Scripts; the library
        // is with the base interpreter (pyvenv.cfg's `home`).
        let dir = exe.parent().map(Path::to_path_buf).unwrap_or_default();
        if let Some(home) = dir
            .parent()
            .and_then(|d| std::fs::read_to_string(d.join("pyvenv.cfg")).ok())
            .and_then(|t| {
                t.lines().find_map(|l| {
                    l.split_once('=')
                        .filter(|(k, _)| k.trim() == "home")
                        .map(|(_, v)| PathBuf::from(v.trim()))
                })
            })
        {
            in_dir(&home, &mut tries);
        }
        in_dir(&dir, &mut tries);
        if !libdir.is_empty() {
            in_dir(Path::new(libdir), &mut tries);
        }
    }
    // Last: the bare names, for the system's library search.
    for n in &names {
        tries.push(PathBuf::from(n));
    }
    tries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_versioned_dll_beside_the_stub_is_the_highest_one() {
        // EXT-10
        let names = [
            "python3.dll",
            "python312.dll",
            "python311.dll",
            "python3_d.dll",
            "vcruntime140.dll",
            "python.exe",
        ];
        assert_eq!(
            versioned_python_dll(&names).as_deref(),
            Some("python312.dll")
        );
        assert_eq!(
            versioned_python_dll(&["python3.dll", "python3_d.dll"]),
            None
        );
    }

    /// Regression: dropping an `Api` (thread exit) must not unload libpython,
    /// which segfaulted on 3.13. Runs for every libpython3.N found (ignored: needs one installed).
    #[test]
    #[ignore = "external: libpython installed on this machine"]
    fn dropping_the_api_after_initialising_is_safe_for_every_installed_python() {
        for p in find_library("", "", "")
            .into_iter()
            .filter(|p| p.is_absolute() && p.is_file())
        {
            let p2 = p.clone();
            std::thread::spawn(move || {
                if let Ok(api) = Api::load(&p2) {
                    unsafe { (api.Py_InitializeEx)(0) };
                }
            })
            .join()
            .unwrap_or_else(|_| panic!("{}", p.display()));
        }
    }
}
