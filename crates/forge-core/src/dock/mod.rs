//! Docking, the pure part: the split tree of tab groups, where a dragged tab lands and the saved
//! layout with its versioning and migration.  The model lives in CCL (`ccl::dockhost`, which
//! `DockHost` is built on); this module re-exports it under the paths the IDE has always used.
//!
//! Nothing here touches a control.  The IDE's view layer (`designer/ide/dockgroups.rs`) reads the
//! controls into a [`layout::DockLayout`], applies an operation of the model to it and builds the
//! panels, splitters and tab strips again from the result.

pub use ccl::dockhost::{layout, tree, zones};

pub use ccl::dockhost::{DockLayout, DropTarget, GroupArea, GroupState, Node, Side, fit_sizes};
