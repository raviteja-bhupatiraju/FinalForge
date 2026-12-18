//! A Python module written in Rust: `import $ID`.  tests/test_module.py
//! tests it with pytest; example.py uses it.

use std::collections::HashMap;

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;

/// The sum of two numbers, as a string.
#[pyfunction]
fn sum_as_string(a: usize, b: usize) -> PyResult<String> {
    Ok((a + b).to_string())
}

/// The numbers of `values` (a list) that are at least `min`, sorted.
#[pyfunction]
fn sorted_at_least(values: Vec<f64>, min: f64) -> Vec<f64> {
    let mut kept: Vec<f64> = values.into_iter().filter(|v| *v >= min).collect();
    kept.sort_by(f64::total_cmp);
    kept
}

/// The mean of `values`; ValueError when the list is empty.
#[pyfunction]
fn mean(values: Vec<f64>) -> PyResult<f64> {
    if values.is_empty() {
        return Err(PyValueError::new_err("mean of an empty list"));
    }
    Ok(values.iter().sum::<f64>() / values.len() as f64)
}

/// How often each word of `text` occurs (a dict), ignoring case and
/// punctuation.
#[pyfunction]
fn word_counts(text: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for word in text.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()) {
        *counts.entry(word.to_lowercase()).or_insert(0) += 1;
    }
    counts
}

/// A counter: a Python class with a constructor, methods and a property.
#[pyclass]
struct Counter {
    /// The current value (read-only from Python).
    #[pyo3(get)]
    value: i64,
    start: i64,
    step: i64,
}

#[pymethods]
impl Counter {
    /// Counter(start=0, step=1); ValueError when step is 0.
    #[new]
    #[pyo3(signature = (start = 0, step = 1))]
    fn new(start: i64, step: i64) -> PyResult<Self> {
        if step == 0 {
            return Err(PyValueError::new_err("step must not be 0"));
        }
        Ok(Counter { value: start, start, step })
    }

    /// Adds the step; the new value.
    fn increment(&mut self) -> i64 {
        self.value += self.step;
        self.value
    }

    /// Back to the start value.
    fn reset(&mut self) {
        self.value = self.start;
    }

    fn __repr__(&self) -> String {
        format!("Counter(value={}, step={})", self.value, self.step)
    }
}

/// The module Python imports.
#[pymodule]
fn $ID(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_function(wrap_pyfunction!(sum_as_string, m)?)?;
    m.add_function(wrap_pyfunction!(sorted_at_least, m)?)?;
    m.add_function(wrap_pyfunction!(mean, m)?)?;
    m.add_function(wrap_pyfunction!(word_counts, m)?)?;
    m.add_class::<Counter>()?;
    Ok(())
}
