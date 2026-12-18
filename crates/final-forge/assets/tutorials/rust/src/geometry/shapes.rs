//! `geometry::shapes`: shapes with private fields and checked constructors.

// `super` is the parent module, `geometry`. `crate` would start from the
// library root: `use crate::geometry::Point;` names the same item.
use super::Point;
use crate::geometry::valid_length;

/// A circle. Its fields are private, so code outside this module cannot
/// build a circle with a negative radius: the only way in is `Circle::new`,
/// which checks. Getters give read access.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Circle {
    center: Point,
    radius: f64,
}

impl Circle {
    /// Returns `None` if the radius is negative or not finite.
    pub fn new(center: Point, radius: f64) -> Option<Circle> {
        if valid_length(radius) { Some(Circle { center, radius }) } else { None }
    }

    pub fn center(&self) -> Point {
        self.center
    }

    pub fn radius(&self) -> f64 {
        self.radius
    }
}

/// An axis-aligned rectangle given by its top-left corner and size, with
/// the same private-fields-plus-constructor design.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    corner: Point,
    width: f64,
    height: f64,
}

impl Rect {
    /// Returns `None` if a side is negative or not finite.
    pub fn new(corner: Point, width: f64, height: f64) -> Option<Rect> {
        if valid_length(width) && valid_length(height) {
            Some(Rect { corner, width, height })
        } else {
            None
        }
    }

    pub fn corner(&self) -> Point {
        self.corner
    }

    pub fn width(&self) -> f64 {
        self.width
    }

    pub fn height(&self) -> f64 {
        self.height
    }

    /// True if the point lies inside or on the border.
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.corner.x
            && p.x <= self.corner.x + self.width
            && p.y >= self.corner.y
            && p.y <= self.corner.y + self.height
    }
}

/// A shape. The variants of a public enum are always public, as are the
/// fields inside them; privacy is achieved by wrapping structs with private
/// fields (Circle, Rect) as the variants' data.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    Circle(Circle),
    Rect(Rect),
    Dot(Point),
}

impl Shape {
    /// A circle shape, or `None` for an invalid radius.
    pub fn circle(center: Point, radius: f64) -> Option<Shape> {
        Circle::new(center, radius).map(Shape::Circle)
    }

    /// A rectangle shape, or `None` for invalid sides.
    pub fn rect(corner: Point, width: f64, height: f64) -> Option<Shape> {
        Rect::new(corner, width, height).map(Shape::Rect)
    }

    /// A square shape, or `None` for an invalid side.
    pub fn square(corner: Point, side: f64) -> Option<Shape> {
        Shape::rect(corner, side, side)
    }

    pub fn area(&self) -> f64 {
        match self {
            Shape::Circle(c) => std::f64::consts::PI * c.radius * c.radius,
            Shape::Rect(r) => r.width * r.height,
            Shape::Dot(_) => 0.0,
        }
    }

    /// The shape's name. `pub(super)`: visible in the parent module
    /// (`geometry`, which uses it in `describe`) but not outside it.
    pub(super) fn kind(&self) -> &'static str {
        match self {
            Shape::Circle(_) => "circle",
            Shape::Rect(_) => "rectangle",
            Shape::Dot(_) => "dot",
        }
    }
}
