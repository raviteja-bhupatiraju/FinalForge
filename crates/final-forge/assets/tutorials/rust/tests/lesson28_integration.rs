// Integration tests for the tour's library (lesson 28).
//
// Every file in `tests/` is compiled as its OWN crate that depends on the
// library `rust_tour`.  So these tests see only what the library makes
// public, exactly like a user of the crate would.  They check that the
// pieces work together through the public API; unit tests (inside src/)
// check the details.
//
// Run them alone with:
//     cargo test --test lesson28_integration
//
// No `#[cfg(test)]` module is needed here: the whole file is test code.
// Helpers shared by several integration test files would go in
// `tests/common/mod.rs` and be included with `mod common;`.

use rust_tour::stats::{self, Summary};

// A helper function: not a test because it has no #[test] attribute.
fn sample() -> Vec<f64> {
    vec![12.0, 7.0, 3.0, 4.0, 9.0]
}

#[test]
fn mean_median_and_range_agree_on_a_sample() {
    let data = sample();
    assert_eq!(stats::mean(&data), Some(7.0));
    assert_eq!(stats::median(&data), Some(7.0));
    assert_eq!(stats::min_max(&data), Some((3.0, 12.0)));
}

#[test]
fn empty_input_gives_none_everywhere() {
    assert_eq!(stats::mean(&[]), None);
    assert_eq!(stats::median(&[]), None);
    assert_eq!(stats::min_max(&[]), None);
    assert_eq!(stats::std_dev(&[]), None);
    assert_eq!(stats::mode(&[]), None);
}

#[test]
fn summary_matches_the_slice_functions() {
    let data = sample();
    let mut s = Summary::new();
    for &x in &data {
        s.add(x);
    }
    assert_eq!(s.count(), data.len());
    assert_eq!(s.mean(), stats::mean(&data));
    assert_eq!(Some((s.min().unwrap(), s.max().unwrap())), stats::min_max(&data));
}

#[test]
fn normalize_maps_onto_zero_one() {
    let n = stats::normalize(&sample());
    assert!(n.iter().all(|v| (0.0..=1.0).contains(v)));
    assert_eq!(n.iter().cloned().fold(f64::MIN, f64::max), 1.0);
}

#[test]
#[should_panic(expected = "not all equal")]
fn normalize_panics_on_constant_input() {
    stats::normalize(&[1.0, 1.0, 1.0]);
}

#[test]
fn std_dev_of_a_constant_is_zero() -> Result<(), String> {
    let s = stats::std_dev(&[4.0; 6]).ok_or("expected a value")?;
    assert_eq!(s, 0.0);
    Ok(())
}
