//! The SQL editor's engine room, free of windows so that it is tested
//! headless: splitting a script into statements and binding its
//! placeholders ([`split`]), running statements on a connection
//! component ([`run`]) or on a thread of its own that can be canceled
//! ([`session`]), the rows that came back ([`result`]), editing
//! them in place ([`edit`]), exporting them ([`export`]) and what was run
//! ([`history`]).  The window around it is
//! `designer/ide/features/sqleditor.rs`.

pub mod edit;
pub mod export;
pub mod history;
pub mod result;
pub mod run;
pub mod session;
pub mod shape;
pub mod split;
