//! Discoverability, the logic without the UI: where the help is and which
//! page a context opens ([`help`]), the tips of the day ([`tips`]), the
//! Search Everywhere model behind the command palette ([`search`]) and the
//! keyboard reference page made from the live key mappings ([`keyref`]).
//!
//! The UI is in `designer/ide/features/{welcome,help,palette}.rs`.

pub mod help;
pub mod keyref;
pub mod manual;
pub mod quickbar;
pub mod search;
pub mod tips;
