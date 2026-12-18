//! Final Forge, the IDE of CCL: the form designer, the code tabs, the
//! language abstraction (Rust, Nim, Zig, Python), the language-server
//! client and the build runner.  Applications never link
//! this crate; they take only `ccl`, statically.

pub mod a11y;
pub mod ai;
pub mod brand;
pub mod cli;
pub use forge_kit::borrowviz;
pub use forge_kit::ccl_upgrade;
pub use forge_kit::coverage;
pub use forge_kit::debug;
pub use forge_kit::deploy;
pub use forge_kit::editorconfig;
pub use forge_kit::sample_files;
pub use forge_sql::dbdata;
pub mod designer;
pub mod discover;
pub mod dock;
pub mod keys;
pub use forge_kit::lang;
pub use forge_kit::lsp;
pub use forge_kit::model;
pub use forge_l10n as l10n;
pub mod nav;
pub use forge_kit::par;
pub use forge_kit::perf;
pub use forge_pkg as pkg;
pub mod onboarding;
pub use forge_kit::profile;
pub mod refactor;
pub use forge_kit::remote;
pub use forge_sql::sqlrun;
pub use forge_sql::sqltools;
pub mod splash;
pub use forge_kit::httpcompat;
pub use forge_kit::network;
pub mod startup;
pub use forge_kit::sysdeps;
pub use forge_kit::sysenv;
pub use forge_kit::tempdirs;
pub mod tasks;
pub use forge_kit::terminal;
pub mod todo;
pub use forge_kit::testing;
pub mod vcs;
pub use forge_kit::workflow;
pub use forge_vsctheme as vsctheme;

/// Registers the IDE's own classes beside CCL's standard ones (an App
/// that designs forms calls this once).
pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register::<designer::DesignSurface>();
}
