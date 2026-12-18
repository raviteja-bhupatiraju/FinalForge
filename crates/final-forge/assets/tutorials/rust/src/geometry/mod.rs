//! Plane geometry: points, shapes and unit conversions.
//!
//! This module is the example module tree of lesson 15 (modules, paths and
//! visibility). It is spread over several files:
//!
//! ```text
//! src/lib.rs               declares `pub mod geometry;`
//! src/geometry/mod.rs      this file: the `geometry` module itself
//! src/geometry/point.rs    `mod point;`  (private module, type re-exported)
//! src/geometry/shapes.rs   `mod shapes;` (private module, types re-exported)
//! src/geometry/units.rs    `pub mod units;` (public module)
//! ```
//!
//! A module declared with `mod name;` is looked up in `name.rs` or
//! `name/mod.rs` next to the declaring file. (For a module that has
//! children, the newer layout `geometry.rs` + `geometry/child.rs` works too;
//! this tour uses `geometry/mod.rs` so the whole tree sits in one folder.)
//!
//! Users of the library write `rust_tour::geometry::Point`, not
//! `rust_tour::geometry::point::Point`: the `pub use` re-exports below lift
//! the types to this level and keep the file layout an internal detail.
//!
//! ```
//! use rust_tour::geometry::{Point, Shape};
//!
//! let c = Shape::circle(Point::ORIGIN, 1.0).unwrap();
//! assert!((c.area() - std::f64::consts::PI).abs() < 1e-12);
//! ```

// Private child modules: only `geometry` (and its descendants) can name
// them. Their public items are made available through the re-exports.
mod point;
mod shapes;

// A public child module: users can write `geometry::units::...`.
pub mod units;

// Re-exports. `pub use` makes these names part of `geometry`'s public API.
pub use point::Point;
pub use shapes::{Circle, Rect, Shape};

/// Total area of a list of shapes.
///
/// ```
/// use rust_tour::geometry::{total_area, Point, Shape};
///
/// let shapes = [Shape::square(Point::ORIGIN, 2.0).unwrap(), Shape::Dot(Point::ORIGIN)];
/// assert_eq!(total_area(&shapes), 4.0);
/// ```
pub fn total_area(shapes: &[Shape]) -> f64 {
    shapes.iter().map(Shape::area).sum()
}

/// Rejects lengths that are negative, infinite or NaN. `pub(crate)`: any
/// module of this library may use it (the shapes module does), but it is
/// not part of the public API, so users of the library cannot call it.
pub(crate) fn valid_length(x: f64) -> bool {
    x.is_finite() && x >= 0.0
}

/// How many shapes have been described by `describe`. A private static:
/// visible in this module and its children, nowhere else.
static DESCRIPTIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A one-line description of a shape, built from the shape's public API
/// and the module-private counter.
pub fn describe(shape: &Shape) -> String {
    let n = DESCRIPTIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    format!("#{n}: {} with area {:.2}", shape.kind(), shape.area())
}
