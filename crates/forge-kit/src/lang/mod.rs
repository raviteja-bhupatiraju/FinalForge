//! The languages Final Forge works in, behind one trait each, so that a
//! language other than Rust plugs into the same designer, build, editor
//! and language-server machinery:
//!
//! * [`Language`]: identity (id, name, file extensions, the files that
//!   mark a project, comments), highlighting, the toolchain and its build,
//!   project templates, the language server and the UML model;
//! * [`FormUnits`]: the code side of designed forms (Delphi's units): the
//!   code file of a form, its component list, handler stubs (added,
//!   renamed, removed, found) and the project's main file with its forms;
//! * [`Toolchain`] and [`LanguageServer`]: where the programs are (the
//!   path set in Tools > Options > Languages, else the environment, the
//!   `PATH` and the usual install folders), and how the server is started
//!   and configured.
//!
//! The designer speaks CCL's own vocabulary (`Button`, `MouseArgs`: the
//! Rust names of the classes and event arguments); each language's
//! [`FormUnits`] writes them in its own terms.
//!
//! Rust ([`rust`]) is the reference implementation; Nim ([`nim`]) and Zig
//! ([`zig`]) design forms too, through CCL's C ABI ([`capi`]: the
//! project's runtime, built before their build; [`forms`]: what their
//! units share); Python ([`python`]) has uv and Pixi projects
//! ([`python_project`]), pytest ([`python_tests`]) and a language server
//! that analyses with the project's environment; the web languages ([`web`]: HTML, CSS, JavaScript with
//! TypeScript, JSON) have their language servers, project templates and
//! F9 (a local web server, or `npm start`); Craw ([`craw`]) has its own
//! tools (`craw`, with `craw repl`, `craw lsp`, `craw dap`: [`craw_tools`]), projects and forms;
//! Go ([`go`]) has modules and workspaces, `gopls`, Delve ([`go_debug`]),
//! `go test -json` ([`go_tests`]) and forms through cgo ([`go_forms`]);
//! Haskell ([`haskell`]) has cabal, stack and plain GHC projects, `haskell-language-server`,
//! hspec and tasty tests ([`haskell_tests`]) and samples ([`haskell_samples`]);
//! OCaml ([`ocaml`]) has dune projects ([`ocaml_dune`], [`ocaml_project`]), `ocamllsp`, opam switches, dune's tests
//! ([`ocaml_tests`]) and samples ([`samples`]); [`tours`] are the tutorial
//! projects that teach Rust, Nim, Zig, Craw and Go lesson by lesson.

pub mod capi;
pub mod capi_cache;
pub mod common;
pub mod craw_tools;
pub mod debug;
pub mod diagnostics;
pub mod forms;
pub mod go_win;
pub mod install;
pub mod launcher;
pub mod nim_cc;
pub mod nim_import;
pub mod polyglot;
pub mod project_langs;
pub mod samples;
pub mod skia_gallery;
pub mod testing;
pub mod tours;
pub mod web_install;

use std::path::{Path, PathBuf};

use ccl::extra::CodeLanguage;

pub use diagnostics::{
    BuildMessage, ByteColumns, byte_to_char_column, parse_build_line, parse_build_output, same_file,
};

use crate::build::{BuildEvent, Job};
use crate::model::Frontend;

/// How a language writes comments.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comments {
    /// `//`, `#`.
    pub line: &'static str,
    /// `/*` and `*/`, `#[` and `]#`; `None` when it has none.
    pub block: Option<(&'static str, &'static str)>,
}

/// A project template of a language (File > New > Other, Templates).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProjectTemplate {
    /// The [`Language::id`] it belongs to.
    pub lang: &'static str,
    /// Its name for the assistant's and MCP's `new_project` tool.
    pub key: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    /// It makes a program (F9 runs it), not a library.
    pub runs: bool,
    /// It makes a program with a form (it opens in the designer; New
    /// Items lists it with the applications).
    pub form: bool,
}

/// The form a new application starts with.
pub const NEW_FORM_RFM: &str = "object Form1: Form\n  Left = 200\n  Top = 120\n  Width = 480\n  Height = 360\n  Caption = 'Form1'\n  ClientWidth = 480\n  ClientHeight = 360\n  Position = poScreenCenter\nend\n";

/// The form of the common "Button and Event Demo" template: [`NEW_FORM_RFM`] with `Button1`
/// (`Click me`, `OnClick = Button1Click`) and `Label1` (`Ready`), the same in every language
/// that has forms (see `designer::common_templates`).
pub const BUTTON_DEMO_RFM: &str = "object Form1: Form\n  Left = 200\n  Top = 120\n  Width = 480\n  Height = 360\n  Caption = 'Form1'\n  ClientWidth = 480\n  ClientHeight = 360\n  Position = poScreenCenter\n  object Button1: Button\n    Left = 24\n    Top = 24\n    Width = 120\n    Height = 32\n    TabOrder = 0\n    OnClick = Button1Click\n    Caption = 'Click me'\n  end\n  object Label1: Label\n    Left = 24\n    Top = 72\n    Width = 432\n    Height = 24\n    Anchors = [akTop, akLeft, akRight]\n    AutoSize = False\n    TabOrder = 1\n    Caption = 'Ready'\n  end\nend\n";

/// cargo, to build what Rust code a language's project needs (the CCL
/// runtime of Nim and Zig programs).
pub fn cargo_program() -> PathBuf {
    crate::toolchain::cargo().unwrap_or_else(crate::toolchain::cargo_command)
}

/// The paths set in Tools > Options > Languages for one language (empty:
/// what is found).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolPaths {
    /// The compiler or build tool (`cargo`, `nimble`, `zig`; Python's
    /// interpreter).
    pub toolchain: String,
    /// The language server (a path, or a command line).
    pub server: String,
}

/// Where build events go (called on the build's worker threads).
pub type BuildCallback = Box<dyn Fn(BuildEvent) + Send + Sync>;

/// A language (see the module docs).
pub trait Language: Send + Sync {
    /// Its key in settings and templates (`rust`).
    fn id(&self) -> &'static str;
    /// Its name for people (`Rust`).
    fn name(&self) -> &'static str;
    /// Its source files' extensions, without the dot.
    fn extensions(&self) -> &'static [&'static str];
    /// The files that make a folder its project: a file name
    /// (`Cargo.toml`, `build.zig`) or `*.ext` (`*.nimble`).
    fn project_markers(&self) -> &'static [&'static str];
    fn comments(&self) -> Comments;
    /// The editor's highlighting; [`CodeLanguage::None`] while CCL has no
    /// grammar for it (Nim).
    fn highlighting(&self) -> CodeLanguage;
    /// The highlighting of its file `path` (a language of several
    /// grammars: JavaScript's `.ts` files are TypeScript).
    fn highlighting_of(&self, _path: &Path) -> CodeLanguage {
        self.highlighting()
    }
    /// The LSP `languageId` of `path`.
    fn lsp_language_id(&self, _path: &Path) -> &'static str {
        self.id()
    }
    /// The compiler or build tool.
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        None
    }
    /// The build command for messages (`cargo build --release`).
    fn build_command_line(&self, _profile: &str) -> String {
        String::new()
    }
    /// Starts building the project in `dir` with `program` (the
    /// [`Toolchain`] found): status lines and compiler messages as they
    /// come, then `Finished` with the program to run.  `None`: the
    /// language does not build projects.
    fn build(
        &self,
        _dir: &Path,
        _profile: &str,
        _program: &Path,
        _on_event: BuildCallback,
    ) -> Option<Job> {
        None
    }
    /// The code side of its designed forms (`None`: not yet).
    fn form_units(&self) -> Option<&dyn FormUnits> {
        None
    }
    /// Whether the project `dir` (of this language) is one that holds designed forms, for [`form_project`].
    /// A language whose projects are recognized loosely (C++: any folder with a source or a Makefile) says
    /// no for the folders that are not form projects, so it does not claim forms outside of one.
    fn holds_forms(&self, _dir: &Path) -> bool {
        true
    }
    /// Its project templates beyond CCL's own wizards (`Rust`: none, its
    /// templates are the New Items wizards themselves).
    fn templates(&self) -> &'static [ProjectTemplate] {
        &[]
    }
    /// Makes template `key` in `dir`; returns the file to open.
    fn create_from_template(&self, key: &str, _dir: &Path) -> std::io::Result<PathBuf> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            format!("{} has no template {key}", self.name()),
        ))
    }
    /// Its language server.
    fn server(&self) -> Option<&dyn LanguageServer> {
        None
    }
    /// Its reader for the UML views.
    fn uml_frontend(&self) -> Option<Box<dyn Frontend>> {
        None
    }
    /// Its tests for the Test Explorer (by default the built-in support
    /// of its id: Rust, Nim, Zig).
    fn tests(&self) -> Option<&'static dyn testing::TestSupport> {
        testing::builtin(self.id())
    }
    /// Its debugging (by default the built-in support of its id: Rust,
    /// Nim, Zig; `None`: no debugger).
    fn debug(&self) -> Option<&'static dyn debug::DebugSupport> {
        debug::for_language(self.id())
    }

    /// Whether `path` is one of its source files.
    fn owns(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.extensions().iter().any(|x| x.eq_ignore_ascii_case(e)))
    }
    /// Snippets for the editor (a VS Code snippet file's JSON); empty: none.
    fn snippets(&self) -> &'static str {
        ""
    }
    /// A hint for why its language server stopped (`reason` is the server's last output), when it can tell.
    fn explain_server_failure(&self, _reason: &str) -> Option<String> {
        None
    }
    /// Folders its installers put programs in, which the running IDE's `PATH` may lack.
    fn tool_dirs(&self) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Whether the tool `key` of the install catalog (`install.rs`) is there, if `key` is one of this language's
    /// (`None`: not its tool).  `paths` are this language's settings.
    fn tool_present(&self, _key: &str, _paths: &ToolPaths) -> Option<bool> {
        None
    }
    /// The CCL runtime (`capi`): writes this language's bindings that come with CCL into the runtime's folder.
    fn runtime_seed(&self, _rt: &capi::Runtime) -> std::io::Result<()> {
        Ok(())
    }
    /// The CCL runtime: makes this language's generated bindings with `bindgen` (`force`: even when they look current).
    fn runtime_install(
        &self,
        _rt: &capi::Runtime,
        _bindgen: &Path,
        _force: bool,
    ) -> std::io::Result<()> {
        Ok(())
    }
    /// The CCL runtime: the files of this language a complete runtime has.
    fn runtime_files(&self, _rt: &capi::Runtime) -> Vec<PathBuf> {
        Vec::new()
    }
    /// The installer settings' facts about its project in `dir` (name, version, ...), when it knows them.
    fn deploy_facts(&self, _dir: &Path, _p: &mut crate::deploy::settings::ProjectInfo) {}
    /// Called after a project folder was renamed or copied to `dir` (a name that appears in a manifest changes with it).
    fn after_project_rename(&self, _dir: &Path) -> std::io::Result<()> {
        Ok(())
    }
    /// How to read one line of its compiler's output as a message, when it differs from the common `file:line:col: level: text`.
    fn build_line_parser(&self) -> Option<fn(&Path, &str) -> Option<BuildMessage>> {
        None
    }
    /// A second language server that runs beside its own for the same files (Emmet for HTML and CSS): the server's
    /// description, the program and its arguments.
    fn companion_server(&self) -> Option<(&'static dyn LanguageServer, PathBuf, Vec<String>)> {
        None
    }
    /// It has an Options page of its own (a feature contributes it): the shared "Languages" page leaves it out.
    fn has_options_page(&self) -> bool {
        false
    }
    /// Its loose source files run on their own (F9 on a `.py` file runs it with the interpreter): the run configurations leave
    /// them alone.
    fn runs_files_directly(&self) -> bool {
        false
    }
    /// The syntax colors of file `path` when they are not its language's grammar's (`None`: the grammar's).
    fn custom_highlighter(
        &self,
        _path: &Path,
    ) -> Option<Box<dyn ccl::extra::codeedit::Highlighter>> {
        None
    }
    /// Environment variables a program built from the project in `dir` needs when the IDE runs it for debugging (the libraries it loads).
    fn run_env(&self, _toolchain: &str, _dir: &Path) -> Vec<(String, String)> {
        Vec::new()
    }
    /// Where the extra tool or library `spec_id` of the system check is (it is a library when [`Language::is_library_tool`]).
    fn extra_tool(&self, _spec_id: &str, _configured: &str) -> Option<PathBuf> {
        None
    }
    /// Whether the system check's `spec_id` names a library, not a program (nothing to run for its version).
    fn is_library_tool(&self, _spec_id: &str) -> bool {
        false
    }
    /// Environment variables its tools need when the IDE runs `program` in `dir` (dune in its opam switch, the go command with
    /// the Go page's flags); empty for other programs.
    fn command_env(&self, _program: &Path, _dir: &Path) -> Vec<(String, String)> {
        Vec::new()
    }
    /// The program a build of its project in `dir` makes, for the debugger, when the build did not say.
    fn debug_program(&self, _dir: &Path) -> Option<PathBuf> {
        None
    }
    /// The feature command (Alt+O) that switches between the two halves of one of its files (`.ml` and `.mli`), if it has such.
    fn switch_command(&self, _path: &Path) -> Option<&'static str> {
        None
    }
    /// Whether a code lens with the title `title` and no command, in `path`, is an action of its own (OCaml's types: click writes
    /// them into the interface); the feature of the language hears `IdeEvent::LensClicked`.
    fn lens_is_action(&self, _path: &Path, _title: &str) -> bool {
        false
    }
    /// The command that builds the release program of the project `p` for the installer (`exe` is the program's file name):
    /// the program, its arguments and the file it makes.
    fn deploy_command(
        &self,
        _p: &crate::deploy::settings::ProjectInfo,
        _exe: &str,
    ) -> Option<(PathBuf, Vec<String>, PathBuf)> {
        None
    }
    /// The same as a shell line for the Alpine package: the build command and the path of the program to package.
    fn deploy_script(
        &self,
        _p: &crate::deploy::settings::ProjectInfo,
        _exe: &str,
    ) -> Option<(String, String)> {
        None
    }
    /// A tour lesson's build and run: the build arguments and the program it makes (relative to the tour).
    fn tour_build(&self, _lesson: &tours::Lesson) -> Option<(Vec<String>, PathBuf)> {
        None
    }
    /// The arguments of Check Lesson, when it is not the common `test` run.
    fn tour_check_args(&self, _lesson: &tours::Lesson) -> Option<Vec<String>> {
        None
    }
    /// Coverage of its tests run on this machine (`toolchain` is its compiler or tool as set), when it can do that itself.
    fn local_coverage(
        &self,
        _root: &Path,
        _toolchain: &str,
        _stop: &crate::profile::sampler::StopFlag,
        _report: &dyn Fn(String),
    ) -> Option<Result<crate::coverage::Coverage, String>> {
        None
    }
    /// Project > Run Linter: the title, the command line and the build step that lint its project in `root` with `tool` (its
    /// resolved compiler or tool), when it has a linter.
    fn lint_step(
        &self,
        _tool: &Path,
        _root: &Path,
    ) -> Option<(String, String, crate::build::BuildStep)> {
        None
    }
    /// The documentation page of the symbol at column `col` of `line` in `text`, when it knows where that lives.
    fn doc_url(&self, _text: &str, _line: &str, _col: usize) -> Option<String> {
        None
    }
    /// Environment variables for the tour's commands run with `tool`.
    fn tour_env(&self, _tool: &Path) -> Option<Vec<(String, String)>> {
        None
    }
    /// File > New Form in one of its projects, when it adds forms its own way (Craw's `.crawform` beside its script): the form's
    /// file.  `None`: the common way (a unit and a `.rfm`).
    fn add_form_to_project(&self, _dir: &Path) -> Option<std::io::Result<PathBuf>> {
        None
    }
    /// The form its program shows first (Craw: the last top-level `ui.load_form("X.crawform")` of the entry file), so opening a
    /// project with several forms designs that one instead of asking.  `None`: no such form is known.
    fn entry_form(&self, _dir: &Path) -> Option<PathBuf> {
        None
    }
    /// The program that runs its tests when it is not its toolchain's (C and C++ tests run with CTest, whatever the compiler).
    fn test_runner(&self) -> Option<PathBuf> {
        None
    }
    /// Where its language server program is, when it has one and it is installed.
    fn server_path(&self) -> Option<PathBuf> {
        None
    }
    /// How the "Button and Event Demo" wizard writes its click handler in this language's unit (`None`: it has no such wizard).
    fn button_demo_fill(&self) -> Option<fn(&str) -> String> {
        None
    }
    /// For a Rust file `path` inside one of this language's projects: the folder of the rust-analyzer project
    /// that includes it (Craw's shadow crate, whose `rust-project.json` lists the project's `rust/` folder),
    /// made if need be.  `None`: the file is not one of the project's Rust files.
    fn rust_root_for(&self, _path: &Path) -> Option<PathBuf> {
        None
    }
    /// Whether Rust file `path` is a module of a program of this language (Craw's `rust/` folder): [`Language::rust_root_for`]
    /// would make its shadow crate.  Cheap: makes nothing.
    fn is_rust_module(&self, _path: &Path) -> bool {
        false
    }
    /// Whether `dir` holds one of its projects.
    fn is_project(&self, dir: &Path) -> bool {
        self.project_markers()
            .iter()
            .any(|m| match m.strip_prefix("*.") {
                Some(ext) => std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .any(|e| {
                        e.path()
                            .extension()
                            .is_some_and(|x| x.eq_ignore_ascii_case(ext))
                            && e.path().is_file()
                    }),
                None => dir.join(m).is_file(),
            })
    }
}

/// The code side of a language's designed forms.  Types are CCL's names
/// (`Button`, `ccl::spin::SpinEdit`, `MouseArgs`, `dyn Component` for any
/// component); the implementation writes them its own way.
pub trait FormUnits: Send + Sync {
    /// The code file of form `rfm` (`unit1.rfm` → `unit1.rs`).
    fn unit_path(&self, rfm: &Path) -> PathBuf;
    /// The name a new handler of the form's `method` gets in code
    /// (`Button1Click` → `button1_click`).
    fn handler_name(&self, method: &str) -> String;
    /// The text of a new, empty unit for form `form` saved as `rfm`.
    fn new_unit(&self, form: &str, rfm: &str) -> String;
    /// Brings the unit's list of the form's components (`(name, type)`)
    /// up to date, creating the file when missing; whether it changed.
    fn sync_components(
        &self,
        unit: &Path,
        form: &str,
        fields: &[(String, String)],
    ) -> std::io::Result<bool>;
    /// Makes sure the unit has a handler for `method` (event `event`,
    /// arguments `args`, sender `sender`): the stub's signature follows
    /// from the argument type.  Returns the 1-based line of its body.
    fn add_handler(
        &self,
        unit: &Path,
        form: &str,
        method: &str,
        event: &str,
        args: &str,
        sender: &str,
    ) -> std::io::Result<usize>;
    /// Renames handler `old` to `new` in code; whether anything changed.
    fn rename_handler(&self, unit: &Path, old: &str, new: &str) -> std::io::Result<bool>;
    /// Whether handler `method` has code in its body.
    fn handler_has_code(&self, unit: &Path, method: &str) -> bool;
    /// Removes handler `method` when its body is empty (code is never
    /// deleted); whether it did.
    fn remove_handler(&self, unit: &Path, method: &str) -> std::io::Result<bool>;
    /// The handlers in a unit's text (assigned to an event or not).
    fn handlers(&self, text: &str) -> Vec<UnitHandler>;
    /// The 0-based line where handler `method` is defined in `text`.
    fn handler_line(&self, text: &str, method: &str) -> Option<usize>;
    /// Makes a project for form `form` in `dir` (keeping files that
    /// exist); returns where the form goes.
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf>;
    /// Brings the project in `dir` up to date for form `rfm`: its
    /// manifest, and the main file that lists the forms.  Returns the
    /// files written.
    fn ensure_project_files(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
    ) -> std::io::Result<Vec<PathBuf>>;
    /// The project's main file, which lists its units (`src/main.rs`).
    fn main_file(&self, dir: &Path) -> Option<PathBuf>;
    /// The units the main file's text lists (their modules).
    fn project_units(&self, main_text: &str) -> Vec<String>;
    /// Lists the unit of form `rfm` (named `form`) in the project in
    /// `dir`; `first`: created before the forms (a data module).  Whether
    /// the main file changed.
    fn add_project_unit(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
        first: bool,
    ) -> std::io::Result<bool>;
    /// The main file's text without unit `module` (`None`: no change).
    fn remove_project_unit(&self, main_text: &str, module: &str) -> Option<String>;
    /// The files Final Forge generates beside unit `unit` (Nim's
    /// `unit1_form.nim`): they move and copy with it.
    fn generated_files(&self, _unit: &Path) -> Vec<PathBuf> {
        Vec::new()
    }

    /// Whether the designer names new components with a lower case first letter (`button1`, not
    /// `Button1`): the language's code uses them as values (a record field, a function), which
    /// start lower case there.
    fn lowercase_names(&self) -> bool {
        false
    }

    /// Adds a stub for each `(method, event, args, sender)` the form uses
    /// that the unit lacks.
    fn sync_handlers(
        &self,
        unit: &Path,
        form: &str,
        handlers: &[(String, String, &str, String)],
    ) -> std::io::Result<()> {
        if !unit.exists() {
            std::fs::write(
                unit,
                self.new_unit(form, &unit.with_extension("rfm").to_string_lossy()),
            )?;
        }
        for (method, event, args, sender) in handlers {
            self.add_handler(unit, form, method, event, args, sender)?;
        }
        Ok(())
    }
}

/// A handler a unit's code has: the name the form calls it by, and the
/// types of its `sender` and `args` (`()` when it takes none), in CCL's
/// names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnitHandler {
    pub method: String,
    pub sender: String,
    pub args: String,
}

/// A language's compiler or build tool.
pub trait Toolchain: Send + Sync {
    /// The program's name (`cargo`).
    fn program(&self) -> &'static str;
    /// Where it is: `configured` (Tools > Options > Languages) when set,
    /// else where it is usually installed.
    fn locate(&self, configured: &str) -> Option<PathBuf>;
    /// Its version line (`cargo 1.98.1 (...)`).
    fn version(&self, exe: &Path) -> Option<String> {
        program_version(exe, &["--version"])
    }
    /// What to do when it is not found.
    fn install_hint(&self) -> &'static str;
}

/// A language server, as Final Forge starts and configures it.
pub trait LanguageServer: Send + Sync {
    /// Its name in the status bar and the messages (`rust-analyzer`).
    fn name(&self) -> &'static str;
    /// Whether the language is on at all (Python: when an interpreter is
    /// set).
    fn enabled(&self, _paths: &ToolPaths) -> bool {
        true
    }
    /// The command line that starts it: `paths.server` when set, else
    /// the first server found.
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)>;
    /// Whether the server found suits the toolchain (zls must be the
    /// version of `zig`); the error says why not.
    fn check(&self, _program: &Path, _paths: &ToolPaths) -> Result<(), String> {
        Ok(())
    }
    /// `initializationOptions` and the `workspace/configuration` answers.
    fn settings(&self) -> crate::lsp::ServerSettings {
        crate::lsp::ServerSettings::default()
    }
    /// [`command`](Self::command) for the server of the folder `root`
    /// (Python's: the one in the project's environment first).
    fn command_for(&self, paths: &ToolPaths, _root: &Path) -> Option<(PathBuf, Vec<String>)> {
        self.command(paths)
    }
    /// [`settings`](Self::settings) for the server of the folder `root`
    /// (Python's: the project's environment).
    fn settings_for(&self, _paths: &ToolPaths, _root: &Path) -> crate::lsp::ServerSettings {
        self.settings()
    }
    /// Whether the settings are also sent as a `workspace/didChangeConfiguration` notification once the server is
    /// ready (ocamllsp enables its code lenses and inlay hints that way, not through `initializationOptions`).
    fn push_configuration(&self) -> bool {
        false
    }
    /// It needs a project folder of its language as its root (Cargo.toml
    /// for rust-analyzer); otherwise any folder does.
    fn needs_project(&self) -> bool {
        true
    }
    /// The status bar's text and the status line when no server is found.
    fn not_found(&self) -> (String, String) {
        (
            format!("{}: not found", self.name()),
            format!(
                "{} was not found: syntax highlighting only. Set it in Tools > Options > Languages.",
                self.name()
            ),
        )
    }
}

/// The order languages are listed in (menus, Options, the project wizard); one that is not here comes last, in the order it
/// was registered.  Languages in their own crates add themselves with [`register`].
const ORDER: &[&str] = &[
    "craw",
    "rust",
    "nim",
    "zig",
    "python",
    "html",
    "css",
    "javascript",
    "json",
    "go",
    "cpp",
    "haskell",
    "ocaml",
];

static REGISTERED: std::sync::RwLock<&'static [&'static dyn Language]> =
    std::sync::RwLock::new(&[]);

/// Every language, in [`ORDER`].
pub fn all() -> &'static [&'static dyn Language] {
    let g = REGISTERED.read().unwrap_or_else(|e| e.into_inner());
    if g.is_empty() {
        drop(g);
        return register_builtin();
    }
    *g
}

/// Adds a language that lives outside this crate (idempotent; the program registers them all once at start).
pub fn register(lang: &'static dyn Language) {
    let mut list: Vec<&'static dyn Language> = all().to_vec();
    if list.iter().any(|l| l.id() == lang.id()) {
        return;
    }
    list.push(lang);
    let rank = |l: &&'static dyn Language| {
        ORDER
            .iter()
            .position(|id| *id == l.id())
            .unwrap_or(ORDER.len())
    };
    list.sort_by_key(rank);
    *REGISTERED.write().unwrap_or_else(|e| e.into_inner()) = Box::leak(list.into_boxed_slice());
}

/// The languages of this crate.
fn register_builtin() -> &'static [&'static dyn Language] {
    let mut g = REGISTERED.write().unwrap_or_else(|e| e.into_inner());
    if g.is_empty() {
        let list: Vec<&'static dyn Language> = Vec::new();
        *g = Box::leak(list.into_boxed_slice());
    }
    *g
}

/// The language with id `id`.
pub fn by_id(id: &str) -> Option<&'static dyn Language> {
    all().iter().copied().find(|l| l.id() == id)
}

/// The syntax colors some language gives file `path` instead of its grammar's.
pub fn custom_highlighter(path: &Path) -> Option<Box<dyn ccl::extra::codeedit::Highlighter>> {
    all().iter().find_map(|l| l.custom_highlighter(path))
}

/// The id of the language a new project gets and the designer writes when nothing says otherwise (a setting of the
/// program; the language itself is a crate like any other).
pub const DEFAULT_LANGUAGE: &str = "rust";

/// The default language, or the first registered one, or an empty stand-in when none is registered (unit tests of this crate).
pub fn default_language() -> &'static dyn Language {
    by_id(DEFAULT_LANGUAGE)
        .or_else(|| all().first().copied())
        .unwrap_or(&NoLanguage)
}

/// [`default_language`] (the name this function always had).
pub fn rust() -> &'static dyn Language {
    default_language()
}

/// The form units of the default language.
pub fn default_units() -> &'static dyn FormUnits {
    default_language().form_units().unwrap_or(&NoUnits)
}

/// No language registered.
struct NoLanguage;

impl Language for NoLanguage {
    fn id(&self) -> &'static str {
        "none"
    }
    fn name(&self) -> &'static str {
        "(no language)"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &[]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &[]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "//",
            block: None,
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::None
    }
}

/// The form units of no language: nothing is written.
struct NoUnits;

impl FormUnits for NoUnits {
    fn unit_path(&self, rfm: &Path) -> PathBuf {
        rfm.with_extension("txt")
    }
    fn handler_name(&self, method: &str) -> String {
        method.to_string()
    }
    fn new_unit(&self, _form: &str, _rfm: &str) -> String {
        String::new()
    }
    fn sync_components(
        &self,
        _unit: &Path,
        _form: &str,
        _fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        Ok(false)
    }
    fn add_handler(
        &self,
        _unit: &Path,
        _form: &str,
        _method: &str,
        _event: &str,
        _args: &str,
        _sender: &str,
    ) -> std::io::Result<usize> {
        Ok(0)
    }
    fn rename_handler(&self, _unit: &Path, _old: &str, _new: &str) -> std::io::Result<bool> {
        Ok(false)
    }
    fn handler_has_code(&self, _unit: &Path, _method: &str) -> bool {
        false
    }
    fn remove_handler(&self, _unit: &Path, _method: &str) -> std::io::Result<bool> {
        Ok(false)
    }
    fn handlers(&self, _text: &str) -> Vec<UnitHandler> {
        Vec::new()
    }
    fn handler_line(&self, _text: &str, _method: &str) -> Option<usize> {
        None
    }
    fn create_project(&self, _dir: &Path, _form: &str) -> std::io::Result<PathBuf> {
        Err(std::io::Error::other("no language is registered"))
    }
    fn ensure_project_files(
        &self,
        _dir: &Path,
        _rfm: &Path,
        _form: &str,
    ) -> std::io::Result<Vec<PathBuf>> {
        Ok(Vec::new())
    }
    fn main_file(&self, _dir: &Path) -> Option<PathBuf> {
        None
    }
    fn project_units(&self, _main_text: &str) -> Vec<String> {
        Vec::new()
    }
    fn add_project_unit(
        &self,
        _dir: &Path,
        _rfm: &Path,
        _form: &str,
        _first: bool,
    ) -> std::io::Result<bool> {
        Ok(false)
    }
    fn remove_project_unit(&self, _main_text: &str, _module: &str) -> Option<String> {
        None
    }
}

/// The language of source file `path` (by its extension).
pub fn for_path(path: &Path) -> Option<&'static dyn Language> {
    all().iter().copied().find(|l| l.owns(path))
}

/// The rust-analyzer folder for a Rust file that belongs to a project of another language ([`Language::rust_root_for`]).
pub fn rust_root_for(path: &Path) -> Option<PathBuf> {
    all().iter().copied().find_map(|l| l.rust_root_for(path))
}

/// Whether `path` is a Rust module of a project of another language (see [`Language::is_rust_module`]).
pub fn is_rust_module(path: &Path) -> bool {
    all().iter().copied().any(|l| l.is_rust_module(path))
}

/// The language whose project `dir` is (the first of [`ORDER`], when several: Craw before Rust).
pub fn of_project(dir: &Path) -> Option<&'static dyn Language> {
    all().iter().copied().find(|l| l.is_project(dir))
}

/// The project folder above `path` (`path` itself when it is one) and
/// its language.
pub fn find_project(path: &Path) -> Option<(PathBuf, &'static dyn Language)> {
    let mut dir = if path.is_dir() { path } else { path.parent()? };
    loop {
        if let Some(l) = of_project(dir) {
            return Some((dir.to_path_buf(), l));
        }
        dir = dir.parent()?;
    }
}

/// The project of form `rfm` (or of the folder `rfm`): the nearest
/// folder above it that is a project of a language with form units.
pub fn form_project(rfm: &Path) -> Option<(PathBuf, &'static dyn Language)> {
    let mut dir = if rfm.is_dir() { rfm } else { rfm.parent()? };
    loop {
        if let Some(l) = all()
            .iter()
            .copied()
            .find(|l| l.form_units().is_some() && l.is_project(dir) && l.holds_forms(dir))
        {
            return Some((dir.to_path_buf(), l));
        }
        dir = dir.parent()?;
    }
}

/// The form units of the form `rfm`: its project's language's, else
/// Rust's (a form outside a project, or in a project whose language has
/// no form units yet).
pub fn form_units_for(rfm: &Path) -> &'static dyn FormUnits {
    form_project(rfm)
        .and_then(|(_, l)| l.form_units())
        .unwrap_or_else(default_units)
}

/// The form units of language `id` (Rust's for one without them).
pub fn units_of(id: &str) -> &'static dyn FormUnits {
    by_id(id)
        .and_then(|l| l.form_units())
        .unwrap_or_else(default_units)
}

/// The languages whose programs have forms (a new project's choice).
pub fn form_languages() -> Vec<&'static dyn Language> {
    all()
        .iter()
        .copied()
        .filter(|l| l.form_units().is_some())
        .collect()
}

/// The form units of a new project in `dir` for a form: `language`'s
/// when given (the choice of File > Save of a form not in a project),
/// else the project's there, else Rust's.
pub fn units_for_new_project(dir: &Path, language: Option<&str>) -> &'static dyn FormUnits {
    match language {
        Some(id) => units_of(id),
        None => form_units_for(dir),
    }
}

/// The editor's highlighting of `path`: its language's, else by its name
/// (`.toml`, `.md`, ...).
pub fn code_language(path: &Path) -> CodeLanguage {
    match for_path(path).map(|l| l.highlighting_of(path)) {
        Some(h) if h != CodeLanguage::None => h,
        _ => CodeLanguage::from_path(path),
    }
}

/// The UML views' reader for the project in `root`.
pub fn uml_frontend(root: &Path) -> Box<dyn Frontend> {
    of_project(root)
        .and_then(|l| l.uml_frontend())
        .unwrap_or_else(|| Box::new(crate::model::rust::RustFrontend))
}

// ---- finding programs --------------------------------------------------------

/// The user's home folder.
pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// `text` with the user's home folder written as `~` (`%USERPROFILE%` on Windows): what the screen shows of
/// a path, so a name is not on show in screenshots.  Copy actions and tooltips keep the real path.
pub fn shorten_home(text: &str) -> String {
    let short = if cfg!(windows) { "%USERPROFILE%" } else { "~" };
    match home_dir() {
        Some(h) => replace_home(text, &h.to_string_lossy(), short),
        None => text.to_string(),
    }
}

fn replace_home(text: &str, home: &str, short: &str) -> String {
    let home = home.trim_end_matches(['/', '\\']);
    if home.len() > 1 {
        text.replace(home, short)
    } else {
        text.to_string()
    }
}

/// A path for display: see [`shorten_home`].
pub fn display_path(path: &Path) -> String {
    shorten_home(&path.to_string_lossy())
}

/// `command` as a program: the file itself when it is a path, else the
/// first match on `PATH` (with the `PATHEXT` extensions on Windows,
/// where `code` is `code.cmd`).
pub fn find_on_path(command: &str) -> Option<PathBuf> {
    let exts: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_string())
            .collect()
    } else {
        Vec::new()
    };
    // Windows: `craw` finds `craw.exe`, and `craw.exe` is found as it is.
    // (An extensionless file on the `PATH` is a Unix script there: not a program.)
    let with_ext = |base: &Path, explicit: bool| -> Option<PathBuf> {
        if (explicit || !cfg!(windows) || base.extension().is_some()) && base.is_file() {
            return Some(base.to_path_buf());
        }
        exts.iter()
            .map(|e| PathBuf::from(format!("{}{e}", base.display())))
            .find(|p| p.is_file())
    };
    let direct = Path::new(command);
    if direct.components().count() > 1 || direct.is_absolute() {
        return with_ext(direct, true);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).find_map(|dir| with_ext(&dir.join(command), false))
}

/// Program `name` (no extension): `configured` when set (a path, or a
/// command on `PATH`), else on `PATH`, else in one of `dirs` (the
/// folders installers use).
pub fn locate_program(configured: &str, name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let configured = configured.trim();
    if !configured.is_empty() {
        return find_on_path(configured);
    }
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    find_on_path(name).or_else(|| dirs.iter().map(|d| d.join(&exe)).find(|p| p.is_file()))
}

/// Runs `exe args` (no console window) and returns the first line it
/// prints, on standard output or else standard error.  An answer is
/// reused for a few seconds (starting zls asks zig's and zls's versions
/// more than once, and a spawn each is slow on Windows); not longer, as a
/// rustup shim answers for whichever toolchain is current.
pub fn program_version(exe: &Path, args: &[&str]) -> Option<String> {
    const FRESH: std::time::Duration = std::time::Duration::from_secs(10);
    type Entry = (PathBuf, Vec<String>, std::time::Instant, Option<String>);
    static CACHE: std::sync::Mutex<Vec<Entry>> = std::sync::Mutex::new(Vec::new());
    let args_owned: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    {
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        cache.retain(|e| e.2.elapsed() < FRESH);
        if let Some(e) = cache.iter().find(|e| e.0 == exe && e.1 == args_owned) {
            return e.3.clone();
        }
    }
    let v = run_for_version(exe, args);
    CACHE.lock().unwrap_or_else(|e| e.into_inner()).push((
        exe.to_path_buf(),
        args_owned,
        std::time::Instant::now(),
        v.clone(),
    ));
    v
}

fn run_for_version(exe: &Path, args: &[&str]) -> Option<String> {
    // A hanging program (a shim waiting for a download, a broken install)
    // must not block the caller.
    const TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let out =
        crate::remote::transport::run_local(&exe.to_path_buf(), &args, None, TIMEOUT, "version")
            .ok()?;
    // A program that fails prints its error where the version should be (Nim's
    // "Error: getAppFilename failed", colored): not a version.
    if !out.ok {
        return None;
    }
    [out.stdout, out.stderr].iter().find_map(|b| {
        String::from_utf8_lossy(&strip_ansi(b))
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .map(str::to_string)
    })
}

/// `bytes` without terminal color and cursor sequences (`ESC [ ... letter`) and other control characters.
pub fn strip_ansi(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            0x1b if bytes.get(i + 1) == Some(&b'[') => {
                i += 2;
                while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                    i += 1;
                }
                i += 1;
            }
            b'\n' | b'\t' => {
                out.push(bytes[i]);
                i += 1;
            }
            c if c < 0x20 || c == 0x7f => i += 1,
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Splits a command line the way a shell would for flags: words, with
/// `"double"` and `'single'` quotes keeping spaces.
pub fn split_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_home_folder_is_written_short() {
        assert_eq!(
            replace_home("Running /home/ann/code/app/target/app", "/home/ann", "~"),
            "Running ~/code/app/target/app"
        );
        assert_eq!(
            replace_home("/home/ann/x and /home/ann/y", "/home/ann/", "~"),
            "~/x and ~/y"
        );
        assert_eq!(
            replace_home("/x", "/", "~"),
            "/x",
            "a root home is left alone"
        );
    }

    use super::*;

    #[test]
    fn terminal_colours_are_not_part_of_a_version() {
        assert_eq!(
            strip_ansi(b"\x1b[31m\x1b[1mError:\x1b[0m failed"),
            b"Error: failed"
        );
        assert_eq!(strip_ansi(b"zig 0.17.0\n"), b"zig 0.17.0\n");
        assert_eq!(strip_ansi(b"a\x1b[1"), b"a", "a cut sequence ends the text");
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_program_has_no_version() {
        assert_eq!(
            run_for_version(Path::new("/bin/false"), &["--version"]),
            None
        );
        assert!(
            run_for_version(Path::new("/bin/sh"), &["-c", "echo 'tool 1.2.3'"])
                .is_some_and(|v| v == "tool 1.2.3")
        );
    }

    #[test]
    fn highlighting_follows_the_language() {
        assert_eq!(code_language(Path::new("a.rs")), CodeLanguage::Rust);
        assert_eq!(code_language(Path::new("a.zig")), CodeLanguage::Zig);
        assert_eq!(code_language(Path::new("a.py")), CodeLanguage::Python);
        assert_eq!(code_language(Path::new("a.nim")), CodeLanguage::Nim);
        assert_eq!(code_language(Path::new("x.nimble")), CodeLanguage::Nim);
    }

    #[test]
    fn programs_are_located() {
        let shell = if cfg!(windows) { "cmd" } else { "sh" };
        assert!(locate_program("", shell, &[]).is_some());
        assert!(locate_program("", "rs-no-such-tool-xyz", &[]).is_none());
        // A configured program is that one, found or not.
        assert!(locate_program("rs-no-such-tool-xyz", shell, &[]).is_none());
        assert!(locate_program(shell, "rs-no-such-tool-xyz", &[]).is_some());
    }
}
