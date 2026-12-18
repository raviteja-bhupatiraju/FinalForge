//! Rust helpers that Craw code imports with `from rust.bits import bit_xor`: what Craw has no operator for.

/// Bitwise exclusive or.
pub fn bit_xor(a: i64, b: i64) -> i64 {
    a ^ b
}
