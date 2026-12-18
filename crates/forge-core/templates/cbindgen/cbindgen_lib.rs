//! A C library: cbindgen (build.rs) writes include/<name>.h from the
//! `#[repr(C)]` types and `extern "C"` functions here at every build.

/// A point in the plane.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// The distance between two points.
#[unsafe(no_mangle)]
pub extern "C" fn point_distance(a: Point, b: Point) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

/// The point halfway between two points.
#[unsafe(no_mangle)]
pub extern "C" fn point_midpoint(a: Point, b: Point) -> Point {
    Point { x: (a.x + b.x) / 2.0, y: (a.y + b.y) / 2.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_of_a_3_4_5_triangle() {
        assert_eq!(point_distance(Point { x: 0.0, y: 0.0 }, Point { x: 3.0, y: 4.0 }), 5.0);
    }
}
