//! # Lesson 14: Error handling: panics, custom errors, From
//!
//! Rust splits errors into two kinds and gives each its own mechanism:
//!
//! * **Unrecoverable errors** (bugs): an index out of bounds, a broken
//!   invariant, "this cannot happen". These **panic**: the thread unwinds
//!   its stack (running destructors) and the program stops with a message.
//!   `panic!`, `unwrap()`, `expect()`, `unreachable!()`, `assert!` all panic.
//! * **Recoverable errors** (expected failures): a missing file, bad user
//!   input, a refused connection. These are **values** of type
//!   `Result<T, E>`, returned to the caller, who decides what to do.
//!
//! When to panic? When continuing would be wrong and the caller could not
//! reasonably handle it: a violated precondition that indicates a bug, an
//! impossible state, or in tests, examples and quick prototypes. When to
//! return `Result`? Whenever the failure is part of normal operation. A
//! library should almost never panic on bad *input*.
//!
//! A good error type in Rust:
//!
//! 1. is usually an **enum**, one variant per failure kind, carrying the
//!    details (so callers can `match` on it);
//! 2. implements **`Debug`** (derived) and **`Display`** (a human message);
//! 3. implements **`std::error::Error`**, the common trait of all errors,
//!    whose `source()` method links to the underlying cause, forming a chain;
//! 4. implements **`From<OtherError>`** for the errors it wraps, so that `?`
//!    converts them automatically: `?` on a `Result<T, ParseIntError>` in a
//!    function returning `Result<T, MyError>` calls `MyError::from(e)`.
//!
//! For quick programs, `Box<dyn std::error::Error>` holds *any* error type
//! (every error converts into it with `?`). Popular crates automate the
//! boilerplate (`thiserror` for library error types, `anyhow` for
//! applications); this lesson writes everything by hand so you see what
//! they generate.

use std::error::Error;
use std::fmt;
use std::num::ParseIntError;

// == Panics ==

/// Divides, panicking on a zero divisor. The doc comment says so, which
/// makes the precondition part of the contract.
///
/// # Panics
/// Panics if `b` is zero.
fn divide_or_panic(a: i32, b: i32) -> i32 {
    if b == 0 {
        panic!("division by zero: {a} / {b}");
    }
    a / b
}

fn panics() {
    println!("== Panics ==");
    println!("divide_or_panic(10, 2) = {}", divide_or_panic(10, 2));
    // Catching panics is for special places (thread boundaries, test
    // harnesses, plugin hosts), not for normal error handling. We do it here
    // only to show the message without stopping the lesson.
    let caught = std::panic::catch_unwind(|| divide_or_panic(1, 0));
    if let Err(payload) = caught {
        let message = payload.downcast_ref::<String>().cloned().unwrap_or_default();
        println!("caught a panic: {message}");
    }
    let v = vec![1, 2, 3];
    let caught = std::panic::catch_unwind(|| v[10]);
    println!("indexing past the end panics too: {}", caught.is_err());
    // expect is unwrap with a message saying WHY the value must be there.
    let n: u32 = "42".parse().expect("a literal that is a valid number");
    println!("expect gave {n}");
    // In Cargo.toml, `[profile.release] panic = "abort"` makes panics
    // abort the process at once instead of unwinding (smaller binaries).
}

// == A custom error type ==

/// Everything that can go wrong when reading a configuration line such as
/// `"threads = 8"`.
#[derive(Debug, PartialEq)]
enum ConfigError {
    /// The line has no '='.
    MissingEquals { line: String },
    /// The key is not one we know.
    UnknownKey(String),
    /// The value is not a number; wraps the parser's own error.
    BadNumber { key: String, source: ParseIntError },
    /// The number is out of the allowed range.
    OutOfRange { key: String, value: i64, max: i64 },
}

// Display is the message for humans. Keep it short, lower case, without a
// trailing period, and do not repeat the source error's text (callers can
// walk the chain with `source()`).
impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::MissingEquals { line } => write!(f, "missing '=' in line {line:?}"),
            ConfigError::UnknownKey(key) => write!(f, "unknown key {key:?}"),
            ConfigError::BadNumber { key, .. } => write!(f, "value of {key:?} is not a number"),
            ConfigError::OutOfRange { key, value, max } => {
                write!(f, "value {value} of {key:?} is out of range (max {max})")
            }
        }
    }
}

// The Error trait has only provided methods; overriding `source` links the
// wrapped cause.
impl Error for ConfigError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            ConfigError::BadNumber { source, .. } => Some(source),
            _ => None,
        }
    }
}

const KEYS: [(&str, i64); 2] = [("threads", 64), ("retries", 10)];

/// Parses one `key = value` line.
fn parse_line(line: &str) -> Result<(String, i64), ConfigError> {
    let (key, value) = line
        .split_once('=')
        .ok_or_else(|| ConfigError::MissingEquals { line: line.to_string() })?;
    let key = key.trim().to_string();
    let Some(&(_, max)) = KEYS.iter().find(|(k, _)| *k == key) else {
        return Err(ConfigError::UnknownKey(key));
    };
    // map_err converts the parser's error into ours, adding context.
    let value: i64 = value
        .trim()
        .parse()
        .map_err(|source| ConfigError::BadNumber { key: key.clone(), source })?;
    if !(0..=max).contains(&value) {
        return Err(ConfigError::OutOfRange { key, value, max });
    }
    Ok((key, value))
}

/// Prints an error and every cause behind it.
fn report(err: &dyn Error) -> String {
    let mut text = err.to_string();
    let mut cause = err.source();
    while let Some(c) = cause {
        text.push_str(&format!("\n    caused by: {c}"));
        cause = c.source();
    }
    text
}

fn custom_errors() {
    println!("== Custom error type ==");
    for line in ["threads = 8", "threads 8", "color = 3", "retries = many", "retries = 99"] {
        match parse_line(line) {
            Ok((k, v)) => println!("{line:<16} -> ok: {k} = {v}"),
            Err(e) => println!("{line:<16} -> error: {}", report(&e)),
        }
    }
    // Callers can react to specific failures by matching the variant.
    if let Err(ConfigError::OutOfRange { max, .. }) = parse_line("threads = 100") {
        println!("the caller clamps to the maximum, {max}");
    }
}

// == From conversions make ? convert errors ==
//
// An application error that wraps errors from several layers. With a
// `From` impl per wrapped type, each `?` converts automatically.

#[derive(Debug)]
enum AppError {
    Config(ConfigError),
    Parse(ParseIntError),
    Empty,
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Config(_) => write!(f, "bad configuration"),
            AppError::Parse(_) => write!(f, "bad number"),
            AppError::Empty => write!(f, "no input"),
        }
    }
}

impl Error for AppError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            AppError::Config(e) => Some(e),
            AppError::Parse(e) => Some(e),
            AppError::Empty => None,
        }
    }
}

impl From<ConfigError> for AppError {
    fn from(e: ConfigError) -> Self {
        AppError::Config(e)
    }
}

impl From<ParseIntError> for AppError {
    fn from(e: ParseIntError) -> Self {
        AppError::Parse(e)
    }
}

/// Reads a config line and a multiplier; two different error types are
/// converted into AppError by `?` through the From impls above.
fn scaled_setting(line: &str, factor: &str) -> Result<i64, AppError> {
    if line.trim().is_empty() {
        return Err(AppError::Empty);
    }
    let (_, value) = parse_line(line)?; // ConfigError -> AppError
    let factor: i64 = factor.parse()?; // ParseIntError -> AppError
    Ok(value * factor)
}

fn from_conversions() {
    println!("== From and ? ==");
    for (line, factor) in [("retries = 3", "2"), ("retries = x", "2"), ("retries = 3", "two"), ("", "1")] {
        match scaled_setting(line, factor) {
            Ok(v) => println!("({line:?}, {factor:?}) -> {v}"),
            Err(e) => println!("({line:?}, {factor:?}) -> error: {}", report(&e)),
        }
    }
}

// == Box<dyn Error> ==
//
// When you do not need callers to match on error kinds (small tools,
// `main`, prototypes), return `Box<dyn Error>`: any error type converts
// into it with `?`, and even a plain string does via `.into()`.

fn quick_sum(text: &str) -> Result<i64, Box<dyn Error>> {
    if text.is_empty() {
        return Err("empty input".into()); // &str -> Box<dyn Error>
    }
    let mut sum = 0;
    for part in text.split(',') {
        sum += part.trim().parse::<i64>()?; // ParseIntError -> Box<dyn Error>
    }
    let (_, threads) = parse_line("threads = 4")?; // ConfigError -> Box<dyn Error>
    Ok(sum * threads)
}

fn boxed_errors() -> Result<(), Box<dyn Error>> {
    println!("== Box<dyn Error> ==");
    println!("quick_sum(\"1, 2, 3\") = {}", quick_sum("1, 2, 3")?);
    let err = quick_sum("1, x").unwrap_err();
    println!("quick_sum(\"1, x\") error: {err}");
    // A boxed error can be downcast back to its concrete type.
    println!("is it a ParseIntError? {}", err.downcast_ref::<ParseIntError>().is_some());
    println!("quick_sum(\"\") error: {}", quick_sum("").unwrap_err());
    Ok(())
}

// `main` may return `Result<(), E>` where E: Debug. If it returns Err, the
// error is printed with Debug and the process exits with a failure code.
// Here every step succeeds.
fn main() -> Result<(), Box<dyn Error>> {
    // Silence the default panic messages of the demo, then restore them.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    panics();
    std::panic::set_hook(hook);
    custom_errors();
    from_conversions();
    boxed_errors()?;
    Ok(())
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    use std::error::Error;
    use std::fmt;
    use std::num::ParseIntError;

    /// Errors of a tiny age validator.
    #[derive(Debug, PartialEq)]
    pub enum AgeError {
        NotANumber(ParseIntError),
        Negative(i32),
        TooOld(i32),
    }

    // TODO 1: implement `fmt::Display` for `AgeError` with these messages:
    //   NotANumber(_) -> "not a number"
    //   Negative(n)   -> "age cannot be negative: {n}"
    //   TooOld(n)     -> "age {n} is not believable"
    // The stub below compiles but panics; replace its body.
    impl fmt::Display for AgeError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            todo!("match self and write! each message")
        }
    }

    // TODO 2: make `source()` return the ParseIntError for NotANumber and
    // None otherwise. (The default implementation always returns None.)
    impl Error for AgeError {}

    // TODO 3: implement `From<ParseIntError> for AgeError` (producing
    // NotANumber) so that `?` in `parse_age` converts parse errors. Until
    // you write it, use `.map_err(AgeError::NotANumber)?` in parse_age.

    /// TODO 4: parse `text` (trimmed) as an i32 and check it: negative ->
    /// `Negative`, above 150 -> `TooOld`, otherwise Ok.
    /// `parse_age(" 42 ")` is `Ok(42)`, `parse_age("-1")` is
    /// `Err(AgeError::Negative(-1))`.
    ///
    /// Hint: `let n: i32 = text.trim().parse()?;` once TODO 3 is done.
    pub fn parse_age(text: &str) -> Result<i32, AgeError> {
        todo!("parse with ?, then validate")
    }

    /// TODO 5: return the sum of all ages, or the first error. Use
    /// `Box<dyn Error>` as the error type and `?` on `parse_age`.
    /// `total_age(&["1", "2"])` is `Ok(3)`.
    pub fn total_age(items: &[&str]) -> Result<i32, Box<dyn Error>> {
        todo!("loop, parse_age(item)?, add")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    #[should_panic(expected = "division by zero")]
    fn divide_by_zero_panics() {
        divide_or_panic(1, 0);
    }

    #[test]
    fn config_errors() {
        assert_eq!(parse_line("threads = 8"), Ok(("threads".to_string(), 8)));
        assert_eq!(parse_line("color = 1"), Err(ConfigError::UnknownKey("color".to_string())));
        assert!(matches!(parse_line("x"), Err(ConfigError::MissingEquals { .. })));
        let err = parse_line("retries = many").unwrap_err();
        assert_eq!(err.to_string(), "value of \"retries\" is not a number");
        assert!(err.source().is_some());
        assert_eq!(
            parse_line("retries = 11"),
            Err(ConfigError::OutOfRange { key: "retries".to_string(), value: 11, max: 10 })
        );
    }

    #[test]
    fn from_makes_question_mark_convert() {
        assert_eq!(scaled_setting("retries = 3", "2").unwrap(), 6);
        assert!(matches!(scaled_setting("retries = 3", "x"), Err(AppError::Parse(_))));
        assert!(matches!(scaled_setting("nope", "1"), Err(AppError::Config(_))));
        let chain = report(&scaled_setting("retries = x", "1").unwrap_err());
        assert_eq!(
            chain,
            "bad configuration\n    caused by: value of \"retries\" is not a number\n    caused by: invalid digit found in string"
        );
    }

    #[test]
    fn boxed_dyn_error() {
        assert_eq!(quick_sum("1, 2").unwrap(), 12);
        assert_eq!(quick_sum("").unwrap_err().to_string(), "empty input");
        assert!(boxed_errors().is_ok());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_parse_age() {
        assert_eq!(parse_age(" 42 "), Ok(42));
        assert_eq!(parse_age("-1"), Err(AgeError::Negative(-1)));
        assert_eq!(parse_age("200"), Err(AgeError::TooOld(200)));
        assert!(matches!(parse_age("old"), Err(AgeError::NotANumber(_))));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_age_error_display_and_source() {
        assert_eq!(AgeError::Negative(-3).to_string(), "age cannot be negative: -3");
        assert_eq!(AgeError::TooOld(999).to_string(), "age 999 is not believable");
        let e = parse_age("x").unwrap_err();
        assert_eq!(e.to_string(), "not a number");
        assert!(e.source().is_some());
        assert!(AgeError::TooOld(200).source().is_none());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_total_age() {
        assert_eq!(total_age(&["1", "2"]).unwrap(), 3);
        assert_eq!(total_age(&["1", "-2"]).unwrap_err().to_string(), "age cannot be negative: -2");
        assert!(total_age(&["1", "x"]).is_err());
    }
}
