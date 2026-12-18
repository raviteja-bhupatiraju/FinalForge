//! OCaml as a language of Final Forge: native code with `ocamlopt`, built by dune.
//!
//! * `.ml`, `.mli`, `.mll` (ocamllex), `.mly` (menhir) and `.mld` (odoc) sources, and dune's files (`dune`,
//!   `dune-project`, `dune-workspace`, `*.opam`).  A project is a folder with a `dune-project`, a `*.opam`
//!   file, a `dune-workspace`, a local opam switch (`_opam/`) or a Makefile with `.ml` files
//!   ([`Ocaml::is_project`]);
//! * F9 / Ctrl+F9: `dune build`, then the first executable of the project's `dune` files runs
//!   ([`ocaml_dune`](super::ocaml_dune) reads the stanzas); compiler messages are read into Messages and
//!   Problems with their line and column ([`ocaml_diag`](super::ocaml_diag));
//! * `ocamllsp` (ocaml-lsp-server, built on Merlin) as the language server: completion, hover with types,
//!   definitions, references, rename, code actions (destruct, construct, add missing cases, ...), code lenses,
//!   inlay hints, semantic tokens, formatting with ocamlformat ([`Ocamllsp::settings`]);
//! * dune's tests in the Test Explorer ([`ocaml_tests`](super::ocaml_tests)), native debugging with lldb or gdb
//!   (OCaml emits DWARF);
//! * the opam switch: every tool is looked for in the project's `_opam/bin`, then in the PATH of
//!   `opam env` (which is what `eval $(opam env)` sets in a shell), then in the usual folders, and every
//!   command the IDE starts gets the switch's environment ([`tool_env`]).
//!
//! Without a switch active in the environment the IDE uses opam's current switch; the setting
//! Tools > Options > OCaml > Switch picks another.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ccl::extra::CodeLanguage;
use serde_json::json;

use super::ocaml_diag::{Diag, DiagParser};
use super::ocaml_dune as dune;
use super::{
    BuildCallback, Comments, Language, LanguageServer, ProjectTemplate, ToolPaths, Toolchain,
};
use crate::designer::build::{BuildStep, Job, LineKind};

pub const ID: &str = "ocaml";

/// OCaml.
pub struct Ocaml;

// ---- settings ----------------------------------------------------------------------

/// The settings of the OCaml page of Tools > Options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OcamlSettings {
    /// The opam switch to use (a name or a folder); empty: opam's current one (or the project's `_opam`).
    pub switch: String,
    /// Type signatures above top-level values (ocamllsp's `codelens`).
    pub codelens: bool,
    /// The type of the expression under the mouse can be expanded (`extendedHover`).
    pub extended_hover: bool,
    /// Types of let-bound names and of function parameters in the text.
    pub inlay_hints: bool,
    /// dune's errors for the `dune` files, as Problems.
    pub dune_diagnostics: bool,
    /// The documentation of OCaml's keywords on hover.
    pub syntax_documentation: bool,
    /// Extra `dune build` arguments (`--profile release`, `-j 4`).
    pub build_args: String,
    /// How F9 / Run builds and runs a program: native (default), bytecode or interpreted ([`super::ocaml_modes`]).
    pub run_mode: super::ocaml_modes::RunMode,
}

impl Default for OcamlSettings {
    fn default() -> Self {
        OcamlSettings {
            switch: String::new(),
            codelens: true,
            extended_hover: true,
            inlay_hints: true,
            dune_diagnostics: true,
            syntax_documentation: true,
            build_args: String::new(),
            run_mode: Default::default(),
        }
    }
}

static SETTINGS: Mutex<Option<OcamlSettings>> = Mutex::new(None);

pub fn settings() -> OcamlSettings {
    SETTINGS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

pub fn set_settings(s: OcamlSettings) {
    *SETTINGS.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
    *ENV_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

// ---- file kinds ----------------------------------------------------------------------

/// The extensions of OCaml sources.
pub const EXTENSIONS: &[&str] = &["ml", "mli", "mll", "mly", "mld"];

/// Whether `path` is an OCaml source (`.ml`, `.mli`, `.mll`, `.mly`, `.mld`).
pub fn is_ocaml_source(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// `dune`, `dune-project`, `dune-workspace` or an opam file: what the LSP calls its language id.
pub fn dune_file_kind(path: &Path) -> Option<&'static str> {
    let name = path.file_name()?.to_str()?;
    match name {
        "dune" | "dune.inc" => Some("dune"),
        "dune-project" => Some("dune-project"),
        "dune-workspace" => Some("dune-workspace"),
        n if n.starts_with("dune-workspace.") => Some("dune-workspace"),
        n if n.ends_with(".opam")
            || n.ends_with(".opam.locked")
            || n.ends_with(".opam.template")
            || n == "opam" =>
        {
            Some("opam")
        }
        _ => None,
    }
}

/// The LSP `languageId` of a file (ocamllsp's: `ocaml`, `ocaml.interface`, `ocaml.ocamllex`, `ocaml.menhir`, `dune`).
pub fn language_id_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("mli") => "ocaml.interface",
        Some("mll") => "ocaml.ocamllex",
        Some("mly") => "ocaml.menhir",
        Some("mld") => "ocaml.mld",
        Some("ml") => "ocaml",
        _ => dune_file_kind(path).unwrap_or("ocaml"),
    }
}

/// The name a `let` line defines: `let rec fact n = ...` is `fact`, `let (+++) a b` is `+++`; `None` for `let () =` and the likes.
pub fn let_name(line: &str) -> Option<String> {
    let t = line.trim_start().strip_prefix("let ")?.trim_start();
    let t = t.strip_prefix("rec ").unwrap_or(t).trim_start();
    if let Some(r) = t.strip_prefix('(') {
        let op: String = r.chars().take_while(|c| *c != ')').collect();
        return (!op.trim().is_empty()).then(|| format!("( {} )", op.trim()));
    }
    let name: String = t
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '\'')
        .collect();
    (!name.is_empty() && name != "_" && !name.starts_with(|c: char| c.is_uppercase()))
        .then_some(name)
}

/// Whether an interface text declares value `name` (`val name :`).
pub fn mli_declares(mli: &str, name: &str) -> bool {
    mli.lines().any(|l| {
        l.trim_start().strip_prefix("val ").is_some_and(|r| {
            r.trim_start()
                .strip_prefix(name)
                .is_some_and(|rest| rest.trim_start().starts_with(':'))
        })
    })
}

/// ocamlformat's profiles (`.ocamlformat`).
pub const FORMAT_PROFILES: &[&str] = &[
    "default",
    "conventional",
    "ocamlformat",
    "janestreet",
    "sparse",
    "compact",
];

/// The text of a `.ocamlformat`: the profile, and the version of ocamlformat that formats (it refuses a different one).
pub fn ocamlformat_text(profile: &str, version: Option<&str>) -> String {
    let mut t = format!("profile = {profile}\n");
    if let Some(v) = version
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_digit() || c == '.'))
    {
        t.push_str(&format!("version = {v}\n"));
    }
    t
}

/// Whether `file` is in a dune project (a `dune-project` above it).
pub fn is_dune_project(file: &Path) -> bool {
    file.ancestors()
        .skip(1)
        .any(|d| d.join("dune-project").is_file())
}

/// The other file of an implementation/interface pair: `a.ml` <-> `a.mli`, `a.mly`/`a.mll` -> `a.ml`.
pub fn counterpart(path: &Path) -> Option<PathBuf> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let other = match ext.as_str() {
        "ml" => "mli",
        "mli" => "ml",
        _ => return None,
    };
    Some(path.with_extension(other))
}

// ---- opam and the switch ------------------------------------------------------------------

fn home_bin() -> Vec<PathBuf> {
    super::home_dir()
        .map(|h| vec![h.join(".local").join("bin"), h.join("bin")])
        .unwrap_or_default()
}

/// opam: the configured path, the `PATH`, `~/.local/bin` (where Install OCaml puts it) and the Windows installers' folders.
pub fn find_opam(configured: &str) -> Option<PathBuf> {
    let mut dirs = home_bin();
    dirs.push(PathBuf::from("/usr/local/bin"));
    if let Some(l) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        dirs.push(PathBuf::from(&l).join("Programs").join("opam").join("bin"));
        // winget's alias folder and its package folders (an "already installed" opam may have no alias on the PATH yet).
        let winget = PathBuf::from(&l).join("Microsoft").join("WinGet");
        dirs.push(winget.join("Links"));
        for e in std::fs::read_dir(winget.join("Packages"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if e.file_name().to_string_lossy().starts_with("OCaml.opam") {
                dirs.push(e.path());
            }
        }
    }
    super::locate_program(configured, "opam", &dirs)
}

/// opam's root: `$OPAMROOT`, else `~/.opam`; on Windows opam 2.2 and newer keep it in `%LOCALAPPDATA%\opam`.
pub fn opam_root() -> Option<PathBuf> {
    std::env::var_os("OPAMROOT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            let home = super::home_dir().map(|h| h.join(".opam"));
            let local = cfg!(windows)
                .then(|| {
                    std::env::var_os("LOCALAPPDATA")
                        .filter(|v| !v.is_empty())
                        .map(|l| PathBuf::from(l).join("opam"))
                })
                .flatten();
            match local {
                Some(l)
                    if l.join("config").is_file()
                        || !home.as_ref().is_some_and(|h| h.join("config").is_file()) =>
                {
                    Some(l)
                }
                _ => home,
            }
        })
}

/// The folder with a local switch (`_opam/`) at or above `dir`.
pub fn local_switch_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|d| d.join("_opam").is_dir())
        .map(Path::to_path_buf)
}

/// The name of opam's current switch, from `$OPAMSWITCH` or the root's `config` (`switch: "default"`).
pub fn current_switch_name() -> Option<String> {
    if let Some(s) = std::env::var("OPAMSWITCH").ok().filter(|s| !s.is_empty()) {
        return Some(s);
    }
    let text = std::fs::read_to_string(opam_root()?.join("config")).ok()?;
    text.lines()
        .find_map(|l| {
            l.strip_prefix("switch:")
                .map(|v| v.trim().trim_matches('"').to_string())
        })
        .filter(|s| !s.is_empty())
}

/// The variables of `opam env --sexp` as `(name, value)`: `((PATH "/x/bin:/usr/bin") ...)`; the older three-element
/// form `(PATH "=" "...")` is read too.
pub fn parse_opam_env(text: &str) -> Vec<(String, String)> {
    let all = dune::parse(text);
    let items: &[dune::Sexp] = match all.first() {
        Some(dune::Sexp::List(l)) => l,
        _ => return Vec::new(),
    };
    items
        .iter()
        .filter_map(|i| {
            let l = i.list()?;
            if l.len() < 2 {
                return None;
            }
            Some((
                l.first()?.text()?.to_string(),
                l.last()?.text()?.to_string(),
            ))
        })
        .collect()
}

type EnvEntry = (Instant, Vec<(String, String)>);
static ENV_CACHE: Mutex<Option<HashMap<PathBuf, EnvEntry>>> = Mutex::new(None);

/// The environment `opam env` sets for the project in `dir` (empty without opam or a switch).  An answer is reused
/// for twenty seconds.
pub fn opam_env(dir: &Path) -> Vec<(String, String)> {
    const FRESH: Duration = Duration::from_secs(20);
    {
        let cache = ENV_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = cache
            .as_ref()
            .and_then(|m| m.get(dir))
            .filter(|e| e.0.elapsed() < FRESH)
        {
            return e.1.clone();
        }
    }
    let env = run_opam_env(dir);
    ENV_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(dir.to_path_buf(), (Instant::now(), env.clone()));
    env
}

fn run_opam_env(dir: &Path) -> Vec<(String, String)> {
    let Some(opam) = find_opam("") else {
        return Vec::new();
    };
    let mut cmd = std::process::Command::new(opam);
    cmd.args(["env", "--sexp", "--set-switch"]);
    let chosen = settings().switch;
    if !chosen.trim().is_empty() {
        cmd.arg(format!("--switch={}", chosen.trim()));
    }
    cmd.current_dir(if dir.is_dir() { dir } else { Path::new(".") })
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    match cmd.output() {
        Ok(o) if o.status.success() => parse_opam_env(&String::from_utf8_lossy(&o.stdout)),
        _ => Vec::new(),
    }
}

/// The environment to start OCaml tools with in the project `dir`: opam's, and the switch's folders first on the
/// `PATH` even when `opam env` said nothing (no opam on the PATH, no current switch): dune finds `ocamlc` and the
/// rest by the `PATH`, and the dune the IDE found may be in a folder the IDE itself was not started with.
pub fn tool_env(dir: &Path) -> Vec<(String, String)> {
    let dirs: Vec<PathBuf> = tool_dirs(dir).into_iter().filter(|d| d.is_dir()).collect();
    with_path_first(opam_env(dir), &dirs)
}

/// `env` with `dirs` in front of its `PATH` (the process's when it has none), each once.
pub fn with_path_first(mut env: Vec<(String, String)>, dirs: &[PathBuf]) -> Vec<(String, String)> {
    if dirs.is_empty() {
        return env;
    }
    let at = env.iter().position(|(k, _)| k.eq_ignore_ascii_case("PATH"));
    let current = at
        .map(|i| env[i].1.clone().into())
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let mut all: Vec<PathBuf> = Vec::new();
    for d in dirs.iter().cloned().chain(std::env::split_paths(&current)) {
        if !all.contains(&d) {
            all.push(d);
        }
    }
    let Ok(joined) = std::env::join_paths(all) else {
        return env;
    };
    let value = joined.to_string_lossy().to_string();
    match at {
        Some(i) => env[i].1 = value,
        None => env.push(("PATH".to_string(), value)),
    }
    env
}

/// The folders to look for the switch's programs in, best first.
pub fn tool_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    // Restricted Mode: the folder's own `_opam` is not looked in (LANG-02).
    if !crate::workflow::trust::restricted()
        && let Some(r) = local_switch_root(dir)
    {
        dirs.push(r.join("_opam").join("bin"));
    }
    if let Some((_, path)) = opam_env(dir).into_iter().find(|(k, _)| k == "PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let (Some(root), Some(name)) = (opam_root(), current_switch_name()) {
        dirs.push(root.join(name).join("bin"));
    }
    dirs
}

/// Program `name` of the project `dir`'s switch: `configured` when set, else the switch's folders, else the `PATH`.
pub fn find_tool(name: &str, dir: &Path, configured: &str) -> Option<PathBuf> {
    if !configured.trim().is_empty() {
        return super::find_on_path(configured.trim());
    }
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    tool_dirs(dir)
        .iter()
        .map(|d| d.join(&exe))
        .find(|p| p.is_file())
        .or_else(|| super::find_on_path(name))
}

#[cfg(test)]
mod path_tests {
    use super::*;

    #[test]
    fn the_switch_folders_come_first_on_the_path_once() {
        let a = std::env::temp_dir().join("sw_a_bin");
        let b = std::env::temp_dir().join("sw_b_bin");
        let base = std::env::join_paths([b.clone(), PathBuf::from("/usr/bin")])
            .unwrap()
            .to_string_lossy()
            .to_string();
        let env = with_path_first(
            vec![
                ("PATH".into(), base),
                ("OPAM_SWITCH_PREFIX".into(), "x".into()),
            ],
            &[a.clone(), b.clone()],
        );
        let path = env.iter().find(|(k, _)| k == "PATH").unwrap().1.clone();
        let parts: Vec<PathBuf> = std::env::split_paths(&path).collect();
        assert_eq!(&parts[..2], [a, b.clone()]);
        assert_eq!(parts.iter().filter(|p| **p == b).count(), 1);
        assert!(env.iter().any(|(k, _)| k == "OPAM_SWITCH_PREFIX"));
        // No PATH from opam: the process's own follows the folders.
        let env = with_path_first(Vec::new(), std::slice::from_ref(&b));
        assert!(std::env::split_paths(&env[0].1).next() == Some(b));
    }
}

fn here() -> PathBuf {
    std::env::current_dir().unwrap_or_default()
}

/// The version number of `ocamlc -vnum` of the project's switch.
pub fn ocaml_version(dir: &Path) -> Option<String> {
    let exe = find_tool("ocamlc", dir, "")?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("-vnum")
        .envs(tool_env(dir))
        .stdin(std::process::Stdio::null());
    crate::workflow::hide_console(&mut cmd);
    let o = cmd.output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&o.stdout).trim().to_string()).filter(|v| !v.is_empty())
}

// ---- the toolchain: dune ----------------------------------------------------------------

/// dune, the build tool, for [`Language::toolchain`].
pub struct OcamlToolchain;

impl Toolchain for OcamlToolchain {
    fn program(&self) -> &'static str {
        "dune"
    }
    fn locate(&self, configured: &str) -> Option<PathBuf> {
        find_tool("dune", &here(), configured)
    }
    fn install_hint(&self) -> &'static str {
        if cfg!(windows) {
            "Install OCaml: Tools > Set Up Languages installs opam (winget install OCaml.opam), then opam install dune ocaml-lsp-server ocamlformat; or set the path of dune in Tools > Options > Languages."
        } else {
            "Install OCaml: Tools > Set Up Languages installs opam and an OCaml switch in your home folder (no administrator rights), or run opam install dune ocaml-lsp-server ocamlformat in your own switch; or set the path of dune in Tools > Options > Languages."
        }
    }
}

// ---- ocamllsp -------------------------------------------------------------------------------

/// `ocamllsp`, ocaml-lsp-server.
pub struct Ocamllsp;

/// `initializationOptions` and settings of ocamllsp.
pub fn lsp_options(s: &OcamlSettings) -> serde_json::Value {
    json!({
        "codelens": { "enable": s.codelens },
        "extendedHover": { "enable": s.extended_hover },
        "standardHover": { "enable": true },
        "duneDiagnostics": { "enable": s.dune_diagnostics },
        "syntaxDocumentation": { "enable": s.syntax_documentation },
        "inlayHints": {
            "hintPatternVariables": false,
            "hintLetBindings": s.inlay_hints,
            "hintFunctionParams": s.inlay_hints,
        },
        "merlinJumpCodeActions": { "enable": true },
    })
}

impl LanguageServer for Ocamllsp {
    fn name(&self) -> &'static str {
        "ocamllsp"
    }
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        self.command_for(paths, &here())
    }
    /// The server of the project `root`'s switch.  It starts `dune`, `ocamlformat` and `ocamlmerlin` from its
    /// environment: it is started with the switch's variables (`env K=V ocamllsp` on Unix, the program's registered environment on Windows).
    fn command_for(&self, paths: &ToolPaths, root: &Path) -> Option<(PathBuf, Vec<String>)> {
        let configured = paths.server.trim();
        let (program, mut extra): (PathBuf, Vec<String>) = if configured.is_empty() {
            (find_tool("ocamllsp", root, "")?, Vec::new())
        } else if let Some(p) = super::find_on_path(configured) {
            (p, Vec::new())
        } else {
            let mut words = super::split_words(configured).into_iter();
            (super::find_on_path(&words.next()?)?, words.collect())
        };
        let env = tool_env(root);
        if env.is_empty() {
            return Some((program, extra));
        }
        if cfg!(windows) {
            // The server's own environment (opam's variables, the chosen switch's folders first on `PATH`), as
            // for the builds: no `opam exec`, which would run in opam's current switch (LANG-11).
            crate::lsp::register_program_env(&program, env);
            return Some((program, extra));
        }
        let mut args: Vec<String> = env.into_iter().map(|(k, v)| format!("{k}={v}")).collect();
        args.push(program.to_string_lossy().to_string());
        args.append(&mut extra);
        Some((PathBuf::from("/usr/bin/env"), args))
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        let o = lsp_options(&settings());
        crate::lsp::ServerSettings {
            initialization_options: o.clone(),
            section: String::new(),
            configuration: o,
        }
    }
    fn push_configuration(&self) -> bool {
        true
    }
    fn needs_project(&self) -> bool {
        true
    }
    fn not_found(&self) -> (String, String) {
        ("OCaml: syntax only".into(), "ocamllsp was not found: OCaml files are highlighted only. Run opam install ocaml-lsp-server ocamlformat in the project's switch (Tools > OCaml > Install OCaml Tools does it), or set the path in Tools > Options > Languages.".into())
    }
}

// ---- the language ---------------------------------------------------------------------------

const BASE_TEMPLATES: &[ProjectTemplate] = &[
    ProjectTemplate {
        lang: ID,
        key: "ocaml_application",
        title: "OCaml: Application",
        description: "An empty main form (Form1, 480 x 360, centered) with its paired unit and the program that shows it. A dune project with a form designed in Final Forge (bin/unit1.rfm, bin/unit1.ml for the handlers, bin/main.ml listing the forms), using CCL through C stubs linked statically (no extra opam package). F9 builds the CCL runtime once, then dune build; needs OCaml with dune and a C compiler.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: ID,
        key: "ocaml_button_demo",
        title: "OCaml: Button and Event Demo",
        description: "The empty form plus button1 (Click me) and label1 (Ready); the OnClick handler is already written in bin/unit1.ml and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working at once. Needs OCaml with dune and a C compiler, like OCaml: Application.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: ID,
        key: "ocaml_skia_gallery",
        title: "OCaml: Skia / Material Gallery",
        description: "The full control set in a form designed here (bin/unit1.rfm): a Material app bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls, with handlers written in OCaml (bin/unit1.ml). It runs in a Skia window (Run target: Windows, Skia window). Needs OCaml with dune, a C compiler and Rust (CCL's library is built with Skia for the project once). No Android target: OCaml has no maintained Android toolchain.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: ID,
        key: "ocaml_console",
        title: "OCaml: Console Application",
        description: "A program without a window: hello world, its command-line arguments and an exit code. A dune project with a library (greeting), the executable bin/main.ml and a test. F9 runs dune build and the program; ocamllsp gives completion, types on hover, code lenses and the refactorings. Needs OCaml with dune (Tools > Set Up Languages installs opam, OCaml and dune in your home folder).",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: ID,
        key: "ocaml_library",
        title: "OCaml: Library",
        description: "A reusable library with one documented function, its interface (.mli) and a test. A dune project with a public library that other projects depend on, and a test that dune test (or the Test Explorer) runs.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: ID,
        key: "ocaml_shared_library",
        title: "OCaml: Shared Library (C ABI)",
        description: "A dune project built as a C shared library (lib<name>.so on Linux, <name>.dll on Windows) that C, C++, Rust or Python can call. OCaml functions registered with Callback.register, C stubs that export them and start the runtime (caml_startup), linked by (modes shared_object): add, fib, an Adler-32 checksum, word count, stats into a C struct, an opaque counter handle and a string returned with an explicit free. Includes the C header, C and Python (ctypes) examples, an ABI test, build.sh and build.ps1, and a README that states the limits (one thread, runtime start). Needs OCaml with dune and gcc.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: ID,
        key: "ocaml_tests",
        title: "OCaml: Unit Test Project",
        description: "A project made of tests: several test executables with a tiny assertion helper, no library needed. Run it with dune test or the Test Explorer.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: ID,
        key: "ocaml_alcotest",
        title: "OCaml: dune Project with Alcotest",
        description: "A library and an Alcotest suite (test groups and cases, listed one by one in the Test Explorer). Needs opam install alcotest.",
        runs: false,
        form: false,
    },
];

/// Every template: the project templates and the samples.
fn all_templates() -> &'static [ProjectTemplate] {
    static ALL: std::sync::OnceLock<Vec<ProjectTemplate>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        BASE_TEMPLATES
            .iter()
            .copied()
            .chain(super::samples::templates(
                "OCaml",
                super::ocaml_samples::SAMPLES,
            ))
            .collect()
    })
}

impl Language for Ocaml {
    fn debug_program(&self, dir: &Path) -> Option<PathBuf> {
        program_of(dir).filter(|p| p.is_file())
    }
    fn switch_command(&self, path: &Path) -> Option<&'static str> {
        is_ocaml_source(path).then_some(crate::designer::ide::features::ocaml::SWITCH)
    }
    fn lens_is_action(&self, path: &Path, _title: &str) -> bool {
        is_ocaml_source(path) && path.extension().is_some_and(|e| e == "ml")
    }
    fn tool_dirs(&self) -> Vec<PathBuf> {
        install_dirs()
    }
    fn command_env(&self, program: &Path, dir: &Path) -> Vec<(String, String)> {
        if program.file_stem().is_some_and(|n| n == "dune") {
            tool_env(dir)
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect()
        } else {
            Vec::new()
        }
    }
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "opam" => find_opam("").is_some(),
            "ocaml" => OcamlToolchain.locate(&paths.toolchain).is_some(),
            "ocaml-lsp" => Ocamllsp.command(paths).is_some(),
            "ocaml-tools" => ["utop", "odoc", "menhir"]
                .iter()
                .all(|t| find_tool(t, &std::env::current_dir().unwrap_or_default(), "").is_some()),
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        ID
    }
    fn name(&self) -> &'static str {
        "OCaml"
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        crate::model::symbols::frontend("ocaml")
    }
    fn extensions(&self) -> &'static [&'static str] {
        EXTENSIONS
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &["dune-project", "*.opam", "dune-workspace"]
    }
    /// A `dune-project`, an opam file, a `dune-workspace`, a local switch, or a Makefile beside `.ml` files.
    fn is_project(&self, dir: &Path) -> bool {
        if dir.join("dune-project").is_file()
            || dir.join("dune-workspace").is_file()
            || dir.join("_opam").is_dir()
        {
            return true;
        }
        let entries: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        if entries.iter().any(|n| n.ends_with(".opam") && n.len() > 5) {
            return true;
        }
        let makefile = entries.iter().any(|n| {
            matches!(
                n.as_str(),
                "Makefile" | "makefile" | "GNUmakefile" | "OCamlMakefile"
            )
        });
        makefile
            && entries
                .iter()
                .any(|n| n.ends_with(".ml") || n.ends_with(".mli"))
    }
    fn comments(&self) -> Comments {
        // OCaml has block comments only (and they nest): toggling a line wraps it.
        Comments {
            line: "(*",
            block: Some(("(*", "*)")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::OCaml
    }
    fn highlighting_of(&self, path: &Path) -> CodeLanguage {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("mli") => CodeLanguage::OCamlInterface,
            Some("ml" | "mll" | "mly") => CodeLanguage::OCaml,
            _ => CodeLanguage::None,
        }
    }
    fn lsp_language_id(&self, path: &Path) -> &'static str {
        language_id_of(path)
    }
    fn owns(&self, path: &Path) -> bool {
        is_ocaml_source(path) || dune_file_kind(path).is_some()
    }
    /// Dune's and opam's files have lexers of their own (no grammar).
    fn custom_highlighter(
        &self,
        path: &Path,
    ) -> Option<Box<dyn ccl::extra::codeedit::Highlighter>> {
        super::ocaml_dune_highlight::highlighter_for(path)
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&OcamlToolchain)
    }
    fn build_command_line(&self, profile: &str) -> String {
        let mut line = String::from("dune build");
        if is_release(profile) {
            line.push_str(" --profile release");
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
        // A form program's `bin/dune` still exactly as the old template wrote it gets the byte mode (before the mode is
        // chosen, so this build already runs as bytecode); a changed one stays, and the output says how (`auto_hint`).
        let upgraded = super::ocaml_forms::uses_ccl(dir)
            && super::ocaml_forms::upgrade_bin_dune(dir).unwrap_or(false);
        let wanted = settings().run_mode;
        let (mut steps, exe) = match super::ocaml_modes::effective(dir, wanted, release) {
            Ok(mode) if mode != super::ocaml_modes::RunMode::Native => {
                match super::ocaml_modes::steps(dir, mode, program) {
                    Some((steps, launcher)) => (steps, Some(launcher)),
                    None => build_steps(dir, program, release),
                }
            }
            Ok(_) => build_steps(dir, program, release),
            Err(why) => {
                let (mut steps, exe) = build_steps(dir, program, release);
                steps.insert(0, super::ocaml_modes::note_step(why));
                (steps, exe)
            }
        };
        if upgraded {
            steps.insert(0, super::ocaml_modes::note_step(format!(
                "Added (modes byte exe) to {}: Debug runs of this form program start as bytecode.",
                dir.join("bin").join("dune").display()
            )));
        }
        if let Some(hint) = super::ocaml_modes::auto_hint(dir, wanted, release) {
            steps.insert(0, super::ocaml_modes::note_step(hint));
        }
        Some(crate::designer::build::start_steps(steps, exe, on_event))
    }
    fn templates(&self) -> &'static [ProjectTemplate] {
        all_templates()
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        if let Some(s) = super::samples::find(super::ocaml_samples::SAMPLES, key) {
            return super::samples::create(s, dir);
        }
        match key {
            "ocaml_application" => return super::ocaml_forms::create_application(dir),
            "ocaml_button_demo" => return super::ocaml_forms::create_button_demo(dir),
            "ocaml_skia_gallery" => return super::ocaml_forms::create_skia_gallery(dir),
            _ => {}
        }
        super::ocaml_project::create(key, dir)
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&Ocamllsp)
    }
    fn tests(&self) -> Option<&'static dyn super::testing::TestSupport> {
        Some(&super::ocaml_tests::OcamlTests)
    }
    fn debug(&self) -> Option<&'static dyn super::debug::DebugSupport> {
        Some(&OcamlDebug)
    }
    fn form_units(&self) -> Option<&dyn super::FormUnits> {
        Some(&super::ocaml_forms::OcamlUnits)
    }
}

fn is_release(profile: &str) -> bool {
    profile.to_ascii_lowercase().contains("release")
}

// ---- building -------------------------------------------------------------------------------

/// The program a build of the project in `dir` makes: the first executable (`bin/` first).
pub fn program_of(dir: &Path) -> Option<PathBuf> {
    let stanzas = dune::project_stanzas(dir);
    let (s, name) = dune::main_executable(&stanzas)?;
    Some(dir.join(s.exe_path(name)))
}

/// `dune build` (and the settings' extra arguments) as steps, and the program it makes.
pub fn build_steps(
    dir: &Path,
    dune_exe: &Path,
    release: bool,
) -> (Vec<BuildStep>, Option<PathBuf>) {
    let mut args: Vec<String> = vec!["build".into()];
    if release {
        args.extend(["--profile".to_string(), "release".into()]);
    }
    args.extend(super::split_words(&settings().build_args));
    // A project with forms builds the CCL runtime (cached) and points ccl/dune at it first.
    let mut steps = super::ocaml_forms::runtime_steps(dir).unwrap_or_default();
    steps.push(dune_step(dune_exe, &args, dir, "error"));
    // Windows: a form program loads ccl.dll from its own folder, so the DLL goes beside the program after the build.
    steps.extend(super::ocaml_forms::after_build_steps(dir));
    (steps, program_of(dir))
}

/// A dune (or ocamlfind) command as a build step: the compiler's messages ([`DiagParser`]) become messages, the rest
/// status lines.  The compiler's byte columns become the editor's character columns.
pub fn dune_step(program: &Path, args: &[String], dir: &Path, _level: &'static str) -> BuildStep {
    let parser = Mutex::new(DiagParser::new(dir));
    let columns = Mutex::new(super::ByteColumns::new());
    BuildStep::Run {
        program: program.to_path_buf(),
        args: args.to_vec(),
        dir: dir.to_path_buf(),
        // The dune that runs is in the switch whose compiler it needs.
        env: with_path_first(
            tool_env(dir),
            &program
                .parent()
                .filter(|p| p.is_dir())
                .map(|p| vec![p.to_path_buf()])
                .unwrap_or_default(),
        ),
        read: Box::new(move |_, line| {
            if line.is_empty() {
                // The end of the output: a message still held for its next line.
                let held = parser.lock().unwrap_or_else(|e| e.into_inner()).finish();
                return match held {
                    Some(mut m) => {
                        columns
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .fix(&mut m);
                        LineKind::Message(m)
                    }
                    None => LineKind::Skip,
                };
            }
            let plain = String::from_utf8_lossy(&super::strip_ansi(line.as_bytes())).to_string();
            let d = parser
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .feed(&plain);
            match d {
                Diag::Message(mut m) => {
                    columns
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .fix(&mut m);
                    LineKind::Message(m)
                }
                Diag::More(t) => LineKind::Status(t),
                Diag::Other => match super::ocaml_diag::parse_tool_error(&plain) {
                    Some(m) => LineKind::Message(m),
                    None => LineKind::Status(plain.trim_start().to_string()),
                },
            }
        }),
        on_line: None,
    }
}

/// The steps that build one loose file with ocamlfind and run nothing: `ocamlfind ocamlopt -package <pkgs> -linkpkg file.ml -o out`.
pub fn single_file_args(file: &Path, out: &Path, packages: &[String]) -> Vec<String> {
    single_file_args_with("ocamlopt", file, out, packages)
}

/// [`single_file_args`] with another compiler (`ocamlc` makes bytecode).
pub fn single_file_args_with(
    compiler: &str,
    file: &Path,
    out: &Path,
    packages: &[String],
) -> Vec<String> {
    let mut args = vec!["ocamlfind".to_string(), compiler.to_string(), "-g".into()];
    if !packages.is_empty() {
        args.extend([
            "-package".to_string(),
            packages.join(","),
            "-linkpkg".into(),
        ]);
    }
    args.push(
        file.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
    );
    args.extend(["-o".to_string(), out.to_string_lossy().to_string()]);
    args
}

/// `#require "a,b";;` / `open Lwt` hints: the findlib packages a loose file names with `(* packages: a b *)`.
pub fn packages_comment(text: &str) -> Vec<String> {
    text.lines()
        .take(10)
        .find_map(|l| {
            l.trim().strip_prefix("(* packages:").map(|r| {
                r.trim()
                    .trim_end_matches("*)")
                    .split_whitespace()
                    .map(str::to_string)
                    .collect()
            })
        })
        .unwrap_or_default()
}

// ---- debugging --------------------------------------------------------------------------------

/// Native debugging: OCaml's native code carries DWARF (`ocamlopt -g`, which dune's dev profile passes).
pub struct OcamlDebug;

impl super::debug::DebugSupport for OcamlDebug {
    fn adapters(&self) -> Vec<crate::debug::AdapterKind> {
        super::debug::default_adapters()
    }
    /// OCaml's runtime reports exceptions through `caml_raise_exn` and `caml_raise`.
    fn panic_functions(&self) -> &'static [&'static str] {
        &["caml_raise_exn", "caml_raise"]
    }
    /// Frames are `camlDune__exe__Main$fun_123` or `camlStdlib__List$map_456`: shown as `Main.fun` / `List.map`.
    fn frame_name(&self, name: &str) -> String {
        demangle(name)
    }
    /// Debugging needs native code (DWARF): the bytecode and interpreted run modes do not apply.
    fn debug_build(
        &self,
        dir: &Path,
        program: &Path,
        on_event: BuildCallback,
    ) -> Result<Job, BuildCallback> {
        let (steps, exe) = build_steps(dir, program, false);
        Ok(crate::designer::build::start_steps(steps, exe, on_event))
    }
}

/// `camlDune__exe__Main$f_123` -> `Main.f`, `camlStdlib__List$map_456` -> `List.map`, `camlFoo$entry` -> `Foo.entry`.
pub fn demangle(name: &str) -> String {
    let Some(rest) = name.strip_prefix("caml") else {
        return name.to_string();
    };
    let Some((module, func)) = rest.split_once('$') else {
        return name.to_string();
    };
    // The module path is `A__B__C`: the last part names the module.
    let module = module.rsplit("__").next().unwrap_or(module);
    let func = match func.rsplit_once('_') {
        Some((f, n)) if !f.is_empty() && n.chars().all(|c| c.is_ascii_digit()) => f,
        _ => func,
    };
    format!("{module}.{func}")
}

/// The folders the tools Install OCaml makes live in.
pub fn install_dirs() -> Vec<PathBuf> {
    let mut dirs = home_bin();
    dirs.extend(opam_dirs(
        opam_root().as_deref(),
        current_switch_name().as_deref(),
        std::env::var_os("LOCALAPPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .as_deref(),
    ));
    dirs
}

/// Where opam's programs are, wherever the running process' `PATH` and opam's `config` are (a fresh Windows install has neither):
/// winget's opam (`%LOCALAPPDATA%\Programs\opam\bin`), the current switch's `bin` and the `default` switch's `bin`, which
/// Install OCaml creates.
pub fn opam_dirs(
    root: Option<&Path>,
    current_switch: Option<&str>,
    local_app_data: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(l) = local_app_data {
        dirs.push(l.join("Programs").join("opam").join("bin"));
    }
    if let Some(root) = root {
        for name in current_switch.into_iter().chain(Some("default")) {
            let bin = root.join(name).join("bin");
            if !dirs.contains(&bin) {
                dirs.push(bin);
            }
        }
    }
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opams_folders_are_found_without_the_path_or_a_config() {
        let dirs = opam_dirs(
            Some(Path::new("/h/.opam")),
            None,
            Some(Path::new("/h/AppData/Local")),
        );
        assert_eq!(
            dirs,
            [
                PathBuf::from("/h/AppData/Local/Programs/opam/bin"),
                PathBuf::from("/h/.opam/default/bin")
            ]
        );
        let dirs = opam_dirs(Some(Path::new("/h/.opam")), Some("5.2"), None);
        assert_eq!(
            dirs,
            [
                PathBuf::from("/h/.opam/5.2/bin"),
                PathBuf::from("/h/.opam/default/bin")
            ]
        );
        assert!(opam_dirs(None, Some("x"), None).is_empty());
    }

    fn layout(files: &[&str]) -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rs-ocaml-{}-{}",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            if f.ends_with('/') {
                continue;
            }
            std::fs::write(p, "").unwrap();
        }
        dir
    }

    #[test]
    fn projects_are_found_by_dune_opam_switch_and_makefile() {
        crate::register();
        for (files, yes) in [
            (&["dune-project"][..], true),
            (&["app.opam", "src/a.ml"][..], true),
            (&["dune-workspace"][..], true),
            (&["_opam/bin/ocaml"][..], true),
            (&["Makefile", "main.ml"][..], true),
            (&["Makefile", "main.c"][..], false),
            (&["main.ml"][..], false),
            (&[".opam"][..], false),
        ] {
            let d = layout(files);
            assert_eq!(Ocaml.is_project(&d), yes, "{files:?}");
        }
    }

    #[test]
    fn files_are_owned_with_their_language_ids() {
        crate::register();
        for (name, id) in [
            ("a.ml", "ocaml"),
            ("a.mli", "ocaml.interface"),
            ("lexer.mll", "ocaml.ocamllex"),
            ("parser.mly", "ocaml.menhir"),
            ("dune", "dune"),
            ("dune-project", "dune-project"),
            ("x.opam", "opam"),
        ] {
            assert!(Ocaml.owns(Path::new(name)), "{name}");
            assert_eq!(language_id_of(Path::new(name)), id, "{name}");
        }
        assert!(!Ocaml.owns(Path::new("a.hs")) && !Ocaml.owns(Path::new("Makefile")));
        assert_eq!(
            counterpart(Path::new("/p/a.ml")),
            Some(PathBuf::from("/p/a.mli"))
        );
        assert_eq!(
            counterpart(Path::new("/p/a.mli")),
            Some(PathBuf::from("/p/a.ml"))
        );
        assert_eq!(counterpart(Path::new("/p/a.mll")), None);
        assert_eq!(
            Ocaml.highlighting_of(Path::new("a.mli")),
            CodeLanguage::OCamlInterface
        );
        assert_eq!(Ocaml.highlighting_of(Path::new("dune")), CodeLanguage::None);
    }

    #[test]
    fn opam_env_is_read_from_the_sexp_forms() {
        crate::register();
        let new = "(\n  (\"OPAM_LAST_ENV\" \"/h/.opam/.last-env/env-1\")\n  (\"OPAMSWITCH\" \"default\")\n  (\"PATH\" \"/h/.opam/default/bin:/usr/bin\")\n)\n";
        let v = parse_opam_env(new);
        assert_eq!(v.len(), 3);
        assert_eq!(
            v[2],
            (
                "PATH".to_string(),
                "/h/.opam/default/bin:/usr/bin".to_string()
            )
        );
        let old = "((CAML_LD_LIBRARY_PATH \"=\" \"/h/.opam/s/lib/stublibs\") (OPAM_SWITCH_PREFIX \"=\" \"/h/.opam/s\"))";
        assert_eq!(
            parse_opam_env(old),
            [
                (
                    "CAML_LD_LIBRARY_PATH".to_string(),
                    "/h/.opam/s/lib/stublibs".to_string()
                ),
                ("OPAM_SWITCH_PREFIX".to_string(), "/h/.opam/s".to_string())
            ]
        );
        assert!(parse_opam_env("").is_empty() && parse_opam_env("garbage").is_empty());
    }

    #[test]
    fn a_local_switch_is_found_above_the_project() {
        crate::register();
        // A program on Windows is `dune.exe`.
        let d = layout(&[
            if cfg!(windows) {
                "_opam/bin/dune.exe"
            } else {
                "_opam/bin/dune"
            },
            "src/deep/a.ml",
        ]);
        assert_eq!(
            local_switch_root(&d.join("src").join("deep")),
            Some(d.clone())
        );
        assert!(tool_dirs(&d.join("src")).contains(&d.join("_opam").join("bin")));
        // LANG-02: ocaml_tools_skip_the_local_switch_when_restricted.
        crate::workflow::trust::set_restricted(true);
        let restricted = tool_dirs(&d.join("src"));
        crate::workflow::trust::set_restricted(false);
        assert!(!restricted.contains(&d.join("_opam").join("bin")));
        assert_eq!(
            find_tool("dune", &d, "").map(|p| p.starts_with(&d)),
            Some(true)
        );
    }

    #[test]
    fn language_server_options() {
        crate::register();
        let o = lsp_options(&OcamlSettings::default());
        assert_eq!(o["codelens"]["enable"], json!(true));
        assert_eq!(o["extendedHover"]["enable"], json!(true));
        assert_eq!(o["inlayHints"]["hintLetBindings"], json!(true));
        let off = lsp_options(&OcamlSettings {
            codelens: false,
            inlay_hints: false,
            ..Default::default()
        });
        assert_eq!(
            (
                off["codelens"]["enable"].clone(),
                off["inlayHints"]["hintFunctionParams"].clone()
            ),
            (json!(false), json!(false))
        );
    }

    #[test]
    fn the_lens_names_the_value_to_declare() {
        crate::register();
        assert_eq!(let_name("let rec fact n ="), Some("fact".into()));
        assert_eq!(let_name("  let add x y = x + y"), Some("add".into()));
        assert_eq!(let_name("let (+++) a b = a"), Some("( +++ )".into()));
        assert_eq!(let_name("let () = main ()"), None);
        assert_eq!(let_name("let _ = 1"), None);
        assert!(
            mli_declares("val add : int -> int\n", "add")
                && !mli_declares("val adder : int\n", "add")
        );
    }

    #[test]
    fn ocamlformat_files_pin_the_version() {
        crate::register();
        assert_eq!(
            ocamlformat_text("default", Some("0.29.0")),
            "profile = default\nversion = 0.29.0\n"
        );
        assert_eq!(
            ocamlformat_text("janestreet", None),
            "profile = janestreet\n"
        );
        assert_eq!(
            ocamlformat_text("default", Some("ocamlformat: error")),
            "profile = default\n"
        );
    }

    #[test]
    fn frames_are_shown_as_module_dot_function() {
        crate::register();
        assert_eq!(demangle("camlDune__exe__Main$fun_123"), "Main.fun");
        assert_eq!(demangle("camlStdlib__List$map_456"), "List.map");
        assert_eq!(demangle("camlFoo$entry"), "Foo.entry");
        assert_eq!(demangle("main"), "main");
    }

    #[test]
    fn the_build_makes_the_first_executable() {
        crate::register();
        let d = layout(&["bin/dune", "tools/dune"]);
        std::fs::write(d.join("bin/dune"), "(executable (name main))").unwrap();
        std::fs::write(d.join("tools/dune"), "(executable (name tool))").unwrap();
        assert_eq!(program_of(&d), Some(d.join("_build/default/bin/main.exe")));
        assert_eq!(
            Ocaml.build_command_line("release"),
            "dune build --profile release"
        );
        assert_eq!(
            packages_comment("(* packages: lwt yojson *)\nlet x = 1"),
            ["lwt", "yojson"]
        );
        assert_eq!(
            single_file_args(Path::new("/p/a.ml"), Path::new("/p/a"), &["lwt".into()]),
            [
                "ocamlfind",
                "ocamlopt",
                "-g",
                "-package",
                "lwt",
                "-linkpkg",
                "a.ml",
                "-o",
                "/p/a"
            ]
        );
    }
}
