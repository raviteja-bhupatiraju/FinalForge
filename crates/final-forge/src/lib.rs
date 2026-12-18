//! Final Forge, the IDE of CCL.  The code lives in the `forge-core` and `forge-shell` crates and one crate per language
//! that has been split out (`forge-lang-*`); this crate re-exports all of it under the paths it always had
//! (`final_forge::designer::ide::Ide`, `final_forge::lang::haskell`, ...), registers the languages
//! ([`register_languages`]) and holds the `final-forge` program and the IDE's integration tests.  Applications never link
//! this crate; they take only `ccl`, statically.
//!
//! Generated parts: the `lang`/`designer` re-exports and `register_languages` come from `scripts/split/langs.json`
//! (`scripts/split/split_lang.py --top`).

pub use forge_shell::*;

/// The `lang` module: the core's, plus the languages in crates of their own.
pub mod lang {
    pub use forge_lang_cpp::lang::{cpp, cpp_forms, cpp_tests, cpp_toolchain};
    pub use forge_lang_craw::lang::{
        craw, craw_debug, craw_forms, craw_highlight, craw_modes, craw_tests,
    };
    pub use forge_lang_go::lang::{go, go_debug, go_forms, go_tests, go_tour};
    pub use forge_lang_haskell::lang::{
        haskell, haskell_forms, haskell_runtime, haskell_samples, haskell_templates, haskell_tests,
    };
    pub use forge_lang_nim::lang::{nim, nim_build, nim_debug};
    pub use forge_lang_ocaml::lang::{
        ocaml, ocaml_diag, ocaml_dune, ocaml_forms, ocaml_modes, ocaml_project, ocaml_samples,
        ocaml_tests,
    };
    pub use forge_lang_python::lang::{python, python_project, python_tests};
    pub use forge_lang_rust::lang::rust;
    pub use forge_lang_web::lang::web;
    pub use forge_lang_zig::lang::{zig, zig_debug};
    pub use forge_shell::lang::*;
}

/// The `designer` module: the shell's, plus the modules of the languages in crates of their own.
pub mod designer {
    pub use forge_shell::designer::*;
    pub mod ide {
        pub use forge_lang_craw::designer::ide::craw_forms;
        pub use forge_lang_python::designer::ide::python;
        pub use forge_shell::designer::ide::*;
        pub mod features {
            pub use forge_feat_db::designer::ide::features::{
                datagen, datatools, dbdesigner, dbexplorer, dbmodel, dbplan, demodb, qbe, sqleditor,
            };
            pub use forge_feat_tools::designer::ide::features::{
                a11y, coverage, deps, form_preview, i18n, markdown, mcp, refactor_ui, remote,
                runtarget, style_designer, timeline, toolgroups, uml, zen,
            };
            pub use forge_lang_cpp::designer::ide::features::cpp;
            pub use forge_lang_craw::designer::ide::features::craw;
            pub use forge_lang_go::designer::ide::features::go;
            pub use forge_lang_haskell::designer::ide::features::haskell;
            pub use forge_lang_ocaml::designer::ide::features::ocaml;
            pub use forge_lang_python::designer::ide::features::python_env;
            pub use forge_lang_web::designer::ide::features::web;
            pub use forge_shell::designer::ide::features::*;
        }
    }
}

/// The `lsp` module: the shell's, plus the parts of the languages in crates of their own.
pub mod lsp {
    pub use forge_shell::lsp::*;
}

/// The `coverage` module: the shell's, plus the parts of the languages in crates of their own.
pub mod coverage {
    pub use forge_lang_go::coverage::go;
    pub use forge_shell::coverage::*;
}

/// The `testing` module: the shell's, plus the parts of the languages in crates of their own.
pub mod testing {
    pub use forge_lang_nim::testing::nim;
    pub use forge_lang_rust::testing::rust;
    pub use forge_lang_zig::testing::zig;
    pub use forge_shell::testing::*;
}

/// Whether the command line or the environment asks for the terminal front end (`--widgetset=tui`, `--widgetset tui`, or
/// `CCL_WIDGETSET=tui`).  Reads the arguments as CCL's `requested_widgetset` does: the first flag decides, and an explicit
/// flag wins over the environment.
pub fn terminal_requested(args: &[String], env_widgetset: Option<&str>) -> bool {
    let flag = args.iter().enumerate().find_map(|(i, a)| {
        a.strip_prefix("--widgetset=")
            .or_else(|| (a == "--widgetset").then(|| args.get(i + 1).map_or("", String::as_str)))
    });
    flag.or(env_widgetset)
        .is_some_and(|w| w.eq_ignore_ascii_case("tui"))
}

/// Registers the languages that live in crates of their own (and their IDE features).  Idempotent; the program calls it
/// first thing, and [`open_ide`] calls it for tests.
pub fn register_languages() {
    forge_feat_db::register();
    forge_feat_tools::register();
    forge_lang_cpp::register();
    forge_lang_craw::register();
    forge_lang_go::register();
    forge_lang_haskell::register();
    forge_lang_nim::register();
    forge_lang_ocaml::register();
    forge_lang_python::register();
    forge_lang_rust::register();
    forge_lang_web::register();
    forge_lang_zig::register();
}

/// `Ide::open` after [`register_languages`]: what tests and tools that open the IDE use.
pub fn open_ide(
    app: &mut ccl::app::App,
    path: Option<&str>,
) -> ccl::component::Handle<designer::ide::Ide> {
    register_languages();
    let ide = designer::ide::Ide::open(app, path);
    // Workspace trust: the projects tests and tools open programmatically are trusted (debug
    // builds only; `FINAL_FORGE_TRUST_ALL=0` keeps Restricted Mode for a run that tests it).
    if cfg!(debug_assertions) && std::env::var("FINAL_FORGE_TRUST_ALL").map_or(true, |v| v != "0") {
        app.with_taken_as::<designer::ide::Ide, _>(ide, |app, i| i.set_trust_all(app, true));
    }
    ide
}
