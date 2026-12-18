//! # Lesson 09: Strings, chars and UTF-8
//!
//! Rust has two main string types, and knowing which to use is half the
//! battle:
//!
//! * `String`: an owned, growable, heap-allocated buffer of UTF-8 text. You
//!   own it, you can change it. Think `std::string` or `StringBuilder`.
//! * `&str`: a borrowed string slice (lesson 08): a view of UTF-8 bytes
//!   owned by someone else (a `String`, or the program binary for literals).
//!
//! Rule of thumb: **take `&str` parameters, return or store `String`**. A
//! `&String` coerces to `&str` automatically; going the other way you call
//! `.to_string()`, `String::from(...)`, `.to_owned()` or `.into()`.
//!
//! Strings are always valid **UTF-8**. A character outside ASCII takes 2-4
//! bytes, so:
//!
//! * `s.len()` is the length in BYTES, not characters;
//! * `s[i]` (indexing a single position) does not compile: a byte is not a
//!   character, and Rust refuses to pretend it is;
//! * you choose a view: `s.bytes()` (u8), `s.chars()` (Unicode scalar
//!   values), or `s.char_indices()` (byte offset + char). What users call a
//!   "character" (a grapheme cluster like an emoji with a skin tone) can be
//!   several chars; that needs an external crate.
//!
//! The second half of the lesson is the **formatting syntax** used by
//! `format!`, `println!`, `write!` and friends.

use std::fmt::Write as _; // brings `write!` into scope for Strings

// == String and &str ==

/// Takes `&str`, so it accepts literals, `&String` and slices alike.
fn shout(s: &str) -> String {
    let mut out = s.to_uppercase();
    out.push('!');
    out
}

fn string_basics() {
    println!("== String and &str ==");
    let literal: &str = "hello";
    let mut owned: String = String::from(literal);
    owned.push_str(", world"); // append a &str
    owned.push('.'); // append a char
    println!("owned = {owned:?}, capacity >= len: {}", owned.capacity() >= owned.len());

    // Several ways to build a String from a &str; all do the same.
    let a = "x".to_string();
    let b = String::from("x");
    let c: String = "x".into();
    let d = "x".to_owned();
    println!("all equal: {}", a == b && b == c && c == d);

    // Concatenation. `+` takes the left String by value and a &str on the
    // right; format! is usually clearer and borrows everything.
    let first = String::from("Ada");
    let last = "Lovelace";
    let full = first + " " + last; // `first` is moved into `full`
    let joined = format!("{full} ({})", 1815);
    println!("{joined}");
    println!("shout(&joined) = {}", shout(&joined));

    // Common methods.
    let text = "  Rust is fun, Rust is fast  ";
    println!("trim = {:?}", text.trim());
    println!("replace = {:?}", text.trim().replace("Rust", "Zig"));
    println!("contains(\"fun\") = {}, starts_with(' ') = {}", text.contains("fun"), text.starts_with(' '));
    println!("find(\"is\") = {:?}", text.find("is"));
    let words: Vec<&str> = text.split_whitespace().collect();
    println!("split_whitespace = {words:?}");
    println!("join with '-' = {}", words.join("-"));
    println!("split(',') = {:?}", text.trim().split(',').map(str::trim).collect::<Vec<_>>());
    println!("lines = {:?}", "one\ntwo\r\nthree".lines().collect::<Vec<_>>());
    println!("repeat = {}", "ab".repeat(3));
    println!("parse::<f64>(\"2.5\") = {:?}", "2.5".parse::<f64>());

    // Raw strings need no escaping; byte strings are &[u8; N].
    let raw = r"C:\path\no\escapes";
    let raw_quotes = r#"she said "hi""#;
    let bytes = b"ASCII";
    println!("raw = {raw}, raw_quotes = {raw_quotes}, bytes = {bytes:?}");
    // A backslash at the end of a line continues the string and skips the
    // leading spaces of the next line.
    let long = "one long line \
                written on two";
    println!("{long}");
}

// == UTF-8: bytes and chars ==

/// Reverses a string by characters (not bytes, which would break UTF-8).
fn reverse_chars(s: &str) -> String {
    s.chars().rev().collect()
}

/// Returns the character at char position `n` (not byte position).
fn nth_char(s: &str, n: usize) -> Option<char> {
    s.chars().nth(n)
}

fn utf8() {
    println!("== UTF-8 ==");
    let s = "naïve café 🦀";
    println!("{s:?}: {} bytes, {} chars", s.len(), s.chars().count());
    print!("chars: ");
    for c in s.chars() {
        print!("[{c}]");
    }
    println!();
    print!("first 8 bytes: ");
    for b in s.bytes().take(8) {
        print!("{b:02x} ");
    }
    println!();
    for (i, c) in s.char_indices().filter(|(_, c)| !c.is_ascii()) {
        println!("non-ASCII {c:?} starts at byte {i}, uses {} bytes", c.len_utf8());
    }
    println!("reverse_chars = {}", reverse_chars(s));
    println!("nth_char(s, 2) = {:?}", nth_char(s, 2));
    // From bytes back to text: from_utf8 checks validity.
    let good = String::from_utf8(vec![0x52, 0x75, 0x73, 0x74]);
    let bad = String::from_utf8(vec![0xff, 0xfe]);
    println!("from_utf8(good) = {good:?}");
    println!("from_utf8(bad) is an error: {}", bad.is_err());
    // Chars can be converted case-wise and classified.
    println!("'ß'.to_uppercase() = {}", 'ß'.to_uppercase()); // "SS": one char to two!
}

// == Formatting ==
//
// Inside `{}` the full syntax is `{argument:fill align sign # 0 width .precision type}`,
// all parts optional:
//
//   argument   position (`{0}`), name (`{name}`), or nothing (next one)
//   fill/align `<` left, `>` right, `^` center, with an optional fill char
//   sign       `+` always print the sign
//   #          "alternate" form: `{:#?}` pretty Debug, `{:#x}` adds 0x
//   0          pad numbers with zeros
//   width      minimum width, a number or `name$` / `0$` taken from arguments
//   .precision digits after the point (floats) or max chars (strings)
//   type       `?` Debug, `x` `X` hex, `o` octal, `b` binary, `e` exponent
//
// `Display` (`{}`) is for users and must be implemented by hand (lesson 14
// does it for an error type); `Debug` (`{:?}`) is for programmers and can
// be derived with `#[derive(Debug)]`.

#[derive(Debug)]
struct Point {
    x: i32,
    y: i32,
}

fn formatting() {
    println!("== Formatting ==");
    let pi = std::f64::consts::PI;
    let name = "Ferris";
    println!("positional: {0} {1} {0}", "a", "b");
    println!("named: {who} is {age}", who = name, age = 8);
    println!("captured: {name}");
    // Numbers align right by default, strings left.
    println!("width:     [{:5}] [{:<5}] [{:>5}] [{:^5}] [{:5}]", 42, 42, 42, 42, "ab");
    println!("fill:      [{:*^9}] [{:->6}]", "mid", 7);
    println!("zeros:     [{:05}] [{:+}] [{:+05}]", 42, 42, -42);
    println!("precision: {:.2} {:.0} {:8.3}|", pi, pi, pi);
    println!("width from args: [{:>width$}] [{:>1$}] [{:.*}]", "r", 4, 3, pi, width = 6);
    println!("strings truncated: {:.3}", "abcdef");
    println!("radix:     {:x} {:X} {:#x} {:o} {:b} {:#010b}", 255, 255, 255, 8, 5, 5);
    println!("exponent:  {:e} {:E}", 1234.5, 0.00012);
    println!("Debug str: {:?}  Debug char: {:?}", "quote\"d", '\n');
    let p = Point { x: 3, y: -4 };
    // Fields can be formatted directly, but not with the captured-name
    // shorthand: `{p.x}` is not allowed, only plain identifiers are.
    println!("fields:       x = {}, y = {}", p.x, p.y);
    println!("Debug:        {p:?}");
    println!("pretty Debug: {p:#?}");
    let nested = vec![(1, "one"), (2, "two")];
    println!("Debug vec: {nested:?}");
    // format! builds a String; write! appends to one (needs fmt::Write).
    let mut report = String::new();
    for (i, item) in ["apple", "kiwi"].iter().enumerate() {
        writeln!(report, "{:>2}. {item:<6}|", i + 1).unwrap();
    }
    print!("{report}");
    println!("table row: {}", table_row("Widget", 3, 4.5));
}

/// Formats one row of a price table: name left-aligned in 10 columns,
/// quantity right-aligned in 4, price with two decimals in 8.
fn table_row(name: &str, qty: u32, price: f64) -> String {
    format!("{name:<10}|{qty:>4}|{price:>8.2}")
}

fn main() {
    string_basics();
    utf8();
    formatting();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// TODO: return the number of characters (not bytes) in `s` that are
    /// vowels a, e, i, o, u in either case. `count_vowels("Ünïcode AE")`
    /// is 4 (o, e, A, E; ï and Ü are not plain vowels).
    ///
    /// Hint: `s.chars().filter(|c| "aeiouAEIOU".contains(*c)).count()` or a
    /// `for c in s.chars()` loop.
    pub fn count_vowels(s: &str) -> usize {
        todo!("walk the chars")
    }

    /// TODO: capitalize the first letter of every word (words are separated
    /// by single spaces) and lower-case the rest.
    /// `title_case("hello wORLD")` is `"Hello World"`.
    ///
    /// Hint: for each word from `split(' ')`, take `let mut chars = w.chars();`,
    /// then `chars.next()` is the first char: push its `to_uppercase()`, then
    /// push `chars.as_str().to_lowercase()`. Join the words with " ".
    pub fn title_case(s: &str) -> String {
        todo!("split, fix each word, join")
    }

    /// TODO: format a receipt line: the item name left-aligned and padded
    /// with dots to 12 characters, then the price right-aligned in 7 columns
    /// with 2 decimals. `receipt_line("Tea", 3.5)` is `"Tea.........   3.50"`.
    ///
    /// Hint: `format!("{name:.<12}{price:>7.2}")`.
    pub fn receipt_line(name: &str, price: f64) -> String {
        todo!("one format! call")
    }

    /// TODO: return true if `s` reads the same forwards and backwards,
    /// ignoring case and any character that is not alphanumeric.
    /// `is_palindrome("A man, a plan, a canal: Panama")` is true.
    ///
    /// Hint: collect the cleaned, lower-cased chars into a `Vec<char>`,
    /// then compare it with its reverse.
    pub fn is_palindrome(s: &str) -> bool {
        todo!("clean, then compare")
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn strings_and_utf8() {
        assert_eq!(shout("hi"), "HI!");
        assert_eq!(reverse_chars("añb🦀"), "🦀bña");
        assert_eq!(nth_char("añb", 1), Some('ñ'));
        assert_eq!("añb".len(), 4);
        assert_eq!("añb".chars().count(), 3);
    }

    #[test]
    fn formatting_syntax() {
        assert_eq!(format!("[{:^7}]", "ab"), "[  ab   ]");
        assert_eq!(format!("{:08.3}", -3.14159), "-003.142");
        assert_eq!(format!("{:#06x}", 255), "0x00ff");
        assert_eq!(format!("{0}-{0}-{1}", 1, 2), "1-1-2");
        assert_eq!(format!("{:?}", Point { x: 1, y: 2 }), "Point { x: 1, y: 2 }");
        assert_eq!(table_row("Widget", 3, 4.5), "Widget    |   3|    4.50");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_count_vowels() {
        assert_eq!(count_vowels("Ünïcode AE"), 4);
        assert_eq!(count_vowels("rhythm"), 0);
        assert_eq!(count_vowels(""), 0);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_title_case() {
        assert_eq!(title_case("hello wORLD"), "Hello World");
        assert_eq!(title_case("élan vital"), "Élan Vital");
        assert_eq!(title_case("x"), "X");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_receipt_line() {
        assert_eq!(receipt_line("Tea", 3.5), "Tea.........   3.50");
        assert_eq!(receipt_line("Sandwich", 12.25), "Sandwich....  12.25");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_is_palindrome() {
        assert!(is_palindrome("A man, a plan, a canal: Panama"));
        assert!(is_palindrome("été"));
        assert!(!is_palindrome("Rust"));
        assert!(is_palindrome(""));
    }
}
