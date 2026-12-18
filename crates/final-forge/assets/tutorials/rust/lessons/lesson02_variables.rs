//! # Lesson 02: Variables, mutability, shadowing and constants
//!
//! In most languages a variable is a named box you can refill at will. Rust
//! flips the default: a `let` binding is **immutable** unless you write
//! `let mut`. This is not about performance; it is about reading code. When
//! you see `let total = ...` you know `total` never changes below that line,
//! so you do not have to scan the rest of the function to find out.
//!
//! The lesson covers:
//!
//! * `let` and `let mut`, and the compile error you get for assigning to an
//!   immutable binding;
//! * type inference and type annotations;
//! * declaring first and initializing later (the compiler checks that every
//!   path initializes the variable before use);
//! * **shadowing**: a new `let` with the same name creates a new variable,
//!   possibly of a different type;
//! * scopes: a variable lives until the end of the block that declared it;
//! * `const` (a compile-time value, inlined wherever it is used) and
//!   `static` (a single value at a fixed address for the whole program).
//!
//! Compared with other languages: `let` is like `const` in JavaScript or
//! `final` in Java, `let mut` like `let` / a plain variable. Rust has no
//! uninitialized reads (unlike C) and no `null` (lesson 13 shows `Option`).

// == Constants and statics ==
//
// `const` items must have an explicit type and a value the compiler can
// compute at compile time (arithmetic, other consts, `const fn` calls). The
// convention is SCREAMING_SNAKE_CASE. A const has no fixed address: every use
// is as if you had typed the value there.
const SECONDS_PER_HOUR: u32 = 60 * 60;
const MAX_PLAYERS: usize = 4;

// A `const fn` can be called in a const context, as here.
const fn hours(n: u32) -> u32 {
    n * SECONDS_PER_HOUR
}
const SECONDS_PER_DAY: u32 = hours(24);

// A `static` is one value that lives for the whole run of the program, at
// one address. Use it for larger tables or when an address matters. A
// `static mut` exists but reading or writing it needs `unsafe` (data races!);
// lesson 24 shows the safe alternatives (atomics, Mutex, OnceLock).
static GREETING: &str = "hello from a static";
static PRIMES: [u32; 5] = [2, 3, 5, 7, 11];

fn constants() {
    println!("== Constants and statics ==");
    println!("seconds per hour: {SECONDS_PER_HOUR}");
    println!("seconds per day:  {SECONDS_PER_DAY}");
    println!("max players:      {MAX_PLAYERS}");
    println!("GREETING:         {GREETING}");
    println!("PRIMES:           {PRIMES:?}");
    // Constants can also be declared inside a function; they are then only
    // visible there.
    const LOCAL_LIMIT: i32 = -1;
    println!("local const:      {LOCAL_LIMIT}");
}

// == Immutable and mutable bindings ==

fn mutability() {
    println!("== Mutability ==");
    let x = 5;
    // x = 6;  // error[E0384]: cannot assign twice to immutable variable `x`
    println!("x = {x}");

    let mut counter = 0;
    counter += 1;
    counter += 1;
    println!("counter after two increments = {counter}");

    // The compiler infers types from use. Here `scores` becomes Vec<i32>.
    let mut scores = Vec::new();
    scores.push(10);
    scores.push(20);
    println!("scores = {scores:?}");

    // An annotation is needed when inference has nothing to go on, or when
    // you want a type other than the default (integers default to i32,
    // floats to f64).
    let big: u64 = 5_000_000_000; // underscores are just for readability
    let ratio: f32 = 0.5;
    println!("big = {big}, ratio = {ratio}");
}

/// Declare first, assign later. The compiler proves that `label` is set on
/// every path before it is read, so there is no "uninitialized" bug, and
/// `label` does not even need `mut` because it is assigned exactly once.
fn describe(n: i32) -> &'static str {
    let label;
    if n < 0 {
        label = "negative";
    } else if n == 0 {
        label = "zero";
    } else {
        label = "positive";
    }
    label
}

// == Shadowing ==
//
// Writing `let x = ...` again does not modify the old `x`: it declares a
// brand new variable that hides ("shadows") the old one from that point on.
// Two big uses:
//
// 1. Transform a value step by step while keeping one good name, without
//    making it mutable.
// 2. Change the type: parse a `&str` into a number under the same name.
//
// Shadowing inside an inner block ends with the block: the outer variable
// is visible again afterwards.

/// Parses a string with optional surrounding spaces and returns the number
/// doubled. The name `input` is reused three times: the parameter (&str),
/// the trimmed text (&str again) and finally the parsed number (i64).
fn parse_and_double(input: &str) -> i64 {
    let input = input.trim(); // still &str, spaces gone
    let input: i64 = input.parse().unwrap_or(0); // now an i64
    input * 2
}

fn shadowing() {
    println!("== Shadowing ==");
    let x = 5;
    let x = x + 1; // a new x, equal to 6
    {
        let x = x * 2; // inner x shadows the outer one in this block
        println!("inner block x = {x}");
    }
    println!("outer x = {x}");

    let spaces = "   ";
    let spaces = spaces.len(); // &str -> usize, same name
    println!("spaces = {spaces}");

    println!("parse_and_double(\" 21 \") = {}", parse_and_double(" 21 "));

    // Contrast: `mut` cannot change the type.
    // let mut s = "   ";
    // s = s.len(); // error[E0308]: mismatched types
}

// == Scopes ==
//
// A variable lives from its `let` to the end of the enclosing block `{}`.
// Blocks are expressions too (lesson 04): the last expression without a
// semicolon is the block's value.

fn scopes() {
    println!("== Scopes ==");
    let outer = 1;
    let sum = {
        let inner = 10;
        outer + inner // the value of the block
    };
    // `inner` does not exist here any more.
    println!("sum = {sum}");

    // Unused variables produce a warning; a leading underscore says "I know".
    let _unused = 42;

    // Destructuring: one `let` can bind several names (lesson 12 has more).
    let (a, mut b) = (1, 2);
    b += a;
    println!("a = {a}, b = {b}");
}

fn main() {
    constants();
    mutability();
    println!("describe(-3) = {}, describe(0) = {}", describe(-3), describe(0));
    shadowing();
    scopes();
}

// == Exercises ==
//
// Exercise functions are only called by the tests, and their stubs ignore
// their parameters, so this module silences those two warnings.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: define a constant `MINUTES_PER_WEEK: u32` equal to the number of
    /// minutes in a week, computed from smaller numbers (not typed in as
    /// 10080), and return it from this function.
    ///
    /// Hint: `const MINUTES_PER_WEEK: u32 = 7 * 24 * 60;` can live right
    /// inside the function body.
    pub fn minutes_per_week() -> u32 {
        todo!("declare a const and return it")
    }

    /// TODO: return the sum `1 + 2 + ... + n` using a `let mut total` and a
    /// `for i in 1..=n` loop. `sum_up_to(0)` is 0.
    ///
    /// Hint: `total += i;` inside the loop, then return `total`.
    pub fn sum_up_to(n: u64) -> u64 {
        todo!("accumulate into a mutable variable")
    }

    /// TODO: `text` holds a number with spaces around it, like `"  7 "`.
    /// Using shadowing (three `let text = ...` lines, no `mut`), trim it,
    /// parse it as an `i32` (use 0 if it does not parse) and return the
    /// square. `square_of_text(" 7 ")` is 49, `square_of_text("x")` is 0.
    ///
    /// Hint: `text.trim()`, then `text.parse().unwrap_or(0)` with a type
    /// annotation `let text: i32 = ...`.
    pub fn square_of_text(text: &str) -> i32 {
        todo!("shadow text twice, then square it")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn consts_are_computed() {
        assert_eq!(SECONDS_PER_HOUR, 3600);
        assert_eq!(SECONDS_PER_DAY, 86_400);
        assert_eq!(PRIMES.len(), 5);
    }

    #[test]
    fn describe_initializes_on_every_path() {
        assert_eq!(describe(-1), "negative");
        assert_eq!(describe(0), "zero");
        assert_eq!(describe(9), "positive");
    }

    #[test]
    fn shadowing_changes_type() {
        assert_eq!(parse_and_double(" 21 "), 42);
        assert_eq!(parse_and_double("oops"), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_minutes_per_week() {
        assert_eq!(minutes_per_week(), 10_080);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_sum_up_to() {
        assert_eq!(sum_up_to(0), 0);
        assert_eq!(sum_up_to(1), 1);
        assert_eq!(sum_up_to(100), 5050);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_square_of_text() {
        assert_eq!(square_of_text(" 7 "), 49);
        assert_eq!(square_of_text("-3"), 9);
        assert_eq!(square_of_text("x"), 0);
    }
}
