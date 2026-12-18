//! Docking: `DockHost`, a split tree of tab groups with drag-to-dock drop zones, resizable
//! splitters, maximize/restore and a saved layout, and `OverlayPanel` / `DropOverlay`, the
//! translucent preview of a drop.
//!
//! The model is pure and tested without a window: the split tree ([`tree`]), where a dragged tab
//! lands ([`zones`]), the saved layout with its versioning and migration ([`layout`]) and the
//! rectangles of a tree ([`geom`]).  [`DockHost`] applies an operation of the model and shows the
//! result in `PageControl` strips.

pub mod geom;
mod host;
pub mod layout;
mod overlay;
pub mod tree;
pub mod zones;

pub use host::{DockHit, DockHost, PaneArgs};
pub use layout::{DockLayout, GroupState};
pub use overlay::{DropOverlay, OverlayPanel};
pub use tree::{Node, fit_sizes};
pub use zones::{DropTarget, GroupArea, Side};

pub(crate) use host::register_classes;

#[cfg(test)]
mod tests;
