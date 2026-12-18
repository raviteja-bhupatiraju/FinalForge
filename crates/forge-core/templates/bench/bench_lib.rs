//! A library with benchmarks: benches/compare.rs times these functions
//! with criterion (`cargo bench`); the tests check that each pair agrees.

/// The n-th Fibonacci number, by recursion (exponential time).
pub fn fibonacci_recursive(n: u32) -> u64 {
    if n < 2 { n as u64 } else { fibonacci_recursive(n - 1) + fibonacci_recursive(n - 2) }
}

/// The n-th Fibonacci number, by iteration (linear time).
pub fn fibonacci_iterative(n: u32) -> u64 {
    let (mut a, mut b) = (0u64, 1u64);
    for _ in 0..n {
        (a, b) = (b, a + b);
    }
    a
}

/// Whether `values` holds `x`, looking at each in turn.
pub fn contains_linear(values: &[u64], x: u64) -> bool {
    values.iter().any(|&v| v == x)
}

/// Whether sorted `values` holds `x`, by binary search.
pub fn contains_sorted(values: &[u64], x: u64) -> bool {
    values.binary_search(&x).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fibonacci_functions_agree() {
        for n in 0..25 {
            assert_eq!(fibonacci_recursive(n), fibonacci_iterative(n), "n = {n}");
        }
        assert_eq!(fibonacci_iterative(10), 55);
    }

    #[test]
    fn the_searches_agree() {
        let values: Vec<u64> = (0..100).map(|i| i * 3).collect();
        for x in 0..300 {
            assert_eq!(contains_linear(&values, x), contains_sorted(&values, x), "x = {x}");
        }
    }
}
