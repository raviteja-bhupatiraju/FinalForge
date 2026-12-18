//! Tasks (after Eclipse Mylyn's task-focused interface, without any tracker connector): a small
//! to-do list per project in which one task can be active.  A task keeps its *context*: the files
//! that were open while it was active, with the caret of each and the tab in front, and the time
//! spent on it.  The store lives in the user's settings area, never in the project folder.

pub mod model;
pub mod store;

pub use model::{ContextEntry, Status, Task, format_duration, today, today_plus, valid_date};
pub use store::{TaskStore, store_file};
