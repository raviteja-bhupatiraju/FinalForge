//! `geometry::units`: a public module with a nested inline module.
//!
//! Lesson 15 imports from here with a glob: `use rust_tour::geometry::units::*;`.

/// Centimetres per inch.
pub const CM_PER_INCH: f64 = 2.54;

/// Converts inches to centimetres.
pub fn inches_to_cm(inches: f64) -> f64 {
    inches * CM_PER_INCH
}

/// Converts centimetres to inches.
pub fn cm_to_inches(cm: f64) -> f64 {
    cm / CM_PER_INCH
}

/// Angle conversions, in a module inside the module. Its path is
/// `rust_tour::geometry::units::angles`.
pub mod angles {
    /// Degrees to radians. `super::` would reach `units`, `super::super::`
    /// `geometry`; this function needs neither.
    pub fn to_radians(degrees: f64) -> f64 {
        degrees * std::f64::consts::PI / 180.0
    }

    /// Radians to degrees.
    pub fn to_degrees(radians: f64) -> f64 {
        radians * 180.0 / std::f64::consts::PI
    }

    /// The angle of the line from the origin to `p`, in degrees. Uses an
    /// absolute path from the crate root.
    pub fn heading(p: crate::geometry::Point) -> f64 {
        to_degrees(p.y.atan2(p.x))
    }
}
