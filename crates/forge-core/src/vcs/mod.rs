//! Version control for the Source Control pane: git through its command
//! line ([`git`]) and line diffs ([`diff`]) for the editor's change bars
//! and the diff view.

pub mod conflict;
pub mod diff;
pub mod errors;
pub mod git;
pub mod graph;
pub mod ops;
pub mod patch;

pub use diff::{ChangeKind, Hunk};
pub use git::{BlameLine, Branch, Commit, FileStatus, Git, Status};
