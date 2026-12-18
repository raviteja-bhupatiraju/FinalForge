// Lesson 28: Testing: unit, integration and doc tests
//
// Testing is built into Rust and Cargo; no framework to install.  A test is
// a function marked `#[test]`.  `cargo test` compiles your code in a special
// test mode, runs every test (in parallel, on several threads) and reports
// the results.  A test PASSES if it returns normally and FAILS if it panics
// (or returns an Err).  Since every assert macro panics on failure, that is
// all the machinery there is.
//
// Three kinds of tests, by where they live:
//
//   Unit tests         in a `#[cfg(test)] mod tests` inside the file they
//                      test.  They can see PRIVATE items.  Fast, focused.
//                      (Every lesson in this tour has some at the bottom.)
//   Integration tests  in the `tests/` folder next to `src/`.  Each file is a
//                      separate crate that uses your LIBRARY like an outside
//                      user would: only its public API.  This tour has
//                      `tests/lesson28_integration.rs`.
//   Doc tests          code examples in `///` documentation comments of a
//                      library, compiled and run as tests.  See
//                      `src/stats.rs`: every example there is a test.
//
// Why does the tour have a `src/lib.rs`?  Integration tests and doc tests
// only work with a LIBRARY crate: a binary (src/main.rs, lessons/*.rs) has no
// public API for another crate to import, and rustdoc does not test docs in
// binaries.  So real projects keep their logic in `src/lib.rs` and make
// `main.rs` a thin wrapper around it.  This lesson's binary uses the library
// too: `use rust_tour::stats;`.
//
// Running tests (in Final Forge: the Test Explorer, or Check Lesson):
//   cargo test                         everything: unit, integration, doc
//   cargo test --bin lesson28_testing  only this lesson's unit tests
//   cargo test grade                   only tests whose NAME contains "grade"
//   cargo test -- --exact tests::x     exactly one test
//   cargo test --lib / --doc / --test lesson28_integration
//   cargo test -- --ignored            only #[ignore]d tests
//   cargo test -- --include-ignored    all tests, ignored ones too
//   cargo test -- --nocapture          show println! output of passing tests
//   cargo test -- --test-threads=1     run one at a time (shared resources)
// Arguments before `--` go to cargo, after `--` to the test runner.

use rust_tour::stats;

// ---------------------------------------------------------------------------
// Code under test
// ---------------------------------------------------------------------------

/// Letter grade for a score 0..=100.
fn grade(score: u32) -> char {
    // debug_assert! checks an assumption in debug builds (and therefore in
    // tests) and costs nothing in release builds.  Use it for internal
    // invariants; use assert! for checks that must always happen.
    debug_assert!(score <= 100, "score {score} out of range");
    match score {
        90.. => 'A',
        80..=89 => 'B',
        70..=79 => 'C',
        60..=69 => 'D',
        _ => 'F',
    }
}

/// Parses "21.5C" or "70F" into degrees Celsius.
fn parse_temperature(s: &str) -> Result<f64, String> {
    let s = s.trim();
    let (num, unit) = s.split_at(s.len().saturating_sub(1));
    let value: f64 = num.parse().map_err(|_| format!("bad number in {s:?}"))?;
    match unit {
        "C" => Ok(value),
        "F" => Ok((value - 32.0) * 5.0 / 9.0),
        _ => Err(format!("unknown unit in {s:?}")),
    }
}

/// A bounded stack that panics when full: panics are part of its contract.
struct BoundedStack {
    items: Vec<i32>,
    cap: usize,
}

impl BoundedStack {
    fn new(cap: usize) -> Self {
        BoundedStack { items: Vec::with_capacity(cap), cap }
    }
    fn push(&mut self, x: i32) {
        if self.items.len() == self.cap {
            panic!("stack full (capacity {})", self.cap);
        }
        self.items.push(x);
    }
    // Private helper: unit tests can still test it directly.
    fn is_full(&self) -> bool {
        self.items.len() == self.cap
    }
}

/// A report built from the library's stats module.
fn class_report(scores: &[f64]) -> String {
    match (stats::mean(scores), stats::median(scores), stats::min_max(scores)) {
        (Some(mean), Some(median), Some((lo, hi))) => {
            format!("n={} mean={mean:.1} median={median:.1} range={lo}..{hi}", scores.len())
        }
        _ => String::from("no scores"),
    }
}

fn main() {
    println!("== The code this lesson tests ==");
    for s in [95, 85, 72, 64, 10] {
        println!("grade({s}) = {}", grade(s));
    }
    for t in ["21.5C", "212F", "hot", "10K"] {
        println!("parse_temperature({t:?}) = {:?}", parse_temperature(t));
    }
    let mut st = BoundedStack::new(2);
    st.push(1);
    st.push(2);
    println!("stack full after 2 pushes: {} (a third push would panic)", st.is_full());

    println!("\n== Using the library (src/stats.rs) ==");
    println!("{}", class_report(&[72.0, 95.0, 88.0, 61.0]));
    println!("{}", class_report(&[]));

    println!("\n== How to run the tests ==");
    println!("cargo test --bin lesson28_testing        this file's unit tests");
    println!("cargo test --doc                         the doc tests in src/stats.rs");
    println!("cargo test --test lesson28_integration   the integration tests");
    println!("cargo test -- --include-ignored          including ignored tests");
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
// Make the given tests pass, then add a test of your own for each function.
mod exercises {
    #![allow(dead_code, unused_variables)]

    // TODO 1: leap years: divisible by 4, except centuries, except every
    // 400 years.  2024 and 2000 are leap years; 1900 and 2023 are not.
    // Hint: `(y % 4 == 0 && y % 100 != 0) || y % 400 == 0`.
    pub fn is_leap_year(y: u32) -> bool {
        todo!("apply the leap year rule")
    }

    // TODO 2: average of the values, or Err("empty") for an empty slice
    // and Err("negative value") if any value is negative.
    // The test for this one returns Result and uses `?`.
    // Hint: check the errors first, then sum as f64 / len.
    pub fn checked_average(v: &[i32]) -> Result<f64, String> {
        todo!("validate, then average")
    }

    // TODO 3: withdraw `amount` from `balance` and return the new balance.
    // If the amount is larger than the balance, PANIC with a message that
    // contains "insufficient funds".  (The test uses #[should_panic].)
    // Hint: `panic!("insufficient funds: ...")` or assert!(cond, "...").
    pub fn withdraw(balance: u64, amount: u64) -> u64 {
        todo!("subtract or panic")
    }
}

// ---------------------------------------------------------------------------
// Unit tests
// ---------------------------------------------------------------------------
//
// `#[cfg(test)]` compiles this module only for `cargo test`, so test code
// and test-only helpers never end up in your release binary.  `use super::*`
// imports everything from the parent module, private items included.
#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    // The three assert macros.  Each takes an optional format message,
    // shown when the assertion fails: say what was expected and why.
    #[test]
    fn grades_by_band() {
        assert_eq!(grade(90), 'A');
        assert_eq!(grade(89), 'B', "89 is the top of the B band");
        assert_ne!(grade(59), 'D');
        assert!(grade(100) == 'A', "perfect score must be an A, got {}", grade(100));
    }

    // Test edge cases separately with descriptive names: the name is what
    // you see when it fails.
    #[test]
    fn grade_boundaries() {
        let cases = [(0, 'F'), (59, 'F'), (60, 'D'), (69, 'D'), (70, 'C'), (79, 'C'), (80, 'B')];
        for (score, expected) in cases {
            assert_eq!(grade(score), expected, "grade({score})");
        }
    }

    // debug_assert! fires in test builds (debug), so out-of-range input is
    // caught.  `expected` checks that the panic message CONTAINS this text,
    // so the test does not pass for the wrong panic.
    #[test]
    #[should_panic(expected = "out of range")]
    fn grade_rejects_scores_over_100() {
        grade(101);
    }

    #[test]
    #[should_panic(expected = "stack full")]
    fn push_past_capacity_panics() {
        let mut s = BoundedStack::new(1);
        s.push(1);
        s.push(2);
    }

    // Unit tests may call private functions and read private fields.
    #[test]
    fn private_helper_is_testable() {
        let mut s = BoundedStack::new(1);
        assert!(!s.is_full());
        s.push(7);
        assert!(s.is_full());
        assert_eq!(s.items, [7]);
    }

    // A test can return Result: Err fails the test, and `?` works inside.
    // Handy when the code under test returns Results anyway.
    #[test]
    fn temperatures_parse() -> Result<(), String> {
        assert_eq!(parse_temperature("100C")?, 100.0);
        assert_eq!(parse_temperature(" 32F ")?, 0.0);
        Ok(())
    }

    #[test]
    fn bad_temperatures_are_errors() {
        assert!(parse_temperature("").is_err());
        let err = parse_temperature("5X").unwrap_err();
        assert!(err.contains("unknown unit"), "unexpected message: {err}");
    }

    // Floats: never compare computed floats with == ; allow a tolerance.
    #[test]
    fn fahrenheit_conversion_is_close() {
        let c = parse_temperature("100F").unwrap();
        assert!((c - 37.777_777).abs() < 1e-4, "got {c}");
    }

    // #[ignore] skips a test unless asked for (`-- --ignored` or
    // `-- --include-ignored`).  Use it for slow or environment-dependent
    // tests.  This one is just "slow"; it passes when you run it.
    #[test]
    #[ignore = "slow: runs a million iterations"]
    fn every_score_has_a_grade() {
        for i in 0..1_000_000u32 {
            let g = grade(i % 101);
            assert!(matches!(g, 'A'..='D' | 'F'));
        }
    }

    #[test]
    fn report_uses_the_library() {
        assert_eq!(class_report(&[50.0, 100.0]), "n=2 mean=75.0 median=75.0 range=50..100");
        assert_eq!(class_report(&[]), "no scores");
    }

    // Test organization tips:
    // * One behavior per test; name it after the behavior.
    // * Shared setup goes into ordinary helper functions in this module.
    // * For integration tests, shared helpers go in `tests/common/mod.rs`
    //   (a folder, so Cargo does not treat it as a test crate of its own),
    //   used with `mod common;` at the top of each test file.

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_leap_years() {
        for y in [2024, 2000, 1600, 4] {
            assert!(is_leap_year(y), "{y} should be a leap year");
        }
        for y in [1900, 2023, 2100, 1] {
            assert!(!is_leap_year(y), "{y} should not be a leap year");
        }
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_checked_average() -> Result<(), String> {
        assert_eq!(checked_average(&[1, 2, 3, 4])?, 2.5);
        assert_eq!(checked_average(&[]), Err("empty".to_string()));
        assert_eq!(checked_average(&[3, -1]), Err("negative value".to_string()));
        Ok(())
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_withdraw_ok() {
        assert_eq!(withdraw(100, 30), 70);
        assert_eq!(withdraw(5, 5), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    #[should_panic(expected = "insufficient funds")]
    fn exercise_withdraw_too_much() {
        withdraw(10, 11);
    }
}
