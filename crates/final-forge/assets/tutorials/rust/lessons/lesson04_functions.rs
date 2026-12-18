//! # Lesson 04: Functions, statements and expressions
//!
//! Functions are declared with `fn`, parameters always carry a type, and the
//! return type follows `->`. Rust does not infer function signatures: the
//! signature is a contract that the compiler checks on both sides, and it is
//! what lets type inference stay local and fast inside function bodies.
//!
//! The most important idea of this lesson is that Rust is an
//! **expression language**. Almost everything produces a value: blocks,
//! `if`, `match`, `loop`. A function body is a block, and the value of a
//! block is its last expression *without a semicolon*. That is why most Rust
//! functions end in a bare value instead of `return value;`.
//!
//! * A **statement** performs an action and produces no value: a `let`
//!   binding, or an expression followed by `;` (the semicolon throws the
//!   value away, leaving `()`).
//! * An **expression** evaluates to a value: `5`, `a + b`, `f(x)`, `{ ... }`,
//!   `if c { 1 } else { 2 }`.
//!
//! The classic beginner error is an extra semicolon at the end of a function:
//! `fn two() -> i32 { 2; }` fails with "expected `i32`, found `()`", and the
//! compiler even suggests removing the semicolon.
//!
//! Other points: functions can be declared in any order (no forward
//! declarations), can be nested inside other functions, there is no function
//! overloading and no default arguments (use different names, `Option`
//! parameters or a builder), and a function that never returns has the
//! return type `!` (a *diverging* function).

// == Basics ==

/// A function with parameters and a return value. The body is a single
/// expression, so no `return` is needed.
fn add(a: i32, b: i32) -> i32 {
    a + b
}

/// `return` exists for early exits. Here it handles the special case first.
fn safe_divide(a: i32, b: i32) -> i32 {
    if b == 0 {
        return 0;
    }
    a / b
}

/// A function with no `->` returns the unit value `()`.
fn print_labeled(label: &str, value: i32) {
    println!("{label}: {value}");
}

/// Several results come back as a tuple.
fn div_rem(a: i32, b: i32) -> (i32, i32) {
    (a / b, a % b)
}

fn basics() {
    println!("== Basics ==");
    print_labeled("add(2, 3)", add(2, 3));
    print_labeled("safe_divide(7, 0)", safe_divide(7, 0));
    let (q, r) = div_rem(17, 5);
    println!("div_rem(17, 5) = ({q}, {r})");
    // Functions are values too: `fn(i32, i32) -> i32` is a function pointer
    // type. Lesson 17 shows closures, which are more flexible.
    let op: fn(i32, i32) -> i32 = add;
    println!("through a function pointer: {}", op(10, 20));
    println!("apply_twice(add_one, 5) = {}", apply_twice(add_one, 5));
}

fn add_one(x: i32) -> i32 {
    x + 1
}

/// A function that takes another function as a parameter.
fn apply_twice(f: fn(i32) -> i32, x: i32) -> i32 {
    f(f(x))
}

// == Statements and expressions ==

fn statements_and_expressions() {
    println!("== Statements and expressions ==");
    // `let` is a statement; it has no value, so `let a = (let b = 1);` is
    // an error (unlike `a = b = 1` in C).
    let x = 5;

    // A block is an expression. Its value is its last expression.
    let y = {
        let doubled = x * 2;
        doubled + 1 // no semicolon: this is the block's value
    };
    println!("block value y = {y}");

    // With a semicolon, the block's value is `()`.
    let nothing = {
        let _ = x * 2;
    };
    println!("block ending in ';' = {nothing:?}");

    // `if` is an expression, so there is no separate ternary operator.
    let parity = if x % 2 == 0 { "even" } else { "odd" };
    println!("{x} is {parity}");

    // Assignment is an expression of type (), which is why `if (a = b)`
    // bugs from C cannot happen: the condition must be a bool.
    let mut z = 0;
    println!("z starts at {z}");
    let assigned = z = 3;
    println!("z = {z}, value of the assignment = {assigned:?}");
}

/// Computes `x^2 + 2x + 1` with a block that names intermediate steps.
fn polynomial(x: i64) -> i64 {
    let square = x * x;
    let linear = 2 * x;
    square + linear + 1
}

// == Nested functions and recursion ==

fn factorial(n: u64) -> u64 {
    // A helper function declared inside another is visible only there. It
    // cannot see the outer function's local variables (closures can).
    fn go(n: u64, acc: u64) -> u64 {
        if n <= 1 { acc } else { go(n - 1, acc * n) }
    }
    go(n, 1)
}

fn fibonacci(n: u32) -> u64 {
    match n {
        0 => 0,
        1 => 1,
        _ => fibonacci(n - 1) + fibonacci(n - 2),
    }
}

fn recursion() {
    println!("== Nested functions and recursion ==");
    println!("factorial(10) = {}", factorial(10));
    let fibs: Vec<u64> = (0..10).map(fibonacci).collect();
    println!("first fibonacci numbers: {fibs:?}");
    println!("polynomial(3) = {}", polynomial(3));
}

// == Diverging functions ==
//
// A function whose return type is `!` never returns: it panics, exits the
// process or loops forever. Because `!` converts to any type, a call to such
// a function can sit wherever any value is expected.

fn fail(message: &str) -> ! {
    panic!("fatal: {message}");
}

/// Uses a diverging call in one arm. The arm has type `!`, so it is
/// compatible with the `u8` produced by the other arm.
fn digit_value(c: char) -> u8 {
    match c.to_digit(10) {
        Some(d) => d as u8,
        None => fail("not a digit"),
    }
}

fn diverging() {
    println!("== Diverging functions ==");
    println!("digit_value('7') = {}", digit_value('7'));
    // digit_value('x') would panic with "fatal: not a digit". We catch the
    // panic here only to show it without stopping the program; normal code
    // does not do this (lesson 14 explains panics).
    let result = std::panic::catch_unwind(|| digit_value('x'));
    println!("digit_value('x') panicked? {}", result.is_err());
}

fn main() {
    basics();
    statements_and_expressions();
    recursion();
    // Silence the panic message the hook would print, then restore it.
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    diverging();
    std::panic::set_hook(hook);
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: return the larger of the two numbers, written as a single `if`
    /// expression with no `return` keyword and no semicolon at the end.
    ///
    /// Hint: `if a > b { a } else { b }` is already the whole body.
    pub fn max_of(a: i32, b: i32) -> i32 {
        todo!("one if expression")
    }

    /// TODO: return the greatest common divisor of `a` and `b` using
    /// recursion (Euclid): gcd(a, 0) = a, gcd(a, b) = gcd(b, a % b).
    /// `gcd(48, 18)` is 6.
    ///
    /// Hint: the function calls itself; the base case is `b == 0`.
    pub fn gcd(a: u64, b: u64) -> u64 {
        todo!("Euclid's algorithm")
    }

    /// TODO: return the number of digits of `n` in base 10 (0 has one digit)
    /// together with their sum, as a tuple. `digits(9045)` is `(4, 18)`.
    ///
    /// Hint: loop with `n % 10` and `n /= 10`; shadow `n` with `let mut n = n;`.
    pub fn digits(n: u32) -> (u32, u32) {
        todo!("peel off digits")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn simple_functions() {
        assert_eq!(add(2, 3), 5);
        assert_eq!(safe_divide(7, 0), 0);
        assert_eq!(div_rem(17, 5), (3, 2));
        assert_eq!(apply_twice(add_one, 5), 7);
        assert_eq!(polynomial(3), 16);
    }

    #[test]
    fn recursion_works() {
        assert_eq!(factorial(0), 1);
        assert_eq!(factorial(10), 3_628_800);
        assert_eq!(fibonacci(10), 55);
    }

    #[test]
    fn digit_value_of_digits() {
        assert_eq!(digit_value('3'), 3);
    }

    #[test]
    #[should_panic(expected = "not a digit")]
    fn diverging_function_panics_on_bad_input() {
        digit_value('x');
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_max_of() {
        assert_eq!(max_of(1, 2), 2);
        assert_eq!(max_of(-5, -9), -5);
        assert_eq!(max_of(4, 4), 4);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_gcd() {
        assert_eq!(gcd(48, 18), 6);
        assert_eq!(gcd(17, 5), 1);
        assert_eq!(gcd(10, 0), 10);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_digits() {
        assert_eq!(digits(9045), (4, 18));
        assert_eq!(digits(0), (1, 0));
        assert_eq!(digits(7), (1, 7));
    }
}
