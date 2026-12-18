//! The PyO3 layer: `#[pymodule] craw_ext` is the module Python imports. Each `#[pyfunction]` converts its
//! Python arguments to Craw values, calls the Craw function of the same name that `src/craw_ext.craw`
//! registered (`registry::invoke`) and converts the result back. `Counter` is a Python class whose
//! state, a Craw dict, belongs to the Python object.
//!
//! Craw values are not `Send` (they use `Rc`), so `Counter` is `unsendable`: Python refuses to touch one
//! from a thread other than the one that made it. Module functions work on any thread; each thread
//! runs its own copy of the Craw program (see registry.rs).

use crate::registry::{self, Failure};
use crate::CrawValue;
use pyo3::exceptions::{PyRuntimeError, PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::{PyBool, PyDict, PyFloat, PyInt, PyList, PyString, PyTuple};
use pyo3::IntoPyObjectExt;
use std::cell::RefCell;
use std::rc::Rc;

// ---- Python <-> Craw values --------------------------------------------------------------------

fn craw_list(items: Vec<CrawValue>) -> CrawValue {
    CrawValue::List(Rc::new(RefCell::new(items)))
}

/// A Python number (`int` or `float`, not `bool`) as a Craw value; anything else is a `ValueError`.
fn number(item: Bound<'_, PyAny>) -> PyResult<CrawValue> {
    if item.is_instance_of::<PyBool>() {
        Err(PyValueError::new_err("expected a number, got a bool"))
    } else if item.is_instance_of::<PyInt>() {
        Ok(CrawValue::Int(item.extract()?))
    } else if item.is_instance_of::<PyFloat>() {
        Ok(CrawValue::Float(item.extract()?))
    } else {
        Err(PyValueError::new_err(format!("expected a number, got {}", item.get_type().name()?)))
    }
}

/// The bytes of a bytes-like object. The stable ABI (`abi3`) has no buffer API before Python 3.11, so this
/// asks Python: `memoryview(data).tobytes()` accepts every buffer and raises `TypeError` for anything else.
fn bytes_of(data: &Bound<'_, PyAny>) -> PyResult<Vec<u8>> {
    data.py().import("builtins")?.getattr("memoryview")?.call1((data,))?.call_method0("tobytes")?.extract()
}

fn as_i64(value: CrawValue) -> PyResult<i64> {
    match value {
        CrawValue::Int(n) => Ok(n),
        other => Err(PyRuntimeError::new_err(format!("expected an Int result, got {other:?}"))),
    }
}

/// A Craw result as a Python object: numbers, bool, str, None, list, tuple and dict convert.
fn to_py(py: Python<'_>, value: CrawValue) -> PyResult<Py<PyAny>> {
    let all = |items: Vec<CrawValue>| items.into_iter().map(|v| to_py(py, v)).collect::<PyResult<Vec<_>>>();
    match value {
        CrawValue::Int(n) => n.into_py_any(py),
        CrawValue::Float(x) => x.into_py_any(py),
        CrawValue::Bool(b) => b.into_py_any(py),
        CrawValue::String(s) => s.as_str().into_py_any(py),
        CrawValue::None => Ok(py.None()),
        CrawValue::List(items) => PyList::new(py, all(items.borrow().clone())?)?.into_py_any(py),
        CrawValue::Tuple(items) => PyTuple::new(py, all(items.to_vec())?)?.into_py_any(py),
        CrawValue::Dict(entries) => {
            let dict = PyDict::new(py);
            for (key, value) in entries.borrow().iter() {
                dict.set_item(to_py(py, key.clone())?, to_py(py, value.clone())?)?;
            }
            dict.into_py_any(py)
        }
        other => Err(PyTypeError::new_err(format!("cannot convert {other:?} to a Python object"))),
    }
}

fn failure(failure: Failure) -> PyErr {
    match failure {
        Failure::Rejected(message) => PyValueError::new_err(message),
        Failure::Crashed(message) => PyRuntimeError::new_err(message),
    }
}

/// Calls the registered Craw function `name`.
fn call(name: &str, args: Vec<CrawValue>) -> PyResult<CrawValue> {
    registry::invoke(name, args).map_err(failure)
}

// ---- the module's functions --------------------------------------------------------------------

/// `word_count(text)`: how many words (runs of non-white-space characters) `text` has.
#[pyfunction]
fn word_count(text: &str) -> PyResult<i64> {
    call("word_count", vec![CrawValue::String(Rc::new(text.to_owned()))]).and_then(as_i64)
}

/// `checksum(data)`: the FNV-1a hash (32 bits) of a bytes-like object (`bytes`, `bytearray`, `memoryview`, ...).
#[pyfunction]
fn checksum(data: &Bound<'_, PyAny>) -> PyResult<i64> {
    let octets = bytes_of(data)?;
    let list = craw_list(octets.into_iter().map(|b| CrawValue::Int(i64::from(b))).collect());
    call("checksum", vec![list]).and_then(as_i64)
}

/// `stats(numbers)`: a dict with `count`, `min`, `max` and `mean`. `ValueError` for an empty list or a non-number.
#[pyfunction]
fn stats(py: Python<'_>, numbers: &Bound<'_, PyAny>) -> PyResult<Py<PyAny>> {
    let items = numbers.try_iter()?.map(|item| number(item?)).collect::<PyResult<Vec<_>>>()?;
    to_py(py, call("stats", vec![craw_list(items)])?)
}

// ---- the Counter class -------------------------------------------------------------------------

/// `Counter(start=0, step=1)`; `ValueError` when `step` is 0.
#[pyclass(unsendable)]
struct Counter {
    state: CrawValue,
}

#[pymethods]
impl Counter {
    #[new]
    #[pyo3(signature = (start = 0, step = 1))]
    fn new(start: i64, step: i64) -> PyResult<Self> {
        Ok(Counter { state: call("counter_new", vec![CrawValue::Int(start), CrawValue::Int(step)])? })
    }

    /// Adds the step; returns the new value.
    fn increment(&self) -> PyResult<i64> {
        call("counter_increment", vec![self.state.clone()]).and_then(as_i64)
    }

    /// Back to the start value.
    fn reset(&self) -> PyResult<()> {
        call("counter_reset", vec![self.state.clone()]).map(drop)
    }

    /// The current value (read-only).
    #[getter]
    fn value(&self) -> PyResult<i64> {
        call("counter_value", vec![self.state.clone()]).and_then(as_i64)
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        to_py(py, call("counter_repr", vec![self.state.clone()])?)?.extract(py)
    }
}

/// The module Python imports.
#[pymodule]
fn craw_ext(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(word_count, m)?)?;
    m.add_function(wrap_pyfunction!(checksum, m)?)?;
    m.add_function(wrap_pyfunction!(stats, m)?)?;
    m.add_class::<Counter>()?;
    Ok(())
}
