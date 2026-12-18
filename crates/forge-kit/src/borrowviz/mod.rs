//! Seeing ownership and borrows in the Rust editor, computed natively (no compiler driver, no external tool; the ideas
//! of RustOwl, REVIS and Aquascope, none of their code).
//!
//! * [`story`] turns a borrow-checker error from rust-analyzer (code, ranges, related locations) into what the editor
//!   draws: the borrow region, the conflicting point and a one-line explanation with a tip ([`codes`]).
//! * The ownership view's analysis is approximate and says so.

pub mod codes;
pub mod facts;
pub mod ownership;
pub mod story;

#[cfg(test)]
mod ownership_tests;
#[cfg(test)]
mod story_tests;
