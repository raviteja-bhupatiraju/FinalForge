//! # Lesson 13: Option, Result and the ? operator
//!
//! Rust has no `null` and no exceptions. Two ordinary enums from the
//! standard library take their place:
//!
//! ```text
//! enum Option<T>    { Some(T), None }      // a value, or nothing
//! enum Result<T, E> { Ok(T),   Err(E) }    // a value, or an error
//! ```
//!
//! Because "might be missing" and "might fail" are part of the *type*, the
//! compiler makes you deal with them: you cannot use an `Option<User>` as a
//! `User` by accident (the "billion-dollar mistake" of null), and you cannot
//! ignore a `Result` silently (it is marked `#[must_use]`, so dropping one
//! gives a warning).
//!
//! You handle them in four ways:
//!
//! 1. `match` / `if let` / `let-else` (lessons 11-12): explicit and complete.
//! 2. **Combinators**: methods like `map`, `and_then`, `unwrap_or`, `ok_or`
//!    that transform the value inside without unpacking it by hand.
//! 3. **The `?` operator**: inside a function that itself returns `Option`
//!    (or `Result`), `expr?` unwraps a `Some`/`Ok`, or returns the
//!    `None`/`Err` from the function immediately. It is the clean
//!    replacement for exception propagation, and it is visible at every
//!    call that can fail.
//! 4. `unwrap()` / `expect("why")`: get the value or panic. Fine in tests,
//!    examples and when a failure is truly a bug; avoid in library code.
//!
//! A cheat sheet of the most used methods:
//!
//! | method                        | on Option<T>                 | on Result<T, E>               |
//! |-------------------------------|------------------------------|-------------------------------|
//! | `is_some/is_none`, `is_ok/is_err` | test                     | test                          |
//! | `map(f)`                      | `Some(f(v))` or `None`       | `Ok(f(v))` or the `Err`       |
//! | `and_then(f)`                 | `f` returns an Option        | `f` returns a Result          |
//! | `unwrap_or(d)` / `unwrap_or_else(f)` / `unwrap_or_default()` | value or fallback | same |
//! | `ok_or(e)` / `ok_or_else(f)`  | Option -> Result             |                               |
//! | `ok()` / `err()`              |                              | Result -> Option              |
//! | `map_err(f)`                  |                              | change the error              |
//! | `filter(p)`, `or(o)`, `xor`, `zip`, `take`, `replace` | various      |                               |

// == Option ==

/// Finds the index of the first even number, if any.
fn first_even(values: &[i32]) -> Option<usize> {
    for (i, v) in values.iter().enumerate() {
        if v % 2 == 0 {
            return Some(i);
        }
    }
    None
}

/// Returns the middle character of a word with an odd number of chars.
fn middle_char(word: &str) -> Option<char> {
    let n = word.chars().count();
    if n % 2 == 1 { word.chars().nth(n / 2) } else { None }
}

fn options() {
    println!("== Option ==");
    let values = [3, 7, 8, 5];
    match first_even(&values) {
        Some(i) => println!("first even at index {i}"),
        None => println!("no even number"),
    }
    println!("first_even([1, 3]) = {:?}", first_even(&[1, 3]));
    println!("middle_char(\"rusty\") = {:?}", middle_char("rusty"));
    println!("middle_char(\"rust\") = {:?}", middle_char("rust"));

    // The standard library returns Option everywhere something may be absent.
    let v = vec![10, 20, 30];
    println!("v.get(1) = {:?}, v.get(9) = {:?}", v.get(1), v.get(9));
    println!("v.iter().max() = {:?}", v.iter().max());
    println!("\"abc\".find('c') = {:?}", "abc".find('c'));
    println!("\"42\".parse::<u8>().ok() = {:?}", "42".parse::<u8>().ok());
}

// == Combinators ==

fn combinators() {
    println!("== Combinators ==");
    let some: Option<i32> = Some(4);
    let none: Option<i32> = None;

    // map: transform the inside, keep the Option shape.
    println!("some.map(|x| x * 2) = {:?}", some.map(|x| x * 2));
    println!("none.map(|x| x * 2) = {:?}", none.map(|x| x * 2));

    // and_then: chain steps that may themselves fail (flatMap).
    let half = |x: i32| if x % 2 == 0 { Some(x / 2) } else { None };
    println!("Some(8).and_then(half).and_then(half) = {:?}", Some(8).and_then(half).and_then(half));
    println!("Some(6).and_then(half).and_then(half) = {:?}", Some(6).and_then(half).and_then(half));

    // Fallbacks. unwrap_or evaluates its argument always; unwrap_or_else
    // only when needed (use it when the fallback is costly).
    println!("none.unwrap_or(0) = {}", none.unwrap_or(0));
    println!("none.unwrap_or_else(|| 40 + 2) = {}", none.unwrap_or_else(|| 40 + 2));
    println!("none.unwrap_or_default() = {}", none.unwrap_or_default());

    // filter keeps the value only if the predicate holds.
    println!("some.filter(|x| *x > 10) = {:?}", some.filter(|x| *x > 10));
    // or: the first Some wins.
    println!("none.or(Some(9)) = {:?}", none.or(Some(9)));
    // zip: both or nothing.
    println!("some.zip(Some('a')) = {:?}", some.zip(Some('a')));

    // Results have the same family, plus map_err for the error side.
    let parsed: Result<i32, std::num::ParseIntError> = "12".parse();
    let failed: Result<i32, std::num::ParseIntError> = "1x".parse();
    println!("parsed.map(|n| n + 1) = {:?}", parsed.clone().map(|n| n + 1));
    println!("failed.map_err(|e| e.to_string()) = {:?}", failed.clone().map_err(|e| e.to_string()));
    println!("failed.unwrap_or(-1) = {}", failed.clone().unwrap_or(-1));

    // as_ref / as_deref: look inside without moving. Very common with
    // Option<String> -> Option<&str>.
    let name: Option<String> = Some("Ferris".to_string());
    let len = name.as_deref().map(str::len);
    println!("name.as_deref().map(str::len) = {len:?}, name still owned: {name:?}");

    // take: move the value out and leave None behind.
    let mut slot = Some(3);
    let taken = slot.take();
    println!("taken = {taken:?}, slot = {slot:?}");
}

// == Converting between Option and Result ==

fn conversions() {
    println!("== Option <-> Result ==");
    let present: Option<u32> = Some(5);
    let absent: Option<u32> = None;
    // Option -> Result: supply the error for the None case.
    println!("present.ok_or(\"missing\") = {:?}", present.ok_or("missing"));
    println!("absent.ok_or(\"missing\") = {:?}", absent.ok_or("missing"));
    println!("absent.ok_or_else(|| format!(...)) = {:?}", absent.ok_or_else(|| format!("no value at {}", 3)));
    // Result -> Option: keep Ok, discard the error (or keep only the error).
    let r: Result<u32, String> = Err("boom".to_string());
    println!("r.clone().ok() = {:?}, r.err() = {:?}", r.clone().ok(), r.err());
    // transpose swaps the nesting: Option<Result<T, E>> <-> Result<Option<T>, E>.
    let maybe_text: Option<&str> = Some("7");
    let flipped: Result<Option<i32>, _> = maybe_text.map(str::parse::<i32>).transpose();
    println!("Some(\"7\") parsed and transposed = {flipped:?}");
}

// == The ? operator ==

/// Reads "width x height" (like "3x4") and returns the area. Every step
/// that can fail uses `?`; on None the function returns None at once.
fn area_from(text: &str) -> Option<u32> {
    let (w, h) = text.split_once('x')?;
    let w: u32 = w.trim().parse().ok()?;
    let h: u32 = h.trim().parse().ok()?;
    w.checked_mul(h)
}

/// The same with Result: `?` returns the Err. Here every error has the
/// same type, `ParseIntError`, so no conversion is needed (lesson 14 shows
/// how `?` converts between error types with `From`).
fn sum_all(items: &[&str]) -> Result<i64, std::num::ParseIntError> {
    let mut total = 0;
    for item in items {
        total += item.trim().parse::<i64>()?;
    }
    Ok(total)
}

/// Without `?` the same function needs an explicit match per step. This is
/// what `?` expands to (plus an `Into` conversion of the error).
fn sum_all_verbose(items: &[&str]) -> Result<i64, std::num::ParseIntError> {
    let mut total = 0;
    for item in items {
        let n = match item.trim().parse::<i64>() {
            Ok(n) => n,
            Err(e) => return Err(e),
        };
        total += n;
    }
    Ok(total)
}

/// `?` in Option context mixed with a Result: convert with `.ok()?`, and
/// the other way with `.ok_or(...)?`.
fn port_of(url: &str) -> Result<u16, String> {
    let after_colon = url.rsplit_once(':').map(|(_, p)| p).ok_or("no port in url")?;
    after_colon.parse::<u16>().map_err(|e| format!("bad port {after_colon:?}: {e}"))
}

fn question_mark() {
    println!("== The ? operator ==");
    for t in ["3x4", "3 x 4", "3*4", "ax4", "70000x70000"] {
        println!("area_from({t:?}) = {:?}", area_from(t));
    }
    println!("sum_all([1, 2, 3]) = {:?}", sum_all(&["1", " 2", "3 "]));
    println!("sum_all([1, x]) = {:?}", sum_all(&["1", "x"]));
    println!("sum_all_verbose agrees: {}", sum_all(&["4", "5"]) == sum_all_verbose(&["4", "5"]));
    for url in ["localhost:8080", "localhost", "host:99999"] {
        println!("port_of({url:?}) = {:?}", port_of(url));
    }
    // `main` can return a Result too, so `?` works there (lesson 14).
}

fn main() {
    options();
    combinators();
    conversions();
    question_mark();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    use std::collections::HashMap;

    /// TODO: return the first word of `text` in upper case, or `None` if
    /// there are no words. Use `split_whitespace().next()` and `map`, no
    /// `match`. `shout_first("hi there")` is `Some("HI")`.
    ///
    /// Hint: `.map(|w| w.to_uppercase())` or `.map(str::to_uppercase)`.
    pub fn shout_first(text: &str) -> Option<String> {
        todo!("next() then map")
    }

    /// TODO: look up `name` in `ages` and return the age next year, or an
    /// error message "unknown person: NAME" if the name is missing.
    /// Use `get`, `ok_or_else` (or `ok_or`) and `map`.
    ///
    /// Hint: `ages.get(name)` gives `Option<&u32>`; `.copied()` turns it
    /// into `Option<u32>`.
    pub fn age_next_year(ages: &HashMap<String, u32>, name: &str) -> Result<u32, String> {
        todo!("get, ok_or_else, map")
    }

    /// TODO: parse "a/b" into a fraction and return `a / b` as an `f64`.
    /// Use `?` for every step; return `None` when there is no '/', when a
    /// number does not parse as `i32`, or when `b` is 0.
    /// `divide("3/4")` is `Some(0.75)`.
    ///
    /// Hint: `let (a, b) = text.split_once('/')?;`, `a.parse::<i32>().ok()?`,
    /// and `if b == 0 { return None; }`.
    pub fn divide(text: &str) -> Option<f64> {
        todo!("split_once, parse, ?")
    }

    /// TODO: parse every string as `u8` and return them all, or the first
    /// error, using `?` inside a loop. `parse_bytes(&["1", "255"])` is
    /// `Ok(vec![1, 255])`; `parse_bytes(&["1", "256"])` is an `Err`.
    ///
    /// Hint: `let mut out = Vec::new();` then `out.push(s.parse::<u8>()?);`.
    pub fn parse_bytes(items: &[&str]) -> Result<Vec<u8>, std::num::ParseIntError> {
        todo!("loop with ?")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn option_functions() {
        assert_eq!(first_even(&[1, 4, 6]), Some(1));
        assert_eq!(first_even(&[1, 3]), None);
        assert_eq!(middle_char("abc"), Some('b'));
        assert_eq!(middle_char("ab"), None);
    }

    #[test]
    fn question_mark_on_option_and_result() {
        assert_eq!(area_from("3x4"), Some(12));
        assert_eq!(area_from("3*4"), None);
        assert_eq!(area_from("70000x70000"), None);
        assert_eq!(sum_all(&["1", "2"]), Ok(3));
        assert!(sum_all(&["1", "z"]).is_err());
        assert_eq!(sum_all_verbose(&["1", "2"]), Ok(3));
        assert_eq!(port_of("a:80"), Ok(80));
        assert_eq!(port_of("a"), Err("no port in url".to_string()));
        assert!(port_of("a:x").unwrap_err().starts_with("bad port"));
    }

    #[test]
    fn conversions_between_option_and_result() {
        assert_eq!(Some(1).ok_or("e"), Ok(1));
        assert_eq!(None::<i32>.ok_or("e"), Err("e"));
        assert_eq!(Ok::<i32, &str>(1).ok(), Some(1));
        assert_eq!(Some("5").map(str::parse::<i32>).transpose(), Ok(Some(5)));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_shout_first() {
        assert_eq!(shout_first("hi there"), Some("HI".to_string()));
        assert_eq!(shout_first("   "), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_age_next_year() {
        let mut ages = std::collections::HashMap::new();
        ages.insert("ada".to_string(), 36);
        assert_eq!(age_next_year(&ages, "ada"), Ok(37));
        assert_eq!(age_next_year(&ages, "bob"), Err("unknown person: bob".to_string()));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_divide() {
        assert_eq!(divide("3/4"), Some(0.75));
        assert_eq!(divide("-1/2"), Some(-0.5));
        assert_eq!(divide("1/0"), None);
        assert_eq!(divide("1:2"), None);
        assert_eq!(divide("a/2"), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_parse_bytes() {
        assert_eq!(parse_bytes(&["1", "255"]), Ok(vec![1, 255]));
        assert!(parse_bytes(&["1", "256"]).is_err());
        assert_eq!(parse_bytes(&[]), Ok(vec![]));
    }
}
