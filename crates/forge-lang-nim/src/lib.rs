//! nim in Final Forge, a language crate above the shell: the program calls [`register`] once at start.
//!
//! The paths inside are the ones the code had when it lived in the core and the shell (`crate::lang::...`,
//! `crate::designer::ide::features::...`): the modules below re-export the originals beside what is added here.

pub use forge_shell::*;

pub mod lang {
    pub use forge_shell::lang::*;
    pub mod nim;
    pub mod nim_build;
    pub mod nim_debug;
}

pub mod testing {
    pub use forge_shell::testing::*;
    pub mod nim;
}

/// Registers the language(s) and the IDE features of this crate. Idempotent.
pub fn register() {
    forge_shell::lang::register(&lang::nim::Nim);
}
