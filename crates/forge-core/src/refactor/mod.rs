//! Refactoring breadth, the logic without the UI.
//!
//! * [`textpos`]: LSP positions (UTF-8/16/32, `\n` / `\r\n` / `\r` lines) and
//!   applying text edits to a string, with overlap detection;
//! * [`plan`]: a `WorkspaceEdit` as a [`plan::Plan`] (text edits per file and
//!   file create / rename / delete), resolved against the current text of
//!   the files (open buffers first) with version checks;
//! * [`preview`]: the plan as a tree of files and hunks, each hunk accepted
//!   or rejected, giving back the plan of what is accepted;
//! * [`txn`]: applying a plan to buffers as one step with rollback on
//!   failure, and undoing it as one step;
//! * [`actions`]: a server's code actions sorted into the Refactor menu's
//!   groups and matched to the refactorings of [`matrix`];
//! * [`matrix`]: which refactoring each language has, from its server or
//!   from a fallback of [`fallback`], and what to say when it has none;
//! * [`fallback`]: tree-sitter / text based refactorings, only where they
//!   are safe (they refuse otherwise).
//!
//! The UI is `designer/ide/features/refactor_ui.rs`.

pub mod actions;
pub mod fallback;
pub mod matrix;
pub mod plan;
pub mod preview;
pub mod textpos;
pub mod txn;

#[cfg(test)]
mod actions_matrix_tests;
#[cfg(test)]
mod fallback_python_tests;
#[cfg(test)]
mod fallback_rust_tests;
#[cfg(test)]
mod fallback_safe_delete_tests;
#[cfg(test)]
mod preview_tests;
#[cfg(test)]
mod test_support;
#[cfg(test)]
mod textpos_tests;
#[cfg(test)]
mod txn_tests;
