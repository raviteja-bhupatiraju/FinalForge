//! Go as a language of Final Forge, at the level of Nim and Zig:
//!
//! * `.go` sources, `go.mod`, `go.sum` and `go.work`; a project is a
//!   folder with a `go.mod` (a module) or a `go.work` (a workspace);
//! * F9 / Ctrl+F9: `go build -o <out> <main package>` (the output goes to
//!   `bin/` of the project unless Tools > Options > Languages > Go says
//!   otherwise) and the program runs; compiler messages are read from
//!   `./file.go:12:5: ...` lines into Messages and Problems;
//! * `gopls` as the language server (completion with auto-import, hover,
//!   signature help, definition, references, rename, code actions
//!   including organize imports and fill struct, inlay hints, semantic
//!   tokens, call hierarchy, workspace symbols, code lens, formatting);
//! * Delve (`dlv dap`) for debugging ([`super::go_debug`]), `go test -json`
//!   for the Test Explorer ([`super::go_tests`]);
//! * the settings of the Go page (GOROOT, GOPATH, GOFLAGS, GOPROXY, build
//!   tags, linker flags, the output folder, CGO) apply to every go command
//!   the IDE starts ([`go_env`]), and to gopls.
//!
//! Where `go` is: the path set in Tools > Options > Languages, the
//! `GOROOT` setting or variable, the `PATH`, and the usual install
//! folders (`/usr/local/go/bin`, `C:\Program Files\Go\bin`, scoop,
//! Homebrew, `~/sdk/go*/bin`).  `gopls`, `dlv`, `goimports` and the other
//! tools `go install` makes are looked for beside `go`, in `GOBIN`, in
//! `GOPATH/bin` and in `~/go/bin`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ccl::extra::CodeLanguage;
use serde_json::json;

use super::{
    BuildCallback, BuildMessage, Comments, Language, LanguageServer, ProjectTemplate, ToolPaths,
    Toolchain,
};
use crate::designer::build::{BuildStep, Job, LineKind};

/// Go.
pub struct Go;

pub const MODULE_FILE: &str = "go.mod";
pub const WORK_FILE: &str = "go.work";

// ---- settings ---------------------------------------------------------------------

/// The settings of the Go page of Tools > Options (empty: not set).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoSettings {
    pub goroot: String,
    pub gopath: String,
    pub goflags: String,
    pub goproxy: String,
    /// `GOPRIVATE` (modules that skip the proxy and the checksum database).
    pub goprivate: String,
    /// `GOTOOLCHAIN` (`local`, `auto`, `go1.24.1`).
    pub gotoolchain: String,
    /// `CGO_ENABLED`: empty (Go decides), `0` or `1`.
    pub cgo_enabled: String,
    /// `CC` for cgo (`gcc`, `zig cc`, a MinGW path).
    pub cc: String,
    /// Build tags, comma separated (`integration,sqlite`).
    pub tags: String,
    /// More build tags, from the active run configuration (not saved).
    pub run_tags: String,
    /// `-ldflags` of release builds beyond `-s -w`.
    pub ldflags: String,
    /// Where `go build -o` writes, relative to the project (default `bin`).
    pub out_dir: String,
    /// Extra arguments for `go build` (`-race`, `-trimpath`).
    pub build_args: String,
    /// Extra arguments for `go test` (`-race -count=1`).
    pub test_args: String,
    /// gopls: run staticcheck analyses.
    pub staticcheck: bool,
    /// gopls: format with gofumpt.
    pub gofumpt: bool,
    /// gopls: offer unimported packages in completion (and import them).
    pub complete_unimported: Option<bool>,
}

static SETTINGS: Mutex<Option<GoSettings>> = Mutex::new(None);

/// The current settings.
pub fn settings() -> GoSettings {
    SETTINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// Sets them (the Go page applies them; tests set them).
pub fn set_settings(s: GoSettings) {
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
}

pub use super::split_words;

// ---- the language -----------------------------------------------------------------

const TEMPLATES: &[ProjectTemplate] = &[
    ProjectTemplate {
        lang: "go",
        key: "go_console",
        title: "Go: Console Application",
        description: "A program without a window: hello world, its command-line arguments (the flag package) and an exit code. A Go module with a main package (go.mod, main.go and a test). F9 builds it with go build into bin/ and runs it; gopls gives completion, hover, diagnostics and the refactorings. Needs Go (https://go.dev/dl).",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "go",
        key: "go_library",
        title: "Go: Library",
        description: "A reusable library with one documented function and a test. A Go module that is a package other modules import: go.mod, the package, its table-driven test and an example. Run the test with the Test Explorer or go test.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "go",
        key: "go_shared_library",
        title: "Go: Shared Library (C ABI)",
        description: "A Go module built as a C shared library (lib<name>.so on Linux, <name>.dll on Windows) that C, C++, Rust or Python can call. Exports a small C API with cgo (//export): add, fib, an Adler-32 checksum, word count, stats into a C struct, an opaque counter handle and a string returned with an explicit free. Includes the C header, C and Python (ctypes) examples, an ABI test, build.sh and build.ps1, and a README on cgo's pointer rules. Needs Go and a C compiler (gcc).",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "go",
        key: "go_http_server",
        title: "Go: HTTP Server",
        description: "A net/http server (standard library only): a handler, a JSON endpoint, graceful shutdown and an httptest test. F9 runs it on localhost:8080.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "go",
        key: "go_cli",
        title: "Go: Command-Line Tool (flag package)",
        description: "A command-line tool with the standard flag package (no third-party modules): flags, a sub-command, exit codes and a test of the run function.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "go",
        key: "go_tests",
        title: "Go: Unit Test Project",
        description: "A project made of tests: table-driven tests with subtests, an example, a benchmark and a fuzz test, for the Test Explorer, coverage and the debugger. Run it with go test.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "go",
        key: "go_application",
        title: "Go: Application",
        description: "An empty main form (Form1, 480 x 360, centered) with its paired unit and the program that shows it. A Go program with a form designed in Final Forge (unit1.rfm, unit1.go for the handlers, main.go listing the forms), using CCL through cgo. F9 builds the CCL runtime once, then go build; needs Go and a C compiler (gcc, MinGW-w64 or zig cc).",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "go",
        key: "go_button_demo",
        title: "Go: Button and Event Demo",
        description: "The empty form plus Button1 (Click me) and Label1 (Ready); the OnClick handler is already written in unit1.go and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working at once. Needs Go and a C compiler, like Go: Application.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "go",
        key: "go_skia_gallery",
        title: "Go: Skia / Material Gallery",
        description: "The full control set in a form designed here (unit1.rfm): a Material app bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls, with handlers written in Go (unit1.go). It runs in a Skia window (Run target: Windows, Skia window); the program asks for the Skia widgetset itself. Needs Go, a C compiler and Rust (CCL's library is built with Skia for the project once). Android is not supported for Go yet.",
        runs: true,
        form: true,
    },
];

impl Language for Go {
    fn debug_program(&self, dir: &Path) -> Option<PathBuf> {
        Some(program_of(dir, true)).filter(|p| p.is_file())
    }
    fn build_line_parser(&self) -> Option<fn(&Path, &str) -> Option<super::BuildMessage>> {
        Some(super::go_tour::parse_line)
    }
    fn tour_env(&self, tool: &Path) -> Option<Vec<(String, String)>> {
        Some(super::go_tour::env(tool))
    }
    fn doc_url(&self, text: &str, line: &str, col: usize) -> Option<String> {
        Some(doc_url(text, line, col))
    }
    fn local_coverage(
        &self,
        root: &Path,
        toolchain: &str,
        stop: &crate::profile::sampler::StopFlag,
        report: &dyn Fn(String),
    ) -> Option<Result<crate::coverage::Coverage, String>> {
        Some(crate::coverage::go::local(
            root,
            &find_go(toolchain).unwrap_or_else(|| "go".into()),
            stop,
            report,
        ))
    }
    fn lint_step(
        &self,
        tool: &Path,
        root: &Path,
    ) -> Option<(String, String, crate::designer::build::BuildStep)> {
        let args = vec!["vet".to_string(), "./...".into()];
        let step = go_step(tool, &args, root, "warning");
        Some((
            "go vet".into(),
            crate::workflow::command_line("go", &args),
            step,
        ))
    }
    fn deploy_facts(&self, dir: &Path, p: &mut crate::deploy::settings::ProjectInfo) {
        p.name = exe_name(dir);
        p.uses_ccl = std::fs::read_to_string(dir.join("go.mod")).is_ok_and(|t| t.contains("ccl"));
    }
    fn deploy_command(
        &self,
        p: &crate::deploy::settings::ProjectInfo,
        exe: &str,
    ) -> Option<(PathBuf, Vec<String>, PathBuf)> {
        let pkg = main_package(&p.dir).map_or_else(|| ".".to_string(), |(rel, _)| rel);
        // A program with forms is a window program on Windows: no console window opens with it.
        let ld = if cfg!(windows) && p.uses_ccl {
            "-s -w -H=windowsgui"
        } else {
            "-s -w"
        };
        Some((
            find_go("").unwrap_or_else(|| PathBuf::from("go")),
            ["build", "-trimpath", "-ldflags", ld, "-o", exe, &pkg]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            p.dir.join(exe),
        ))
    }
    fn deploy_script(
        &self,
        p: &crate::deploy::settings::ProjectInfo,
        exe: &str,
    ) -> Option<(String, String)> {
        let sh = crate::deploy::generate::sh;
        let pkg = main_package(&p.dir).map_or_else(|| ".".to_string(), |(rel, _)| rel);
        Some((
            format!(
                "go build -trimpath -ldflags \"-s -w\" -o {} {}",
                sh(exe),
                sh(&pkg)
            ),
            format!("\"$PROJECT\"/{}", sh(exe)),
        ))
    }
    fn tour_build(&self, lesson: &super::tours::Lesson) -> Option<(Vec<String>, PathBuf)> {
        Some(super::go_tour::run_build(lesson))
    }
    fn tour_check_args(&self, lesson: &super::tours::Lesson) -> Option<Vec<String>> {
        Some(super::go_tour::check_args(lesson))
    }
    fn tool_dirs(&self) -> Vec<PathBuf> {
        go_install_dirs()
            .into_iter()
            .chain(go_tool_dirs())
            .collect()
    }
    fn command_env(&self, program: &Path, _dir: &Path) -> Vec<(String, String)> {
        if program.file_stem().is_some_and(|n| n == "go") {
            go_env(program)
        } else {
            Vec::new()
        }
    }
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "go" => GoToolchain.locate(&paths.toolchain).is_some(),
            "gopls" => Gopls.command(paths).is_some(),
            "dlv" => find_tool("dlv", "").is_some(),
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        "go"
    }
    fn name(&self) -> &'static str {
        "Go"
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        crate::model::symbols::frontend("go")
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["go"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &[MODULE_FILE, WORK_FILE]
    }
    /// A `go.mod` or `go.work`, or the `tour.toml` of the Go tour.
    fn is_project(&self, dir: &Path) -> bool {
        dir.join(MODULE_FILE).is_file()
            || dir.join(WORK_FILE).is_file()
            || std::fs::read_to_string(dir.join(super::tours::MARKER))
                .ok()
                .and_then(|t| super::tours::parse(&t))
                .is_some_and(|t| t.language == "go")
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "//",
            block: Some(("/*", "*/")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Go
    }
    /// `go.mod`, `go.sum` and `go.work` are not Go syntax.
    fn highlighting_of(&self, path: &Path) -> CodeLanguage {
        if is_go_source(path) {
            CodeLanguage::Go
        } else {
            CodeLanguage::None
        }
    }
    /// `.go` files, and the three files of modules.
    fn owns(&self, path: &Path) -> bool {
        is_go_source(path) || module_file_kind(path).is_some()
    }
    fn lsp_language_id(&self, path: &Path) -> &'static str {
        module_file_kind(path).unwrap_or("go")
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&GoToolchain)
    }
    fn build_command_line(&self, profile: &str) -> String {
        let s = settings();
        let mut line = String::from("go build");
        if let Some(t) = tags_flag(&s) {
            line.push_str(&format!(" -tags {t}"));
        }
        if is_release(profile) {
            line.push_str(" -ldflags \"-s -w\"");
        }
        line
    }
    fn build(
        &self,
        dir: &Path,
        profile: &str,
        program: &Path,
        on_event: BuildCallback,
    ) -> Option<Job> {
        let release = is_release(profile);
        // A project that uses CCL (forms through cgo) builds the CCL runtime first.
        let (steps, exe) = super::go_forms::build_steps(dir, program, release, false)
            .unwrap_or_else(|| build_steps(dir, program, release, false));
        Some(crate::designer::build::start_steps(steps, exe, on_event))
    }
    fn templates(&self) -> &'static [ProjectTemplate] {
        TEMPLATES
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        if key == "go_application" {
            return super::go_forms::create_application(dir);
        }
        if key == "go_button_demo" {
            return super::go_forms::create_button_demo(dir);
        }
        if key == "go_skia_gallery" {
            return super::go_forms::create_skia_gallery(dir);
        }
        create_module(key, dir, &default_module_path(dir))
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&Gopls)
    }
    fn tests(&self) -> Option<&'static dyn super::testing::TestSupport> {
        Some(&super::go_tests::GoTests)
    }
    fn debug(&self) -> Option<&'static dyn super::debug::DebugSupport> {
        Some(&super::go_debug::GoDebug)
    }
    fn form_units(&self) -> Option<&dyn super::FormUnits> {
        Some(&super::go_forms::GoUnits)
    }
}

fn is_release(profile: &str) -> bool {
    profile.to_ascii_lowercase().contains("release")
}

/// Whether `path` is a Go source file.
pub fn is_go_source(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("go"))
}

/// The LSP `languageId` of a module file (`go.mod`, `go.sum`, `go.work`).
pub fn module_file_kind(path: &Path) -> Option<&'static str> {
    match path.file_name()?.to_str()? {
        "go.mod" => Some("go.mod"),
        "go.sum" => Some("go.sum"),
        "go.work" => Some("go.work"),
        "go.work.sum" => Some("go.sum"),
        _ => None,
    }
}

/// `-tags` value of the settings (`a,b`), when there are tags.
pub fn tags_flag(s: &GoSettings) -> Option<String> {
    let mut t: Vec<&str> = s
        .tags
        .split([',', ' '])
        .chain(s.run_tags.split([',', ' ']))
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    t.dedup();
    (!t.is_empty()).then(|| t.join(","))
}

// ---- finding go and its tools -------------------------------------------------------

/// The folders `go` itself is usually installed in.
pub fn go_install_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let s = settings();
    for root in [s.goroot.as_str()]
        .into_iter()
        .map(str::to_string)
        .chain(std::env::var("GOROOT"))
    {
        if !root.trim().is_empty() {
            dirs.push(Path::new(root.trim()).join("bin"));
        }
    }
    if cfg!(windows) {
        for var in ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"] {
            if let Some(pf) = std::env::var_os(var) {
                dirs.push(PathBuf::from(pf).join("Go").join("bin"));
            }
        }
        dirs.push(PathBuf::from("C:\\Go\\bin"));
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Programs").join("Go").join("bin"));
        }
        if let Some(h) = super::home_dir() {
            dirs.push(
                h.join("scoop")
                    .join("apps")
                    .join("go")
                    .join("current")
                    .join("bin"),
            );
            dirs.push(h.join("scoop").join("shims"));
        }
        dirs.push(PathBuf::from("C:\\ProgramData\\chocolatey\\bin"));
    } else {
        dirs.extend(
            [
                "/usr/local/go/bin",
                "/usr/lib/go/bin",
                "/opt/homebrew/bin",
                "/usr/local/bin",
                "/snap/bin",
            ]
            .iter()
            .map(PathBuf::from),
        );
    }
    if let Some(h) = super::home_dir() {
        // golang.org/dl installs and the user-space tarball spots.
        dirs.extend([
            h.join("tools").join("go").join("bin"),
            h.join(".local").join("go").join("bin"),
            h.join("go").join("bin").join("go-sdk"),
        ]);
        let sdk = h.join("sdk");
        let mut sdks: Vec<PathBuf> = std::fs::read_dir(&sdk)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join("bin").is_dir())
            .collect();
        sdks.sort();
        sdks.reverse();
        dirs.extend(sdks.into_iter().map(|p| p.join("bin")));
    }
    dirs
}

/// The folders `go install` puts programs in (`gopls`, `dlv`,
/// `goimports`): `GOBIN`, `GOPATH/bin` (the setting, the variable, then
/// `~/go`).
pub fn go_tool_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(b) = std::env::var_os("GOBIN").filter(|b| !b.is_empty()) {
        dirs.push(PathBuf::from(b));
    }
    let s = settings();
    for gp in [
        s.gopath.clone(),
        std::env::var("GOPATH").unwrap_or_default(),
    ] {
        for p in std::env::split_paths(&gp) {
            if !p.as_os_str().is_empty() {
                dirs.push(p.join("bin"));
            }
        }
    }
    if let Some(h) = super::home_dir() {
        dirs.push(h.join("go").join("bin"));
        if cfg!(windows) {
            dirs.push(h.join("scoop").join("shims"));
        }
    }
    dirs
}

/// `go`: `configured` when set, else the `PATH`, else the install folders.
pub fn find_go(configured: &str) -> Option<PathBuf> {
    super::locate_program(configured, "go", &go_install_dirs())
}

/// Tool `name` (`gopls`, `dlv`, `goimports`): `configured` when set,
/// else the `PATH`, then beside `go`, then the `go install` folders.
pub fn find_tool(name: &str, configured: &str) -> Option<PathBuf> {
    let mut dirs = go_tool_dirs();
    if let Some(go) = find_go("").and_then(|g| g.parent().map(Path::to_path_buf)) {
        dirs.push(go);
    }
    super::locate_program(configured, name, &dirs)
}

/// The environment every go command of the IDE runs with: `PATH` with
/// `go`'s folder (and the `go install` folder, so `go generate` finds its
/// tools) first, and the settings' variables (`GOFLAGS`, `GOPROXY`, ...).
pub fn go_env(go: &Path) -> Vec<(String, String)> {
    let s = settings();
    let mut env: Vec<(String, String)> = Vec::new();
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = go.parent().filter(|d| !d.as_os_str().is_empty()) {
        dirs.push(d.to_path_buf());
    }
    dirs.extend(go_tool_dirs().into_iter().filter(|d| d.is_dir()));
    dirs.extend(
        std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    let mut seen: Vec<PathBuf> = Vec::new();
    dirs.retain(|d| {
        let dup = seen.contains(d);
        seen.push(d.clone());
        !dup
    });
    if let Ok(p) = std::env::join_paths(dirs) {
        env.push(("PATH".into(), p.to_string_lossy().to_string()));
    }
    for (k, v) in [
        ("GOROOT", &s.goroot),
        ("GOPATH", &s.gopath),
        ("GOFLAGS", &s.goflags),
        ("GOPROXY", &s.goproxy),
        ("GOPRIVATE", &s.goprivate),
        ("GOTOOLCHAIN", &s.gotoolchain),
        ("CGO_ENABLED", &s.cgo_enabled),
        ("CC", &s.cc),
    ] {
        if !v.trim().is_empty() {
            env.push((k.to_string(), v.trim().to_string()));
        }
    }
    env
}

/// `go` and its folder as the version line says: `go version go1.27.3
/// linux/amd64` gives `go1.27.3`.
pub fn version_number(line: &str) -> Option<String> {
    line.split_whitespace()
        .find(|w| w.starts_with("go") && w[2..].starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_string)
}

/// The `go` directive a new module gets: the major.minor of the located
/// toolchain (`go1.27.3` is `1.27`), else `1.22`.
pub fn language_version() -> String {
    find_go("")
        .and_then(|g| super::program_version(&g, &["version"]))
        .and_then(|l| version_number(&l))
        .map(|v| v[2..].split('.').take(2).collect::<Vec<_>>().join("."))
        .filter(|v| v.contains('.'))
        .unwrap_or_else(|| "1.22".into())
}

/// The go command's toolchain, for [`Language::toolchain`].
pub struct GoToolchain;

impl Toolchain for GoToolchain {
    fn program(&self) -> &'static str {
        "go"
    }
    fn locate(&self, configured: &str) -> Option<PathBuf> {
        find_go(configured)
    }
    fn version(&self, exe: &Path) -> Option<String> {
        super::program_version(exe, &["version"])
    }
    fn install_hint(&self) -> &'static str {
        if cfg!(windows) {
            "Install Go: winget install GoLang.Go (or the MSI from https://go.dev/dl, or scoop install go), then restart Final Forge; or set the path of go in Tools > Options > Languages."
        } else {
            "Install Go: Tools > Check Dependencies installs it (your package manager, or the tarball in your home folder), or https://go.dev/dl; or set the path of go in Tools > Options > Languages."
        }
    }
}

// ---- gopls ---------------------------------------------------------------------------

/// `gopls`, Go's language server.
pub struct Gopls;

impl LanguageServer for Gopls {
    fn name(&self) -> &'static str {
        "gopls"
    }
    /// The configured server (a path, or a command line), else `gopls`
    /// from the `PATH` or the `go install` folders.  gopls runs `go`: when
    /// `go` is not on the `PATH` the command sets it.
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        let configured = paths.server.trim();
        let (program, extra): (PathBuf, Vec<String>) = if configured.is_empty() {
            (find_tool("gopls", "")?, Vec::new())
        } else if let Some(p) = super::find_on_path(configured) {
            (p, Vec::new())
        } else {
            let mut words = split_words(configured).into_iter();
            (super::find_on_path(&words.next()?)?, words.collect())
        };
        let go = find_go(&paths.toolchain);
        // gopls finds `go` on the PATH it inherits: give it one that has it.
        let on_path = super::find_on_path("go").is_some();
        match (&go, on_path) {
            (Some(go), false) if !cfg!(windows) => {
                let path = go_env(go)
                    .into_iter()
                    .find(|(k, _)| k == "PATH")
                    .map(|(_, v)| v)
                    .unwrap_or_default();
                let mut args = vec![
                    format!("PATH={path}"),
                    program.to_string_lossy().to_string(),
                ];
                args.extend(extra);
                Some((PathBuf::from("/usr/bin/env"), args))
            }
            (Some(go), false) => {
                // Windows: the server's own process gets the folder on its PATH (LANG-27),
                // not the IDE's environment.
                if let Some((_, path)) = go_env(go).into_iter().find(|(k, _)| k == "PATH") {
                    crate::lsp::register_program_env(&program, vec![("PATH".to_string(), path)]);
                }
                Some((program, extra))
            }
            _ => Some((program, extra)),
        }
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        let config = gopls_config(&settings());
        crate::lsp::ServerSettings {
            initialization_options: config.clone(),
            section: "gopls".into(),
            configuration: config,
        }
    }
    fn needs_project(&self) -> bool {
        true
    }
    fn not_found(&self) -> (String, String) {
        ("Go: syntax only".into(), "gopls was not found: Go files are highlighted only (go install golang.org/x/tools/gopls@latest, or set the path in Tools > Options > Languages).".into())
    }
}

/// gopls' settings: everything on that makes an IDE (placeholders, unimported
/// completion, hints, semantic tokens, code lenses), plus the user's.
pub fn gopls_config(s: &GoSettings) -> serde_json::Value {
    let mut cfg = json!({
        "completeUnimported": s.complete_unimported.unwrap_or(true),
        "usePlaceholders": true,
        "deepCompletion": true,
        "matcher": "Fuzzy",
        "staticcheck": s.staticcheck,
        "gofumpt": s.gofumpt,
        "semanticTokens": true,
        "verboseOutput": false,
        "linksInHover": true,
        "analyses": { "unusedparams": true, "unusedwrite": true, "shadow": false, "fillreturns": true, "nonewvars": true, "undeclaredname": true, "useany": true },
        "hints": {
            "assignVariableTypes": true,
            "compositeLiteralFields": true,
            "compositeLiteralTypes": true,
            "constantValues": true,
            "functionTypeParameters": true,
            "parameterNames": true,
            "rangeVariableTypes": true
        },
        "codelenses": {
            "gc_details": false,
            "generate": true,
            "regenerate_cgo": true,
            "run_govulncheck": false,
            "test": true,
            "tidy": true,
            "upgrade_dependency": true,
            "vendor": true
        }
    });
    let mut build_flags: Vec<String> = Vec::new();
    if let Some(t) = tags_flag(s) {
        build_flags.push(format!("-tags={t}"));
    }
    if !build_flags.is_empty() {
        cfg["buildFlags"] = json!(build_flags);
    }
    let mut env = serde_json::Map::new();
    for (k, v) in [
        ("GOFLAGS", &s.goflags),
        ("GOPROXY", &s.goproxy),
        ("GOPRIVATE", &s.goprivate),
        ("GOTOOLCHAIN", &s.gotoolchain),
        ("CGO_ENABLED", &s.cgo_enabled),
        ("CC", &s.cc),
        ("GOROOT", &s.goroot),
        ("GOPATH", &s.gopath),
    ] {
        if !v.trim().is_empty() {
            env.insert(k.into(), json!(v.trim()));
        }
    }
    if !env.is_empty() {
        cfg["env"] = serde_json::Value::Object(env);
    }
    cfg
}

// ---- go.mod --------------------------------------------------------------------------

/// What the IDE reads of a `go.mod`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GoMod {
    pub module: String,
    pub go: String,
    pub toolchain: String,
    /// `(path, version, indirect)`.
    pub requires: Vec<(String, String, bool)>,
    /// `(old, new)`: `old [version] => new [version]` as written.
    pub replaces: Vec<(String, String)>,
}

/// Reads a `go.mod` (block and single-line directives, comments).
pub fn parse_go_mod(text: &str) -> GoMod {
    let mut m = GoMod::default();
    let mut block: Option<String> = None;
    for raw in text.lines() {
        let indirect = raw.contains("// indirect");
        let line = raw.split("//").next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        if let Some(b) = &block {
            if line == ")" {
                block = None;
                continue;
            }
            m.directive(b.clone().as_str(), line, indirect);
            continue;
        }
        let (word, rest) = line
            .split_once(char::is_whitespace)
            .map_or((line, ""), |(w, r)| (w, r.trim()));
        if rest == "(" {
            block = Some(word.to_string());
        } else {
            m.directive(word, rest, indirect);
        }
    }
    m
}

impl GoMod {
    fn directive(&mut self, word: &str, rest: &str, indirect: bool) {
        let unq = |s: &str| s.trim().trim_matches('"').trim_matches('`').to_string();
        match word {
            "module" => self.module = unq(rest),
            "go" => self.go = rest.to_string(),
            "toolchain" => self.toolchain = rest.to_string(),
            "require" => {
                let mut w = rest.split_whitespace();
                if let (Some(p), Some(v)) = (w.next(), w.next()) {
                    self.requires.push((unq(p), v.to_string(), indirect));
                }
            }
            "replace" => {
                if let Some((old, new)) = rest.split_once("=>") {
                    self.replaces
                        .push((old.trim().to_string(), new.trim().to_string()));
                }
            }
            _ => {}
        }
    }
}

/// The module path of the `go.mod` in `dir`.
pub fn module_path(dir: &Path) -> Option<String> {
    let m = parse_go_mod(&std::fs::read_to_string(dir.join(MODULE_FILE)).ok()?);
    (!m.module.is_empty()).then_some(m.module)
}

/// The directories a `go.work` lists with `use` (as paths against `dir`).
pub fn workspace_modules(dir: &Path) -> Vec<PathBuf> {
    let text = std::fs::read_to_string(dir.join(WORK_FILE)).unwrap_or_default();
    let mut out = Vec::new();
    let mut block = false;
    for raw in text.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        if block {
            if line == ")" {
                block = false;
            } else if !line.is_empty() {
                out.push(dir.join(line.trim_matches('"')));
            }
        } else if line == "use (" {
            block = true;
        } else if let Some(p) = line.strip_prefix("use ") {
            out.push(dir.join(p.trim().trim_matches('"')));
        }
    }
    out
}

/// The binary's name for module path `module`: its last element, without a
/// major-version suffix (`example.com/tools/v2` is `tools`).
pub fn binary_name_of(module: &str) -> String {
    let mut parts: Vec<&str> = module.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() > 1
        && parts.last().is_some_and(|p| {
            p.len() > 1 && p.starts_with('v') && p[1..].chars().all(|c| c.is_ascii_digit())
        })
    {
        parts.pop();
    }
    let n = parts.last().copied().unwrap_or("app");
    let n: String = n
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if n.is_empty() { "app".into() } else { n }
}

/// A module path for a new project in `dir`: the folder's name.
pub fn default_module_path(dir: &Path) -> String {
    let n = crate::designer::codegen::package_name(dir);
    if n.is_empty() { "app".into() } else { n }
}

/// The package clause of a Go source text (`main`), skipping comments.
pub fn package_clause(text: &str) -> Option<String> {
    let mut in_block = false;
    for line in text.lines() {
        let t = line.trim();
        if in_block {
            if let Some(i) = t.find("*/") {
                in_block = false;
                let rest = t[i + 2..].trim();
                if let Some(p) = rest.strip_prefix("package ") {
                    return Some(p.split_whitespace().next()?.to_string());
                }
            }
            continue;
        }
        if t.starts_with("/*") {
            in_block = !t.contains("*/");
            continue;
        }
        if t.is_empty() || t.starts_with("//") {
            continue;
        }
        return t
            .strip_prefix("package ")
            .and_then(|p| p.split([' ', '\t', ';']).next())
            .map(str::to_string);
    }
    None
}

/// Whether the folder `dir` itself holds a `package main` (a non-test `.go`
/// file with a `func main`).
fn is_main_dir(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_go_source(p) && !p.to_string_lossy().ends_with("_test.go"))
        .any(|p| {
            std::fs::read_to_string(&p).ok().is_some_and(|t| {
                package_clause(&t).as_deref() == Some("main") && t.contains("func main(")
            })
        })
}

/// The main package of the project in `dir`: `(relative package path,
/// folder)`: the root, else `cmd/<name>` (the one named like the module
/// first), else the first main package found in the first two levels, in
/// every module of a `go.work`.
pub fn main_package(dir: &Path) -> Option<(String, PathBuf)> {
    let roots: Vec<PathBuf> = if dir.join(MODULE_FILE).is_file() {
        vec![dir.to_path_buf()]
    } else {
        workspace_modules(dir)
    };
    let module_name = module_path(dir).map(|m| binary_name_of(&m));
    for root in &roots {
        if is_main_dir(root) {
            return Some((package_arg(dir, root), root.clone()));
        }
    }
    for root in &roots {
        let cmd = root.join("cmd");
        let mut subs: Vec<PathBuf> = std::fs::read_dir(&cmd)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir() && is_main_dir(p))
            .collect();
        subs.sort_by_key(|p| {
            (
                Some(
                    p.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default(),
                ) != module_name,
                p.clone(),
            )
        });
        if let Some(p) = subs.into_iter().next() {
            return Some((package_arg(dir, &p), p));
        }
    }
    // One or two levels down (a `server/` or `apps/x/` folder).
    for root in &roots {
        let mut found: Vec<PathBuf> = Vec::new();
        for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let p = e.path();
            let skip = p.file_name().is_some_and(|n| {
                n.to_string_lossy().starts_with('.')
                    || matches!(
                        n.to_string_lossy().as_ref(),
                        "vendor" | "testdata" | "bin" | "node_modules"
                    )
            });
            if !p.is_dir() || skip {
                continue;
            }
            if is_main_dir(&p) {
                found.push(p.clone());
            }
            for e2 in std::fs::read_dir(&p).into_iter().flatten().flatten() {
                if e2.path().is_dir() && is_main_dir(&e2.path()) {
                    found.push(e2.path());
                }
            }
        }
        found.sort();
        if let Some(p) = found.into_iter().next() {
            return Some((package_arg(dir, &p), p));
        }
    }
    None
}

/// `./sub/dir` (the package argument of `go build`) for folder `pkg`
/// below `dir`; `.` for `dir` itself.
fn package_arg(dir: &Path, pkg: &Path) -> String {
    match pkg.strip_prefix(dir) {
        Ok(rel) if rel.as_os_str().is_empty() => ".".into(),
        Ok(rel) => format!("./{}", rel.to_string_lossy().replace('\\', "/")),
        Err(_) => pkg.to_string_lossy().to_string(),
    }
}

/// The name of the program built from the project in `dir`: the main
/// package's folder when it is below the root (`cmd/serve`), else the
/// module's last element, else the folder's name.
pub fn exe_name(dir: &Path) -> String {
    if let Some((rel, p)) = main_package(dir)
        && rel != "."
        && let Some(n) = p.file_name()
    {
        return n.to_string_lossy().to_string();
    }
    module_path(dir)
        .map(|m| binary_name_of(&m))
        .unwrap_or_else(|| default_module_path(dir))
}

/// Where the build writes: `<dir>/bin` or the setting's folder.
pub fn out_dir(dir: &Path) -> PathBuf {
    let s = settings();
    let o = s.out_dir.trim();
    if o.is_empty() {
        dir.join("bin")
    } else if Path::new(o).is_absolute() {
        PathBuf::from(o)
    } else {
        dir.join(o)
    }
}

/// The program `go build` makes of the project (release or debug builds:
/// debug builds go to `<out>/debug`).
pub fn program_of(dir: &Path, debug: bool) -> PathBuf {
    let mut out = out_dir(dir);
    if debug {
        out = out.join("debug");
    }
    out.join(format!("{}{}", exe_name(dir), std::env::consts::EXE_SUFFIX))
}

// ---- building ------------------------------------------------------------------------

/// The `-ldflags` of a build: `-s -w` for release (never for the debugger's), `-H=windowsgui` for a program with
/// forms on Windows, then the user's own (not in a debug build, as before); `None` when there are none.
pub fn ldflags(release: bool, debug: bool, gui: bool, user: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    if release && !debug {
        parts.push("-s -w");
    }
    if gui {
        parts.push("-H=windowsgui");
    }
    if !debug && !user.is_empty() {
        parts.push(user);
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// The arguments of `go build` for the project in `dir`.  `debug`: no
/// optimization and no inlining (`-gcflags=all=-N -l`) so Delve sees every
/// variable.  `None` for the package when the project has no main package
/// (the build then checks `./...` and writes no program).
pub fn build_args(dir: &Path, release: bool, debug: bool) -> (Vec<String>, Option<PathBuf>) {
    let s = settings();
    let mut args = vec!["build".to_string()];
    if let Some(t) = tags_flag(&s) {
        args.push("-tags".into());
        args.push(t);
    }
    // A program with forms is a window program on Windows (no console window opens with it), in every kind of build.
    let gui = cfg!(windows) && super::go_forms::uses_ccl(dir);
    if debug {
        args.push("-gcflags=all=-N -l".into());
    }
    if let Some(ld) = ldflags(release, debug, gui, s.ldflags.trim()) {
        args.push("-ldflags".into());
        args.push(ld);
    }
    args.extend(split_words(&s.build_args));
    match main_package(dir) {
        Some((pkg, _)) => {
            let exe = program_of(dir, debug);
            args.push("-o".into());
            args.push(exe.to_string_lossy().to_string());
            args.push(pkg);
            (args, Some(exe))
        }
        None => {
            args.push("./...".into());
            (args, None)
        }
    }
}

/// The steps of a build of the project in `dir` with `go`, and the
/// program it makes.
pub fn build_steps(
    dir: &Path,
    go: &Path,
    release: bool,
    debug: bool,
) -> (Vec<BuildStep>, Option<PathBuf>) {
    let (args, exe) = build_args(dir, release, debug);
    let mut steps = Vec::new();
    if let Some(out) = exe.as_ref().and_then(|e| e.parent()) {
        let out = out.to_path_buf();
        steps.push(BuildStep::Work {
            status: format!("Building into {}", out.display()),
            work: Box::new(move || {
                std::fs::create_dir_all(&out)
                    .map_err(|e| format!("cannot create {}: {e}", out.display()))
            }),
        });
    }
    steps.push(go_step(go, &args, dir, "error"));
    (steps, exe)
}

/// A go command as a build step: its `file.go:line:col: text` lines are
/// messages of level `level`, `# package` and `go: ...` lines are status.
pub fn go_step(go: &Path, args: &[String], dir: &Path, level: &'static str) -> BuildStep {
    BuildStep::Run {
        program: go.to_path_buf(),
        args: args.to_vec(),
        dir: dir.to_path_buf(),
        env: go_env(go),
        read: Box::new(move |root, line| {
            let plain = String::from_utf8_lossy(&super::strip_ansi(line.as_bytes())).to_string();
            match parse_go_line(root, &plain, level) {
                Some(m) => LineKind::Message(m),
                None => LineKind::Status(plain.trim_start().to_string()),
            }
        }),
        on_line: None,
    }
}

/// One line of `go build`, `go vet` or `go run` output as a message:
///
/// ```text
/// ./main.go:7:2: undefined: x                 (the compiler; level `level`)
/// vet: ./main.go:7:2: declared and not used   (vet reports failures to type check this way)
/// ./a.go:9:2: fmt.Printf format %d has arg    (go vet)
/// main.go:4:2: no required module provides package github.com/x/y
/// ```
///
/// Lines without a position (`go: downloading ...`, `# example.com/m`,
/// `FAIL`) are `None`.  The text after `:line:col:` is the message; a line
/// whose text starts with `warning:` or `note:` keeps that level.
pub fn parse_go_line(dir: &Path, line: &str, level: &str) -> Option<BuildMessage> {
    let t = line.trim_end();
    let t = t.strip_prefix("vet: ").unwrap_or(t);
    if t.starts_with('#')
        || t.starts_with("go: ")
        || t.starts_with('\t')
        || t.starts_with(' ') && t.trim_start().starts_with("/")
    {
        return None;
    }
    // path.go:line:col: text  |  path.go:line: text
    let go_at = t.find(".go:")?;
    let (path, rest) = (&t[..go_at + 3], &t[go_at + 4..]);
    if path.trim().is_empty() {
        return None;
    }
    let mut parts = rest.splitn(3, ':');
    let ln: usize = parts.next()?.trim().parse().ok()?;
    let second = parts.next()?;
    let (col, text) = match second.trim().parse::<usize>() {
        Ok(c) => (c, parts.next().unwrap_or("").trim().to_string()),
        Err(_) => (
            0,
            format!(
                "{}{}",
                second.trim_start(),
                parts.next().map(|r| format!(":{r}")).unwrap_or_default()
            ),
        ),
    };
    let file = {
        let p = Path::new(path.trim());
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            dir.join(p)
        }
    };
    let (lv, text) = match text.split_once(": ") {
        Some((l, rest)) if matches!(l, "warning" | "note" | "error") => {
            (l.to_string(), rest.to_string())
        }
        _ => (level.to_string(), text),
    };
    Some(BuildMessage {
        level: lv,
        text,
        file: Some(file),
        line: ln,
        column: col.max(1),
        detail: String::new(),
    })
}

/// Messages of a whole output.
pub fn parse_go_output(dir: &Path, output: &str, level: &str) -> Vec<BuildMessage> {
    output
        .lines()
        .filter_map(|l| parse_go_line(dir, l, level))
        .collect()
}

/// A goroutine panic or `log.Fatal` trace on a program's stderr: the
/// frames `\t/path/file.go:12 +0x1d` as notes.  `panic: ...` gives the
/// error without a place.
pub fn parse_runtime_line(dir: &Path, line: &str) -> Option<BuildMessage> {
    let t = line.trim_end();
    if let Some(msg) = t.strip_prefix("panic: ") {
        return Some(BuildMessage {
            level: "error".into(),
            text: format!("panic: {msg}"),
            file: None,
            line: 0,
            column: 0,
            detail: String::new(),
        });
    }
    let body = t.strip_prefix('\t')?;
    let at = body.find(".go:")?;
    let path = &body[..at + 3];
    let rest = &body[at + 4..];
    let ln: usize = rest
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()?;
    let p = Path::new(path);
    let file = if p.is_absolute() {
        p.to_path_buf()
    } else {
        dir.join(p)
    };
    Some(BuildMessage {
        level: "note".into(),
        text: "at".into(),
        file: Some(file),
        line: ln,
        column: 1,
        detail: String::new(),
    })
}

// ---- documentation ---------------------------------------------------------------------

/// The import paths a Go source text imports: `(name it is used by, path)`.
pub fn imports_of(source: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut block = false;
    for raw in source.lines() {
        let line = raw.split("//").next().unwrap_or("").trim();
        let spec = if block {
            if line == ")" {
                block = false;
                continue;
            }
            line
        } else if let Some(rest) = line.strip_prefix("import") {
            let rest = rest.trim();
            if rest == "(" {
                block = true;
                continue;
            }
            rest
        } else {
            continue;
        };
        let (alias, path) = match spec.rsplit_once('"') {
            Some(_) => {
                let q = spec.find('"').unwrap_or(0);
                let path = spec[q + 1..]
                    .trim_end_matches('"')
                    .trim_end_matches('`')
                    .to_string();
                (spec[..q].trim().to_string(), path)
            }
            None => continue,
        };
        let path = path.trim_end_matches('"').to_string();
        if path.is_empty() {
            continue;
        }
        let name = if alias.is_empty() || alias == "_" || alias == "." {
            let mut parts: Vec<&str> = path.split('/').collect();
            if parts.len() > 1
                && parts.last().is_some_and(|p| {
                    p.len() > 1 && p.starts_with('v') && p[1..].chars().all(|c| c.is_ascii_digit())
                })
            {
                parts.pop();
            }
            parts
                .last()
                .copied()
                .unwrap_or("")
                .trim_start_matches("go-")
                .trim_end_matches(".go")
                .to_string()
        } else {
            alias
        };
        out.push((name, path));
    }
    out
}

/// The pkg.go.dev page for the name under column `col` of `line`: a
/// qualified name (`strings.Split`) of an imported package goes to
/// its anchor (`https://pkg.go.dev/strings#Split`), a predeclared
/// identifier to `builtin`, anything else to pkg.go.dev's search.
pub fn doc_url(source: &str, line: &str, col: usize) -> String {
    let chars: Vec<char> = line.chars().collect();
    let is = |c: char| c.is_alphanumeric() || c == '_' || c == '.';
    let col = col.min(chars.len());
    let (mut s, mut e) = (col, col);
    while s > 0 && is(chars[s - 1]) {
        s -= 1;
    }
    while e < chars.len() && is(chars[e]) {
        e += 1;
    }
    let token: String = chars[s..e]
        .iter()
        .collect::<String>()
        .trim_matches('.')
        .to_string();
    if let Some((q, name)) = token.split_once('.') {
        let name = name.split('.').next().unwrap_or("");
        if let Some((_, path)) = imports_of(source).into_iter().find(|(n, _)| n == q) {
            return if name.is_empty() {
                format!("https://pkg.go.dev/{path}")
            } else {
                format!("https://pkg.go.dev/{path}#{name}")
            };
        }
    } else if !token.is_empty() {
        if let Some((_, path)) = imports_of(source).into_iter().find(|(n, _)| *n == token) {
            return format!("https://pkg.go.dev/{path}");
        }
        const BUILTINS: &[&str] = &[
            "append",
            "cap",
            "clear",
            "close",
            "complex",
            "copy",
            "delete",
            "imag",
            "len",
            "make",
            "max",
            "min",
            "new",
            "panic",
            "print",
            "println",
            "real",
            "recover",
            "bool",
            "byte",
            "comparable",
            "complex64",
            "complex128",
            "error",
            "float32",
            "float64",
            "int",
            "int8",
            "int16",
            "int32",
            "int64",
            "rune",
            "string",
            "uint",
            "uint8",
            "uint16",
            "uint32",
            "uint64",
            "uintptr",
            "any",
            "true",
            "false",
            "iota",
            "nil",
        ];
        if BUILTINS.contains(&token.as_str()) {
            return format!("https://pkg.go.dev/builtin#{token}");
        }
    }
    format!("https://pkg.go.dev/search?q={}", token.replace(' ', "+"))
}

// ---- templates -----------------------------------------------------------------------

/// Makes template `key` in `dir` as module `module`; returns the file to
/// open.  Existing files are kept.
pub fn create_module(key: &str, dir: &Path, module: &str) -> std::io::Result<PathBuf> {
    let module = module.trim();
    let module = if module.is_empty() {
        default_module_path(dir)
    } else {
        module.to_string()
    };
    let bin = binary_name_of(&module);
    let pkg_name = package_ident(&bin);
    let write = |rel: &str, text: &str| -> std::io::Result<()> {
        let p = dir.join(rel);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        if !p.exists() {
            std::fs::write(&p, text)?;
        }
        Ok(())
    };
    std::fs::create_dir_all(dir)?;
    if key == "go_shared_library" {
        return super::go_shared::create(dir, &module);
    }
    let what = match key {
        "go_console" => {
            "A console program: `go run . -name Ada` greets Ada; F9 builds it into bin/ and runs it (Run > Parameters sets the arguments)."
        }
        "go_library" => {
            "A library: `go test ./...` runs its tests (the Test Explorer does it); other modules import it."
        }
        "go_tests" => {
            "A project made of tests: `go test ./...`, `go test -bench .` and `go test -fuzz Fuzz` (the Test Explorer runs them)."
        }
        "go_http_server" => {
            "An HTTP server: F9 runs it on localhost:8080; `go test ./...` runs its httptest test."
        }
        _ => {
            "A command-line tool: F9 builds it into bin/ and runs it; `go test ./...` tests its run function."
        }
    };
    write(
        "README.md",
        &format!(
            "# {}\n\nA Go module made with Final Forge. {what}\n",
            binary_name_of(&module)
        ),
    )?;
    write(
        MODULE_FILE,
        &format!("module {module}\n\ngo {}\n", language_version()),
    )?;
    write(".gitignore", "bin/\n*.test\n*.out\ncoverage.out\n")?;
    let open = match key {
        "go_console" => {
            write("main.go", &CONSOLE_MAIN.replace("$MODULE", &module))?;
            write("greet.go", GREET)?;
            write("greet_test.go", GREET_TEST)?;
            "main.go"
        }
        "go_library" => {
            write(
                &format!("{pkg_name}.go"),
                &LIBRARY.replace("$PKG", &pkg_name),
            )?;
            write(
                &format!("{pkg_name}_test.go"),
                &LIBRARY_TEST.replace("$PKG", &pkg_name),
            )?;
            write(
                "example_test.go",
                &LIBRARY_EXAMPLE
                    .replace("$PKG", &pkg_name)
                    .replace("$MODULE", &module),
            )?;
            return Ok(dir.join(format!("{pkg_name}.go")));
        }
        "go_http_server" => {
            write("main.go", HTTP_MAIN)?;
            write("server.go", HTTP_SERVER)?;
            write("server_test.go", HTTP_TEST)?;
            "main.go"
        }
        "go_cli" => {
            write("main.go", CLI_MAIN)?;
            write("run_test.go", CLI_TEST)?;
            "main.go"
        }
        "go_tests" => {
            write("calc.go", &TESTS_CALC.replace("$PKG", &pkg_name))?;
            write("calc_test.go", &TESTS_TEST.replace("$PKG", &pkg_name))?;
            return Ok(dir.join("calc_test.go"));
        }
        _ => {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("Go has no template {key}"),
            ));
        }
    };
    Ok(dir.join(open))
}

/// A package name for module binary name `n`: lowercase letters, digits
/// and underscores; not starting with a digit; not `main`.
pub fn package_ident(n: &str) -> String {
    let mut s: String = n
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        s.insert_str(0, "pkg");
    }
    if s == "main" { "mainlib".into() } else { s }
}

const CONSOLE_MAIN: &str = r#"// Command $MODULE is a console program made by Final Forge.
// F9 builds it with go build (into bin/) and runs it.
package main

import (
	"flag"
	"fmt"
)

func main() {
	name := flag.String("name", "world", "who to greet")
	flag.Parse()
	fmt.Println(Greet(*name))
}
"#;

const GREET: &str = r#"package main

import "fmt"

// Greet returns the greeting for name.
func Greet(name string) string {
	return fmt.Sprintf("Hello, %s!", name)
}
"#;

const GREET_TEST: &str = r#"package main

import "testing"

func TestGreet(t *testing.T) {
	cases := []struct {
		name, want string
	}{
		{"world", "Hello, world!"},
		{"Go", "Hello, Go!"},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			if got := Greet(c.name); got != c.want {
				t.Errorf("Greet(%q) = %q, want %q", c.name, got, c.want)
			}
		})
	}
}
"#;

const LIBRARY: &str = r#"// Package $PKG is a library module made by Final Forge.
package $PKG

import "strings"

// Reverse returns s with its runes in reverse order.
func Reverse(s string) string {
	r := []rune(s)
	for i, j := 0, len(r)-1; i < j; i, j = i+1, j-1 {
		r[i], r[j] = r[j], r[i]
	}
	return string(r)
}

// Title upper-cases the first letter of every word of s.
func Title(s string) string {
	words := strings.Fields(s)
	for i, w := range words {
		words[i] = strings.ToUpper(w[:1]) + w[1:]
	}
	return strings.Join(words, " ")
}
"#;

const LIBRARY_TEST: &str = r#"package $PKG

import "testing"

func TestReverse(t *testing.T) {
	tests := map[string]string{
		"":       "",
		"abc":    "cba",
		"héllo":  "olléh",
		"日本語": "語本日",
	}
	for in, want := range tests {
		t.Run(in, func(t *testing.T) {
			if got := Reverse(in); got != want {
				t.Fatalf("Reverse(%q) = %q, want %q", in, got, want)
			}
		})
	}
}

func TestTitle(t *testing.T) {
	if got := Title("hello go world"); got != "Hello Go World" {
		t.Fatalf("Title = %q", got)
	}
}
"#;

const LIBRARY_EXAMPLE: &str = r#"package $PKG_test

import (
	"fmt"

	"$MODULE"
)

func ExampleReverse() {
	fmt.Println($PKG.Reverse("Go"))
	// Output: oG
}
"#;

const HTTP_MAIN: &str = r#"// An HTTP server made by Final Forge (standard library only).
package main

import (
	"context"
	"errors"
	"log"
	"net/http"
	"os"
	"os/signal"
	"time"
)

func main() {
	addr := os.Getenv("ADDR")
	if addr == "" {
		addr = "localhost:8080"
	}
	srv := &http.Server{Addr: addr, Handler: NewMux(), ReadHeaderTimeout: 5 * time.Second}

	stop := make(chan os.Signal, 1)
	signal.Notify(stop, os.Interrupt)
	go func() {
		<-stop
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_ = srv.Shutdown(ctx)
	}()

	log.Printf("listening on http://%s", addr)
	if err := srv.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
		log.Fatal(err)
	}
}
"#;

const HTTP_SERVER: &str = r#"package main

import (
	"encoding/json"
	"fmt"
	"net/http"
	"time"
)

// NewMux returns the server's routes.
func NewMux() *http.ServeMux {
	mux := http.NewServeMux()
	mux.HandleFunc("GET /", func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprintln(w, "Hello from Go!")
	})
	mux.HandleFunc("GET /api/time", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]string{"time": time.Now().Format(time.RFC3339)})
	})
	return mux
}
"#;

const HTTP_TEST: &str = r#"package main

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestHello(t *testing.T) {
	rec := httptest.NewRecorder()
	NewMux().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/", nil))
	if rec.Code != http.StatusOK || !strings.Contains(rec.Body.String(), "Hello") {
		t.Fatalf("got %d %q", rec.Code, rec.Body.String())
	}
}

func TestTimeIsJSON(t *testing.T) {
	rec := httptest.NewRecorder()
	NewMux().ServeHTTP(rec, httptest.NewRequest(http.MethodGet, "/api/time", nil))
	if ct := rec.Header().Get("Content-Type"); ct != "application/json" {
		t.Fatalf("Content-Type = %q", ct)
	}
}
"#;

const CLI_MAIN: &str = r#"// A command-line tool made by Final Forge (flag package only).
package main

import (
	"flag"
	"fmt"
	"io"
	"os"
	"strings"
)

func main() {
	os.Exit(run(os.Args[1:], os.Stdout, os.Stderr))
}

// run is main without the process: easy to test.
func run(args []string, stdout, stderr io.Writer) int {
	fs := flag.NewFlagSet("tool", flag.ContinueOnError)
	fs.SetOutput(stderr)
	upper := fs.Bool("upper", false, "print in upper case")
	times := fs.Int("n", 1, "how many times")
	if err := fs.Parse(args); err != nil {
		return 2
	}
	if fs.NArg() == 0 {
		fmt.Fprintln(stderr, "usage: tool [-upper] [-n N] words...")
		return 2
	}
	text := strings.Join(fs.Args(), " ")
	if *upper {
		text = strings.ToUpper(text)
	}
	for i := 0; i < *times; i++ {
		fmt.Fprintln(stdout, text)
	}
	return 0
}
"#;

const CLI_TEST: &str = r#"package main

import (
	"bytes"
	"testing"
)

func TestRun(t *testing.T) {
	var out, errb bytes.Buffer
	if code := run([]string{"-upper", "-n", "2", "hi", "go"}, &out, &errb); code != 0 {
		t.Fatalf("exit %d: %s", code, errb.String())
	}
	if got, want := out.String(), "HI GO\nHI GO\n"; got != want {
		t.Fatalf("got %q, want %q", got, want)
	}
}

func TestRunUsage(t *testing.T) {
	var out, errb bytes.Buffer
	if code := run(nil, &out, &errb); code != 2 {
		t.Fatalf("exit %d, want 2", code)
	}
}
"#;

const TESTS_CALC: &str = r#"// Package $PKG has code with every kind of Go test.
package $PKG

import "errors"

// ErrDivideByZero is returned by Div.
var ErrDivideByZero = errors.New("divide by zero")

// Add returns a+b.
func Add(a, b int) int { return a + b }

// Div returns a/b.
func Div(a, b int) (int, error) {
	if b == 0 {
		return 0, ErrDivideByZero
	}
	return a / b, nil
}

// Fib returns the n-th Fibonacci number.
func Fib(n int) int {
	if n < 2 {
		return n
	}
	return Fib(n-1) + Fib(n-2)
}
"#;

const TESTS_TEST: &str = r#"package $PKG

import (
	"errors"
	"fmt"
	"testing"
)

func TestAdd(t *testing.T) {
	tests := []struct {
		name string
		a, b int
		want int
	}{
		{"zero", 0, 0, 0},
		{"positive", 2, 3, 5},
		{"negative", -2, -3, -5},
	}
	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			if got := Add(tt.a, tt.b); got != tt.want {
				t.Errorf("Add(%d, %d) = %d, want %d", tt.a, tt.b, got, tt.want)
			}
		})
	}
}

func TestDiv(t *testing.T) {
	if _, err := Div(1, 0); !errors.Is(err, ErrDivideByZero) {
		t.Fatalf("err = %v", err)
	}
	got, err := Div(7, 2)
	if err != nil || got != 3 {
		t.Fatalf("Div(7, 2) = %d, %v", got, err)
	}
}

func ExampleAdd() {
	fmt.Println(Add(1, 2))
	// Output: 3
}

func BenchmarkFib(b *testing.B) {
	for i := 0; i < b.N; i++ {
		Fib(15)
	}
}

func FuzzAdd(f *testing.F) {
	f.Add(1, 2)
	f.Fuzz(func(t *testing.T, a, b int) {
		if Add(a, b) != Add(b, a) {
			t.Fatalf("Add is not commutative for %d, %d", a, b)
		}
	})
}
"#;

#[cfg(test)]
mod tests {
    #[test]
    fn a_program_with_forms_gets_the_windows_gui_flag_in_every_kind_of_build() {
        assert_eq!(
            ldflags(false, false, true, ""),
            Some("-H=windowsgui".into()),
            "dev build"
        );
        assert_eq!(
            ldflags(true, false, true, "-X main.v=1"),
            Some("-s -w -H=windowsgui -X main.v=1".into()),
            "release"
        );
        assert_eq!(
            ldflags(false, true, true, "-X main.v=1"),
            Some("-H=windowsgui".into()),
            "debugger: no stripping, the GUI flag stays"
        );
        assert_eq!(
            ldflags(true, false, false, ""),
            Some("-s -w".into()),
            "a console program is unchanged"
        );
        assert_eq!(ldflags(false, false, false, ""), None);
    }

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-go-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn go_files_and_projects_are_recognised() {
        crate::register();
        let l = super::super::for_path(Path::new("a/main.go")).unwrap();
        assert_eq!(l.id(), "go");
        for f in ["go.mod", "go.sum", "go.work"] {
            assert_eq!(
                super::super::for_path(Path::new(f)).map(|l| l.id()),
                Some("go"),
                "{f}"
            );
        }
        assert_eq!(Go.lsp_language_id(Path::new("go.mod")), "go.mod");
        assert_eq!(Go.lsp_language_id(Path::new("x/go.work")), "go.work");
        assert_eq!(Go.lsp_language_id(Path::new("m.go")), "go");
        assert_eq!(
            super::super::code_language(Path::new("m.go")),
            CodeLanguage::Go
        );
        assert!(super::super::for_path(Path::new("Cargo.toml")).is_none());
        let dir = scratch("proj");
        assert!(!Go.is_project(&dir));
        Go.create_from_template("go_console", &dir).unwrap();
        assert!(Go.is_project(&dir));
        assert_eq!(super::super::of_project(&dir).map(|l| l.id()), Some("go"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_template_makes_a_module() {
        crate::register();
        for t in TEMPLATES {
            let dir = scratch(t.key);
            let open = Go.create_from_template(t.key, &dir).unwrap();
            assert!(open.is_file(), "{}", t.key);
            assert!(dir.join("go.mod").is_file());
            assert!(Go.is_project(&dir));
            let _ = std::fs::remove_dir_all(&dir);
        }
        assert!(Go.create_from_template("nope", &scratch("no")).is_err());
    }

    #[test]
    fn go_errors_are_compiler_messages() {
        crate::register();
        let dir = Path::new("proj");
        let out = "# example.com/hello\n./main.go:7:2: undefined: x\n./main.go:9:5: declared and not used: y\nvet: ./a.go:3:2: undefined: z\n./a.go:12:2: fmt.Printf format %d has arg s of wrong type string\ngo: downloading github.com/x/y v1.0.0\nmain.go:4:2: no required module provides package github.com/x/y; to add it:\n\tgo get github.com/x/y\n";
        let m = parse_go_output(dir, out, "error");
        assert_eq!(m.len(), 5, "{m:?}");
        assert_eq!(
            (
                m[0].line,
                m[0].column,
                m[0].text.as_str(),
                m[0].level.as_str()
            ),
            (7, 2, "undefined: x", "error")
        );
        assert_eq!(m[0].file, Some(dir.join("./main.go")));
        assert_eq!(m[2].file, Some(dir.join("./a.go")));
        assert_eq!(m[4].line, 4);
        let vet = parse_go_output(
            dir,
            "./a.go:12:2: fmt.Printf format %d has arg s of wrong type string\n",
            "warning",
        );
        assert_eq!(vet[0].level, "warning");
        // Windows paths.
        let w = parse_go_line(dir, r"C:\Users\Jo\p\main.go:7:2: undefined: x", "error").unwrap();
        assert_eq!((w.line, w.column), (7, 2));
        assert!(w.file.unwrap().to_string_lossy().ends_with("main.go"));
        // No column.
        let n = parse_go_line(dir, "x_test.go:12: expected 3, got 4", "error").unwrap();
        assert_eq!(
            (n.line, n.column, n.text.as_str()),
            (12, 1, "expected 3, got 4")
        );
        for noise in [
            "FAIL",
            "ok  \texample.com/x\t0.003s",
            "go: downloading a v1",
            "# pkg",
            "exit status 2",
        ] {
            assert_eq!(parse_go_line(dir, noise, "error"), None, "{noise}");
        }
    }

    #[test]
    fn a_panic_report_is_an_error_and_notes() {
        crate::register();
        let dir = Path::new("p");
        let e = parse_runtime_line(
            dir,
            "panic: runtime error: index out of range [5] with length 3",
        )
        .unwrap();
        assert!(e.is_error() && e.file.is_none());
        let f = parse_runtime_line(dir, "\t/home/u/p/main.go:12 +0x1d").unwrap();
        assert_eq!((f.level.as_str(), f.line), ("note", 12));
        assert!(parse_runtime_line(dir, "main.main()").is_none());
    }

    #[test]
    fn go_mod_is_read() {
        crate::register();
        let m = parse_go_mod(
            "module example.com/x/v2 // the module\n\ngo 1.22\ntoolchain go1.22.3\n\nrequire (\n\tgithub.com/a/b v1.2.3\n\tgolang.org/x/text v0.3.0 // indirect\n)\nrequire github.com/c/d v0.1.0\nreplace github.com/a/b => ../b\nreplace (\n\tgithub.com/c/d v0.1.0 => ./vendor/d\n)\n",
        );
        assert_eq!(
            (m.module.as_str(), m.go.as_str(), m.toolchain.as_str()),
            ("example.com/x/v2", "1.22", "go1.22.3")
        );
        assert_eq!(m.requires.len(), 3);
        assert_eq!(
            m.requires[1],
            ("golang.org/x/text".to_string(), "v0.3.0".to_string(), true)
        );
        assert_eq!(
            m.replaces,
            [
                ("github.com/a/b".to_string(), "../b".to_string()),
                (
                    "github.com/c/d v0.1.0".to_string(),
                    "./vendor/d".to_string()
                )
            ]
        );
        assert_eq!(binary_name_of("example.com/x/v2"), "x");
        assert_eq!(binary_name_of("example.com/tools"), "tools");
        assert_eq!(binary_name_of("v2"), "v2");
        assert_eq!(package_ident("my-lib"), "mylib");
        assert_eq!(package_ident("9x"), "pkg9x");
    }

    #[test]
    fn the_main_package_is_found() {
        crate::register();
        let dir = scratch("main");
        std::fs::write(dir.join("go.mod"), "module example.com/tool\n\ngo 1.22\n").unwrap();
        assert_eq!(main_package(&dir), None);
        std::fs::create_dir_all(dir.join("cmd/other")).unwrap();
        std::fs::create_dir_all(dir.join("cmd/tool")).unwrap();
        for c in ["other", "tool"] {
            std::fs::write(
                dir.join("cmd").join(c).join("main.go"),
                "// c\npackage main\n\nfunc main() {}\n",
            )
            .unwrap();
        }
        assert_eq!(
            main_package(&dir).map(|(r, _)| r),
            Some("./cmd/tool".to_string()),
            "named like the module first"
        );
        assert_eq!(exe_name(&dir), "tool");
        std::fs::write(
            dir.join("main.go"),
            "/* x */\npackage main\n\nfunc main() {}\n",
        )
        .unwrap();
        assert_eq!(main_package(&dir).map(|(r, _)| r), Some(".".to_string()));
        let (args, exe) = build_args(&dir, true, false);
        assert_eq!(&args[..1], ["build"]);
        assert!(
            args.contains(&"-ldflags".to_string()) && args.last().map(String::as_str) == Some(".")
        );
        assert_eq!(
            exe,
            Some(
                dir.join("bin")
                    .join(format!("tool{}", std::env::consts::EXE_SUFFIX))
            )
        );
        let (dbg, _) = build_args(&dir, false, true);
        assert!(dbg.contains(&"-gcflags=all=-N -l".to_string()));
        assert_eq!(
            package_clause("// x\n/* y\nz */ package q\n"),
            Some("q".into())
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn workspaces_list_their_modules() {
        crate::register();
        let dir = Path::new("w");
        let mods = workspace_modules(dir);
        assert!(mods.is_empty());
        let d = scratch("work");
        std::fs::write(
            d.join("go.work"),
            "go 1.22\n\nuse (\n\t./a\n\t./b // second\n)\nuse ./c\n",
        )
        .unwrap();
        assert_eq!(
            workspace_modules(&d),
            [d.join("./a"), d.join("./b"), d.join("./c")]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn documentation_urls_follow_the_imports() {
        crate::register();
        let src = "package main\n\nimport (\n\t\"fmt\"\n\tcobra \"github.com/spf13/cobra\"\n\t\"github.com/x/y/v2\"\n\t_ \"embed\"\n)\n";
        assert_eq!(
            imports_of(src),
            [
                ("fmt".to_string(), "fmt".to_string()),
                ("cobra".into(), "github.com/spf13/cobra".into()),
                ("y".into(), "github.com/x/y/v2".into()),
                ("embed".into(), "embed".into())
            ]
        );
        assert_eq!(
            doc_url(src, "\tfmt.Println(x)", 8),
            "https://pkg.go.dev/fmt#Println"
        );
        assert_eq!(
            doc_url(src, "\tcobra.Command{}", 3),
            "https://pkg.go.dev/github.com/spf13/cobra#Command"
        );
        assert_eq!(
            doc_url(src, "n := len(xs)", 7),
            "https://pkg.go.dev/builtin#len"
        );
        assert_eq!(
            doc_url(src, "foo.Bar()", 1),
            "https://pkg.go.dev/search?q=foo.Bar"
        );
        assert_eq!(
            imports_of("import \"os\"\n"),
            [("os".to_string(), "os".to_string())]
        );
    }

    #[test]
    fn words_keep_quotes() {
        crate::register();
        assert_eq!(
            split_words(r#"-race -ldflags "-X main.v=1 -s" 'a b'"#),
            ["-race", "-ldflags", "-X main.v=1 -s", "a b"]
        );
        assert!(split_words("  ").is_empty());
    }

    #[test]
    fn gopls_is_configured_from_the_settings() {
        crate::register();
        let s = GoSettings {
            tags: "a, b".into(),
            goproxy: "off".into(),
            staticcheck: true,
            ..Default::default()
        };
        let c = gopls_config(&s);
        assert_eq!(c["buildFlags"], json!(["-tags=a,b"]));
        assert_eq!(c["env"]["GOPROXY"], "off");
        assert_eq!(c["staticcheck"], true);
        assert_eq!(c["hints"]["parameterNames"], true);
        assert_eq!(
            version_number("go version go1.27.3 linux/amd64"),
            Some("go1.27.3".into())
        );
        let env = go_env(Path::new("/opt/go/bin/go"));
        assert!(env.iter().any(|(k, v)| k == "PATH" && v.contains("go")));
    }
}
