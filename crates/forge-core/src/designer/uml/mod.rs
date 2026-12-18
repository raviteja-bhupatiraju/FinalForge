//! UML views of the code, in the manner of Delphi's Together/LiveSource:
//! the source is the single source of truth (see [`crate::model`]), a
//! diagram is a live view of it, and an edit made on a diagram is a code
//! edit made through the editor.
//!
//! - [`diagram`]: a diagram's file (`.forge/diagrams/<name>.json`: which
//!   elements show and where, never the model).
//! - [`scene`]: what a diagram draws, built from the model.
//! - [`layout`]: automatic layered layout, grouped by module.
//! - [`modules`]: which modules a module diagram shows by default.
//! - [`notation`]: types, noise and module names in the project's language.
//! - [`view`]: the custom-drawn diagram control.
//! - [`export`]: SVG and PNG files.
//!
//! The IDE side (the diagram tabs, menus, edits, call hierarchies) is
//! `ide::uml_ui`.

pub mod diagram;
pub mod erd_paint;
pub mod export;
pub mod insight;
pub mod layout;
pub mod links;
pub mod modules;
pub mod notation;
pub mod scene;
pub mod view;

pub use diagram::{DiagramDoc, DiagramKind, ViewOptions};
pub use scene::{CallGraph, CallNode, Scene};
pub use view::DiagramView;
