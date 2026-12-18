//! Rust, the reference language: forms' units are Rust files next to the
//! `.rfm` ([`codegen`]), the project is a Cargo package whose `main.rs`
//! lists the forms ([`project`]), cargo builds it (its JSON messages, see
//! `designer::build`), rust-analyzer serves the editor, and the UML views
//! read it with tree-sitter (`model::rust`).

pub mod codegen;
pub mod debug;
pub mod project;
mod shared_library;
pub mod style;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ccl::extra::CodeLanguage;
use serde_json::{Value, json};

use super::{
    BuildCallback, Comments, FormUnits, Language, LanguageServer, ToolPaths, Toolchain, UnitHandler,
};
use crate::designer::build::Job;

/// Rust.
pub struct Rust;

impl Language for Rust {
    fn server_path(&self) -> Option<PathBuf> {
        rust_analyzer_path()
    }
    fn button_demo_fill(&self) -> Option<fn(&str) -> String> {
        // The shared body names the components `Button1`/`Label1`; here they are `button1`/`label1`.
        Some(|text| {
            crate::lang::common::fill_rust(text)
                .replace("self.Label1()", "self.label1()")
                .replace("Button1 was clicked", "button1 was clicked")
        })
    }
    fn templates(&self) -> &'static [super::ProjectTemplate] {
        &[SKIA_GALLERY, SHARED_LIBRARY]
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        match key {
            "rust_skia_gallery" => skia_gallery(dir),
            "rust_shared_library" => shared_library::create(dir),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("Rust has no template {key}"),
            )),
        }
    }
    fn debug(&self) -> Option<&'static dyn crate::lang::debug::DebugSupport> {
        Some(&debug::RustDebug)
    }
    fn tests(&self) -> Option<&'static dyn crate::lang::testing::TestSupport> {
        Some(&crate::testing::rust::RustTests)
    }
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "rust-analyzer" => RustAnalyzer.command(paths).is_some(),
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        "rust"
    }
    fn name(&self) -> &'static str {
        "Rust"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["rs"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &["Cargo.toml"]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "//",
            block: Some(("/*", "*/")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Rust
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&Cargo)
    }
    fn build_command_line(&self, profile: &str) -> String {
        std::iter::once("cargo build".to_string())
            .chain(crate::designer::configs::cargo_profile_args(profile))
            .collect::<Vec<_>>()
            .join(" ")
    }
    fn build(
        &self,
        dir: &Path,
        profile: &str,
        program: &Path,
        on_event: BuildCallback,
    ) -> Option<Job> {
        Some(crate::designer::build::start_cargo_build(
            program, dir, profile, on_event,
        ))
    }
    fn form_units(&self) -> Option<&dyn FormUnits> {
        Some(&RustUnits)
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&RustAnalyzer)
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        Some(Box::new(crate::model::rust::RustFrontend))
    }
}

const SKIA_GALLERY: super::ProjectTemplate = super::ProjectTemplate {
    lang: "rust",
    key: "rust_skia_gallery",
    title: "Rust: Skia / Material Gallery",
    description: "The full control set in a form designed here (src/unit1.rfm): a Material app bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls, with handlers written in Rust (src/unit1.rs). It runs in a Skia window (Run target: Windows, Skia window; cargo builds CCL with its skia feature). Needs Rust.",
    runs: true,
    form: true,
};

const SHARED_LIBRARY: super::ProjectTemplate = super::ProjectTemplate {
    lang: "rust",
    key: "rust_shared_library",
    title: "Rust: Shared Library (C ABI)",
    description: "A library that C, C++, Python and any language with an FFI can load: a Cargo cdylib (.dll on Windows, .so on Linux) with eleven `extern \"C\"` functions, panics caught at the boundary, and a hand-written header (include/). Examples in C and Python (ctypes), a Rust test, build.sh and build.ps1. Needs Rust.",
    runs: false,
    form: false,
};

/// The Skia / Material Gallery: the shared designed form with its handlers in Rust.
fn skia_gallery(dir: &Path) -> std::io::Result<PathBuf> {
    let rfm = crate::lang::common::skia_gallery(&RustUnits, dir, fill_gallery)?;
    crate::designer::wizards::write_app_notes(dir, false)?;
    Ok(rfm)
}

/// The gallery's handlers written: the app bar title counts the filled button's clicks, the switch turns the
/// Material look dark or light, the navigation bar shows the name of its page.
fn fill_gallery(text: &str) -> String {
    use crate::lang::common::fill_rust_method as fill;
    // The handlers name the Material controls by their class.
    let t = text.replacen(
        "use ccl::prelude::*;\n",
        "use ccl::material::{MdButton, MdNavBar, MdSwitch};\nuse ccl::prelude::*;\n",
        1,
    );
    let t = fill(
        &t,
        "filled_button_click",
        "let n = CLICKS.get() + 1;\nCLICKS.set(n);\nself.appBar().ctl.set_text(format!(\"Filled clicked {n}x\"));",
    );
    let t = fill(
        &t,
        "dark_switch_change",
        "// The Material look, dark or light.\nlet dark = sender.is_on();\nccl::material::install(self, dark);\nself.appBar().set_actions(&[if dark { \"sun\" } else { \"moon\" }]);",
    );
    let t = fill(
        &t,
        "nav_select",
        "// The number of the destination that was tapped.\nlet page = PAGES.get(*args).copied().unwrap_or(\"Material\");\nself.appBar().ctl.set_text(page);",
    );
    t + "\nconst PAGES: [&str; 5] = [\"Material\", \"Modern\", \"Classic\", \"Data\", \"Dialogs\"];\n\nthread_local! {\n    /// How many times the filled button was clicked.\n    static CLICKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };\n}\n"
}

/// Rust's form units: [`codegen`] (and [`project`] for `main.rs`).
pub struct RustUnits;

impl FormUnits for RustUnits {
    fn unit_path(&self, rfm: &Path) -> PathBuf {
        codegen::companion_path(rfm)
    }
    fn handler_name(&self, method: &str) -> String {
        codegen::handler_fn_name(method)
    }
    fn lowercase_names(&self) -> bool {
        true
    }
    fn new_unit(&self, form: &str, rfm: &str) -> String {
        codegen::new_file(form, rfm)
    }
    fn sync_components(
        &self,
        unit: &Path,
        form: &str,
        fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        codegen::sync_form_struct(unit, form, fields)
    }
    fn add_handler(
        &self,
        unit: &Path,
        form: &str,
        method: &str,
        event: &str,
        args: &str,
        sender: &str,
    ) -> std::io::Result<usize> {
        // The shared tables name an index argument `IndexArgs`; Rust's is `usize`.
        let args = crate::lang::forms::ccl_args_of(args);
        codegen::ensure_typed_handler(unit, form, method, event, &args, sender)
    }
    fn rename_handler(&self, unit: &Path, old: &str, new: &str) -> std::io::Result<bool> {
        codegen::rename_handler(unit, old, new)
    }
    fn handler_has_code(&self, unit: &Path, method: &str) -> bool {
        codegen::handler_has_code(unit, method)
    }
    fn remove_handler(&self, unit: &Path, method: &str) -> std::io::Result<bool> {
        codegen::remove_handler(unit, method)
    }
    fn handlers(&self, text: &str) -> Vec<UnitHandler> {
        codegen::unit_handlers(text)
    }
    fn handler_line(&self, text: &str, method: &str) -> Option<usize> {
        codegen::handler_line(text, method)
    }
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf> {
        codegen::create_project(dir, form)
    }
    fn ensure_project_files(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
    ) -> std::io::Result<Vec<PathBuf>> {
        codegen::ensure_project_files(dir, rfm, form)
    }
    fn sync_handlers(
        &self,
        unit: &Path,
        form: &str,
        handlers: &[(String, String, &str, String)],
    ) -> std::io::Result<()> {
        codegen::sync_handlers(unit, form, handlers)
    }
    fn main_file(&self, dir: &Path) -> Option<PathBuf> {
        Some(dir.join("src").join("main.rs"))
    }
    fn project_units(&self, main_text: &str) -> Vec<String> {
        project::modules(main_text)
    }
    fn add_project_unit(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
        first: bool,
    ) -> std::io::Result<bool> {
        let main = dir.join("src").join("main.rs");
        let Ok(text) = std::fs::read_to_string(&main) else {
            return Ok(false);
        };
        let rfm_text = crate::lang::forms::read_if_exists(rfm)?.unwrap_or_default();
        let unit = project::unit_for(rfm, &rfm_text).unwrap_or_else(|| {
            project::Unit::new(
                &crate::designer::codegen::unit_module(rfm),
                &codegen::form_struct_for(form),
                true,
            )
        });
        let new = if first {
            project::add_unit_first(&text, &unit)
        } else {
            project::add_unit(&text, &unit)
        };
        match new {
            Some(t) => crate::lang::forms::save_unit(&main, &t).map(|_| true),
            None => Ok(false),
        }
    }
    fn remove_project_unit(&self, main_text: &str, module: &str) -> Option<String> {
        project::remove_unit(main_text, module)
    }
}

/// cargo, from rustup.
pub struct Cargo;

impl Toolchain for Cargo {
    fn program(&self) -> &'static str {
        "cargo"
    }
    fn locate(&self, configured: &str) -> Option<PathBuf> {
        if !configured.trim().is_empty() {
            return super::locate_program(configured, "cargo", &[]);
        }
        crate::designer::toolchain::cargo()
    }
    fn install_hint(&self) -> &'static str {
        "Install Rust: https://rustup.rs (Compile offers to install it)."
    }
}

/// rust-analyzer.
pub struct RustAnalyzer;

impl LanguageServer for RustAnalyzer {
    fn name(&self) -> &'static str {
        "rust-analyzer"
    }
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        let configured = paths.server.trim();
        let path = if configured.is_empty() {
            rust_analyzer_path()
        } else {
            super::find_on_path(configured)
        };
        path.map(|p| (p, Vec::new()))
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        analyzer_settings()
    }
    /// A generated crate (Craw's shadow crate) reads Rust files outside its folder; rust-analyzer loads those only when
    /// the client lists them in `vfs.extraIncludes` (its `rust-analyzer.toml` is not enough).
    fn settings_for(&self, _paths: &ToolPaths, root: &Path) -> crate::lsp::ServerSettings {
        let mut settings = analyzer_settings();
        let includes = extra_includes(root);
        if !includes.is_empty() {
            settings.initialization_options["vfs"]["extraIncludes"] = json!(includes);
            settings.configuration["vfs"]["extraIncludes"] = json!(includes);
        }
        settings
    }
    fn not_found(&self) -> (String, String) {
        ("rust-analyzer not found".into(), "rust-analyzer was not found: run `rustup component add rust-analyzer` for completion and navigation.".into())
    }
}

/// The `[vfs] extraIncludes` folders of the `rust-analyzer.toml` in `root` (a generated crate lists the Rust files it
/// reads from elsewhere there).
fn extra_includes(root: &Path) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(root.join("rust-analyzer.toml")) else {
        return Vec::new();
    };
    let Ok(doc) = text.parse::<toml_edit::DocumentMut>() else {
        return Vec::new();
    };
    doc["vfs"]["extraIncludes"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// rust-analyzer's settings: sent as `initializationOptions` and returned
/// for `workspace/configuration` (section `rust-analyzer`).
pub fn analyzer_settings() -> crate::lsp::ServerSettings {
    let config = rust_analyzer_config();
    crate::lsp::ServerSettings {
        initialization_options: config.clone(),
        section: "rust-analyzer".into(),
        configuration: config,
    }
}

/// rust-analyzer settings that work out of the box.
fn rust_analyzer_config() -> Value {
    let mut config = rust_analyzer_config_base();
    // Restricted Mode (workspace trust): build scripts and proc macros run project code, so
    // rust-analyzer does without them until the folder is trusted.
    if crate::workflow::trust::restricted() {
        config["cargo"]["buildScripts"]["enable"] = json!(false);
        config["procMacro"]["enable"] = json!(false);
        // `cargo check` (flycheck) builds and runs build scripts and proc macros too (TRUST-01).
        config["checkOnSave"] = json!(false);
        config["cargo"]["noDeps"] = json!(true);
    }
    config
}

fn rust_analyzer_config_base() -> Value {
    json!({
        // A separate target dir keeps `cargo check` from blocking the IDE's own builds.
        "cargo": { "buildScripts": { "enable": true }, "targetDir": true },
        "procMacro": { "enable": true },
        "checkOnSave": true,
        // Tools > Options > Rust: `clippy` on save (workflow::lint).
        "check": { "command": crate::workflow::lint::check_command(), "extraArgs": crate::workflow::lint::check_extra_args() },
        // The client does not implement file watching.
        // Craw's generated shadow crate (`.craw`) has its own rust-analyzer.toml with `check.overrideCommand`;
        // inside another workspace (a mixed Cargo + Craw project) rust-analyzer rejects that file as an
        // "invalid config value".  Relative to the workspace root, so the shadow crate itself is unaffected.
        "files": { "watcher": "server", "excludeDirs": [".craw"] },
        "completion": {
            "callable": { "snippets": "fill_arguments" },
            "autoimport": { "enable": true },
            "postfix": { "enable": true },
        },
        "inlayHints": {
            "typeHints": { "enable": true },
            "parameterHints": { "enable": true },
            "chainingHints": { "enable": true },
            "closingBraceHints": { "enable": true, "minLines": 25 },
        },
        "semanticHighlighting": { "strings": { "enable": true }, "punctuation": { "enable": false } },
        "hover": { "actions": { "enable": false }, "documentation": { "enable": true } },
        // Code lens (the editor feature asks only when its option is on):
        // Run on binaries, references and implementations counts.  Tests
        // have the Test Explorer's lens.
        "lens": {
            "enable": true,
            "run": { "enable": true },
            "debug": { "enable": false },
            "implementations": { "enable": true },
            "references": { "adt": { "enable": true }, "trait": { "enable": true }, "method": { "enable": false }, "enumVariant": { "enable": false } },
        },
    })
}

/// Locates rust-analyzer: `CCL_RUST_ANALYZER`, then `PATH`, then
/// `~/.cargo/bin`, then `rustup which rust-analyzer`.
pub fn rust_analyzer_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("CCL_RUST_ANALYZER").map(PathBuf::from)
        && p.is_file()
    {
        return Some(p);
    }
    let exe = format!("rust-analyzer{}", std::env::consts::EXE_SUFFIX);
    if let Some(paths) = std::env::var_os("PATH")
        && let Some(p) = std::env::split_paths(&paths)
            .map(|d| d.join(&exe))
            .find(|p| p.is_file())
    {
        return Some(p);
    }
    if let Some(p) = super::home_dir()
        .map(|h| h.join(".cargo").join("bin").join(&exe))
        .filter(|p| p.is_file())
    {
        return Some(p);
    }
    let mut cmd = Command::new("rustup");
    cmd.args(["which", "rust-analyzer"])
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    let out = cmd.output().ok().filter(|o| o.status.success())?;
    let p = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    p.is_file().then_some(p)
}

#[cfg(test)]
mod gallery_tests;
#[cfg(test)]
mod wizards_tests;

#[cfg(test)]
mod trust_tests {
    use super::*;
    use std::sync::{Mutex, MutexGuard};

    /// Restricted Mode is one process-wide flag; the tests that flip it take turns.
    fn flag_turn() -> MutexGuard<'static, ()> {
        static TURN: Mutex<()> = Mutex::new(());
        TURN.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Restricted Mode (workspace trust) turns off what runs project code: build scripts and proc macros.
    #[test]
    fn restricted_mode_turns_off_build_scripts_and_proc_macros() {
        let _turn = flag_turn();
        crate::workflow::trust::set_restricted(false);
        let open = analyzer_settings();
        assert_eq!(
            open.initialization_options["cargo"]["buildScripts"]["enable"],
            true
        );
        assert_eq!(open.initialization_options["procMacro"]["enable"], true);
        crate::workflow::trust::set_restricted(true);
        let shut = analyzer_settings();
        crate::workflow::trust::set_restricted(false);
        for config in [&shut.initialization_options, &shut.configuration] {
            assert_eq!(config["cargo"]["buildScripts"]["enable"], false);
            assert_eq!(config["procMacro"]["enable"], false);
            // `cargo check` runs project code too (TRUST-01).
            assert_eq!(config["checkOnSave"], false);
        }
    }

    /// TRUST-01: the restricted configuration runs no `cargo check`.
    #[test]
    fn restricted_mode_runs_no_cargo_check() {
        let _turn = flag_turn();
        crate::workflow::trust::set_restricted(true);
        let shut = rust_analyzer_config();
        crate::workflow::trust::set_restricted(false);
        assert_eq!(shut["checkOnSave"], false);
        assert_eq!(rust_analyzer_config()["checkOnSave"], true);
    }
}
