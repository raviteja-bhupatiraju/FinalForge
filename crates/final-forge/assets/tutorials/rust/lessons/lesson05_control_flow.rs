//! # Lesson 05: Control flow: if, loop, while, for
//!
//! Rust has a small set of control-flow constructs, and all of them are
//! expressions:
//!
//! * `if` / `else if` / `else`: the condition must be a `bool` (no
//!   "truthy" integers or empty strings) and needs no parentheses. Braces are
//!   mandatory, so the "dangling else" problem cannot happen.
//! * `loop`: repeat forever until `break`. `break value` makes the loop
//!   produce that value.
//! * `while condition { ... }`: the familiar one.
//! * `for item in iterable { ... }`: the workhorse. It walks anything that
//!   can be turned into an iterator: ranges (`0..10`, `0..=10`), arrays,
//!   vectors, string characters, map entries... There is no C-style
//!   `for (i = 0; i < n; i++)`; you write `for i in 0..n`.
//! * Labels (`'outer: for ...`) let `break` and `continue` target an outer
//!   loop.
//! * `match` (lesson 11) is the fifth and most powerful.
//!
//! Because `for` uses iterators, it never indexes out of bounds and the
//! optimizer removes most bounds checks. Prefer it to `while` with an index.

// == if as an expression ==

/// Classifies a number. Each branch is an expression; all must have the
/// same type, here `&'static str`.
fn classify(n: i32) -> &'static str {
    if n < 0 {
        "negative"
    } else if n == 0 {
        "zero"
    } else if n % 2 == 0 {
        "positive even"
    } else {
        "positive odd"
    }
}

fn if_expressions() {
    println!("== if ==");
    for n in [-4, 0, 7, 10] {
        println!("{n:>3} is {}", classify(n));
    }
    // if as a value, in place of a ternary operator.
    let temperature = 23;
    let advice = if temperature > 20 { "t-shirt" } else { "jacket" };
    println!("{temperature} degrees: wear a {advice}");
    // An if without else has type (), so it cannot be used as a value of
    // another type: `let x = if c { 1 };` is an error.
}

// == loop with a value ==

/// Returns the first power of two that is >= n, computed with `loop` and
/// `break value`.
fn next_power_of_two(n: u32) -> u32 {
    let mut p = 1;
    loop {
        if p >= n {
            break p; // the loop expression evaluates to p
        }
        p *= 2;
    }
}

/// Counts the steps of the Collatz sequence from n down to 1.
fn collatz_steps(mut n: u64) -> u32 {
    let mut steps = 0;
    while n != 1 {
        n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 };
        steps += 1;
    }
    steps
}

fn loops() {
    println!("== loop and while ==");
    println!("next_power_of_two(100) = {}", next_power_of_two(100));
    println!("collatz_steps(27) = {}", collatz_steps(27));

    // `while` with a countdown.
    let mut n = 3;
    while n > 0 {
        print!("{n}... ");
        n -= 1;
    }
    println!("liftoff!");
}

// == for over ranges and iterators ==

fn for_loops() {
    println!("== for ==");
    // a..b excludes b; a..=b includes it.
    let exclusive: Vec<i32> = (1..5).collect();
    let inclusive: Vec<i32> = (1..=5).collect();
    println!("1..5 = {exclusive:?}, 1..=5 = {inclusive:?}");

    // Reverse and step.
    print!("countdown by 2: ");
    for i in (0..=10).rev().step_by(2) {
        print!("{i} ");
    }
    println!();

    // Iterating an array gives its items; `.iter().enumerate()` gives
    // (index, &item) pairs when you also need the position.
    let planets = ["Mercury", "Venus", "Earth"];
    for (i, planet) in planets.iter().enumerate() {
        println!("planet #{} is {planet}", i + 1);
    }

    // Characters of a string.
    let mut vowels = 0;
    for c in "control flow".chars() {
        if "aeiou".contains(c) {
            vowels += 1;
        }
    }
    println!("vowels in \"control flow\": {vowels}");

    // `continue` skips to the next iteration.
    let mut odd_sum = 0;
    for i in 1..=10 {
        if i % 2 == 0 {
            continue;
        }
        odd_sum += i;
    }
    println!("sum of odd numbers 1..=10 = {odd_sum}");
}

// == Labeled breaks and continues ==

/// Finds the first pair (a, b) with 1 <= a <= b <= limit and a * b == target,
/// stopping both loops as soon as it is found.
fn find_factors(target: u32, limit: u32) -> Option<(u32, u32)> {
    let mut found = None;
    'outer: for a in 1..=limit {
        for b in a..=limit {
            if a * b == target {
                found = Some((a, b));
                break 'outer; // leaves both loops
            }
            if a * b > target {
                continue 'outer; // next a: larger b only makes it worse
            }
        }
    }
    found
}

/// Labels work on `loop` too, and a labeled `break` can carry a value.
fn first_negative_row(grid: &[[i32; 3]]) -> Option<usize> {
    let mut row = 0;
    let result = 'search: loop {
        if row == grid.len() {
            break 'search None;
        }
        for value in grid[row] {
            if value < 0 {
                break 'search Some(row);
            }
        }
        row += 1;
    };
    result
}

fn labels() {
    println!("== Labels ==");
    println!("find_factors(91, 20) = {:?}", find_factors(91, 20));
    println!("find_factors(97, 20) = {:?}", find_factors(97, 20));
    let grid = [[1, 2, 3], [4, -5, 6], [-7, 8, 9]];
    println!("first row with a negative: {:?}", first_negative_row(&grid));

    // Even a plain block can carry a label and `break` out early with a
    // value. Useful for "compute or bail out" code without a helper fn.
    let n = 12;
    let size = 'size: {
        if n < 10 {
            break 'size "small";
        }
        if n < 100 {
            break 'size "medium";
        }
        "large"
    };
    println!("{n} is {size}");
}

fn main() {
    if_expressions();
    loops();
    for_loops();
    labels();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: classic FizzBuzz for one number: "FizzBuzz" if `n` is divisible
    /// by 15, "Fizz" if by 3, "Buzz" if by 5, otherwise the number as text.
    ///
    /// Hint: an `if` / `else if` chain whose branches all return `String`;
    /// `n.to_string()` for the last one, `"Fizz".to_string()` for the others.
    pub fn fizzbuzz(n: u32) -> String {
        todo!("if / else if chain")
    }

    /// TODO: return the sum of all multiples of 3 or 5 below `limit`, using
    /// a `for` loop over a range. `sum_multiples(10)` is 3+5+6+9 = 23.
    ///
    /// Hint: `for i in 1..limit` and `if i % 3 == 0 || i % 5 == 0`.
    pub fn sum_multiples(limit: u32) -> u32 {
        todo!("for over a range")
    }

    /// TODO: return the smallest prime number strictly greater than `n`,
    /// using `loop` with `break value`, and a labeled `continue` from an
    /// inner divisor loop. `next_prime(7)` is 11, `next_prime(0)` is 2.
    ///
    /// Hint: `let mut candidate = n + 1;`, then `'next: loop { ... }`; inside,
    /// skip candidates below 2, and for `d in 2..candidate` with
    /// `candidate % d == 0` do `candidate += 1; continue 'next;`.
    pub fn next_prime(n: u32) -> u32 {
        todo!("loop + labeled continue")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn if_is_an_expression() {
        assert_eq!(classify(-1), "negative");
        assert_eq!(classify(0), "zero");
        assert_eq!(classify(4), "positive even");
        assert_eq!(classify(5), "positive odd");
    }

    #[test]
    fn loops_produce_values() {
        assert_eq!(next_power_of_two(100), 128);
        assert_eq!(next_power_of_two(1), 1);
        assert_eq!(collatz_steps(1), 0);
        assert_eq!(collatz_steps(27), 111);
    }

    #[test]
    fn labeled_breaks() {
        assert_eq!(find_factors(91, 20), Some((7, 13)));
        assert_eq!(find_factors(97, 20), None);
        assert_eq!(first_negative_row(&[[1, 2, 3], [4, -5, 6]]), Some(1));
        assert_eq!(first_negative_row(&[[1, 2, 3]]), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_fizzbuzz() {
        assert_eq!(fizzbuzz(1), "1");
        assert_eq!(fizzbuzz(3), "Fizz");
        assert_eq!(fizzbuzz(10), "Buzz");
        assert_eq!(fizzbuzz(30), "FizzBuzz");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_sum_multiples() {
        assert_eq!(sum_multiples(10), 23);
        assert_eq!(sum_multiples(1), 0);
        assert_eq!(sum_multiples(1000), 233_168);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_next_prime() {
        assert_eq!(next_prime(0), 2);
        assert_eq!(next_prime(2), 3);
        assert_eq!(next_prime(7), 11);
        assert_eq!(next_prime(89), 97);
    }
}
