//! Rust code of the project: every function here is callable from Craw
//! (`from rust.helpers import checksum`). rust-analyzer checks this file like any Rust file.

/// A small checksum of a text (FNV-1a, 32 bits).
pub fn checksum(text: &str) -> i64 {
    let mut h: u32 = 2166136261;
    for b in text.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h as i64
}

/// The nth Fibonacci number.
pub fn fib(n: i64) -> i64 {
    let (mut a, mut b) = (0i64, 1i64);
    for _ in 0..n.max(0) {
        let t = a.wrapping_add(b);
        a = b;
        b = t;
    }
    a
}

/// The mean of some numbers (0 when there are none).
pub fn mean(values: Vec<f64>) -> f64 {
    if values.is_empty() { 0.0 } else { values.iter().sum::<f64>() / values.len() as f64 }
}
