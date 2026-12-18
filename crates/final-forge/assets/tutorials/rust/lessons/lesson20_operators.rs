// Lesson 20: Operator overloading, derive and the standard conversion traits
//
// Rust has no special syntax for operator overloading: every operator is a
// method of a trait in `std::ops` or `std::cmp`.  `a + b` is sugar for
// `std::ops::Add::add(a, b)`, `a == b` for `PartialEq::eq(&a, &b)`, `v[i]`
// for `*Index::index(&v, i)`.  Implement the trait and the operator works
// for your type.  You cannot invent NEW operators, and you cannot change
// precedence: only the existing ones can be given meaning.
//
// Many standard traits can be implemented automatically with `#[derive]`:
//
//   Debug       {:?} formatting (for programmers)
//   Clone       explicit deep copy: `x.clone()`
//   Copy        implicit bitwise copy instead of a move (only for types
//               whose fields are all Copy; no heap data, no Drop)
//   PartialEq   == and != (field by field)
//   Eq          marker: equality is reflexive (x == x always; f64 is not)
//   PartialOrd  < <= > >= (fields compared in declaration order)
//   Ord         total ordering, needed for sort() and BTreeMap keys
//   Hash        needed for HashMap/HashSet keys (must agree with Eq)
//   Default     a value with every field set to its default
//
// And a family of CONVERSION traits gives the language a uniform vocabulary:
// From/Into, TryFrom/TryInto, FromStr (`parse`), AsRef, Display/ToString.

use std::collections::{BTreeSet, HashSet};
use std::fmt;
use std::ops::{Add, AddAssign, Index, IndexMut, Mul, Neg, Sub};
use std::str::FromStr;

// ---------------------------------------------------------------------------
// Arithmetic operators on a value type
// ---------------------------------------------------------------------------

// A 2D vector.  `Copy` makes `a + b` leave `a` and `b` usable afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct V2 {
    x: f64,
    y: f64,
}

impl Add for V2 {
    type Output = V2; // the result type of `+`
    fn add(self, o: V2) -> V2 {
        V2 { x: self.x + o.x, y: self.y + o.y }
    }
}

impl Sub for V2 {
    type Output = V2;
    fn sub(self, o: V2) -> V2 {
        V2 { x: self.x - o.x, y: self.y - o.y }
    }
}

// The right-hand side can be a different type: V2 * f64 (scaling).
impl Mul<f64> for V2 {
    type Output = V2;
    fn mul(self, k: f64) -> V2 {
        V2 { x: self.x * k, y: self.y * k }
    }
}

// Unary minus.
impl Neg for V2 {
    type Output = V2;
    fn neg(self) -> V2 {
        V2 { x: -self.x, y: -self.y }
    }
}

// Compound assignment `+=` is a separate trait.
impl AddAssign for V2 {
    fn add_assign(&mut self, o: V2) {
        self.x += o.x;
        self.y += o.y;
    }
}

// ---------------------------------------------------------------------------
// Display vs Debug
// ---------------------------------------------------------------------------

// Debug ({:?}) is for developers and can be derived.  Display ({}) is for
// users and must be written by hand, because only you know what your type
// should look like to a user.  Implementing Display also gives you
// `.to_string()` for free (a blanket impl of ToString).
impl fmt::Display for V2 {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        // Respect a precision if the caller gave one: format!("{:.1}", v).
        match f.precision() {
            Some(p) => write!(f, "({:.*}, {:.*})", p, self.x, p, self.y),
            None => write!(f, "({}, {})", self.x, self.y),
        }
    }
}

// ---------------------------------------------------------------------------
// Index and IndexMut
// ---------------------------------------------------------------------------

/// A tiny grid stored as one flat Vec, indexed by (row, col).
struct Grid {
    cols: usize,
    cells: Vec<char>,
}

impl Index<(usize, usize)> for Grid {
    type Output = char;
    fn index(&self, (r, c): (usize, usize)) -> &char {
        &self.cells[r * self.cols + c]
    }
}

impl IndexMut<(usize, usize)> for Grid {
    fn index_mut(&mut self, (r, c): (usize, usize)) -> &mut char {
        &mut self.cells[r * self.cols + c]
    }
}

// ---------------------------------------------------------------------------
// Comparison traits and derive
// ---------------------------------------------------------------------------

// Derived ordering compares fields top to bottom, so put the most important
// field first.  Here versions sort by major, then minor, then patch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

// For enums, derived ordering follows the order of the variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Level {
    Low,
    Medium,
    High,
}

// A hand-written PartialEq: two usernames are equal ignoring case.  If you
// implement Hash by hand too, it MUST agree: equal values, equal hashes.
#[derive(Debug, Clone)]
struct Username(String);

impl PartialEq for Username {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}
impl Eq for Username {}
impl std::hash::Hash for Username {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.to_ascii_lowercase().hash(state);
    }
}

// ---------------------------------------------------------------------------
// Conversions: From/Into, TryFrom/TryInto, FromStr, AsRef
// ---------------------------------------------------------------------------

// Implement `From`; you get `Into` in the other direction for free.
impl From<(f64, f64)> for V2 {
    fn from((x, y): (f64, f64)) -> V2 {
        V2 { x, y }
    }
}

// TryFrom: a conversion that can fail.  Percent accepts only 0..=100.
#[derive(Debug, PartialEq)]
struct Percent(u8);

impl TryFrom<i32> for Percent {
    type Error = String;
    fn try_from(v: i32) -> Result<Self, Self::Error> {
        if (0..=100).contains(&v) {
            Ok(Percent(v as u8))
        } else {
            Err(format!("{v} is not a percentage"))
        }
    }
}

// FromStr powers `str::parse`.  "1.2.3" -> Version.
impl FromStr for Version {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let parts: Vec<&str> = s.trim().split('.').collect();
        let [major, minor, patch] = parts.as_slice() else {
            return Err(format!("expected major.minor.patch, got {s:?}"));
        };
        let num = |p: &str| p.parse::<u32>().map_err(|e| format!("{p:?}: {e}"));
        Ok(Version { major: num(major)?, minor: num(minor)?, patch: num(patch)? })
    }
}

// AsRef<str> accepts anything that can be cheaply viewed as a &str:
// &str, String, &String, Box<str>...  A friendly signature for APIs.
fn shout<S: AsRef<str>>(s: S) -> String {
    s.as_ref().to_uppercase()
}

// `impl Into<String>` lets callers pass a &str or a String.
fn greet(name: impl Into<String>) -> String {
    let mut s: String = name.into();
    s.insert_str(0, "hi ");
    s
}

// ---------------------------------------------------------------------------
// Default, Clone and Copy
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
struct Config {
    name: String,
    retries: u32,
    verbose: bool,
}

// Default can be derived (all fields default: "", 0, false) or written:
impl Default for Config {
    fn default() -> Self {
        Config { name: "app".into(), retries: 3, verbose: false }
    }
}

fn main() {
    println!("== Arithmetic operators ==");
    let a = V2 { x: 1.0, y: 2.0 };
    let b = V2 { x: 0.5, y: -1.0 };
    let mut c = a + b * 2.0 - V2::default();
    println!("a + b*2 = {c}, -a = {}", -a);
    c += a;
    println!("after += a: {c:.2} (Display with precision) / {c:?} (Debug)");

    println!("\n== Index and IndexMut ==");
    let mut g = Grid { cols: 3, cells: "abcdef".chars().collect() };
    g[(1, 2)] = 'X';
    println!("g[(0, 1)] = {}, g[(1, 2)] = {}", g[(0, 1)], g[(1, 2)]);

    println!("\n== Comparison and derive ==");
    let mut versions = vec![
        Version { major: 1, minor: 10, patch: 0 },
        Version { major: 1, minor: 2, patch: 7 },
        Version { major: 0, minor: 9, patch: 9 },
    ];
    versions.sort(); // needs Ord
    println!("sorted versions: {versions:?}");
    println!("Low < High: {}, max level: {:?}", Level::Low < Level::High, [Level::Medium, Level::High, Level::Low].iter().max());
    let users: HashSet<Username> = [Username("Ada".into()), Username("ADA".into()), Username("bob".into())].into();
    println!("case-insensitive users: {} distinct", users.len());
    // Floats are only PartialOrd: NaN is not comparable.  Use total_cmp.
    // (The compiler even warns if you write `x == f64::NAN`: it is always
    // false.  Use `x.is_nan()`.)
    let mut fs = [2.5, -1.0, 9.75];
    fs.sort_by(f64::total_cmp);
    let nan = "NaN".parse::<f64>().unwrap_or_default();
    println!("floats sorted with total_cmp: {fs:?}; nan.partial_cmp(&nan) is {:?}", nan.partial_cmp(&nan));

    println!("\n== From and Into ==");
    let p = V2::from((3.0, 4.0));
    let q: V2 = (5.0, 6.0).into(); // Into came for free
    println!("from {p}, into {q}");
    let big: i64 = 7i32.into(); // lossless numeric conversions use From too
    println!("i32 -> i64: {big}; {}", greet("Ferris"));

    println!("\n== TryFrom, TryInto, FromStr ==");
    println!("Percent::try_from(42)  = {:?}", Percent::try_from(42));
    let bad: Result<Percent, _> = 250.try_into();
    println!("250.try_into()         = {bad:?}");
    let small: Result<u8, _> = u8::try_from(300i32);
    println!("u8::try_from(300)      = {}", if small.is_err() { "error: out of range" } else { "ok" });
    let v: Result<Version, _> = "2.1.0".parse();
    println!("\"2.1.0\".parse()        = {v:?}");
    println!("\"2.x\".parse()          = {:?}", "2.x".parse::<Version>());

    println!("\n== AsRef ==");
    println!("{} {} {}", shout("str"), shout(String::from("string")), shout(&String::from("ref")));

    println!("\n== Default, Clone, Copy ==");
    let base = Config::default();
    // Struct update syntax: take the remaining fields from another value.
    let custom = Config { verbose: true, ..base.clone() };
    println!("default {base:?}\ncustom  {custom:?}");
    let v1 = Version { major: 1, minor: 0, patch: 0 };
    let v2 = v1; // Copy: v1 is still valid
    let s1 = BTreeSet::from([1, 2]);
    let s2 = s1.clone(); // Clone: an explicit, possibly expensive copy
    println!("copied {v1:?} == {v2:?}: {}; cloned set {s2:?} (original {s1:?})", v1 == v2);
}

// ---------------------------------------------------------------------------
// Exercises
// ---------------------------------------------------------------------------
mod exercises {
    #![allow(dead_code, unused_variables)]
    use std::fmt;
    use std::ops::{Add, Mul};
    use std::str::FromStr;

    /// Money in cents, to avoid floating point rounding.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
    pub struct Money {
        pub cents: i64,
    }

    // TODO 1: make `Money + Money` and `Money * i64` work.
    // Hint: `type Output = Money;` and add/multiply the cents.
    impl Add for Money {
        type Output = Money;
        fn add(self, other: Money) -> Money {
            todo!("add the cents")
        }
    }

    impl Mul<i64> for Money {
        type Output = Money;
        fn mul(self, k: i64) -> Money {
            todo!("multiply the cents")
        }
    }

    // TODO 2: display money as dollars with two decimals: 1234 cents ->
    // "$12.34", 5 -> "$0.05", -250 -> "-$2.50".
    // Hint: `self.cents.abs() / 100` and `% 100`, and `{:02}` pads with zeros.
    impl fmt::Display for Money {
        fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
            todo!("write!(f, ...)")
        }
    }

    // TODO 3: parse "12.34" or "$12.34" or "7" into Money.  Anything else
    // (empty, letters, more than two decimals) is an Err with a message.
    // Hint: strip_prefix('$'), split_once('.'), parse the parts; "12.3"
    // means 12 dollars 30 cents.
    impl FromStr for Money {
        type Err = String;
        fn from_str(s: &str) -> Result<Self, Self::Err> {
            todo!("parse dollars and cents")
        }
    }

    // TODO 4: an RGB color that converts from a u32 like 0xFF8000 (red 255,
    // green 128, blue 0) with `From<u32>`, and back into a u32 with
    // `From<Rgb> for u32`.
    // Hint: shift and mask: `(v >> 16) & 0xFF` is the red byte.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Rgb {
        pub r: u8,
        pub g: u8,
        pub b: u8,
    }

    impl From<u32> for Rgb {
        fn from(v: u32) -> Self {
            todo!("split the u32 into bytes")
        }
    }

    impl From<Rgb> for u32 {
        fn from(c: Rgb) -> u32 {
            todo!("combine the bytes")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn vector_operators() {
        let a = V2 { x: 1.0, y: 2.0 };
        assert_eq!(a + a, a * 2.0);
        assert_eq!(-a - a, V2 { x: -2.0, y: -4.0 });
        let mut b = a;
        b += a;
        assert_eq!(b.to_string(), "(2, 4)");
        assert_eq!(format!("{b:.1}"), "(2.0, 4.0)");
    }

    #[test]
    fn grid_indexing() {
        let mut g = Grid { cols: 2, cells: vec!['.'; 4] };
        g[(1, 0)] = '#';
        assert_eq!(g.cells, ['.', '.', '#', '.']);
    }

    #[test]
    fn derived_ordering_and_parse() {
        let v: Version = "1.2.3".parse().unwrap();
        assert!(v < Version { major: 1, minor: 10, patch: 0 });
        assert!("1.2".parse::<Version>().is_err());
        assert_eq!(Username("X".into()), Username("x".into()));
    }

    #[test]
    fn conversions() {
        assert_eq!(Percent::try_from(100), Ok(Percent(100)));
        assert!(Percent::try_from(-1).is_err());
        assert_eq!(V2::from((1.0, 1.0)), V2 { x: 1.0, y: 1.0 });
        assert_eq!(shout("a"), "A");
        assert_eq!(Config::default().retries, 3);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_money_arithmetic() {
        let a = Money { cents: 150 };
        assert_eq!(a + Money { cents: 50 }, Money { cents: 200 });
        assert_eq!(a * 3, Money { cents: 450 });
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_money_display() {
        assert_eq!(Money { cents: 1234 }.to_string(), "$12.34");
        assert_eq!(Money { cents: 5 }.to_string(), "$0.05");
        assert_eq!(Money { cents: -250 }.to_string(), "-$2.50");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_money_parse() {
        assert_eq!("12.34".parse(), Ok(Money { cents: 1234 }));
        assert_eq!("$12.3".parse(), Ok(Money { cents: 1230 }));
        assert_eq!("7".parse(), Ok(Money { cents: 700 }));
        assert!("".parse::<Money>().is_err());
        assert!("1.234".parse::<Money>().is_err());
        assert!("ab".parse::<Money>().is_err());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_rgb() {
        let c = Rgb::from(0xFF8000);
        assert_eq!(c, Rgb { r: 255, g: 128, b: 0 });
        let back: u32 = Rgb { r: 1, g: 2, b: 3 }.into();
        assert_eq!(back, 0x010203);
    }
}
