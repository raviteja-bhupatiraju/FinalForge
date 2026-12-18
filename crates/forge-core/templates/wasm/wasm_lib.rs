//! A WebAssembly library: the `#[wasm_bindgen]` items are what
//! JavaScript sees.

use wasm_bindgen::prelude::*;

/// A greeting for `name`.
#[wasm_bindgen]
pub fn greet(name: &str) -> String {
    format!("Hello, {name}!")
}

/// The n-th Fibonacci number.
#[wasm_bindgen]
pub fn fibonacci(n: u32) -> u64 {
    let (mut a, mut b) = (0u64, 1u64);
    for _ in 0..n {
        (a, b) = (b, a.wrapping_add(b));
    }
    a
}
