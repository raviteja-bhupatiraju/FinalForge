//! Haskell as a language of Final Forge (GHC, a compiled language):
//!
//! * `.hs`, `.lhs`, `.hsc`, `.hs-boot` sources and `.cabal` package files; a project is a folder
//!   with a `*.cabal`, `cabal.project`, `stack.yaml` or `package.yaml` (hpack);
//! * F9 / Ctrl+F9: `cabal build` (or `stack build`, or `ghc` for a lone file: always compiled,
//!   never `runghc`), the executable is copied to `bin/` and runs; GHC's messages
//!   (`file:line:col: error: [GHC-88464]` and the lines under it) go to Messages and Problems
//!   ([`GhcReader`]);
//! * `haskell-language-server-wrapper` as the language server (it picks the HLS that fits the
//!   project's GHC), configured with the `haskell` section ([`hls_config`]);
//! * the tests of hspec and tasty for the Test Explorer ([`super::haskell_tests`]);
//! * ghcup installs everything in the user's account ([`super::install`], recipe `haskell`).
//!
//! Where the programs are: the path set in Tools > Options > Languages, the `PATH`, `~/.ghcup/bin`,
//! `~/.cabal/bin`, `~/.local/bin` (Stack's), and on Windows `C:\ghcup\bin`, `%APPDATA%\ghcup\bin`,
//! `%APPDATA%\cabal\bin` and `%APPDATA%\local\bin`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ccl::extra::CodeLanguage;
use serde_json::{Value, json};

use super::capi::Runtime;
use super::{
    BuildCallback, BuildMessage, Comments, Language, LanguageServer, ProjectTemplate, ToolPaths,
    Toolchain,
};
use crate::designer::build::{BuildStep, Job, LineKind};

/// Haskell.
pub struct Haskell;

// ---- settings ---------------------------------------------------------------------

/// The settings of the Haskell page of Tools > Options (empty: HLS' own default).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HaskellSettings {
    /// `ormolu`, `fourmolu`, `stylish-haskell`, `brittany`, `floskell`, `none`.
    pub formatter: String,
    /// `cabal-gild`, `cabal-fmt`.
    pub cabal_formatter: String,
    pub max_completions: u32,
    pub check_project: bool,
    pub hlint: bool,
    pub eval: bool,
    /// Type signature lenses: `always`, `exported`, `diagnostics`.
    pub type_lens: String,
    /// Extra arguments of `cabal build` / `stack build`.
    pub build_args: String,
    /// Run `cabal`/`stack` tests with these extra arguments.
    pub test_args: String,
    /// How F9 / Run builds and runs a program: native (default), bytecode or interpreted ([`super::haskell_modes`]).
    pub run_mode: super::haskell_modes::RunMode,
}

impl Default for HaskellSettings {
    fn default() -> Self {
        HaskellSettings {
            formatter: String::new(),
            cabal_formatter: String::new(),
            max_completions: 40,
            check_project: true,
            hlint: true,
            eval: true,
            type_lens: "always".into(),
            build_args: String::new(),
            test_args: String::new(),
            run_mode: Default::default(),
        }
    }
}

static SETTINGS: Mutex<Option<HaskellSettings>> = Mutex::new(None);

pub fn settings() -> HaskellSettings {
    SETTINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

pub fn set_settings(s: HaskellSettings) {
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
}

// ---- the language -----------------------------------------------------------------

/// The project templates: the common set, the extras, and the samples
/// ([`super::haskell_samples::SAMPLES`]: one entry each).
fn core_templates() -> Vec<ProjectTemplate> {
    vec![
        ProjectTemplate {
            lang: "haskell",
            key: "haskell_application",
            title: "Haskell: Application",
            description: "An empty main form (Form1, 480 x 360, centered) with its paired unit and the program that shows it. A cabal package with one form, designed here like any form: its handlers are functions of Unit1.hs, its components typed fields of a record (Unit1Form.hs, kept in step with the designer). F9 builds it with cabal, CCL linked in statically through the foreign function interface (base only), and runs it. Needs GHC and cabal (Tools > Check Dependencies) and Rust (CCL's library is built for the project once).",
            runs: true,
            form: true,
        },
        ProjectTemplate {
            lang: "haskell",
            key: "haskell_button_demo",
            title: "Haskell: Button and Event Demo",
            description: "The empty form plus button1 (Click me) and label1 (Ready); the OnClick handler is already written in Unit1.hs and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working at once. Needs GHC, cabal and Rust, like Haskell: Application.",
            runs: true,
            form: true,
        },
        ProjectTemplate {
            lang: "haskell",
            key: "haskell_skia_gallery",
            title: "Haskell: Skia / Material Gallery",
            description: "The full control set in a form designed here (src/Unit1.rfm): a Material app bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls, with handlers written in Haskell (Unit1.hs). Main.hs asks for the Skia widgetset (newAppWith \"skia\"), so it runs in a Skia window (Run target: Windows, Skia window). Needs GHC, cabal and Rust (CCL's library is built with Skia for the project once).",
            runs: true,
            form: true,
        },
        ProjectTemplate {
            lang: "haskell",
            key: "haskell_console",
            title: "Haskell: Console Application",
            description: "A program without a window: hello world, its command-line arguments and an exit code. A cabal package with one executable (app/Main.hs) and a small module of pure functions (src/Greeting.hs) with a test suite that needs nothing but GHC. F9 builds it with cabal and runs it; haskell-language-server gives types, completion, hlint hints and the refactorings. Needs GHC and cabal (Tools > Check Dependencies installs them with ghcup).",
            runs: true,
            form: false,
        },
        ProjectTemplate {
            lang: "haskell",
            key: "haskell_library",
            title: "Haskell: Library",
            description: "A reusable library with documented functions (Haddock comments) and a test suite that needs nothing but GHC. A cabal package other packages depend on: src/ holds the exposed module, test/ the tests. Run the tests with the Test Explorer or cabal test.",
            runs: false,
            form: false,
        },
        ProjectTemplate {
            lang: "haskell",
            key: "haskell_shared_library",
            title: "Haskell: Shared Library (C ABI)",
            description: "A cabal package built as a C shared library (lib<name>.so on Linux, <name>.dll on Windows) that C, C++, Rust or Python can call. A foreign-library stanza (native-shared) and foreign export ccall functions: add, fib, an Adler-32 checksum, word count, stats into a C struct, an opaque counter handle (a StablePtr) and a string returned with an explicit free; a C stub starts the GHC runtime (hs_init, hs_exit). Includes the C header, C and Python (ctypes) examples, an ABI test, build.sh and build.ps1, and a README on the runtime rules. Needs GHC, cabal and gcc.",
            runs: false,
            form: false,
        },
        ProjectTemplate {
            lang: "haskell",
            key: "haskell_tests",
            title: "Haskell: Unit Test Project",
            description: "A package made of tests, written with hspec: describe and it blocks, QuickCheck properties, for the Test Explorer. Needs the hspec and QuickCheck packages from Hackage (cabal downloads them the first time).",
            runs: false,
            form: false,
        },
        ProjectTemplate {
            lang: "haskell",
            key: "haskell_tasty",
            title: "Haskell: Cabal Package with tasty Tests",
            description: "A cabal package with a library, an executable and a tasty test suite: unit tests (tasty-hunit) and properties (tasty-quickcheck) in groups. Needs the tasty packages from Hackage (cabal downloads them the first time).",
            runs: true,
            form: false,
        },
    ]
}

/// All templates (built once: the samples are added to the core ones).
fn all_templates() -> &'static [ProjectTemplate] {
    static ALL: std::sync::OnceLock<Vec<ProjectTemplate>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = core_templates();
        v.extend(
            super::haskell_samples::SAMPLES
                .iter()
                .map(|s| ProjectTemplate {
                    lang: "haskell",
                    key: s.key,
                    title: s.title,
                    description: s.pitch,
                    runs: s.runs,
                    form: false,
                }),
        );
        v
    })
}

impl Language for Haskell {
    fn snippets(&self) -> &'static str {
        SNIPPETS
    }
    fn explain_server_failure(&self, reason: &str) -> Option<String> {
        explain_hls_failure(reason)
    }
    fn tool_dirs(&self) -> Vec<PathBuf> {
        tool_dirs()
    }
    fn runtime_seed(&self, rt: &Runtime) -> std::io::Result<()> {
        use super::haskell_runtime::HaskellRuntime;
        rt.seed_haskell()
    }
    fn runtime_install(&self, rt: &Runtime, bindgen: &Path, force: bool) -> std::io::Result<()> {
        use super::haskell_runtime::HaskellRuntime;
        rt.install_haskell(
            bindgen,
            force || super::capi::is_newer(bindgen, &rt.haskell_dir().join("modules.txt")),
        )
    }
    fn runtime_files(&self, rt: &Runtime) -> Vec<PathBuf> {
        use super::haskell_runtime::HaskellRuntime;
        vec![
            rt.haskell_dir().join("Ccl.hs"),
            rt.haskell_dir().join("ccl-ffi.cabal"),
        ]
    }
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "haskell" => Ghc.locate(&paths.toolchain).is_some() && find_tool("cabal", "").is_some(),
            "hls" => Hls.command(paths).is_some(),
            "hlint" | "ormolu" | "hoogle" | "haskell-debug-adapter" => find_tool(key, "").is_some(),
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        "haskell"
    }
    fn name(&self) -> &'static str {
        "Haskell"
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        crate::model::symbols::frontend("haskell")
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["hs", "lhs", "hsc", "hs-boot", "hsig", "cabal"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &["*.cabal", "cabal.project", "stack.yaml", "package.yaml"]
    }
    /// A `*.cabal`, `cabal.project`, `stack.yaml`, or an hpack `package.yaml` (that is not an npm
    /// or other tool's: it names its package with `name:` and has no `dependencies` of Node).
    fn is_project(&self, dir: &Path) -> bool {
        if dir.join("cabal.project").is_file() || dir.join("stack.yaml").is_file() {
            return true;
        }
        if std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "cabal") && e.path().is_file())
        {
            return true;
        }
        std::fs::read_to_string(dir.join("package.yaml")).is_ok_and(|t| {
            t.lines().any(|l| l.starts_with("name:")) && !dir.join("package.json").exists()
        })
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "--",
            block: Some(("{-", "-}")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Haskell
    }
    fn highlighting_of(&self, path: &Path) -> CodeLanguage {
        if super::haskell_cabal_highlight::is_cabal_syntax(path) {
            CodeLanguage::None
        } else {
            CodeLanguage::Haskell
        }
    }
    /// Cabal's files have a lexer of their own (no grammar).
    fn custom_highlighter(
        &self,
        path: &Path,
    ) -> Option<Box<dyn ccl::extra::codeedit::Highlighter>> {
        super::haskell_cabal_highlight::highlighter_for(path)
    }
    fn owns(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| self.extensions().iter().any(|x| x.eq_ignore_ascii_case(e)))
            || super::haskell_cabal_highlight::is_cabal_syntax(path)
    }
    /// HLS' languageIds: `haskell`, `literate haskell`, `cabal`.
    fn lsp_language_id(&self, path: &Path) -> &'static str {
        if is_cabal_file(path) {
            "cabal"
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lhs"))
        {
            "literate haskell"
        } else {
            "haskell"
        }
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&Ghc)
    }
    fn build_command_line(&self, profile: &str) -> String {
        let o = if is_release(profile) { " -O2" } else { "" };
        format!("cabal build{o}")
    }
    fn build(
        &self,
        dir: &Path,
        profile: &str,
        program: &Path,
        on_event: BuildCallback,
    ) -> Option<Job> {
        let release = is_release(profile);
        let ccl = super::haskell_forms::is_ccl_project(dir);
        let mode = super::haskell_modes::effective(dir, settings().run_mode, release);
        if ccl && !matches!(mode, Ok(m) if m != super::haskell_modes::RunMode::Native) {
            // A native build: the project's GHCi session goes (two cabals would share dist-newstyle).
            super::haskell_session::end(dir);
        }
        let (mut steps, exe) = match mode {
            Ok(mode) if mode != super::haskell_modes::RunMode::Native => {
                let tools = super::haskell_modes::Tools::find(program);
                // A form program runs in the project's GHCi session; the others start an interpreter per run.
                let made = if ccl {
                    super::haskell_session::steps(dir, &tools.cabal, Vec::new())
                } else {
                    super::haskell_modes::steps(dir, mode, &tools)
                };
                match made {
                    Some((steps, launcher)) => (steps, Some(launcher)),
                    None => build_steps(dir, program, release),
                }
            }
            Ok(_) => build_steps(dir, program, release),
            Err(why) => {
                let (mut steps, exe) = build_steps(dir, program, release);
                steps.insert(0, super::haskell_modes::note_step(why));
                (steps, exe)
            }
        };
        // A form project: the CCL runtime (the ccl-ffi package over CCL's C library) first.
        if ccl {
            let runtime = super::capi::Runtime::for_project(dir);
            let _ = runtime.seed();
            let _ = super::haskell_forms::HaskellUnits::sync_cabal_modules(dir);
            let mut all = runtime.steps(&super::cargo_program());
            let project = dir.to_path_buf();
            let native_dir = std::sync::Arc::new(std::sync::Mutex::new(None::<PathBuf>));
            let prepared_native_dir = native_dir.clone();
            all.push(BuildStep::Work {
                status: "Preparing the shared Haskell CCL dependency".into(),
                work: Box::new(move || {
                    let directory = super::haskell_cache::refresh_project(&project, &runtime)
                        .map_err(|error| {
                            format!("Could not prepare the Haskell CCL dependency: {error}")
                        })?;
                    *prepared_native_dir
                        .lock()
                        .map_err(|error| error.to_string())? = Some(directory);
                    Ok(())
                }),
            });
            all.append(&mut steps);
            // (GHCi loads the DLL from the snapshot itself: a session run needs no copy.)
            if cfg!(windows)
                && let Some(output) = exe
                    .as_ref()
                    .filter(|path| !super::haskell_session::is_marker(path))
                    .and_then(|path| path.parent())
            {
                let destination = output.join(super::capi::DLL_NAME);
                all.push(BuildStep::Work {
                    status: format!("Copying {} beside the program", super::capi::DLL_NAME),
                    work: Box::new(move || {
                        let directory = native_dir.lock().map_err(|error| error.to_string())?;
                        let directory = directory
                            .as_ref()
                            .ok_or("The Haskell CCL dependency was not prepared")?;
                        // An older immutable snapshot can be selected again; mtime cannot identify its ABI.
                        std::fs::copy(directory.join(super::capi::DLL_NAME), &destination)
                            .map(|_| ())
                            .map_err(|error| {
                                format!(
                                    "Could not copy the selected CCL DLL to {}: {error}",
                                    destination.display()
                                )
                            })
                    }),
                });
            }
            steps = all;
        }
        Some(crate::designer::build::start_steps(steps, exe, on_event))
    }
    fn templates(&self) -> &'static [ProjectTemplate] {
        all_templates()
    }
    fn form_units(&self) -> Option<&dyn super::FormUnits> {
        Some(&super::haskell_forms::HaskellUnits)
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        if matches!(
            key,
            "haskell_application" | "haskell_button_demo" | "haskell_skia_gallery"
        ) {
            return super::haskell_forms::create_form_template(key, dir);
        }
        let name = package_name_for(dir);
        super::haskell_templates::create(key, dir, &name)
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&Hls)
    }
    fn tests(&self) -> Option<&'static dyn super::testing::TestSupport> {
        Some(&super::haskell_tests::HaskellTests)
    }
}

fn is_release(profile: &str) -> bool {
    profile.to_ascii_lowercase().contains("release")
}

/// Whether `path` is a cabal package description (`foo.cabal`).
pub fn is_cabal_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cabal"))
}

/// The package name a new project in `dir` gets: the folder's name as cabal writes it
/// (letters, digits and hyphens, starting with a letter).
pub fn package_name_for(dir: &Path) -> String {
    let raw = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    package_ident(&raw)
}

/// `raw` as a cabal package name: lower case, other characters as hyphens, no leading digit.
pub fn package_ident(raw: &str) -> String {
    let mut s: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    let s = s.trim_matches('-').to_string();
    match s.chars().next() {
        None => "app".into(),
        Some(c) if c.is_ascii_digit() => format!("p{s}"),
        _ => s,
    }
}

// ---- finding GHC and its tools ---------------------------------------------------------

/// The folders ghcup, cabal and Stack put programs in.
pub fn tool_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("GHCUP_INSTALL_BASE_PREFIX").filter(|v| !v.is_empty()) {
        let p = PathBuf::from(p);
        dirs.push(p.join(".ghcup").join("bin"));
        dirs.push(p.join("ghcup").join("bin"));
    }
    if let Some(h) = super::home_dir() {
        dirs.push(h.join(".ghcup").join("bin"));
        dirs.push(h.join(".cabal").join("bin"));
        dirs.push(h.join(".local").join("bin"));
        dirs.push(h.join(".local").join("state").join("cabal").join("bin"));
        dirs.push(h.join(".local").join("bin"));
    }
    if cfg!(windows) {
        dirs.push(PathBuf::from("C:\\ghcup\\bin"));
        dirs.push(PathBuf::from("C:\\cabal\\bin"));
        if let Some(a) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
            let a = PathBuf::from(a);
            dirs.push(a.join("ghcup").join("bin"));
            dirs.push(a.join("cabal").join("bin"));
            dirs.push(a.join("local").join("bin"));
        }
        if let Some(a) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            dirs.push(PathBuf::from(a).join("Programs").join("stack"));
        }
    }
    dirs.retain(|d| d.is_dir());
    dirs
}

/// Program `name` (`ghc`, `cabal`, `stack`, `hlint`, `ormolu`, `hoogle`): `configured` when set, the
/// `PATH`, then ghcup's and cabal's folders.
pub fn find_tool(name: &str, configured: &str) -> Option<PathBuf> {
    super::locate_program(configured, name, &tool_dirs())
}

pub fn find_ghc(configured: &str) -> Option<PathBuf> {
    find_tool("ghc", configured)
}

/// The HLS wrapper: `haskell-language-server-wrapper`, which starts the HLS that fits the project's GHC.
pub fn find_wrapper(configured: &str) -> Option<PathBuf> {
    let configured = configured.trim();
    if !configured.is_empty() {
        let first = split_words(configured).into_iter().next()?;
        return super::find_on_path(&first);
    }
    find_tool("haskell-language-server-wrapper", "")
}

/// Splits a command line into words (quotes group).
pub fn split_words(text: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote, mut any) = (Vec::new(), String::new(), None::<char>, false);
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

/// The environment Haskell tools need: `PATH` with ghcup's folders (the wrapper and cabal start `ghc` and `ghcup`).
pub fn tool_env() -> Vec<(String, String)> {
    let current = std::env::var_os("PATH").unwrap_or_default();
    match crate::sysenv::merged_path(&current, &[], &tool_dirs()) {
        Some(p) => vec![("PATH".to_string(), p.to_string_lossy().to_string())],
        None => Vec::new(),
    }
}

/// `ghc 9.6.7` from `ghc --version` (`The Glorious Glasgow Haskell Compilation System, version 9.6.7`).
pub fn version_number(line: &str) -> Option<String> {
    line.split_whitespace()
        .rev()
        .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()) && w.contains('.'))
        .map(str::to_string)
}

/// GHC's version for the status bar and messages.
pub fn language_version() -> String {
    find_ghc("")
        .and_then(|g| super::program_version(&g, &["--numeric-version"]))
        .unwrap_or_else(|| "9.6".into())
}

/// The compiler, for [`Language::toolchain`].
pub struct Ghc;

impl Toolchain for Ghc {
    fn program(&self) -> &'static str {
        "ghc"
    }
    fn locate(&self, configured: &str) -> Option<PathBuf> {
        find_ghc(configured)
    }
    fn version(&self, exe: &Path) -> Option<String> {
        let v = super::program_version(exe, &["--numeric-version"])?;
        let cabal =
            find_tool("cabal", "").and_then(|c| super::program_version(&c, &["--numeric-version"]));
        Some(match cabal {
            Some(c) => format!("ghc {v}, cabal {c}"),
            None => format!("ghc {v} (cabal was not found)"),
        })
    }
    fn install_hint(&self) -> &'static str {
        if cfg!(windows) {
            "Install Haskell: Tools > Check Dependencies installs GHC, cabal and the language server with ghcup (for your account), or run the PowerShell bootstrap from https://www.haskell.org/ghcup/; or set the path of ghc in Tools > Options > Languages."
        } else {
            "Install Haskell: Tools > Check Dependencies installs GHC, cabal and the language server with ghcup (into ~/.ghcup, for your account), or https://www.haskell.org/ghcup/; or set the path of ghc in Tools > Options > Languages."
        }
    }
}

// ---- haskell-language-server ---------------------------------------------------------

/// `haskell-language-server-wrapper`, Haskell's language server.
pub struct Hls;

impl LanguageServer for Hls {
    fn name(&self) -> &'static str {
        "haskell-language-server"
    }
    /// The configured server (a path, or a command line), else the wrapper from the `PATH` or ghcup's
    /// folder, started with `--lsp` and with ghcup's folders on the `PATH` it sees.
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        let configured = paths.server.trim();
        let (program, mut extra): (PathBuf, Vec<String>) = if configured.is_empty() {
            (find_wrapper("")?, lsp_args())
        } else if let Some(p) = super::find_on_path(configured) {
            (p, lsp_args())
        } else {
            let mut words = split_words(configured).into_iter();
            (super::find_on_path(&words.next()?)?, words.collect())
        };
        let env = tool_env();
        match env.first() {
            Some((_, path)) if !cfg!(windows) => {
                let mut args = vec![
                    format!("PATH={path}"),
                    program.to_string_lossy().to_string(),
                ];
                args.append(&mut extra);
                Some((PathBuf::from("/usr/bin/env"), args))
            }
            Some((_, path)) => {
                // Windows: the server's own process gets the folders on its PATH (set on the child
                // `Command` when it is spawned), not the IDE's environment.
                crate::lsp::register_program_env(
                    &program,
                    vec![("PATH".to_string(), path.clone())],
                );
                Some((program, extra))
            }
            None => Some((program, extra)),
        }
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        let config = hls_config(&settings());
        crate::lsp::ServerSettings {
            initialization_options: json!({ "haskell": config.clone() }),
            section: "haskell".into(),
            configuration: config,
        }
    }
    fn needs_project(&self) -> bool {
        true
    }
    fn not_found(&self) -> (String, String) {
        ("Haskell: syntax only".into(), "haskell-language-server-wrapper was not found: Haskell files are highlighted only (Tools > Check Dependencies installs it with ghcup, or set the path in Tools > Options > Languages).".into())
    }
}

/// Where the language server writes its log (Tools > Haskell > Show HLS Log opens it).
pub fn hls_log_path() -> PathBuf {
    // A private folder of the user, one file per IDE process; logs older than a week go (LANG-23).
    let dir = forge_core::tempdirs::private_subdir("logs");
    forge_core::tempdirs::remove_older_than(&dir, 7, |n| {
        n.starts_with("hls-") && n.ends_with(".log")
    });
    dir.join(format!("hls-{}.log", std::process::id()))
}

/// The wrapper's arguments: the LSP over standard input and output, logged to [`hls_log_path`].
fn lsp_args() -> Vec<String> {
    vec![
        "--lsp".into(),
        "--logfile".into(),
        hls_log_path().to_string_lossy().to_string(),
    ]
}

/// What the HLS wrapper's stderr says when it cannot serve the project, as a sentence that says what to do.
pub fn explain_hls_failure(stderr: &str) -> Option<String> {
    let t = stderr.to_ascii_lowercase();
    if t.contains("cannot find any haskell-language-server exe")
        || t.contains("no matching haskell language server")
        || t.contains("failed to find a hls version")
        || t.contains("no hls") && t.contains("ghc")
    {
        return Some("haskell-language-server has no build for this project's GHC. Install one that does: ghcup install ghc <version> and ghcup install hls (ghcup tui lists the versions), or pick a GHC with a build (ghcup set ghc <version>).".into());
    }
    if t.contains("ghcup") && t.contains("not found")
        || t.contains("could not find ghc")
        || t.contains("couldn't find ghc")
    {
        return Some(
            "GHC was not found: Tools > Check Dependencies installs it with ghcup.".into(),
        );
    }
    if t.contains("cradle") && t.contains("fail") {
        return Some("HLS could not load the project (cabal or stack failed to set it up): build the project once (F9) to see the error, or add a hie.yaml.".into());
    }
    None
}

/// HLS' `haskell` configuration: everything on that makes an IDE, plus the user's choices.
pub fn hls_config(s: &HaskellSettings) -> Value {
    let mut cfg = json!({
        "maxCompletions": s.max_completions,
        "checkProject": s.check_project,
        "checkParents": "CheckOnSave",
        "plugin": {
            "hlint": { "globalOn": s.hlint },
            "eval": { "globalOn": s.eval },
            "ghcide-type-lenses": { "globalOn": true, "config": { "mode": s.type_lens } },
            "ghcide-completions": { "globalOn": true, "config": { "autoExtendOn": true, "snippetsOn": true } },
            "importLens": { "globalOn": true },
            "rename": { "globalOn": true, "config": { "crossModule": true } },
            "semanticTokens": { "globalOn": true }
        }
    });
    if !s.formatter.is_empty() {
        cfg["formattingProvider"] = json!(s.formatter);
    }
    if !s.cabal_formatter.is_empty() {
        cfg["cabalFormattingProvider"] = json!(s.cabal_formatter);
    }
    cfg
}

// ---- cabal files ---------------------------------------------------------------------------

/// What kind of component a cabal stanza is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComponentKind {
    Library,
    Executable,
    Test,
    Benchmark,
}

/// A component of a package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Component {
    pub kind: ComponentKind,
    /// The stanza's name (the package name for an unnamed library).
    pub name: String,
    pub main_is: String,
    pub source_dirs: Vec<String>,
    pub depends: Vec<String>,
}

impl Component {
    /// The cabal target (`exe:hello`, `test:spec`, `lib:pkg`, `bench:b`).
    pub fn target(&self) -> String {
        let p = match self.kind {
            ComponentKind::Library => "lib",
            ComponentKind::Executable => "exe",
            ComponentKind::Test => "test",
            ComponentKind::Benchmark => "bench",
        };
        format!("{p}:{}", self.name)
    }
    /// The test framework of a test suite, from its dependencies.
    pub fn framework(&self) -> Option<&'static str> {
        if self.depends.iter().any(|d| d == "hspec") {
            Some("hspec")
        } else if self.depends.iter().any(|d| d.starts_with("tasty")) {
            Some("tasty")
        } else if self.depends.iter().any(|d| d == "HUnit") {
            Some("hunit")
        } else {
            None
        }
    }
}

/// A package from its `.cabal` file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CabalPackage {
    pub name: String,
    pub version: String,
    pub components: Vec<Component>,
}

fn field_value(line: &str, name: &str) -> Option<String> {
    let (k, v) = line.split_once(':')?;
    k.trim()
        .eq_ignore_ascii_case(name)
        .then(|| v.trim().to_string())
}

/// The package a `.cabal` text describes: its name, version and components (stanzas at column 0:
/// `library`, `executable x`, `test-suite x`, `benchmark x`).
pub fn parse_cabal(text: &str) -> CabalPackage {
    let mut pkg = CabalPackage::default();
    let mut cur: Option<Component> = None;
    let mut in_depends = false;
    let flush = |pkg: &mut CabalPackage, cur: &mut Option<Component>| {
        if let Some(c) = cur.take() {
            pkg.components.push(c);
        }
    };
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with("--") || line.trim().is_empty() {
            continue;
        }
        let indented = line.starts_with(' ') || line.starts_with('\t');
        if !indented {
            in_depends = false;
            let mut words = line.split_whitespace();
            let head = words.next().unwrap_or("").to_ascii_lowercase();
            let rest = words.collect::<Vec<_>>().join(" ");
            let kind = match head.as_str() {
                "library" => Some(ComponentKind::Library),
                "executable" => Some(ComponentKind::Executable),
                "test-suite" => Some(ComponentKind::Test),
                "benchmark" => Some(ComponentKind::Benchmark),
                _ => None,
            };
            if let Some(kind) = kind {
                flush(&mut pkg, &mut cur);
                let name = if rest.is_empty() {
                    pkg.name.clone()
                } else {
                    rest
                };
                cur = Some(Component {
                    kind,
                    name,
                    main_is: String::new(),
                    source_dirs: Vec::new(),
                    depends: Vec::new(),
                });
                continue;
            }
            if head.ends_with(':') || line.contains(':') {
                if cur.is_none() {
                    if let Some(v) = field_value(line, "name") {
                        pkg.name = v;
                    } else if let Some(v) = field_value(line, "version") {
                        pkg.version = v;
                    }
                }
            } else {
                // `common warnings`, `source-repository head`, `flag x`, `if ...`: ends the component.
                flush(&mut pkg, &mut cur);
            }
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        let t = line.trim();
        if let Some(v) = field_value(t, "main-is") {
            c.main_is = v;
            in_depends = false;
        } else if let Some(v) = field_value(t, "hs-source-dirs") {
            c.source_dirs = v
                .split([',', ' '])
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            in_depends = false;
        } else if let Some(v) = field_value(t, "build-depends") {
            c.depends.extend(depends_in(&v));
            in_depends = true;
        } else if in_depends && !t.contains(':') {
            c.depends.extend(depends_in(t));
        } else {
            in_depends = false;
        }
    }
    flush(&mut pkg, &mut cur);
    pkg
}

/// The package names in a `build-depends` value (`base >=4 && <5, text`).
fn depends_in(v: &str) -> Vec<String> {
    v.split(',')
        .filter_map(|p| {
            p.trim()
                .trim_start_matches(',')
                .split(|c: char| c.is_whitespace() || "<>=^".contains(c))
                .next()
                .map(str::to_string)
        })
        .filter(|n| !n.is_empty())
        .collect()
}

/// The `.cabal` files of the project in `root`: its own, else those of its folders (one or two levels), not in
/// build or dependency folders.
pub fn cabal_files(root: &Path) -> Vec<PathBuf> {
    fn here(dir: &Path) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && is_cabal_file(p))
            .collect();
        v.sort();
        v
    }
    let mut out = here(root);
    if !out.is_empty() {
        return out;
    }
    let skip = |n: &str| {
        n.starts_with('.') || matches!(n, "dist-newstyle" | "dist" | "node_modules" | "target")
    };
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !skip(&p.file_name().unwrap_or_default().to_string_lossy()))
        .collect();
    dirs.sort();
    for d in &dirs {
        out.extend(here(d));
    }
    if out.is_empty() {
        for d in &dirs {
            let mut subs: Vec<PathBuf> = std::fs::read_dir(d)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.is_dir() && !skip(&p.file_name().unwrap_or_default().to_string_lossy())
                })
                .collect();
            subs.sort();
            for s in subs {
                out.extend(here(&s));
            }
        }
    }
    out
}

/// The packages of the project in `root`, each with the folder of its `.cabal` file.
pub fn packages(root: &Path) -> Vec<(PathBuf, CabalPackage)> {
    let mut v: Vec<(PathBuf, CabalPackage)> = cabal_files(root)
        .into_iter()
        .filter_map(|f| {
            let text = std::fs::read_to_string(&f).ok()?;
            let mut p = parse_cabal(&text);
            if p.name.is_empty() {
                p.name = f.file_stem()?.to_string_lossy().to_string();
            }
            Some((f.parent()?.to_path_buf(), p))
        })
        .collect();
    if v.is_empty() {
        v.extend(hpack_package(root));
    }
    v
}

/// An hpack `package.yaml`: its name and the keys of `executables:`, `tests:` and `benchmarks:`
/// (a `main`-only package has one executable named like the package).
pub fn hpack_package(root: &Path) -> Option<(PathBuf, CabalPackage)> {
    let text = std::fs::read_to_string(root.join("package.yaml")).ok()?;
    let mut pkg = CabalPackage::default();
    let mut section: Option<ComponentKind> = None;
    let mut has_main = false;
    let mut has_lib = false;
    for line in text.lines() {
        if line.trim_start().starts_with('#') || line.trim().is_empty() {
            continue;
        }
        if !line.starts_with(' ') {
            section = match line.trim_end() {
                "executables:" => Some(ComponentKind::Executable),
                "tests:" => Some(ComponentKind::Test),
                "benchmarks:" => Some(ComponentKind::Benchmark),
                _ => None,
            };
            if let Some(v) = line.strip_prefix("name:") {
                pkg.name = v.trim().trim_matches(['"', '\'']).to_string();
            } else if let Some(v) = line.strip_prefix("version:") {
                pkg.version = v.trim().trim_matches(['"', '\'']).to_string();
            } else if line.starts_with("library:") {
                has_lib = true;
            }
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if let (Some(kind), true) = (section, indent <= 4)
            && let Some(name) = line.trim().strip_suffix(':')
        {
            pkg.components.push(Component {
                kind,
                name: name.to_string(),
                main_is: String::new(),
                source_dirs: Vec::new(),
                depends: Vec::new(),
            });
        }
        if line.trim_start().starts_with("main:") {
            has_main = true;
        }
    }
    let _ = has_main;
    if has_lib {
        pkg.components.insert(
            0,
            Component {
                kind: ComponentKind::Library,
                name: pkg.name.clone(),
                main_is: String::new(),
                source_dirs: vec!["src".into()],
                depends: Vec::new(),
            },
        );
    }
    (!pkg.name.is_empty()).then_some((root.to_path_buf(), pkg))
}

/// The executable the project runs: the first executable of the first package that has one.
pub fn main_executable(root: &Path) -> Option<(PathBuf, String)> {
    packages(root).into_iter().find_map(|(dir, p)| {
        p.components
            .iter()
            .find(|c| c.kind == ComponentKind::Executable)
            .map(|c| (dir.clone(), c.name.clone()))
    })
}

// ---- building ------------------------------------------------------------------------------

/// The build tool of the project in `dir`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuildTool {
    Cabal,
    Stack,
    Ghc,
}

pub fn build_tool(dir: &Path) -> BuildTool {
    if dir.join("stack.yaml").is_file() {
        BuildTool::Stack
    } else if dir.join("cabal.project").is_file() || !cabal_files(dir).is_empty() {
        BuildTool::Cabal
    } else if dir.join("package.yaml").is_file() {
        BuildTool::Stack
    } else {
        BuildTool::Ghc
    }
}

/// The program a build leaves for the project in `dir`: `bin/<name>`.
pub fn program_of(dir: &Path) -> Option<PathBuf> {
    let (_, name) = main_executable(dir)?;
    Some(
        dir.join("bin")
            .join(format!("{name}{}", std::env::consts::EXE_SUFFIX)),
    )
}

/// The steps of a build of the project in `dir` and the program it makes.  `ghc` is the compiler found.
pub fn build_steps(dir: &Path, ghc: &Path, release: bool) -> (Vec<BuildStep>, Option<PathBuf>) {
    let (mut steps, exe) = build_steps_for(dir, ghc, release);
    // Windows: a program that uses CCL links `ccl.dll` and loads it from its own folder, so the DLL goes beside it.
    if cfg!(windows)
        && !super::haskell_forms::is_ccl_project(dir)
        && dir.join("cabal.project").is_file()
        && let Some(out) = exe.as_ref().and_then(|e| e.parent())
    {
        let (from, to) = (
            super::capi::Runtime::for_project(dir).dll_file(),
            out.join(super::capi::DLL_NAME),
        );
        steps.push(BuildStep::Work {
            status: format!("Copying {} beside the program", super::capi::DLL_NAME),
            work: Box::new(move || {
                if from.is_file() {
                    super::capi::copy_dll(&from, &to)
                } else {
                    Ok(())
                }
            }),
        });
    }
    (steps, exe)
}

fn build_steps_for(dir: &Path, ghc: &Path, release: bool) -> (Vec<BuildStep>, Option<PathBuf>) {
    let s = settings();
    let extra = split_words(&s.build_args);
    let exe = main_executable(dir);
    match build_tool(dir) {
        BuildTool::Cabal => {
            let cabal = find_tool("cabal", "").unwrap_or_else(|| PathBuf::from("cabal"));
            let mut args: Vec<String> = vec!["build".into()];
            args.push(
                exe.as_ref()
                    .map(|(_, n)| format!("exe:{n}"))
                    .unwrap_or_else(|| "all".into()),
            );
            args.push(if release { "-O2".into() } else { "-O0".into() });
            args.extend(extra);
            let mut steps = vec![ghc_step(&cabal, &args, dir)];
            let out = exe.as_ref().map(|(_, n)| {
                dir.join("bin")
                    .join(format!("{n}{}", std::env::consts::EXE_SUFFIX))
            });
            if let (Some((_, name)), Some(out)) = (exe, out.clone()) {
                let (cabal2, dir2, o) = (
                    cabal.clone(),
                    dir.to_path_buf(),
                    if release { "-O2" } else { "-O0" },
                );
                steps.push(BuildStep::Later(Box::new(move || BuildStep::Work {
                    status: format!("Copying {name} to {}", out.display()),
                    work: Box::new(move || {
                        let mut cmd = std::process::Command::new(&cabal2);
                        cmd.args(["list-bin", &format!("exe:{name}"), o])
                            .current_dir(&dir2)
                            .envs(tool_env())
                            .stdin(std::process::Stdio::null());
                        crate::workflow::hide_console(&mut cmd);
                        let o = cmd
                            .output()
                            .map_err(|e| format!("cabal list-bin failed: {e}"))?;
                        let bin = String::from_utf8_lossy(&o.stdout)
                            .lines()
                            .last()
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if bin.is_empty() || !Path::new(&bin).is_file() {
                            return Err(format!("cabal list-bin found no program ({bin})"));
                        }
                        std::fs::create_dir_all(out.parent().unwrap_or(Path::new(".")))
                            .map_err(|e| e.to_string())?;
                        std::fs::copy(&bin, &out)
                            .map(|_| ())
                            .map_err(|e| format!("cannot copy {bin}: {e}"))
                    }),
                })));
            }
            (steps, out)
        }
        BuildTool::Stack => {
            let stack = find_tool("stack", "").unwrap_or_else(|| PathBuf::from("stack"));
            let bin = dir.join("bin");
            let mut args: Vec<String> = vec![
                "build".into(),
                "--copy-bins".into(),
                "--local-bin-path".into(),
                bin.to_string_lossy().to_string(),
            ];
            if !release {
                args.push("--fast".into());
            }
            args.extend(extra);
            (vec![ghc_step(&stack, &args, dir)], program_of(dir))
        }
        BuildTool::Ghc => {
            let main = lone_main(dir);
            let name = main
                .as_ref()
                .and_then(|m| m.file_stem())
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "main".into());
            let out = dir
                .join("bin")
                .join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            let mut args = ghc_args(
                &main.unwrap_or_else(|| dir.join("Main.hs")),
                &out,
                dir,
                release,
            );
            args.extend(extra);
            (vec![ghc_step(ghc, &args, dir)], Some(out))
        }
    }
}

/// The `Main.hs` (or the only `.hs` file) of a folder with no package.
pub fn lone_main(dir: &Path) -> Option<PathBuf> {
    let main = dir.join("Main.hs");
    if main.is_file() {
        return Some(main);
    }
    let mut hs: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "hs"))
        .collect();
    hs.sort();
    hs.into_iter().find(|p| {
        std::fs::read_to_string(p).is_ok_and(|t| {
            t.lines()
                .any(|l| l.starts_with("main ::") || l.starts_with("main ="))
        })
    })
}

/// `ghc` arguments to compile `main` into `out` (never `runghc`: the program is native code).
pub fn ghc_args(main: &Path, out: &Path, dir: &Path, release: bool) -> Vec<String> {
    let objs = dir.join("dist-newstyle").join("rs-ghc");
    vec![
        if release { "-O2".into() } else { "-O0".into() },
        "-outputdir".into(),
        objs.to_string_lossy().to_string(),
        "-o".into(),
        out.to_string_lossy().to_string(),
        main.to_string_lossy().to_string(),
    ]
}

/// A cabal, stack or ghc command as a build step: GHC's messages are messages, the rest status lines.
pub fn ghc_step(program: &Path, args: &[String], dir: &Path) -> BuildStep {
    BuildStep::Run {
        program: program.to_path_buf(),
        args: args.to_vec(),
        dir: dir.to_path_buf(),
        env: tool_env(),
        read: ghc_reader(dir),
        on_line: None,
    }
}

/// How a build step reads the lines of GHC (cabal, stack, GHCi) in the project `dir`: messages and status lines.
pub fn ghc_reader(dir: &Path) -> crate::designer::build::LineReader {
    let reader = Mutex::new(GhcReader::with_packages(
        packages(dir).into_iter().map(|(d, _)| d).collect(),
    ));
    Box::new(move |root, line| {
        let mut reader = reader.lock().unwrap_or_else(|e| e.into_inner());
        if line.is_empty() {
            // The end of the output: the message still being read.
            return reader.finish().map_or(LineKind::Skip, LineKind::Message);
        }
        let plain = String::from_utf8_lossy(&super::strip_ansi(line.as_bytes())).to_string();
        reader.feed(root, &plain)
    })
}

// ---- GHC's messages ------------------------------------------------------------------------

/// A position GHC prints before `: error:`: `7:5`, `7:5-9`, `(7,5)-(8,9)`; the start `(line, column)`.
fn parse_position(s: &str) -> Option<(usize, usize)> {
    if let Some(rest) = s.strip_prefix('(') {
        let (a, b) = rest.split_once(')')?;
        let (l, c) = a.split_once(',')?;
        let _ = b;
        return Some((l.trim().parse().ok()?, c.trim().parse().ok()?));
    }
    let mut parts = s.split(['-', ':']);
    let l = parts.next()?.parse().ok()?;
    let c = parts.next().and_then(|c| c.parse().ok()).unwrap_or(1);
    Some((l, c))
}

/// `path:POS: level:` split from the start of `line`: (path, line, column, level, what follows).
pub fn split_header(line: &str) -> Option<(String, usize, usize, String, String)> {
    for (i, _) in line.match_indices(':') {
        // a Windows drive (`C:\x`) is not the end of the path.
        if i == 1 && line.as_bytes()[0].is_ascii_alphabetic() {
            continue;
        }
        let rest = &line[i + 1..];
        let end = rest.find(": ")?;
        let pos = &rest[..end];
        if !pos.starts_with(|c: char| c.is_ascii_digit() || c == '(') {
            continue;
        }
        let (l, c) = parse_position(pos)?;
        let after = &rest[end + 2..];
        let (level, text) = match after.split_once(':') {
            Some((lv, t))
                if matches!(
                    lv.trim(),
                    "error" | "warning" | "Warning" | "Error" | "note" | "Note"
                ) =>
            {
                (lv.trim().to_ascii_lowercase(), t.trim().to_string())
            }
            _ => return None,
        };
        let path = &line[..i];
        return Some((path.to_string(), l, c, level, text));
    }
    None
}

/// Reads GHC's output (through cabal or stack) line by line.  A diagnostic is a header
/// (`src/Main.hs:7:5: error: [GHC-88464]`, or with its text on the same line in GHC 8) and the
/// indented lines under it; it is complete at the next un-indented line that is not progress output, or at
/// the end of the output ([`GhcReader::finish`]; blank lines inside a message are part of it).
#[derive(Default)]
pub struct GhcReader {
    pending: Option<(BuildMessage, Vec<String>)>,
    /// The folders of the project's packages: cabal runs GHC in each one, so a relative path that is
    /// not under the build folder is looked for in them.
    package_dirs: Vec<PathBuf>,
    /// The package cabal says it is building (`Building library for a-0.1..`): when several packages
    /// have a file of the same relative path, its message belongs to this one (LANG-19).
    current: Option<String>,
}

/// The package of a cabal progress line: `Building library for a-0.1.0..` is `a`.
fn package_of_progress(t: &str) -> Option<String> {
    if !(t.starts_with("Building ") || t.starts_with("Preprocessing ")) {
        return None;
    }
    let after = &t[t.rfind(" for ")? + 5..];
    let token = after.split_whitespace().next()?.trim_end_matches('.');
    let cut = token
        .char_indices()
        .rev()
        .find(|(i, c)| *c == '-' && token[i + 1..].starts_with(|d: char| d.is_ascii_digit()))?
        .0;
    Some(token[..cut].to_string())
}

/// The name of the package in `dir`: the stem of its `.cabal` file.
fn package_name_in(dir: &Path) -> Option<String> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let p = e.path();
        (p.extension().is_some_and(|x| x == "cabal"))
            .then(|| p.file_stem().map(|s| s.to_string_lossy().to_string()))
            .flatten()
    })
}

/// Cabal / GHC progress output: it never ends or belongs to a pending message.
fn is_progress_line(t: &str) -> bool {
    (t.starts_with('[') && t.contains(" of "))
        || [
            "Building ",
            "Preprocessing ",
            "Configuring ",
            "Linking ",
            "Up to date",
        ]
        .iter()
        .any(|p| t.starts_with(p))
}

impl GhcReader {
    /// A reader for a project whose packages live in `package_dirs`.
    pub fn with_packages(package_dirs: Vec<PathBuf>) -> Self {
        GhcReader {
            pending: None,
            package_dirs,
            current: None,
        }
    }

    fn resolve(&self, dir: &Path, p: &Path) -> PathBuf {
        if p.is_absolute() {
            return p.to_path_buf();
        }
        // The package being built first: another one may have a file of the same relative path.
        if let Some(cur) = &self.current
            && let Some(f) = self
                .package_dirs
                .iter()
                .filter(|d| package_name_in(d).as_deref() == Some(cur.as_str()))
                .map(|d| d.join(p))
                .find(|c| c.is_file())
        {
            return f;
        }
        let direct = dir.join(p);
        if direct.exists() {
            return direct;
        }
        self.package_dirs
            .iter()
            .map(|d| d.join(p))
            .find(|c| c.is_file())
            .unwrap_or(direct)
    }

    fn complete(&mut self) -> Option<BuildMessage> {
        let (mut m, body) = self.pending.take()?;
        let first = body
            .iter()
            .map(|l| l.trim())
            .find(|l| !l.is_empty())
            .unwrap_or("")
            .to_string();
        if m.text.is_empty() {
            m.text = first;
        } else if m.text.starts_with('[') {
            m.text = if first.is_empty() {
                m.text
            } else {
                format!("{first} {}", m.text)
            };
        }
        let dedent = body
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        m.detail = body
            .iter()
            .map(|l| {
                if l.len() >= dedent {
                    l[dedent..].to_string()
                } else {
                    l.trim().to_string()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string();
        Some(m)
    }

    /// One line of output.
    pub fn feed(&mut self, dir: &Path, line: &str) -> LineKind {
        let t = line.trim_end();
        if let Some(n) = package_of_progress(t.trim_start()) {
            self.current = Some(n);
        }
        if let Some((path, l, c, level, text)) = split_header(t) {
            let done = self.complete();
            let p = Path::new(path.trim());
            let file = self.resolve(dir, p);
            let msg = BuildMessage {
                level,
                text,
                file: Some(file),
                line: l,
                column: c.max(1),
                detail: String::new(),
            };
            self.pending = Some((msg, Vec::new()));
            return done.map(LineKind::Message).unwrap_or(LineKind::Skip);
        }
        if let Some((_, body)) = self.pending.as_mut() {
            if t.trim().is_empty() {
                // A blank line inside a message (between its paragraphs) is followed by an indented line.
                if body.is_empty() {
                    return LineKind::Skip;
                }
                body.push(String::new());
                return LineKind::Skip;
            }
            if t.starts_with(' ') || t.starts_with('\t') {
                body.push(t.to_string());
                return LineKind::Skip;
            }
            // Progress output between a header (stderr) and its body (the other pipe) does not cut it.
            if is_progress_line(t.trim_start()) {
                return LineKind::Status(t.trim_start().to_string());
            }
            let done = self.complete();
            // cabal's own `Error: ...` line starts the next message instead of being lost.
            let next = t
                .strip_prefix("Error: ")
                .map(|r| ("error", r))
                .or_else(|| t.strip_prefix("Warning: ").map(|r| ("warning", r)));
            if let Some((level, rest)) = next {
                self.pending = Some((
                    BuildMessage {
                        level: level.into(),
                        text: rest.to_string(),
                        file: None,
                        line: 0,
                        column: 0,
                        detail: String::new(),
                    },
                    Vec::new(),
                ));
            }
            return match done {
                Some(m) => LineKind::Message(m),
                None => LineKind::Skip,
            };
        }
        // cabal's own errors: `Error: [Cabal-7107]`, `Error: cabal: Could not resolve dependencies:`
        if let Some(rest) = t.strip_prefix("Error: ") {
            return LineKind::Message(BuildMessage {
                level: "error".into(),
                text: rest.to_string(),
                file: None,
                line: 0,
                column: 0,
                detail: String::new(),
            });
        }
        if let Some(rest) = t.strip_prefix("Warning: ") {
            return LineKind::Message(BuildMessage {
                level: "warning".into(),
                text: rest.to_string(),
                file: None,
                line: 0,
                column: 0,
                detail: String::new(),
            });
        }
        LineKind::Status(t.trim_start().to_string())
    }

    /// The message still being read when the output ends.
    pub fn finish(&mut self) -> Option<BuildMessage> {
        self.complete()
    }
}

/// The messages of a whole GHC / cabal output.
pub fn parse_ghc_output(dir: &Path, output: &str) -> Vec<BuildMessage> {
    let mut r = GhcReader::with_packages(packages(dir).into_iter().map(|(d, _)| d).collect());
    let mut out = Vec::new();
    for l in output.lines() {
        if let LineKind::Message(m) = r.feed(dir, l) {
            out.push(m);
        }
    }
    out.extend(r.finish());
    out
}

/// One line as a message (for the Messages pane's quick parse of a program's own output).
pub fn parse_ghc_line(dir: &Path, line: &str) -> Option<BuildMessage> {
    let (path, l, c, level, text) = split_header(line.trim_end())?;
    let p = Path::new(path.trim());
    let file = if p.is_absolute() {
        p.to_path_buf()
    } else {
        dir.join(p)
    };
    Some(BuildMessage {
        level,
        text,
        file: Some(file),
        line: l,
        column: c.max(1),
        detail: String::new(),
    })
}

// ---- snippets ------------------------------------------------------------------------------

/// The built-in snippets (VS Code's format): type the prefix, then Ctrl+Space.
pub const SNIPPETS: &str = r##"{
  "Module header": { "prefix": "module", "body": ["module ${1:${TM_FILENAME_BASE}} (", "  ${2:main},", ") where", "", "$0"], "description": "A module with an export list" },
  "main": { "prefix": "main", "body": ["main :: IO ()", "main = do", "  ${1:putStrLn \"Hello, world!\"}$0"], "description": "The program's entry point" },
  "Type signature": { "prefix": "sig", "body": ["${1:name} :: ${2:Int} -> ${3:Int}", "${1:name} ${4:x} = $0"], "description": "A function with its type signature" },
  "data": { "prefix": "data", "body": ["data ${1:Name} = ${2:Constructor} ${3:Int}", "  deriving (Show, Eq)$0"], "description": "A data type" },
  "data (sum type)": { "prefix": "datas", "body": ["data ${1:Shape}", "  = ${2:Circle} ${3:Double}", "  | ${4:Square} ${5:Double}", "  deriving (Show, Eq)$0"], "description": "A sum type" },
  "newtype": { "prefix": "newtype", "body": ["newtype ${1:Name} = ${1:Name} { un${1:Name} :: ${2:Int} }", "  deriving (Show, Eq)$0"], "description": "A newtype with a field" },
  "class": { "prefix": "class", "body": ["class ${1:Name} ${2:a} where", "  ${3:method} :: ${2:a} -> ${4:String}$0"], "description": "A type class" },
  "instance": { "prefix": "instance", "body": ["instance ${1:Show} ${2:Type} where", "  ${3:show} ${4:x} = $0"], "description": "A type class instance" },
  "case": { "prefix": "case", "body": ["case ${1:expr} of", "  ${2:Just x} -> ${3:x}", "  ${4:Nothing} -> ${5:def}$0"], "description": "A case expression" },
  "do": { "prefix": "do", "body": ["do", "  ${1:x} <- ${2:action}", "  $0"], "description": "A do block" },
  "where": { "prefix": "where", "body": ["  where", "    ${1:helper} = $0"], "description": "A where clause" },
  "let": { "prefix": "let", "body": ["let ${1:x} = ${2:value}", "in ${3:x}$0"], "description": "A let expression" },
  "guards": { "prefix": "guards", "body": ["${1:f} ${2:x}", "  | ${3:x > 0} = ${4:1}", "  | otherwise = ${5:0}$0"], "description": "A function with guards" },
  "import qualified": { "prefix": "impq", "body": "import qualified ${1:Data.Map.Strict} as ${2:Map}$0", "description": "A qualified import" },
  "import": { "prefix": "imp", "body": "import ${1:Data.List} (${2:sortBy})$0", "description": "An import list" },
  "LANGUAGE pragma": { "prefix": "lang", "body": "{-# LANGUAGE ${1:OverloadedStrings} #-}$0", "description": "A language extension" },
  "Haddock comment": { "prefix": "hdoc", "body": ["-- | ${1:What it does.}", "--", "-- >>> ${2:expression}", "-- ${3:result}"], "description": "A Haddock comment with an example (HLS evaluates it)" },
  "hspec spec": { "prefix": "hspec", "body": ["describe \"${1:Module}\" $ do", "  it \"${2:does something}\" $ do", "    ${3:1 + 1} `shouldBe` ${4:2}$0"], "description": "An hspec group and example" },
  "tasty test": { "prefix": "tcase", "body": "testCase \"${1:name}\" $ ${2:actual} @?= ${3:expected}$0", "description": "A tasty HUnit test case" }
}"##;

// ---- tests ---------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_message_is_given_at_the_end_of_output() {
        crate::register();
        let step = ghc_step(Path::new("ghc"), &[], Path::new("/p"));
        let BuildStep::Run { read, .. } = step else {
            panic!("a run step")
        };
        let d = Path::new("/p");
        assert!(matches!(
            read(d, "Main.hs:(5,3)-(7,10): error: [GHC-88464]"),
            LineKind::Skip
        ));
        assert!(matches!(
            read(d, "    Variable not in scope: foo"),
            LineKind::Skip
        ));
        match read(d, "") {
            LineKind::Message(m) => {
                assert!(m.text.contains("Variable not in scope"), "{}", m.text)
            }
            _ => panic!("the pending message is lost"),
        }
    }

    #[test]
    fn a_progress_line_between_header_and_body_does_not_cut_the_message() {
        crate::register();
        let mut r = GhcReader::default();
        let d = Path::new("/p");
        r.feed(d, "src/A.hs:1:1: error: [GHC-88464]");
        assert!(matches!(
            r.feed(d, "[2 of 3] Compiling B ( src/B.hs )"),
            LineKind::Status(_)
        ));
        r.feed(d, "    Variable not in scope: foo");
        let m = r.finish().expect("message");
        assert!(m.text.contains("Variable not in scope: foo"), "{}", m.text);
    }

    #[test]
    fn a_cabal_error_line_is_not_lost() {
        crate::register();
        let mut r = GhcReader::default();
        let d = Path::new("/p");
        r.feed(d, "src/A.hs:1:1: error: boom");
        match r.feed(d, "Error: [Cabal-7125]") {
            LineKind::Message(m) => assert_eq!(m.text, "boom"),
            _ => panic!("first message"),
        }
        assert_eq!(r.finish().expect("cabal error").text, "[Cabal-7125]");
    }

    #[test]
    fn messages_of_a_package_in_a_subfolder_point_into_it() {
        crate::register();
        let tmp = std::env::temp_dir().join(format!("ff-lang19-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("a/src")).unwrap();
        std::fs::write(tmp.join("cabal.project"), "packages: a\n").unwrap();
        std::fs::write(tmp.join("a/a.cabal"), "name: a\nversion: 0.1\n").unwrap();
        std::fs::write(tmp.join("a/src/Lib.hs"), "module Lib where\n").unwrap();
        let m = parse_ghc_output(&tmp, "src/Lib.hs:1:1: error: boom\n");
        assert_eq!(
            m[0].file.as_deref(),
            Some(tmp.join("a/src/Lib.hs").as_path())
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn the_package_being_built_owns_a_shared_relative_path() {
        crate::register();
        let tmp = std::env::temp_dir().join(format!("ff-lang19b-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        for p in ["a", "b"] {
            std::fs::create_dir_all(tmp.join(p).join("src")).unwrap();
            std::fs::write(
                tmp.join(p).join(format!("{p}.cabal")),
                format!("name: {p}\nversion: 0.1\n"),
            )
            .unwrap();
            std::fs::write(tmp.join(p).join("src/Lib.hs"), "module Lib where\n").unwrap();
        }
        std::fs::write(tmp.join("cabal.project"), "packages: a b\n").unwrap();
        let out = "Building library for a-0.1..\nsrc/Lib.hs:1:1: error: x\nBuilding library for b-0.1..\nsrc/Lib.hs:2:1: error: y\n";
        let m = parse_ghc_output(&tmp, out);
        assert_eq!(
            m[0].file.as_deref(),
            Some(tmp.join("a/src/Lib.hs").as_path())
        );
        assert_eq!(
            m[1].file.as_deref(),
            Some(tmp.join("b/src/Lib.hs").as_path())
        );
        assert_eq!(
            package_of_progress("Preprocessing executable 'x-y' for my-pkg-1.2.3.."),
            Some("my-pkg".into())
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn a_ghc_9_error_with_its_code() {
        crate::register();
        let out = "src/Main.hs:7:5: error: [GHC-88464]\n    Variable not in scope: foo :: Int\n    |\n  7 |     foo\n    |     ^^^\n\nsrc/Main.hs:9:1: warning: [GHC-38417] [-Wmissing-signatures]\n    Top-level binding with no type signature: bar :: Int\n  |\n9 | bar = 1\n  | ^^^\n\nError: [Cabal-7125]\nFailed to build exe:x.\n";
        let m = parse_ghc_output(Path::new("/p"), out);
        assert_eq!(m.len(), 3, "{m:?}");
        assert_eq!(
            (m[0].level.as_str(), m[0].line, m[0].column),
            ("error", 7, 5)
        );
        assert_eq!(m[0].file.as_deref(), Some(Path::new("/p/src/Main.hs")));
        assert!(
            m[0].text.contains("Variable not in scope: foo") && m[0].text.contains("GHC-88464"),
            "{}",
            m[0].text
        );
        assert!(m[0].detail.contains("^^^"));
        assert_eq!((m[1].level.as_str(), m[1].line), ("warning", 9));
        assert!(
            m[1].text
                .contains("Top-level binding with no type signature")
        );
        assert!(m[1].text.contains("-Wmissing-signatures"));
        assert_eq!(m[2].level, "error");
    }

    #[test]
    fn a_ghc_8_error_with_the_text_on_the_header_line() {
        crate::register();
        let out = "Main.hs:3:9: error:\n    • Couldn't match expected type ‘Int’ with actual type ‘[Char]’\n    • In the expression: \"a\"\n      In an equation for ‘x’: x = \"a\"\n  |\n3 | x = \"a\"\n  |     ^^^\n";
        let m = parse_ghc_output(Path::new("."), out);
        assert_eq!(m.len(), 1);
        assert!(
            m[0].text.contains("Couldn't match expected type"),
            "{}",
            m[0].text
        );
        assert!(m[0].detail.contains("In an equation"));
        let old = parse_ghc_output(
            Path::new("."),
            "Foo.hs:12:1: error: parse error on input ‘where’\n",
        );
        assert_eq!(
            (old[0].line, old[0].column, old[0].text.as_str()),
            (12, 1, "parse error on input ‘where’")
        );
    }

    #[test]
    fn positions_ranges_and_windows_paths() {
        crate::register();
        assert_eq!(
            split_header("a/B.hs:(7,5)-(8,9): error: [GHC-1]").map(|h| (h.1, h.2)),
            Some((7, 5))
        );
        assert_eq!(
            split_header("a/B.hs:7:5-9: warning: [GHC-2]").map(|h| (h.1, h.2, h.3)),
            Some((7, 5, "warning".to_string()))
        );
        let w = split_header("C:\\proj\\src\\Main.hs:4:1: error: [GHC-3]").unwrap();
        assert_eq!((w.0.as_str(), w.1), ("C:\\proj\\src\\Main.hs", 4));
        assert!(split_header("[1 of 2] Compiling Main ( Main.hs, Main.o )").is_none());
        assert!(split_header("Linking dist/x ...").is_none());
    }

    #[test]
    fn cabal_errors_without_a_file_are_messages() {
        crate::register();
        let out = "Error: [Cabal-7107]\nCould not resolve dependencies:\n[__0] unknown package: foo (dependency of x)\n";
        let m = parse_ghc_output(Path::new("."), out);
        assert_eq!(m[0].text, "[Cabal-7107]");
        assert!(m[0].file.is_none());
    }

    const CABAL: &str = "cabal-version:      2.4\nname:               demo\nversion:            0.1.0.0\n\ncommon warnings\n    ghc-options: -Wall\n\nlibrary\n    import:           warnings\n    exposed-modules:  Demo\n    build-depends:    base >=4 && <5\n    hs-source-dirs:   src\n\nexecutable demo-app\n    main-is:          Main.hs\n    hs-source-dirs:   app\n    build-depends:\n        base,\n        demo\n\ntest-suite spec\n    type: exitcode-stdio-1.0\n    main-is: Spec.hs\n    hs-source-dirs: test\n    build-depends: base, hspec >=2.7, QuickCheck\n\nbenchmark bench\n    type: exitcode-stdio-1.0\n    main-is: Bench.hs\n    build-depends: base, criterion\n";

    #[test]
    fn cabal_targets_are_discovered() {
        crate::register();
        let p = parse_cabal(CABAL);
        assert_eq!((p.name.as_str(), p.version.as_str()), ("demo", "0.1.0.0"));
        let t: Vec<String> = p.components.iter().map(|c| c.target()).collect();
        assert_eq!(t, ["lib:demo", "exe:demo-app", "test:spec", "bench:bench"]);
        assert_eq!(p.components[1].depends, ["base", "demo"]);
        assert_eq!(p.components[1].main_is, "Main.hs");
        assert_eq!(p.components[2].framework(), Some("hspec"));
        assert_eq!(p.components[0].source_dirs, ["src"]);
    }

    #[test]
    fn projects_are_detected_by_their_files() {
        crate::register();
        let dir = std::env::temp_dir().join(format!("rs-hs-proj-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (sub, file, text, expect) in [
            ("cabal", "x.cabal", "name: x\n", true),
            ("proj", "cabal.project", "packages: .\n", true),
            ("stack", "stack.yaml", "resolver: lts-22.0\n", true),
            (
                "hpack",
                "package.yaml",
                "name: y\nexecutables:\n  y:\n    main: Main.hs\n",
                true,
            ),
            ("npm", "package.yaml", "name: z\n", true),
            ("none", "main.hs", "", false),
        ] {
            let d = dir.join(sub);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(file), text).unwrap();
            assert_eq!(Haskell.is_project(&d), expect, "{sub}");
        }
        std::fs::write(dir.join("npm").join("package.json"), "{}").unwrap();
        assert!(!Haskell.is_project(&dir.join("npm")));
        assert_eq!(build_tool(&dir.join("cabal")), BuildTool::Cabal);
        assert_eq!(build_tool(&dir.join("stack")), BuildTool::Stack);
        assert_eq!(build_tool(&dir.join("hpack")), BuildTool::Stack);
        assert_eq!(build_tool(&dir.join("none")), BuildTool::Ghc);
        let (_, p) = hpack_package(&dir.join("hpack")).unwrap();
        assert_eq!(p.components[0].target(), "exe:y");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn file_types_and_language_ids() {
        crate::register();
        let l = Haskell;
        for f in ["A.hs", "A.lhs", "A.hsc", "A.hs-boot", "x.cabal"] {
            assert!(l.owns(Path::new(f)), "{f}");
        }
        assert!(!l.owns(Path::new("stack.yaml")));
        assert_eq!(l.lsp_language_id(Path::new("x.cabal")), "cabal");
        assert_eq!(l.lsp_language_id(Path::new("A.lhs")), "literate haskell");
        assert_eq!(l.lsp_language_id(Path::new("A.hs")), "haskell");
        assert_eq!(l.highlighting_of(Path::new("A.hs")), CodeLanguage::Haskell);
        assert_eq!(l.comments().line, "--");
    }

    #[test]
    fn package_names_follow_cabal() {
        crate::register();
        assert_eq!(package_ident("My App_2"), "my-app-2");
        assert_eq!(package_ident("3d"), "p3d");
        assert_eq!(package_ident("--"), "app");
    }

    #[test]
    fn hls_options_json() {
        crate::register();
        let c = hls_config(&HaskellSettings {
            formatter: "fourmolu".into(),
            ..HaskellSettings::default()
        });
        assert_eq!(c["formattingProvider"], "fourmolu");
        assert_eq!(c["maxCompletions"], 40);
        assert_eq!(c["plugin"]["hlint"]["globalOn"], true);
        assert!(
            hls_config(&HaskellSettings::default())
                .get("formattingProvider")
                .is_none()
        );
        let s = Hls.settings();
        assert_eq!(s.section, "haskell");
        assert!(s.initialization_options["haskell"]["plugin"].is_object());
    }

    #[test]
    fn hls_failures_are_explained() {
        crate::register();
        assert!(explain_hls_failure("haskell-language-server-wrapper: Cannot find any haskell-language-server exe, looked for: [haskell-language-server-9.12.1]").is_some_and(|s| s.contains("ghcup install hls")));
        assert!(explain_hls_failure("something else").is_none());
    }

    #[test]
    fn versions_are_read() {
        crate::register();
        assert_eq!(
            version_number("The Glorious Glasgow Haskell Compilation System, version 9.6.7")
                .as_deref(),
            Some("9.6.7")
        );
    }

    #[test]
    fn the_snippets_are_valid_json_with_the_common_prefixes() {
        crate::register();
        let v: Value = serde_json::from_str(SNIPPETS).unwrap();
        let prefixes: Vec<&str> = v
            .as_object()
            .unwrap()
            .values()
            .filter_map(|s| s["prefix"].as_str())
            .collect();
        for p in [
            "module", "main", "data", "newtype", "class", "instance", "case", "do", "where",
            "impq", "lang", "sig",
        ] {
            assert!(prefixes.contains(&p), "{p}");
        }
    }

    #[test]
    fn words_split_with_quotes() {
        crate::register();
        assert_eq!(split_words("a \"b c\" d"), ["a", "b c", "d"]);
    }
}
