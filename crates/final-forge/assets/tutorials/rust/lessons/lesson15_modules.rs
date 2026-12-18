//! # Lesson 15: Modules, paths and visibility
//!
//! As a program grows you split it into **modules**: named namespaces that
//! group related items (functions, types, constants, other modules) and
//! decide what is visible to whom. Some vocabulary first:
//!
//! * A **crate** is one compilation unit: a library (`src/lib.rs`) or a
//!   binary (`src/main.rs`, or each file in `lessons/` here). This lesson is a
//!   binary crate; the tour's `src/lib.rs` is a library crate named
//!   `rust_tour`, which every lesson can use like any external dependency.
//! * A **package** (one `Cargo.toml`) holds at most one library and any
//!   number of binaries.
//! * A **module** is declared with `mod name { ... }` (inline, as below) or
//!   `mod name;` (its body lives in `name.rs` or `name/mod.rs`; see
//!   `src/geometry/` for a real tree spread over files).
//!
//! **Visibility.** Everything is *private by default*: visible in the module
//! where it is defined and in that module's descendants, nowhere else. You
//! widen it with:
//!
//! | modifier         | visible in                                       |
//! |------------------|--------------------------------------------------|
//! | (nothing)        | this module and its children                     |
//! | `pub(super)`     | the parent module (and its children)             |
//! | `pub(in path)`   | the named ancestor module                        |
//! | `pub(crate)`     | the whole crate, but not to other crates         |
//! | `pub`            | everyone who can reach the item                  |
//!
//! Struct fields have their own visibility: a `pub struct` with private
//! fields can only be *built* inside its module, which is how a type
//! protects its invariants (users must go through a constructor that
//! checks). Enum variants are always as public as the enum.
//!
//! **Paths** name items: `crate::a::b` (absolute, from this crate's root),
//! `self::x` (this module), `super::x` (the parent), or a crate name like
//! `rust_tour::geometry::Point`. `use` brings a path into scope:
//! `use a::b::Thing;`, several at once `use a::b::{self, One, Two};`,
//! renamed `use a::Thing as Other;`, or everything public `use a::b::*;`
//! (a *glob*, handy in tests and preludes, otherwise used sparingly).
//! `pub use` *re-exports*: it makes a name part of the current module's
//! public interface, so users do not depend on your internal file layout.

// == Using the library crate ==
//
// The binary refers to the library by its crate name. The package is
// called `rust-tour`, and the dash becomes an underscore in code.
// `self` in a use list imports the module itself, so both
// `geometry::total_area` and the bare `Point` work below.
use rust_tour::geometry::{self, Point, Shape};
// A rename with `as`: useful when two names clash or one is too long.
use rust_tour::geometry::units::angles as ang;
// A glob import: every public item of `units` (CM_PER_INCH,
// inches_to_cm, cm_to_inches and the `angles` module).
use rust_tour::geometry::units::*;

fn library() {
    println!("== Using the library crate ==");
    let a = Point::new(0.0, 0.0);
    let b = Point::new(3.0, 4.0);
    println!("distance = {}", a.distance(&b));

    // Circle::new checks the radius; the fields are private, so a
    // `Circle { radius: -1.0, .. }` literal would not compile here.
    let shapes = [
        Shape::circle(b, 1.0).expect("valid radius"),
        Shape::rect(a, 2.0, 3.0).expect("valid sides"),
        Shape::Dot(b),
    ];
    for s in &shapes {
        println!("{}", geometry::describe(s));
    }
    println!("total area = {:.3}", geometry::total_area(&shapes));
    println!("negative radius accepted? {}", Shape::circle(a, -1.0).is_some());

    // Private fields are read through getters.
    if let Shape::Rect(r) = shapes[1] {
        println!("rect at {:?}, {} x {}", r.corner(), r.width(), r.height());
        println!("contains (1, 1)? {}", r.contains(Point::new(1.0, 1.0)));
    }

    // Glob-imported items and a renamed module.
    println!("12 inches = {} cm ({CM_PER_INCH} cm per inch)", inches_to_cm(12.0));
    println!("100 cm = {:.2} inches", cm_to_inches(100.0));
    println!("90 degrees = {:.4} radians", ang::to_radians(90.0));
    println!("heading of (1, 1) = {} degrees", angles::heading(Point::new(1.0, 1.0)));

    // These do not compile, because the items are not visible here:
    // geometry::valid_length(1.0);      // pub(crate) in the LIBRARY crate
    // rust_tour::geometry::point::Point // module `point` is private
    // shapes[0].kind();                 // pub(super): only inside geometry
}

// == Inline modules and visibility ==
//
// A small "kitchen" with nested modules shows each visibility level inside
// this binary crate.

mod kitchen {
    /// A public constant of a public module.
    pub const NAME: &str = "Rusty Spoon";

    /// Public module, visible to the crate root (its parent).
    pub mod menu {
        /// A public struct with one public and one private field.
        #[derive(Debug)]
        pub struct Dish {
            pub name: String,
            price_cents: u32, // private: only `menu` (and children) can see it
        }

        impl Dish {
            /// The only way to create a Dish from outside `menu`. It
            /// enforces a rule: prices are at least one dollar.
            pub fn new(name: &str, price_cents: u32) -> Dish {
                Dish { name: name.to_string(), price_cents: price_cents.max(100) }
            }

            /// Read access to the private field.
            pub fn price(&self) -> String {
                format!("${}.{:02}", self.price_cents / 100, self.price_cents % 100)
            }

            /// `pub(super)`: the parent module `kitchen` may call this, the
            /// crate root may not.
            pub(super) fn cost_cents(&self) -> u32 {
                self.price_cents * 3 / 10
            }
        }

        /// `pub(crate)`: usable anywhere in this binary crate.
        pub(crate) fn specials() -> Vec<Dish> {
            vec![Dish::new("soup", 450), Dish::new("bread", 50)]
        }
    }

    /// A private module: only `kitchen` and its children can use it.
    mod staff {
        pub fn chef() -> &'static str {
            "Ferris"
        }

        /// `pub(in crate::kitchen)`: visible inside `kitchen`, which is the
        /// same as pub(super) here but names the module explicitly.
        pub(in crate::kitchen) fn shift() -> &'static str {
            "evening"
        }
    }

    /// Uses private and restricted items of its children on behalf of the
    /// outside world.
    pub fn report() -> String {
        let dishes = menu::specials(); // path relative to this module
        let cost: u32 = dishes.iter().map(|d| d.cost_cents()).sum(); // pub(super)
        format!(
            "{} at {} ({} shift), ingredient cost {} cents",
            staff::chef(),
            self::NAME, // `self::` = this module; same as plain NAME
            staff::shift(),
            cost
        )
    }

    pub mod billing {
        // `super::` climbs one level: from `billing` to `kitchen`.
        use super::menu::Dish;

        pub fn total(dishes: &[Dish]) -> String {
            let cents: u32 = dishes.iter().map(|d| d.cost_cents()).sum::<u32>() * 10 / 3;
            // `crate::` is an absolute path from this crate's root.
            format!("{} owes {} cents", crate::CUSTOMER, cents)
        }
    }
}

/// An item at the crate root, reached from deep inside with `crate::`.
const CUSTOMER: &str = "table 4";

// Re-export: make `kitchen::menu::Dish` available as `crate::Dish`.
pub use kitchen::menu::Dish;

fn inline_modules() {
    println!("== Inline modules and visibility ==");
    println!("restaurant: {}", kitchen::NAME);
    let dish = Dish::new("pasta", 1250); // through the re-export
    println!("{} costs {}", dish.name, dish.price());
    let cheap = kitchen::menu::Dish::new("water", 0);
    println!("{} costs {} (constructor enforced the minimum)", cheap.name, cheap.price());
    println!("specials: {:?}", kitchen::menu::specials().iter().map(|d| d.name.as_str()).collect::<Vec<_>>());
    println!("report: {}", kitchen::report());
    println!("billing: {}", kitchen::billing::total(&[dish, cheap]));

    // Not allowed from here:
    // kitchen::staff::chef();               // module `staff` is private
    // Dish { name: "x".into(), price_cents: 1 }; // field `price_cents` is private
    // cheap.cost_cents();                   // pub(super): visible in kitchen only
}

// == use inside functions, and name clashes ==

fn scoped_use() {
    println!("== Scoped use and clashes ==");
    // `use` can appear inside a block; the import is local to it.
    use std::collections::HashMap;
    let mut stock: HashMap<&str, u32> = HashMap::new();
    stock.insert("spoons", 12);
    println!("stock = {stock:?}");

    // Two items with the same name from different modules: keep one
    // module prefix, or rename one with `as`.
    use std::fmt::Result as FmtResult;
    use std::io::Result as IoResult;
    fn fmt_ok() -> FmtResult {
        Ok(())
    }
    fn io_ok() -> IoResult<u8> {
        Ok(1)
    }
    println!("fmt_ok = {:?}, io_ok = {:?}", fmt_ok(), io_ok().ok());
}

fn main() {
    library();
    inline_modules();
    scoped_use();
}

// == Exercises ==
//
// Used only by the tests; the stubs ignore their parameters.
#[allow(dead_code, unused_variables)]
mod exercises {
    // The exercises use the library through these imports.
    use rust_tour::geometry::{Point, Rect, Shape};

    /// TODO: return the smallest axis-aligned rectangle that contains all
    /// the points, or `None` for an empty slice. Use only the public API of
    /// `rust_tour::geometry` (`Rect::new(corner, width, height)` where the
    /// corner is the minimum x and minimum y).
    ///
    /// Hint: start with `let first = points.first()?;`, track min/max x and
    /// y with `f64::min` / `f64::max`, then `Rect::new(...)`.
    pub fn bounding_box(points: &[Point]) -> Option<Rect> {
        todo!("min/max, then Rect::new")
    }

    /// TODO: return the shape with the largest area, or `None` if the slice
    /// is empty. On ties, return the first such shape.
    ///
    /// Hint: loop, keep `best: Option<&Shape>`, compare `s.area()`.
    pub fn largest(shapes: &[Shape]) -> Option<&Shape> {
        todo!("track the best shape")
    }

    /// TODO: finish this module. `Temperature` keeps its value private so it
    /// can never go below absolute zero (-273.15 degrees Celsius).
    /// * `Temperature::celsius(c)` returns `None` below -273.15, otherwise
    ///   `Some(Temperature { degrees: c })`;
    /// * `degrees()` returns the value;
    /// * `warmed(by)` returns a new Temperature `by` degrees warmer, or `None`
    ///   if the result would be below absolute zero (`by` may be negative).
    ///
    /// Hint: `warmed` can simply call `Temperature::celsius(self.degrees + by)`.
    pub mod thermo {
        #[derive(Debug, Clone, Copy, PartialEq)]
        pub struct Temperature {
            degrees: f64,
        }

        /// The lowest possible temperature, private to this module.
        const ABSOLUTE_ZERO: f64 = -273.15;

        impl Temperature {
            pub fn celsius(c: f64) -> Option<Temperature> {
                todo!("check against ABSOLUTE_ZERO")
            }

            pub fn degrees(&self) -> f64 {
                todo!("return the private field")
            }

            pub fn warmed(self, by: f64) -> Option<Temperature> {
                todo!("reuse celsius")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::exercises::thermo::Temperature;
    use super::exercises::*;
    use super::*;

    #[test]
    fn library_api() {
        let s = [Shape::square(Point::ORIGIN, 2.0).unwrap(), Shape::circle(Point::ORIGIN, 1.0).unwrap()];
        assert!((geometry::total_area(&s) - (4.0 + std::f64::consts::PI)).abs() < 1e-12);
        assert!(Shape::rect(Point::ORIGIN, -1.0, 1.0).is_none());
        assert_eq!(inches_to_cm(1.0), 2.54);
        assert!((ang::to_degrees(ang::to_radians(45.0)) - 45.0).abs() < 1e-12);
        assert_eq!(angles::heading(Point::new(0.0, 1.0)), 90.0);
    }

    #[test]
    fn inline_module_visibility() {
        let d = Dish::new("tea", 20);
        assert_eq!(d.price(), "$1.00");
        assert_eq!(kitchen::menu::specials().len(), 2);
        assert!(kitchen::report().starts_with("Ferris at Rusty Spoon"));
        assert_eq!(kitchen::billing::total(&[Dish::new("x", 1000)]), "table 4 owes 1000 cents");
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_bounding_box() {
        let pts = [Point::new(1.0, 5.0), Point::new(-2.0, 3.0), Point::new(4.0, -1.0)];
        let r = bounding_box(&pts).unwrap();
        assert_eq!(r.corner(), Point::new(-2.0, -1.0));
        assert_eq!((r.width(), r.height()), (6.0, 6.0));
        let one = bounding_box(&[Point::new(2.0, 2.0)]).unwrap();
        assert_eq!((one.width(), one.height()), (0.0, 0.0));
        assert!(bounding_box(&[]).is_none());
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_largest() {
        let shapes = [
            Shape::Dot(Point::ORIGIN),
            Shape::square(Point::ORIGIN, 3.0).unwrap(),
            Shape::circle(Point::ORIGIN, 1.0).unwrap(),
            Shape::rect(Point::ORIGIN, 1.0, 9.0).unwrap(),
        ];
        assert_eq!(largest(&shapes), Some(&shapes[1]));
        assert_eq!(largest(&[]), None);
    }

    #[test]
    #[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]
    fn exercise_thermo() {
        let t = Temperature::celsius(20.0).unwrap();
        assert_eq!(t.degrees(), 20.0);
        assert_eq!(t.warmed(5.0).map(|t| t.degrees()), Some(25.0));
        assert!(t.warmed(-400.0).is_none());
        assert!(Temperature::celsius(-300.0).is_none());
        assert!(Temperature::celsius(-273.15).is_some());
    }
}
