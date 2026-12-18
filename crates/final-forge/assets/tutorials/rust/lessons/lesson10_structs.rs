//! # Lesson 10: Structs and methods
//!
//! A `struct` groups named values into one type, like a class without
//! inheritance or a C struct with methods. Rust has three flavors:
//!
//! * **named-field structs**: `struct User { name: String, age: u32 }`;
//! * **tuple structs**: `struct Meters(f64);` fields are accessed as `.0`,
//!   `.1`. A one-field tuple struct is the *newtype* pattern: a distinct
//!   type with the same representation, so you cannot mix up `Meters` and
//!   `Seconds` by accident;
//! * **unit structs**: `struct Marker;` no fields at all, useful as a type
//!   that implements traits.
//!
//! Behavior goes into `impl` blocks, separate from the data:
//!
//! * **methods** take `self` in one of three forms: `&self` (read),
//!   `&mut self` (modify), `self` (consume: the method takes ownership);
//! * **associated functions** have no `self` and are called with `Type::f()`.
//!   `new` is the conventional constructor name, but it is just a function:
//!   Rust has no special constructors;
//! * inside an `impl`, `Self` is an alias for the type being implemented.
//!
//! Method calls auto-reference: `rect.area()` works whether `rect` is a
//! value, a `&Rect` or a `&mut Rect`, the compiler inserts `&` or `*`.
//!
//! **Derive** asks the compiler to write standard trait impls for you:
//! `Debug` (`{:?}` printing), `Clone` (`.clone()`), `Copy` (implicit
//! copies, only for plain-data types), `PartialEq`/`Eq` (`==`),
//! `PartialOrd`/`Ord` (`<`, sorting), `Hash` (HashMap keys) and `Default`
//! (`Type::default()`). Lesson 20 covers these traits in depth.
//!
//! Fields are private to the module by default (lesson 15); within this one
//! file everything is in the same module, so all fields are accessible.

// == Named-field structs, methods and associated functions ==

#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Rect {
    width: f64,
    height: f64,
}

impl Rect {
    /// An associated function (no `self`): the usual constructor.
    /// Field init shorthand: `width` means `width: width`.
    fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }

    /// Another constructor, with a descriptive name. Rust code uses many
    /// small named constructors instead of overloading.
    fn square(side: f64) -> Self {
        Self::new(side, side)
    }

    /// `&self` is short for `self: &Self`: the method only reads.
    fn area(&self) -> f64 {
        self.width * self.height
    }

    fn perimeter(&self) -> f64 {
        2.0 * (self.width + self.height)
    }

    /// Methods can take other values of the same type.
    fn can_hold(&self, other: &Rect) -> bool {
        self.width >= other.width && self.height >= other.height
    }

    /// `&mut self`: modifies the struct in place.
    fn scale(&mut self, factor: f64) {
        self.width *= factor;
        self.height *= factor;
    }

    /// `self` by value: consumes the original and returns a new one. (Rect
    /// is Copy, so here the caller keeps a copy anyway.)
    fn rotated(self) -> Self {
        Self { width: self.height, height: self.width }
    }
}

// A type can have several impl blocks; this is how code is often grouped.
impl Rect {
    /// Associated constants live in impl blocks too.
    const UNIT: Rect = Rect { width: 1.0, height: 1.0 };

    fn is_square(&self) -> bool {
        self.width == self.height
    }
}

fn rects() {
    println!("== Structs and methods ==");
    let mut r = Rect::new(3.0, 4.0);
    println!("r = {r:?}");
    println!("area {}, perimeter {}", r.area(), r.perimeter());
    println!("r.can_hold(&Rect::square(2.0)) = {}", r.can_hold(&Rect::square(2.0)));
    r.scale(2.0);
    println!("after scale(2.0): {r:?}");
    println!("rotated: {:?}", r.rotated());
    println!("UNIT is square? {}", Rect::UNIT.is_square());
    // Methods are plain functions with `self` as the first parameter, so
    // this fully qualified call is the same as `r.area()`:
    println!("Rect::area(&r) = {}", Rect::area(&r));
    // Derived traits at work.
    let copy = r; // Copy
    println!("copy == r? {}", copy == r); // PartialEq
    println!("Rect::default() = {:?}", Rect::default()); // Default: zeros
}

// == Owned fields, struct update syntax and Default ==

#[derive(Debug, Clone, PartialEq, Default)]
struct Settings {
    user: String,
    volume: u8,
    dark_mode: bool,
    language: String,
}

fn settings() {
    println!("== Struct update syntax and Default ==");
    let base = Settings {
        user: String::from("ada"),
        volume: 7,
        dark_mode: false,
        language: String::from("en"),
    };
    // `..base` fills every field not listed from `base`. Non-Copy fields
    // (the Strings) are MOVED out of base, so base.language is gone after
    // this; base.user and base.volume remain usable because user was given
    // explicitly and volume is Copy.
    let night = Settings { user: String::from("bob"), dark_mode: true, ..base };
    println!("night = {night:?}");
    println!("base.user is still usable: {}", base.user);
    // println!("{}", base.language); // error: value moved into `night`

    // With Default you name only what differs.
    let quiet = Settings { volume: 1, ..Default::default() };
    println!("quiet = {quiet:?}");

    // Clone makes a deep copy; PartialEq compares field by field.
    let mut twin = night.clone();
    println!("twin == night? {}", twin == night);
    twin.volume += 1; // fields of a mutable binding can be assigned
    println!("after change: {}", twin == night);
}

// == Tuple structs and unit structs ==

/// Newtypes: same data as f64, different types.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
struct Meters(f64);
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seconds(f64);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Speed(f64); // meters per second

fn speed(distance: Meters, time: Seconds) -> Speed {
    Speed(distance.0 / time.0)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Rgb(u8, u8, u8);

impl Rgb {
    fn hex(&self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// A unit struct: no data, but it can have methods and implement traits.
#[derive(Debug, Default)]
struct Silent;

impl Silent {
    fn speak(&self) -> &'static str {
        "..."
    }
}

fn tuple_and_unit() {
    println!("== Tuple and unit structs ==");
    let v = speed(Meters(100.0), Seconds(9.58));
    println!("speed = {:.2} m/s ({v:?})", v.0);
    // speed(Seconds(9.58), Meters(100.0)); // error: mismatched types
    let orange = Rgb(255, 165, 0);
    let Rgb(r, g, b) = orange; // destructuring a tuple struct
    println!("orange = {orange:?} = {} (r={r}, g={g}, b={b})", orange.hex());
    println!("Meters(1.0) < Meters(2.0)? {}", Meters(1.0) < Meters(2.0));
    println!("Silent says {:?}, size {} bytes", Silent.speak(), std::mem::size_of::<Silent>());
}

// == A struct with an invariant ==
//
// Methods let a type guard its own rules. Here the counter can only go up
// to its limit; code outside the impl uses the methods, not the fields
// (lesson 15 shows how to make the fields truly private).

#[derive(Debug)]
struct Counter {
    count: u32,
    limit: u32,
}

impl Counter {
    fn with_limit(limit: u32) -> Self {
        Counter { count: 0, limit }
    }

    /// Increments and returns true, or returns false if the limit is hit.
    fn tick(&mut self) -> bool {
        if self.count < self.limit {
            self.count += 1;
            true
        } else {
            false
        }
    }

    fn count(&self) -> u32 {
        self.count
    }
}

fn counter() {
    println!("== Invariants ==");
    let mut c = Counter::with_limit(2);
    let results: Vec<bool> = (0..3).map(|_| c.tick()).collect();
    println!("ticks: {results:?}, count {} of {}", c.count(), c.limit);
}

fn main() {
    rects();
    settings();
    tuple_and_unit();
    counter();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    /// A point on a plane. (The derives are already there; the tests use
    /// `==` and `{:?}` on points.)
    #[derive(Debug, Clone, Copy, PartialEq, Default)]
    pub struct Point {
        pub x: f64,
        pub y: f64,
    }

    impl Point {
        /// TODO: the constructor `Point::new(x, y)`, using field init
        /// shorthand.
        pub fn new(x: f64, y: f64) -> Self {
            todo!("build Self with field init shorthand")
        }

        /// TODO: the Euclidean distance to `other`.
        /// `Point::new(0.0, 0.0).distance(&Point::new(3.0, 4.0))` is 5.0.
        ///
        /// Hint: `((dx * dx) + (dy * dy)).sqrt()`.
        pub fn distance(&self, other: &Point) -> f64 {
            todo!("Pythagoras")
        }

        /// TODO: move the point by (dx, dy) in place.
        ///
        /// Hint: this method needs `&mut self`.
        pub fn translate(&mut self, dx: f64, dy: f64) {
            todo!("add to the fields")
        }
    }

    /// A bank account whose balance never goes negative.
    #[derive(Debug)]
    pub struct Account {
        pub owner: String,
        pub balance: u64,
    }

    impl Account {
        /// TODO: `Account::open(owner)` returns an account with balance 0.
        /// Take `owner: &str` and store an owned String.
        pub fn open(owner: &str) -> Self {
            todo!("build an Account")
        }

        /// TODO: add `amount` to the balance.
        pub fn deposit(&mut self, amount: u64) {
            todo!("increase the balance")
        }

        /// TODO: subtract `amount` if the balance is large enough and return
        /// true; otherwise change nothing and return false.
        ///
        /// Hint: `if amount > self.balance { return false; }`.
        pub fn withdraw(&mut self, amount: u64) -> bool {
            todo!("check, then subtract")
        }
    }

    /// Temperatures as newtypes, so Celsius and Fahrenheit cannot be mixed.
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Celsius(pub f64);
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct Fahrenheit(pub f64);

    impl Celsius {
        /// TODO: convert to Fahrenheit: f = c * 9 / 5 + 32.
        /// `Celsius(100.0).to_fahrenheit()` is `Fahrenheit(212.0)`.
        ///
        /// Hint: the inner value of a tuple struct is `self.0`.
        pub fn to_fahrenheit(self) -> Fahrenheit {
            todo!("wrap the converted number in Fahrenheit(...)")
        }

        /// TODO: return the warmer of `self` and `other`.
        /// `Celsius(3.0).warmer(Celsius(-1.0))` is `Celsius(3.0)`.
        pub fn warmer(self, other: Celsius) -> Celsius {
            todo!("compare self.0 and other.0")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::*;
    use super::*;

    #[test]
    fn rect_methods() {
        let mut r = Rect::new(3.0, 4.0);
        assert_eq!(r.area(), 12.0);
        assert_eq!(r.perimeter(), 14.0);
        assert!(r.can_hold(&Rect::square(3.0)));
        assert!(!r.can_hold(&Rect::square(4.0)));
        r.scale(0.5);
        assert_eq!(r, Rect::new(1.5, 2.0));
        assert_eq!(r.rotated(), Rect::new(2.0, 1.5));
        assert_eq!(Rect::default(), Rect::new(0.0, 0.0));
    }

    #[test]
    fn update_syntax_and_newtypes() {
        let a = Settings { volume: 3, ..Default::default() };
        let b = Settings { dark_mode: true, ..a.clone() };
        assert_eq!(b.volume, 3);
        assert_ne!(a, b);
        assert_eq!(speed(Meters(10.0), Seconds(2.0)), Speed(5.0));
        assert_eq!(Rgb(255, 165, 0).hex(), "#ffa500");
    }

    #[test]
    fn counter_respects_its_limit() {
        let mut c = Counter::with_limit(1);
        assert!(c.tick());
        assert!(!c.tick());
        assert_eq!(c.count(), 1);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_point() {
        let mut p = Point::new(0.0, 0.0);
        assert_eq!(p.distance(&Point::new(3.0, 4.0)), 5.0);
        p.translate(1.0, -2.0);
        assert_eq!(p, Point { x: 1.0, y: -2.0 });
        assert_eq!(Point::default().distance(&p), 5f64.sqrt());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_account() {
        let mut a = Account::open("ada");
        assert_eq!(a.owner, "ada");
        assert_eq!(a.balance, 0);
        a.deposit(50);
        assert!(!a.withdraw(80));
        assert_eq!(a.balance, 50);
        assert!(a.withdraw(20));
        assert_eq!(a.balance, 30);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_temperatures() {
        assert_eq!(Celsius(100.0).to_fahrenheit(), Fahrenheit(212.0));
        assert_eq!(Celsius(-40.0).to_fahrenheit(), Fahrenheit(-40.0));
        assert_eq!(Celsius(3.0).warmer(Celsius(-1.0)), Celsius(3.0));
        assert_eq!(Celsius(-3.0).warmer(Celsius(-1.0)), Celsius(-1.0));
    }
}
