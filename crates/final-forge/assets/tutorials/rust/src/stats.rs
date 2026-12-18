//! Small statistics helpers, written to show off **documentation tests**
//! (lesson 28).
//!
//! Every code block in a `///` or `//!` comment is compiled and run by
//! `cargo test` as a test of its own ("doc test").  That keeps examples in
//! the documentation honest: if the API changes and an example stops
//! compiling or its `assert!` fails, the test suite goes red.
//!
//! Doc tests only exist for **library** crates (`src/lib.rs` and its
//! modules).  Code in `lessons/*.rs` or `src/main.rs` is not documented by
//! rustdoc as a public API, so its doc comments are not tested.  That is
//! why the tour has a small library next to the lesson programs.
//!
//! Run only the doc tests with `cargo test --doc`, and look at the rendered
//! documentation with `cargo doc --open`.
//!
//! A doc test is a tiny program of its own: it sees this crate only through
//! its public API, as `rust_tour::...`, exactly like a user of the crate
//! would.
//!
//! ```
//! use rust_tour::stats;
//!
//! let marks = [70.0, 85.0, 90.0, 55.0];
//! assert_eq!(stats::mean(&marks), Some(75.0));
//! ```

/// Returns the arithmetic mean (average) of `values`, or `None` when the
/// slice is empty (there is no average of nothing).
///
/// # Examples
///
/// ```
/// use rust_tour::stats::mean;
///
/// assert_eq!(mean(&[1.0, 2.0, 3.0, 4.0]), Some(2.5));
/// assert_eq!(mean(&[]), None);
/// ```
pub fn mean(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        None
    } else {
        Some(values.iter().sum::<f64>() / values.len() as f64)
    }
}

/// Returns the median: the middle value once the values are sorted, or the
/// mean of the two middle values when there is an even number of them.
/// `None` for an empty slice.
///
/// The input is not modified; the function sorts a copy.
///
/// # Examples
///
/// ```
/// use rust_tour::stats::median;
///
/// assert_eq!(median(&[5.0, 1.0, 3.0]), Some(3.0));
/// assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
/// ```
///
/// Lines that start with `# ` are compiled and run but hidden from the
/// rendered documentation.  Use them for setup the reader does not need to
/// see.  (Open `cargo doc` and compare: the next example shows only two
/// lines.)
///
/// ```
/// # use rust_tour::stats::median;
/// # let readings = vec![10.0, 30.0, 20.0];
/// let m = median(&readings).unwrap();
/// assert_eq!(m, 20.0);
/// ```
pub fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    // `total_cmp` gives floats a total order (NaN included), so it can sort.
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 0 {
        Some((sorted[mid - 1] + sorted[mid]) / 2.0)
    } else {
        Some(sorted[mid])
    }
}

/// Returns the smallest and the largest value as a pair `(min, max)`, or
/// `None` for an empty slice.
///
/// # Examples
///
/// ```
/// use rust_tour::stats::min_max;
///
/// assert_eq!(min_max(&[3.0, -1.0, 7.5]), Some((-1.0, 7.5)));
/// ```
pub fn min_max(values: &[f64]) -> Option<(f64, f64)> {
    let (&first, rest) = values.split_first()?;
    Some(rest.iter().fold((first, first), |(lo, hi), &v| (lo.min(v), hi.max(v))))
}

/// Returns the population variance: the mean of the squared distances from
/// the mean.  `None` for an empty slice.
///
/// # Examples
///
/// ```
/// use rust_tour::stats::variance;
///
/// // mean 5; squared distances 9 1 1 1 0 0 4 16 sum to 32; 32 / 8 = 4
/// let v = variance(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap();
/// assert!((v - 4.0).abs() < 1e-12);
/// ```
pub fn variance(values: &[f64]) -> Option<f64> {
    let m = mean(values)?;
    mean(&values.iter().map(|v| (v - m) * (v - m)).collect::<Vec<_>>())
}

/// Returns the population standard deviation (the square root of the
/// variance).
///
/// # Examples
///
/// ```
/// use rust_tour::stats::std_dev;
///
/// let s = std_dev(&[2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]).unwrap();
/// assert!((s - 2.0).abs() < 1e-12);
/// ```
pub fn std_dev(values: &[f64]) -> Option<f64> {
    variance(values).map(f64::sqrt)
}

/// Scales `values` into the range 0.0 ..= 1.0 (min becomes 0, max becomes 1).
///
/// # Panics
///
/// Panics when the slice is empty or when all values are equal (the range
/// is zero and there is nothing to divide by).  A `# Panics` section like
/// this one is the convention for documenting panics.
///
/// # Examples
///
/// ```
/// use rust_tour::stats::normalize;
///
/// assert_eq!(normalize(&[10.0, 15.0, 20.0]), vec![0.0, 0.5, 1.0]);
/// ```
///
/// A doc test marked `should_panic` passes only if it panics:
///
/// ```should_panic
/// rust_tour::stats::normalize(&[3.0, 3.0]);
/// ```
pub fn normalize(values: &[f64]) -> Vec<f64> {
    let (lo, hi) = min_max(values).expect("normalize needs at least one value");
    assert!(hi > lo, "normalize needs values that are not all equal");
    values.iter().map(|v| (v - lo) / (hi - lo)).collect()
}

/// Counts how often each value occurs and returns the most frequent one
/// (the *mode*).  Ties go to the smallest value.  Works on integers, which
/// (unlike floats) can be compared for exact equality and hashed.
///
/// # Examples
///
/// ```
/// use rust_tour::stats::mode;
///
/// assert_eq!(mode(&[1, 3, 3, 2, 1, 3]), Some(3));
/// assert_eq!(mode(&[2, 1]), Some(1)); // tie: smallest wins
/// assert_eq!(mode(&[]), None);
/// ```
///
/// A `compile_fail` doc test passes only if the code does NOT compile.  It
/// documents mistakes the type system catches; here, floats cannot be
/// passed because `mode` takes `i64`:
///
/// ```compile_fail
/// rust_tour::stats::mode(&[1.5, 2.5]);
/// ```
pub fn mode(values: &[i64]) -> Option<i64> {
    let mut counts = std::collections::BTreeMap::new();
    for &v in values {
        *counts.entry(v).or_insert(0usize) += 1;
    }
    // BTreeMap iterates in key order; `max_by_key` keeps the LAST maximum,
    // so we iterate in reverse to make the smallest key win ties.
    counts.into_iter().rev().max_by_key(|&(_, n)| n).map(|(v, _)| v)
}

/// A running summary that you feed one value at a time.
///
/// # Examples
///
/// ```
/// use rust_tour::stats::Summary;
///
/// let mut s = Summary::new();
/// for x in [4.0, 8.0, 6.0] {
///     s.add(x);
/// }
/// assert_eq!(s.count(), 3);
/// assert_eq!(s.mean(), Some(6.0));
/// assert_eq!(s.max(), Some(8.0));
/// ```
///
/// `no_run` compiles the example but does not run it, for code that would
/// wait, touch the network or loop forever:
///
/// ```no_run
/// use rust_tour::stats::Summary;
/// let mut s = Summary::new();
/// loop {
///     s.add(1.0); // a sensor that never stops
/// }
/// ```
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Summary {
    count: usize,
    sum: f64,
    min: Option<f64>,
    max: Option<f64>,
}

impl Summary {
    /// Creates an empty summary.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds one value.
    pub fn add(&mut self, value: f64) {
        self.count += 1;
        self.sum += value;
        self.min = Some(self.min.map_or(value, |m| m.min(value)));
        self.max = Some(self.max.map_or(value, |m| m.max(value)));
    }

    /// How many values were added.
    pub fn count(&self) -> usize {
        self.count
    }

    /// The mean of the values so far, `None` before the first value.
    pub fn mean(&self) -> Option<f64> {
        (self.count > 0).then(|| self.sum / self.count as f64)
    }

    /// The smallest value so far.
    pub fn min(&self) -> Option<f64> {
        self.min
    }

    /// The largest value so far.
    pub fn max(&self) -> Option<f64> {
        self.max
    }
}

// Unit tests can live in the library too.  They see private items; doc
// tests and integration tests see only the public API.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mean_of_one_value_is_that_value() {
        assert_eq!(mean(&[42.0]), Some(42.0));
    }

    #[test]
    fn summary_starts_empty() {
        let s = Summary::new();
        assert_eq!((s.count, s.min, s.max), (0, None, None));
    }
}
