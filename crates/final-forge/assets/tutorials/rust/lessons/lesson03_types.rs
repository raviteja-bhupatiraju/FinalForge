//! # Lesson 03: Scalar and compound types
//!
//! Rust is statically typed: every value has a type known at compile time.
//! Most of the time the compiler infers it, but you should know the menu.
//!
//! **Scalar types** hold one value:
//!
//! | kind            | types                                              |
//! |-----------------|----------------------------------------------------|
//! | signed integer  | `i8 i16 i32 i64 i128 isize`                        |
//! | unsigned integer| `u8 u16 u32 u64 u128 usize`                        |
//! | floating point  | `f32 f64` (IEEE 754)                               |
//! | boolean         | `bool` (`true`, `false`), one byte                 |
//! | character       | `char`: one Unicode scalar value, always 4 bytes   |
//!
//! `isize`/`usize` are as wide as a pointer (64 bits on a 64-bit machine);
//! `usize` is the type of indexes and lengths.
//!
//! **Compound types** group values: tuples `(i32, &str, bool)` (fixed size,
//! mixed types) and arrays `[i32; 5]` (fixed size, one type). Growable lists
//! are `Vec<T>` (lesson 16).
//!
//! Two things surprise newcomers:
//!
//! 1. **No implicit numeric conversions.** `let x: i64 = some_i32;` is an
//!    error; you convert explicitly with `as`, `From`/`Into` or `TryFrom`.
//! 2. **Integer overflow is an error, not a silent wrap.** Debug builds
//!    panic on overflow; release builds wrap (two's complement) for speed.
//!    When wrapping, checking or saturating is what you *want*, say so with
//!    the `wrapping_*`, `checked_*`, `saturating_*` and `overflowing_*`
//!    methods shown below.

// == Integers ==

fn integers() {
    println!("== Integers ==");
    // Literal forms. A suffix gives the type: 255u8, 1_000i64.
    let decimal = 98_222;
    let hex = 0xff;
    let octal = 0o77;
    let binary = 0b1111_0000;
    let byte = b'A'; // a u8, only for ASCII characters
    println!("{decimal} {hex} {octal} {binary} {byte}");

    // Every integer type knows its range.
    println!("i8:   {} ..= {}", i8::MIN, i8::MAX);
    println!("u8:   {} ..= {}", u8::MIN, u8::MAX);
    println!("i32:  {} ..= {}", i32::MIN, i32::MAX);
    println!("u64:  0 ..= {}", u64::MAX);
    println!("i128 max has {} digits", i128::MAX.to_string().len());

    // Integer division truncates toward zero; % is the remainder and takes
    // the sign of the left operand. rem_euclid always gives a non-negative
    // result, which is what you want for "wrap around" indexes.
    println!("7 / 2 = {}, -7 / 2 = {}", 7 / 2, -7 / 2);
    println!("-7 % 3 = {}, (-7).rem_euclid(3) = {}", -7 % 3, (-7i32).rem_euclid(3));
    println!("2^10 = {}", 2u32.pow(10));
}

// == Overflow ==
//
// `200u8 + 100` does not fit in a u8. In a debug build `a + b` with those
// values panics ("attempt to add with overflow"). Choose the behavior you
// need explicitly:
//
//   wrapping_add     wraps around modulo 2^bits
//   checked_add      returns Option: None on overflow
//   saturating_add   clamps to MIN or MAX
//   overflowing_add  returns (wrapped result, did_it_overflow)
//
// The same families exist for sub, mul, div, neg, pow, shl and more. For
// whole-program wrapping arithmetic there is also `std::num::Wrapping<T>`.

/// Adds two bytes four ways and returns the four results.
fn overflow_demo(a: u8, b: u8) -> (u8, Option<u8>, u8, (u8, bool)) {
    (
        a.wrapping_add(b),
        a.checked_add(b),
        a.saturating_add(b),
        a.overflowing_add(b),
    )
}

fn overflow() {
    println!("== Overflow ==");
    let (w, c, s, o) = overflow_demo(200, 100);
    println!("200u8 + 100: wrapping {w}, checked {c:?}, saturating {s}, overflowing {o:?}");
    let (w, c, s, o) = overflow_demo(20, 10);
    println!("20u8 + 10:   wrapping {w}, checked {c:?}, saturating {s}, overflowing {o:?}");
    println!("i8::MIN.checked_abs() = {:?}", i8::MIN.checked_abs());
    println!("i32::MAX.wrapping_add(1) = {}", i32::MAX.wrapping_add(1));
    println!("0u32.saturating_sub(5) = {}", 0u32.saturating_sub(5));
}

// == Floats, bools and chars ==

fn floats_bools_chars() {
    println!("== Floats ==");
    let x = 2.0; // f64 by default
    let y: f32 = 3.0;
    println!("x / 3 = {}", x / 3.0);
    println!("y / 3 = {}", y / 3.0);
    // The classic: 0.1 + 0.2 is not exactly 0.3. Compare with a tolerance.
    let sum = 0.1 + 0.2;
    println!("0.1 + 0.2 = {sum}, == 0.3? {}", sum == 0.3);
    println!("close enough? {}", (sum - 0.3f64).abs() < 1e-10);
    // Floats have special values. NaN is not equal to anything, not even
    // itself, which is why f64 implements PartialEq but not Eq.
    let nan = f64::NAN;
    println!("1/0 = {}, NaN == NaN? {}", 1.0f64 / 0.0, nan == nan);
    println!("sqrt(2) = {:.5}, pi = {:.5}", 2f64.sqrt(), std::f64::consts::PI);

    println!("== Bools ==");
    let t = true;
    let f: bool = false;
    // && and || short-circuit; ! is not.
    println!("t && f = {}, t || f = {}, !t = {}", t && f, t || f, !t);

    println!("== Chars ==");
    // A char is a Unicode scalar value written in single quotes; strings use
    // double quotes. Not just ASCII.
    let letters = ['a', 'Z', 'é', '中', '🦀'];
    for c in letters {
        println!(
            "{c:?}: alphabetic {}, uppercase {}, code point U+{:04X}, {} byte(s) in UTF-8",
            c.is_alphabetic(),
            c.is_uppercase(),
            c as u32,
            c.len_utf8()
        );
    }
    println!("'7'.to_digit(10) = {:?}", '7'.to_digit(10));
}

// == Casts with `as` ==
//
// `as` converts between primitive types. It never fails, which is exactly
// why you must know what it does at the edges:
//   * int -> narrower int: truncates (keeps the low bits)
//   * signed <-> unsigned of the same width: reinterprets the bits
//   * float -> int: rounds toward zero and saturates; NaN becomes 0
//   * int -> float: nearest representable value
//   * u8 -> char only (other ints need char::from_u32, which can fail)
// For conversions that must not lose information, prefer `From`/`Into`
// (lossless, e.g. u8 -> u32) and `TryFrom` (checked, returns Result).

fn casts() {
    println!("== Casts ==");
    println!("300i32 as u8   = {}", 300i32 as u8);
    println!("-1i32 as u32   = {}", -1i32 as u32);
    println!("3.99f64 as i32 = {}", 3.99f64 as i32);
    println!("-1.5 as u8     = {}", -1.5f64 as u8);
    println!("1e10 as i32    = {}", 1e10f64 as i32);
    println!("97u8 as char   = {:?}", 97u8 as char);
    println!("'A' as u8      = {}", 'A' as u8);
    let wide: u32 = u32::from(200u8); // lossless, cannot fail
    let narrow = u8::try_from(300u32); // checked
    println!("u32::from(200u8) = {wide}, u8::try_from(300u32) = {narrow:?}");
}

// == Tuples and arrays ==

/// Returns the minimum and maximum of an array as a tuple.
fn min_max(values: [i32; 5]) -> (i32, i32) {
    let mut lo = values[0];
    let mut hi = values[0];
    for v in values {
        if v < lo {
            lo = v;
        }
        if v > hi {
            hi = v;
        }
    }
    (lo, hi)
}

fn compound() {
    println!("== Tuples ==");
    let person: (&str, u32, bool) = ("Ada", 36, true);
    // Access by position, or destructure.
    println!("name {}, age {}, active {}", person.0, person.1, person.2);
    let (name, age, _) = person;
    println!("destructured: {name} is {age}");
    let (lo, hi) = min_max([3, -2, 9, 4, 0]);
    println!("min_max = ({lo}, {hi})");

    println!("== Arrays ==");
    let days = ["Mon", "Tue", "Wed", "Thu", "Fri"];
    let zeros = [0u8; 8]; // [value; length]
    let grid = [[1, 2, 3], [4, 5, 6]]; // 2 rows, 3 columns
    println!("days[0] = {}, len = {}", days[0], days.len());
    println!("zeros = {zeros:?}");
    println!("grid[1][2] = {}", grid[1][2]);
    // Indexing is bounds-checked: days[10] would panic instead of reading
    // random memory. `get` returns an Option instead of panicking.
    println!("days.get(10) = {:?}", days.get(10));
    // The length is part of the type: [i32; 3] and [i32; 4] are different
    // types. Arrays live on the stack and are Copy when their items are.
    println!("size of [u8; 8] = {} bytes", std::mem::size_of::<[u8; 8]>());
}

// == Type aliases, unit and never ==
//
// `type` gives an existing type a second name. It does not create a new
// type (for that, wrap it in a struct, lesson 10).
type Meters = f64;
type Point3 = (Meters, Meters, Meters);

fn distance_from_origin(p: Point3) -> Meters {
    (p.0 * p.0 + p.1 * p.1 + p.2 * p.2).sqrt()
}

// The unit type `()` has exactly one value, also written `()`. Functions
// without a return type return it, like `void` elsewhere but a real value.
fn returns_unit() {}

// The never type `!` is the type of expressions that never produce a value:
// `panic!()`, `loop {}` without break, `return`, `continue`,
// `std::process::exit`. Because it never produces a value it fits any type,
// which is why `todo!()` can stand in for any function body.
fn parse_or_default(s: &str) -> i32 {
    let n: i32 = match s.parse() {
        Ok(n) => n,
        Err(_) => return -1, // `return` has type `!`, so it fits the i32 arm
    };
    n
}

fn aliases_unit_never() {
    println!("== Aliases, unit and never ==");
    println!("distance = {}", distance_from_origin((2.0, 3.0, 6.0)));
    let unit = returns_unit();
    println!("returns_unit() = {unit:?}, size {} bytes", std::mem::size_of::<()>());
    println!("parse_or_default(\"12\") = {}, (\"x\") = {}", parse_or_default("12"), parse_or_default("x"));
}

fn main() {
    integers();
    overflow();
    floats_bools_chars();
    casts();
    compound();
    aliases_unit_never();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: multiply two `u32` values, returning `None` instead of
    /// overflowing. `safe_mul(3, 4)` is `Some(12)`,
    /// `safe_mul(u32::MAX, 2)` is `None`.
    ///
    /// Hint: one method call of the `checked_*` family.
    pub fn safe_mul(a: u32, b: u32) -> Option<u32> {
        todo!("use a checked_ method")
    }

    /// TODO: convert a temperature in Celsius (`f64`) to Fahrenheit and
    /// round it to the nearest whole degree as an `i32`.
    /// `to_fahrenheit(100.0)` is 212, `to_fahrenheit(-40.0)` is -40,
    /// `to_fahrenheit(36.6)` is 98.
    ///
    /// Hint: `f = c * 9.0 / 5.0 + 32.0`, then `.round()` and `as i32`.
    pub fn to_fahrenheit(celsius: f64) -> i32 {
        todo!("compute, round, cast")
    }

    /// TODO: return a tuple `(sum, average)` of the array, where `sum` is an
    /// `i64` (convert each `i32` before adding so it cannot overflow) and
    /// `average` is an `f64`. `sum_and_average([1, 2, 3, 4])` is
    /// `(10, 2.5)`.
    ///
    /// Hint: `i64::from(x)` or `x as i64`; `sum as f64 / 4.0`.
    pub fn sum_and_average(values: [i32; 4]) -> (i64, f64) {
        todo!("loop over the array")
    }

    /// TODO: return the char that is `shift` letters after `c` in the
    /// lowercase alphabet, wrapping from 'z' to 'a' (a Caesar shift). Only
    /// lowercase ASCII letters are passed in. `caesar('a', 3)` is 'd',
    /// `caesar('y', 3)` is 'b'.
    ///
    /// Hint: `(c as u8 - b'a' + shift) % 26 + b'a'`, then `as char`.
    pub fn caesar(c: char, shift: u8) -> char {
        todo!("work in u8, then cast back")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn overflow_methods() {
        assert_eq!(overflow_demo(200, 100), (44, None, 255, (44, true)));
        assert_eq!(overflow_demo(1, 2), (3, Some(3), 3, (3, false)));
    }

    #[test]
    fn as_casts_at_the_edges() {
        assert_eq!(300i32 as u8, 44);
        assert_eq!(-1i32 as u32, u32::MAX);
        assert_eq!(3.99f64 as i32, 3);
        assert_eq!(f64::NAN as i32, 0);
        assert!(u8::try_from(300u32).is_err());
    }

    #[test]
    fn tuples_arrays_aliases() {
        assert_eq!(min_max([3, -2, 9, 4, 0]), (-2, 9));
        assert_eq!(distance_from_origin((2.0, 3.0, 6.0)), 7.0);
        assert_eq!(parse_or_default("x"), -1);
        assert_eq!('🦀'.len_utf8(), 4);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_safe_mul() {
        assert_eq!(safe_mul(3, 4), Some(12));
        assert_eq!(safe_mul(u32::MAX, 2), None);
        assert_eq!(safe_mul(0, u32::MAX), Some(0));
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_to_fahrenheit() {
        assert_eq!(to_fahrenheit(100.0), 212);
        assert_eq!(to_fahrenheit(-40.0), -40);
        assert_eq!(to_fahrenheit(36.6), 98);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_sum_and_average() {
        assert_eq!(sum_and_average([1, 2, 3, 4]), (10, 2.5));
        let (sum, avg) = sum_and_average([i32::MAX; 4]);
        assert_eq!(sum, 4 * i32::MAX as i64);
        assert_eq!(avg, i32::MAX as f64);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_caesar() {
        assert_eq!(caesar('a', 3), 'd');
        assert_eq!(caesar('y', 3), 'b');
        assert_eq!(caesar('m', 0), 'm');
        assert_eq!(caesar('z', 26), 'z');
    }
}
