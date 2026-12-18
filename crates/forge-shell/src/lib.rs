//! Final Forge's shell: the IDE window (`designer::ide::Ide`), its panes, commands and features, on top of the
//! `forge-core` crate (languages, designer, tools).  Every path of the core is re-exported here, so code that moved
//! with the shell keeps reading `crate::lang`, `crate::lsp`, `super::workspace` and so on.

pub use forge_core::*;

pub mod designer;
pub mod perf;
