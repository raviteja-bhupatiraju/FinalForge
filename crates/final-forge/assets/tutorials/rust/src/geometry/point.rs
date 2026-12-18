//! `geometry::point`: a private module whose `Point` type is re-exported by
//! `geometry` (see `pub use point::Point;` in `mod.rs`).

/// A point in the plane. Both fields are `pub`: a point has no invariant
/// to protect, so users may build and change points freely.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    /// The origin, (0, 0).
    pub const ORIGIN: Point = Point { x: 0.0, y: 0.0 };

    /// Creates a point.
    pub fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }

    /// Euclidean distance to another point.
    pub fn distance(&self, other: &Point) -> f64 {
        squared(self.x - other.x, self.y - other.y).sqrt()
    }

    /// The point moved by (dx, dy).
    pub fn offset(self, dx: f64, dy: f64) -> Point {
        Point::new(self.x + dx, self.y + dy)
    }
}

/// A private helper: only code in this file (module `point`) can call it.
fn squared(dx: f64, dy: f64) -> f64 {
    dx * dx + dy * dy
}
