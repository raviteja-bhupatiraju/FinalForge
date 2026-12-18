//! The project machinery behind Final Forge: the language API, toolchains, code generation, builds, packages,
//! the language server and debugger clients, remote work and deployment (no designer, no UI panes).

pub mod borrowviz;
pub mod build;
pub mod ccl_upgrade;
pub mod cmdline;
pub mod codegen;
pub mod configs;
pub mod coverage;
pub mod debug;
pub mod deploy;
pub mod editorconfig;
pub mod formfiles;
pub mod frontend;
pub mod gtk_runtime;
pub mod httpcompat;
pub mod lang;
pub mod lsp;
pub mod model;
pub mod network;
pub mod packages;
pub mod par;
pub mod perf;
pub mod profile;
pub mod project;
pub mod remote;
pub mod sysdeps;
pub mod sysenv;
pub mod tempdirs;
pub mod terminal;
pub mod testing;
pub mod textfile;
pub mod toolchain;
pub mod workflow;
pub mod workspace;
