//! The tour's library crate, `rust_tour`.  Lesson programs in `lessons/`
//! use it like any other crate (`use rust_tour::geometry::Shape;`), and
//! `cargo test` runs the examples in its documentation as doc tests.

// Lesson 15 (modules): a module tree spread over files.
pub mod geometry;
// Lesson 28 (testing): documentation whose examples are tests.
pub mod stats;
