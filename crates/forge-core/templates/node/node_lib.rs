//! A native Node.js module written in Rust (napi-rs).  What `#[napi]`
//! marks is what JavaScript sees, with names in camelCase
//! (`word_count` is `wordCount`).

use napi::bindgen_prelude::*;
use napi_derive::napi;

/// The sum of two numbers.
#[napi]
pub fn add(a: i32, b: i32) -> i32 {
    a.wrapping_add(b)
}

/// How many words `text` has.
#[napi]
pub fn word_count(text: String) -> u32 {
    text.split_whitespace().count() as u32
}

/// Statistics of some numbers: a plain JavaScript object.
#[napi(object)]
pub struct Stats {
    pub count: u32,
    pub mean: f64,
    pub min: f64,
    pub max: f64,
}

/// The statistics of an array of numbers; throws when it is empty.
#[napi]
pub fn stats(values: Vec<f64>) -> Result<Stats> {
    if values.is_empty() {
        return Err(Error::from_reason("stats of an empty array"));
    }
    let sum: f64 = values.iter().sum();
    Ok(Stats {
        count: values.len() as u32,
        mean: sum / values.len() as f64,
        min: values.iter().copied().fold(f64::INFINITY, f64::min),
        max: values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    })
}

/// A counter: a JavaScript class.
#[napi]
pub struct Counter {
    value: i64,
}

#[napi]
impl Counter {
    /// `new Counter(start?)`.
    #[napi(constructor)]
    pub fn new(start: Option<i64>) -> Self {
        Counter { value: start.unwrap_or(0) }
    }

    /// Adds one; the new value.
    #[napi]
    pub fn increment(&mut self) -> i64 {
        self.value += 1;
        self.value
    }

    /// The current value (a property).
    #[napi(getter)]
    pub fn value(&self) -> i64 {
        self.value
    }
}
