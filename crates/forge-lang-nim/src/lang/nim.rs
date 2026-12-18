//! Nim: forms designed in Final Forge, programs built with nimble against
//! CCL's C ABI (the project's [`Runtime`]), nimlangserver in the editor,
//! tree-sitter highlighting.
//!
//! A form's unit is two modules beside its `.rfm`:
//!
//! * `unit1.nim`, the handlers (yours; Final Forge adds a proc when an
//!   event is double-clicked): `proc button1Click(self: Form1; sender:
//!   Button) = ...`, with the event's typed arguments when it has some
//!   (`args: KeyArgs`).  It ends with `bindHandlers(Form1)`, which defines
//!   `Form1.create(app)` binding each method the `.rfm` names to the proc
//!   of that name (`cclCreateProc` of `bindings/nim/cclform.nim`);
//! * `unit1_form.nim`, generated (Final Forge rewrites it when the form
//!   changes): the form's type, a typed accessor per component
//!   (`self.button1`), `registerClasses` (only the classes the form uses
//!   are linked), so the language server knows them all.
//!
//! The project is a nimble package: `<name>.nimble`, `config.nims` (where
//! the runtime is) and `src/<name>.nim`, the main module that lists the
//! units and creates the forms ([`super::forms::MainSyntax`]).

use std::path::{Path, PathBuf};

use ccl::extra::CodeLanguage;
use serde_json::json;

use super::capi::Runtime;
use super::forms::{self, MainSyntax, MainUnit};
use super::install::Platform;
use super::nim_build::{self, CclLink, Compile};
use super::{
    BuildCallback, Comments, FormUnits, Language, LanguageServer, ProjectTemplate, ToolPaths,
    Toolchain, UnitHandler,
};
use crate::designer::build::{BuildStep, Job, LineKind};

/// Nim.
pub struct Nim;

const TEMPLATES: &[ProjectTemplate] = &[
    ProjectTemplate {
        lang: "nim",
        key: "nim_application",
        title: "Nim: Application",
        description: "An empty main form (Form1, 480 x 360, centered) with its paired unit and the program that shows it. A Nim program with one form, designed here like any form: its handlers are Nim procs (unit1.nim), its components typed accessors (unit1_form.nim, kept in step with the designer). F9 builds it and runs it: CCL is linked as a shared library in Debug builds and statically in Release builds. Needs Nim (nimble) and Rust (CCL's library is built for the project once); nimlangserver gives completion.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "nim",
        key: "nim_button_demo",
        title: "Nim: Button and Event Demo",
        description: "The empty form plus button1 (Click me) and label1 (Ready); the OnClick handler is already written in unit1.nim and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working at once. Needs Nim (nimble) and Rust, like Nim: Application.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "nim",
        key: "nim_skia_gallery",
        title: "Nim: Skia / Material Gallery",
        description: "The full control set in a form designed here (src/unit1.rfm): a Material app bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls, with handlers written in Nim (unit1.nim). It runs in a Skia window (Run target: Windows, Skia window) and, with build-android.ps1, as an Android app on an emulator or device. Needs Nim, Rust (CCL's library is built with Skia for the project once) and, for Android, the NDK and cargo-ndk.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "nim",
        key: "nim_console",
        title: "Nim: Console Application",
        description: "A program without a window: hello world, its command-line arguments and an exit code. A nimble package (its .nimble file and src/<name>.nim). F9 builds it with nimble and runs it. Needs Nim (nimble) on this computer; nimlangserver gives completion when it is installed.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "nim",
        key: "nim_library",
        title: "Nim: Library",
        description: "A reusable library with one documented function and a test. A nimble package without a program (src/<name>.nim) and tests/test_<name>.nim, which nimble test (the Test Explorer) runs with unittest. Needs Nim (nimble).",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "nim",
        key: "nim_shared_library",
        title: "Nim: Shared Library (C ABI)",
        description: "A shared library (a .so on Linux, a .dll on Windows) that any language with a C FFI can load. Eleven procs exported with exportc, dynlib and cdecl in src/<name>.nim (numbers, a buffer checksum, a stats struct with error codes, an opaque counter handle, a string the caller frees), compiled with --app:lib --noMain --mm:arc; a C header with the ownership rules and NimMain notes, a C and a Python (ctypes) example, unit tests (nimble test) and a ctypes test of the exports. Needs Nim (nimble); a C compiler for the C example.",
        runs: false,
        form: false,
    },
    // Polyglot: Nim modules for interpreted languages (lang/polyglot.rs).
    ProjectTemplate {
        lang: "nim",
        key: "nim_python_extension",
        title: "Nim: Python Extension (nimpy)",
        description: "A native Python module written in Nim with nimpy: functions (strings, lists, a buffer read without copying), a dict result, Python exceptions and a class; pytest tests. F9 builds it with nimble build into <name>.so (.pyd on Windows) beside the .nimble file, and nimble test runs the tests. Needs Nim (nimble installs nimpy) and Python 3 with pytest.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "nim",
        key: "nim_node_addon",
        title: "Nim: Node.js Addon (N-API)",
        description: "A native Node.js module written in Nim through Node-API, with no node-gyp or headers: src/napi.nim declares the Node-API procs it calls. Functions (wordCount, checksum of a Buffer read in place, stats), a Counter class whose native state the JavaScript object owns, and Nim exceptions thrown as JavaScript TypeError, RangeError or Error. nimble build makes <name>.node, nimble test runs its node --test tests. Needs Nim and Node.js; on Windows the import library for node.exe is made for you (with MinGW dlltool).",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "nim",
        key: "nim_lua_module",
        title: "Nim: Lua Module (C API)",
        description: "A Lua module (Lua 5.4 and 5.5, one build for both) written in Nim through Lua's C API, declared by hand: functions, a table in and out, an object (a userdata with a metatable) and Lua errors. nimble build (F9) makes <name>.so; nimble test runs its Lua tests (tests/test.lua) with every Lua 5.5 and 5.4 installed. Needs Nim and Lua 5.4 or 5.5.",
        runs: false,
        form: false,
    },
];

impl Language for Nim {
    fn deploy_facts(&self, dir: &Path, p: &mut crate::deploy::settings::ProjectInfo) {
        let nimble = nimble_path(dir);
        let text = nimble
            .as_ref()
            .and_then(|n| std::fs::read_to_string(n).ok())
            .unwrap_or_default();
        let f = |k: &str| nimble_field(&text, k).unwrap_or_default();
        p.name = nimble
            .as_ref()
            .and_then(|n| n.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| crate::designer::codegen::package_name(dir));
        p.version = f("version");
        p.description = f("description");
        p.license = f("license");
        p.authors = [f("author")]
            .into_iter()
            .filter(|a| !a.is_empty())
            .collect();
        p.uses_ccl = text.contains("ccl");
    }
    fn deploy_command(
        &self,
        p: &crate::deploy::settings::ProjectInfo,
        exe: &str,
    ) -> Option<(PathBuf, Vec<String>, PathBuf)> {
        Some((
            PathBuf::from("nimble"),
            vec!["build".into(), "-d:release".into(), "-y".into()],
            executable(&p.dir).with_file_name(exe),
        ))
    }
    fn deploy_script(
        &self,
        p: &crate::deploy::settings::ProjectInfo,
        exe: &str,
    ) -> Option<(String, String)> {
        let exe_path = executable(&p.dir);
        let rel = exe_path
            .strip_prefix(&p.dir)
            .map(|x| x.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| exe.to_string());
        Some((
            "nimble build -d:release -y".into(),
            format!(
                "\"$PROJECT\"/{}",
                crate::deploy::generate::sh(rel.trim_end_matches(".exe"))
            ),
        ))
    }
    fn debug(&self) -> Option<&'static dyn super::debug::DebugSupport> {
        Some(&super::nim_debug::NimDebug)
    }
    fn tests(&self) -> Option<&'static dyn super::testing::TestSupport> {
        Some(&crate::testing::nim::NimTests)
    }
    fn tool_dirs(&self) -> Vec<PathBuf> {
        install_dirs()
    }
    fn debug_program(&self, dir: &Path) -> Option<PathBuf> {
        Some(super::nim_debug::nimble_program(dir))
    }
    fn build_line_parser(&self) -> Option<fn(&Path, &str) -> Option<super::BuildMessage>> {
        Some(parse_nim_line)
    }
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "nim" => Nimble.locate(&paths.toolchain).is_some(),
            "nimlangserver" => NimLangServer.command(paths).is_some(),
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        "nim"
    }
    fn name(&self) -> &'static str {
        "Nim"
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        crate::model::symbols::frontend("nim")
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["nim", "nims", "nimble"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &["*.nimble"]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "#",
            block: Some(("#[", "]#")),
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Nim
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&Nimble)
    }
    fn build_command_line(&self, profile: &str) -> String {
        if is_release(profile) {
            "nimble build -d:release".into()
        } else {
            "nimble build".into()
        }
    }
    fn build(
        &self,
        dir: &Path,
        profile: &str,
        program: &Path,
        on_event: BuildCallback,
    ) -> Option<Job> {
        let extra: &[&str] = if is_release(profile) {
            &["-d:release"]
        } else {
            &[]
        };
        Some(crate::designer::build::start_steps(
            build_steps(dir, program, extra),
            Some(executable(dir)),
            on_event,
        ))
    }
    fn form_units(&self) -> Option<&dyn FormUnits> {
        Some(&NimUnits)
    }
    fn templates(&self) -> &'static [ProjectTemplate] {
        TEMPLATES
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        match key {
            "nim_button_demo" => {
                let rfm = super::common::button_demo(&NimUnits, dir, fill_demo)?;
                add_on_create(&rfm, "self.label1", "Set by OnCreate")?;
                super::common::form_notes(
                    dir,
                    "Nim",
                    true,
                    "src/unit1.nim",
                    "F9 builds it and runs it: CCL is linked as a shared library in Debug builds and statically in Release builds (the CCL runtime is built once per CCL).",
                    "nimcache/\nbin/\n",
                )?;
                Ok(rfm)
            }
            "nim_skia_gallery" => {
                let rfm = super::common::skia_gallery(&NimUnits, dir, fill_gallery)?;
                super::common::form_notes(
                    dir,
                    "Nim",
                    false,
                    "src/unit1.nim",
                    "F9 builds it with nimble and runs it in a Skia window (the CCL runtime is built once with Skia); `build-android.ps1` makes the Android APK (see docs/src/ccl/guides/skia-languages.markdown).",
                    "nimcache/\nbin/\nbuild-android/\n",
                )?;
                std::fs::write(dir.join("ccl-widgetset"), "skia\n")?;
                // The program asks for the Skia widgetset itself (on Android the library has no other).
                let main = main_module(dir);
                if let Ok(text) = std::fs::read_to_string(&main) {
                    std::fs::write(
                        &main,
                        text.replacen(
                            "let app = newApp()",
                            "let app = newApp(widgetset = \"skia\")",
                            1,
                        ),
                    )?;
                }
                super::skia_gallery::write_android_files(
                    dir,
                    super::skia_gallery::AndroidLang::Nim,
                    &package_ident(dir),
                )?;
                Ok(rfm)
            }
            "nim_library" => {
                let name = package_ident(dir);
                std::fs::create_dir_all(dir.join("src"))?;
                std::fs::create_dir_all(dir.join("tests"))?;
                let nimble = nimble_file(&name, "A library")
                    .lines()
                    .filter(|l| !l.starts_with("binDir") && !l.starts_with("bin "))
                    .collect::<Vec<_>>()
                    .join("\n")
                    + "\n";
                std::fs::write(dir.join(format!("{name}.nimble")), nimble)?;
                std::fs::write(dir.join(".gitignore"), "nimcache/\nbin/\n*.exe\n")?;
                std::fs::write(
                    dir.join("README.md"),
                    format!(
                        "# {name}\n\nA Nim library made with Final Forge.\n\n- `nimble test` runs tests/test_{name}.nim (the Test Explorer does it).\n- `nimble install` installs it for other projects; they `import {name}`.\n"
                    ),
                )?;
                std::fs::write(
                    dir.join("tests").join(format!("test_{name}.nim")),
                    format!(
                        "import std/unittest\nimport {name}\n\nsuite \"{name}\":\n  test \"add\":\n    check add(2, 3) == 5\n    check add(-1, 1) == 0\n"
                    ),
                )?;
                let main = dir.join("src").join(format!("{name}.nim"));
                std::fs::write(
                    &main,
                    "## A library made by Final Forge.\n\nproc add*(a, b: int): int =\n  ## The sum of `a` and `b`.\n  a + b\n",
                )?;
                Ok(main)
            }
            "nim_application" => {
                let rfm = NimUnits.create_project(dir, "Form1")?;
                if !rfm.exists() {
                    std::fs::write(&rfm, super::NEW_FORM_RFM)?;
                }
                let unit = NimUnits.unit_path(&rfm);
                NimUnits.sync_components(&unit, "Form1", &[])?;
                add_on_create(&rfm, "self", "Form1 - set by OnCreate")?;
                NimUnits.ensure_project_files(dir, &rfm, "Form1")?;
                super::common::form_notes(
                    dir,
                    "Nim",
                    false,
                    "src/unit1.nim",
                    "F9 builds it and runs it: CCL is linked as a shared library in Debug builds and statically in Release builds (the CCL runtime is built once per CCL).",
                    "nimcache/\nbin/\n",
                )?;
                Ok(rfm)
            }
            "nim_console" => {
                let name = package_ident(dir);
                std::fs::create_dir_all(dir.join("src"))?;
                std::fs::write(
                    dir.join(format!("{name}.nimble")),
                    nimble_file(&name, "A console program"),
                )?;
                let main = dir.join("src").join(format!("{name}.nim"));
                std::fs::write(dir.join(".gitignore"), "nimcache/\nbin/\n*.exe\n")?;
                std::fs::write(
                    dir.join("README.md"),
                    format!(
                        "# {name}\n\nA Nim console program made with Final Forge.\n\n- F9 builds it with nimble and runs it; Run > Parameters sets the arguments.\n- `nimble run -- Ada` greets Ada; the exit code is 0 (`quit(1)` would fail).\n"
                    ),
                )?;
                std::fs::write(
                    &main,
                    "## A console program made by Final Forge.\n\nimport std/os\n\nproc greeting(name: string): string =\n  \"Hello, \" & name & \"!\"\n\nwhen isMainModule:\n  # The first argument is who to greet; the exit code is 0 (quit(1) would report a failure).\n  let name = if paramCount() > 0: paramStr(1) else: \"Nim\"\n  echo greeting(name)\n  quit(QuitSuccess)\n",
                )?;
                Ok(main)
            }
            key if super::polyglot::has(key) => super::polyglot::create(key, dir),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("Nim has no template {key}"),
            )),
        }
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&NimLangServer)
    }
}

/// The steps of `nimble build <extra>` in `dir` (`program` is nimble): a project with forms
/// (it links CCL) brings its runtime up to date first.  The debugger's
/// build ([`super::nim_debug`]) passes `--debugger:native`.  A Debug build is made faster
/// ([`super::nim_build`]): `nim c` in place of nimble, CCL as a shared library.
pub fn build_steps(dir: &Path, program: &Path, extra: &[&str]) -> Vec<BuildStep> {
    let release = nim_build::is_release_build(extra);
    let mut args = vec!["build".to_string()];
    args.extend(extra.iter().map(|a| a.to_string()));
    let mut steps = Vec::new();
    let runtime = uses_ccl(dir).then(|| Runtime::for_project(dir));
    if let Some(runtime) = &runtime {
        let _ = runtime.seed();
        let _ = write_config(dir, runtime);
        steps.extend(runtime.steps(&super::cargo_program()));
    }
    args.extend(c_compiler_switches(dir));
    // The C files in the project (`nimcache/`, one folder per kind of build): Nim's default,
    // `~/.cache/nim/<name>_r`, is shared by every project of that name, so two builds of
    // `project1`s at once overwrite each other's objects (undefined references at the link).
    // Relative to `dir` (the step's folder): nimble hands its flags to nim unquoted, so a
    // folder with a space would split an absolute path.
    let kind = if release {
        "release"
    } else if extra.contains(&"--debugger:native") {
        "debug"
    } else {
        "build"
    };
    args.push(format!("--nimcache:nimcache/{kind}"));
    if is_library(dir) {
        // A library has no program for `nimble build` to make ("Nothing to build"): compile its
        // module as far as the C code, which reports its errors.
        let main = main_module(dir);
        let rel = main
            .strip_prefix(dir)
            .unwrap_or(&main)
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        args = ["c".to_string(), "--compileOnly".to_string()]
            .into_iter()
            .chain(args.into_iter().skip(1))
            .collect();
        args.push(rel);
        steps.push(BuildStep::run(program, &args, dir, parse_nim_line));
        return steps;
    }
    // Decided when their turn comes: the runtime's steps before them may just have made its shared library.
    let flags = args.split_off(1);
    let (dir, nimble) = (dir.to_path_buf(), program.to_path_buf());
    if !release {
        let (dir, nimble, runtime) = (dir.clone(), nimble.clone(), runtime.clone());
        steps.push(BuildStep::Later(Box::new(move || {
            debug_build_note(&dir, &nimble, runtime.as_ref())
        })));
    }
    steps.push(BuildStep::Later(Box::new(move || {
        compile_step(&dir, &nimble, release, &flags, runtime.as_ref())
    })));
    steps
}

/// How a build links CCL (`None`: the project does not use it): [`nim_build::ccl_link`] on the
/// files of `runtime`.
fn ccl_link_of(release: bool, runtime: Option<&Runtime>) -> Option<CclLink> {
    runtime.map(|rt| {
        let binding = std::fs::read_to_string(rt.nim_dir().join("ccl.nim"))
            .is_ok_and(|t| t.contains("cclDynamic"));
        let files = nim_build::shared_files(&rt.lib_dir(), Platform::current());
        nim_build::ccl_link(release, binding, &files, Path::is_file)
    })
}

/// The compiler nimble would call: nim beside it (Nim's own folders and choosenim's shims keep
/// them together), else the one on `PATH`.
fn nim_of(nimble: &Path) -> Option<PathBuf> {
    nimble
        .parent()
        .map(|d| d.join(format!("nim{}", std::env::consts::EXE_SUFFIX)))
        .filter(|p| p.is_file())
        .or_else(|| super::find_on_path("nim"))
}

/// The compile of a build in `dir` ([`nim_build::compile`]) and how it links CCL.
fn compile_of(
    dir: &Path,
    nimble: &Path,
    release: bool,
    flags: &[String],
    runtime: Option<&Runtime>,
) -> (Compile, Option<CclLink>) {
    let text = nimble_path(dir)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let link = ccl_link_of(release, runtime);
    let compile = nim_build::compile(
        dir,
        &text,
        &executable(dir),
        release,
        nim_of(nimble).as_deref(),
        flags,
        link.unwrap_or(CclLink::Static),
    );
    (compile, link)
}

/// A Debug build's line in the Output pane (how it compiles and links), and the DLL put beside
/// the program on Windows when it links it.
fn debug_build_note(dir: &Path, nimble: &Path, runtime: Option<&Runtime>) -> BuildStep {
    let (compile, link) = compile_of(dir, nimble, false, &[], runtime);
    let beside = link
        .zip(runtime)
        .map(|(l, rt)| {
            nim_build::files_beside(l, &rt.lib_dir(), &executable(dir), Platform::current())
        })
        .unwrap_or_default();
    BuildStep::Work {
        status: nim_build::build_line(matches!(compile, Compile::Nim { .. }), link),
        work: Box::new(move || {
            beside.iter().try_for_each(|(from, to)| {
                if let Some(out) = to.parent() {
                    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
                }
                super::capi::copy_dll(from, to)
            })
        }),
    }
}

/// The compile itself: nimble, or nim with nimble as its fallback when a module is not found.
fn compile_step(
    dir: &Path,
    nimble: &Path,
    release: bool,
    flags: &[String],
    runtime: Option<&Runtime>,
) -> BuildStep {
    match compile_of(dir, nimble, release, flags, runtime) {
        (Compile::Nim { nim, args }, link) => {
            let fallback = nim_build::nimble_args(flags, link.unwrap_or(CclLink::Static));
            direct_step(
                &nim,
                args,
                dir,
                BuildStep::run(nimble, &fallback, dir, parse_nim_line),
            )
        }
        (Compile::Nimble(args), _) => BuildStep::run(nimble, &args, dir, parse_nim_line),
    }
}

/// `nim c` read as nimble's output, except that a module it cannot find is a status line: the
/// build is then done again by `fallback` (nimble), which knows the packages and reports it if
/// it is really missing.
fn direct_step(nim: &Path, args: Vec<String>, dir: &Path, fallback: BuildStep) -> BuildStep {
    let missing = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let seen = missing.clone();
    BuildStep::Fallback {
        first: Box::new(BuildStep::Run {
            program: nim.to_path_buf(),
            args,
            dir: dir.to_path_buf(),
            env: Vec::new(),
            read: Box::new(|root, line| match parse_nim_line(root, line) {
                Some(m) if !nim_build::missing_module(line) => LineKind::Message(m),
                _ => LineKind::Status(line.trim_start().to_string()),
            }),
            on_line: Some(Box::new(move |line| {
                if nim_build::missing_module(line) {
                    seen.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            })),
        }),
        otherwise: Box::new(move || {
            missing
                .load(std::sync::atomic::Ordering::SeqCst)
                .then_some(fallback)
        }),
    }
}

/// Whether the package in `dir` makes no program (its `.nimble` has no `bin` or `namedBin`).
fn is_library(dir: &Path) -> bool {
    let Some(text) = nimble_path(dir).and_then(|p| std::fs::read_to_string(p).ok()) else {
        return false;
    };
    !text.lines().any(|l| {
        let l = l.trim_start();
        l.starts_with("bin") && l[3..].trim_start().starts_with(['=', '@'])
            || l.starts_with("namedBin")
    })
}

/// The program `nimble build` makes in `dir`.
pub fn program_of(dir: &Path) -> PathBuf {
    executable(dir)
}

fn is_release(profile: &str) -> bool {
    profile.to_ascii_lowercase().contains("release")
}

/// Whether the project in `dir` uses CCL (it has forms, or Final Forge's
/// runtime lines in its config.nims).
fn uses_ccl(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("config.nims")).is_ok_and(|t| t.contains(RUNTIME_MARKER))
        || crate::designer::workspace::project_files(dir)
            .iter()
            .any(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("rfm")))
}

/// The package's `.nimble` file.
pub fn nimble_path(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("nimble"))
                && p.is_file()
        })
}

/// A field of the `.nimble` file (`srcDir`, `binDir`), unquoted.
pub fn nimble_field(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        k.trim().eq_ignore_ascii_case(key).then(|| {
            // A plain string's text, so that a comment after it is no part of the value.
            super::nim_build::string_value(v)
                .unwrap_or_else(|| v.trim().trim_matches('"').to_string())
        })
    })
}

/// The programs `bin = @["a", "b"]` names.
fn nimble_bins(text: &str) -> Vec<String> {
    let Some(v) = nimble_field(text, "bin") else {
        return Vec::new();
    };
    v.split('"')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .filter(|s| !s.is_empty())
        .collect()
}

/// The package's name: its `.nimble` file's.
fn package(dir: &Path) -> String {
    nimble_path(dir)
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_string()))
        .unwrap_or_else(|| package_ident(dir))
}

/// A Nim identifier from the folder's name (`my-app` → `my_app`).
fn package_ident(dir: &Path) -> String {
    crate::designer::codegen::package_name(dir).replace('-', "_")
}

/// The program nimble builds: `binDir/<first bin>` of the `.nimble`.
pub fn executable(dir: &Path) -> PathBuf {
    let text = nimble_path(dir)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let bin = nimble_bins(&text)
        .into_iter()
        .next()
        .unwrap_or_else(|| package(dir));
    let bin_dir = nimble_field(&text, "binDir").unwrap_or_default();
    let base = if bin_dir.is_empty() || bin_dir == "." {
        dir.to_path_buf()
    } else {
        dir.join(bin_dir)
    };
    base.join(format!("{bin}{}", std::env::consts::EXE_SUFFIX))
}

/// The main module: `srcDir/<first bin>.nim`.
fn main_module(dir: &Path) -> PathBuf {
    let text = nimble_path(dir)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    let bin = nimble_bins(&text)
        .into_iter()
        .next()
        .unwrap_or_else(|| package(dir));
    let src = nimble_field(&text, "srcDir").unwrap_or_else(|| "src".into());
    dir.join(src).join(format!("{bin}.nim"))
}

fn nimble_file(name: &str, description: &str) -> String {
    // `nimble test` refuses an empty author: the user's name, as git or
    // the system knows it.
    let mut git = std::process::Command::new("git");
    git.args(["config", "user.name"])
        .stdin(std::process::Stdio::null());
    crate::workflow::hide_console(&mut git);
    let author = git
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            std::env::var("USERNAME")
                .or_else(|_| std::env::var("USER"))
                .ok()
        })
        .unwrap_or_else(|| "Author".into())
        .replace('"', "'");
    format!(
        "# Package\n\nversion       = \"0.1.0\"\nauthor        = \"{author}\"\ndescription   = \"{description}\"\nlicense       = \"MIT\"\nsrcDir        = \"src\"\nbinDir        = \"bin\"\nbin           = @[\"{name}\"]\n\n# Dependencies\n\nrequires \"nim >= 2.0.0\"\n"
    )
}

/// One line of nimble's or nim's output as a message: nimble prefixes
/// nim's lines (` Nim Output path(l, c) Error: ...`, `... path(...)`),
/// and a message in generated code has no file (`... (55, 14) Warning:
/// ...`).
pub fn parse_nim_line(dir: &Path, line: &str) -> Option<super::BuildMessage> {
    let mut t = line.trim_start();
    t = t.strip_prefix("Nim Output").map_or(t, str::trim_start);
    while let Some(r) = t.strip_prefix("...") {
        t = r.trim_start();
    }
    if t.starts_with('(') {
        let close = t.find(')')?;
        let mut nums = t[1..close].split(',').map(|n| n.trim().parse::<usize>());
        let (Some(Ok(_)), Some(Ok(_))) = (nums.next(), nums.next()) else {
            return None;
        };
        let rest = t[close + 1..].trim_start();
        let word: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect();
        let level = word.to_ascii_lowercase();
        if !matches!(level.as_str(), "error" | "warning") || !rest[word.len()..].starts_with(':') {
            return None;
        }
        return Some(super::BuildMessage {
            level,
            text: rest[word.len() + 1..].trim().to_string(),
            file: None,
            line: 0,
            column: 0,
            detail: String::new(),
        });
    }
    super::parse_build_line(dir, t)
}

/// Where Nim's installers put programs: nimble's `bin` (choosenim's
/// shims too).
pub(crate) fn install_dirs() -> Vec<PathBuf> {
    super::home_dir()
        .map(|h| vec![h.join(".nimble").join("bin")])
        .unwrap_or_default()
}

/// nimble, Nim's package manager and build tool.
pub struct Nimble;

impl Toolchain for Nimble {
    fn program(&self) -> &'static str {
        "nimble"
    }
    fn locate(&self, configured: &str) -> Option<PathBuf> {
        super::locate_program(configured, "nimble", &install_dirs())
    }
    fn install_hint(&self) -> &'static str {
        "Install Nim: https://nim-lang.org/install.html (choosenim)."
    }
}

/// nimlangserver.
pub struct NimLangServer;

impl LanguageServer for NimLangServer {
    fn name(&self) -> &'static str {
        "nimlangserver"
    }
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        let configured = paths.server.trim();
        // A configured command line may carry its arguments (LANG-26): the whole string
        // when it is a program, else its words, passed on as they are.
        if configured.contains(char::is_whitespace) && super::find_on_path(configured).is_none() {
            let mut words = super::split_words(configured).into_iter();
            let program = super::find_on_path(&words.next()?)?;
            return Some((program, words.collect()));
        }
        super::locate_program(configured, "nimlangserver", &install_dirs()).map(|p| (p, Vec::new()))
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        // Diagnostics of the file and of the project as you type and save.
        let config = json!({ "autoCheckFile": true, "autoCheckProject": true, "inlayHints": { "typeHints": true, "exceptionHints": false, "parameterHints": true } });
        crate::lsp::ServerSettings {
            initialization_options: serde_json::Value::Null,
            section: "nim".into(),
            configuration: config,
        }
    }
    fn not_found(&self) -> (String, String) {
        ("Nim: syntax only".into(), "nimlangserver was not found: Nim files get no completion (nimble install nimlangserver, or set it in Tools > Options > Languages).".into())
    }
}

// ---- config.nims ---------------------------------------------------------------

const RUNTIME_MARKER: &str = "# rust-studio: ccl runtime";
const END_MARKER: &str = "# rust-studio: end";

/// The lines of config.nims that say where CCL's runtime is.
fn runtime_lines(runtime: &Runtime) -> String {
    let root = runtime.root.to_string_lossy().replace('\\', "/");
    format!(
        "{RUNTIME_MARKER} (its Nim bindings and the C ABI library, built for this project)\n\
         import std/strutils\n\
         const cclRuntime = \"{root}\"\n\
         switch(\"path\", cclRuntime & \"/nim\")\n\
         switch(\"define\", \"cclLibDir=\" & cclRuntime & \"/lib\")\n\
         if fileExists(cclRuntime & \"/lib/native-libs.txt\"):\n  switch(\"define\", \"cclNativeLibs=\" & readFile(cclRuntime & \"/lib/native-libs.txt\").strip)\n\
         when defined(windows):\n  # The C compiler CCL's library is built with (MSVC: Nim's vccexe finds\n  # Visual Studio itself), its C runtime (the DLL one, as Rust's), and a\n  # windowed program.\n  switch(\"cc\", \"vcc\")\n  switch(\"passC\", \"/MD\")\n  switch(\"app\", \"gui\")\n\
         {END_MARKER}\n"
    )
}

/// The runtime lines as `nim c` switches, for a program compiled without
/// the project's config.nims (a single file): the bindings' folder, the
/// library, its system libraries and, on Windows, the C compiler and C
/// runtime the library is built with (MSVC, the DLL one).
pub fn runtime_switches(runtime: &Runtime) -> Vec<String> {
    let mut out = vec![
        format!("--path:{}", runtime.nim_dir().display()),
        format!("-d:cclLibDir={}", runtime.lib_dir().display()),
    ];
    let native = runtime.native_libs();
    if !native.is_empty() {
        out.push(format!("-d:cclNativeLibs={native}"));
    }
    if cfg!(windows) {
        out.extend(["--cc:vcc".to_string(), "--passC:/MD".to_string()]);
    }
    out
}

/// Windows: the C compiler switch for a Nim build in `dir` that chooses
/// none itself.  Nim compiles with gcc unless told otherwise, and its
/// Windows download has no MinGW on `PATH`: without a gcc there, the
/// build uses MSVC (`--cc:vcc`, Nim's vccexe finds Visual Studio) when
/// Visual Studio is installed, as projects with forms always do.
pub fn c_compiler_switches(dir: &Path) -> Vec<String> {
    if !cfg!(windows)
        || chooses_c_compiler(dir)
        || super::find_on_path("gcc").is_some()
        || !visual_studio_installed()
    {
        return Vec::new();
    }
    vec!["--cc:vcc".to_string()]
}

/// Whether the Nim configuration of the project in `dir` (config.nims,
/// nim.cfg, its own `.nims`, in it or `src/`) sets the C compiler.
fn chooses_c_compiler(dir: &Path) -> bool {
    let mut files = Vec::new();
    for d in [dir.to_path_buf(), dir.join("src")] {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("nims") || x.eq_ignore_ascii_case("cfg"))
            {
                files.push(p);
            }
        }
    }
    files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .any(|t| sets_c_compiler(&t))
}

/// `switch("cc", ...)`, `--cc:...`, `cc = ...` in a Nim configuration.
fn sets_c_compiler(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .any(|l| {
            let compact: String = l.chars().filter(|c| !c.is_whitespace()).collect();
            compact.contains("switch(\"cc\"")
                || compact.contains("--cc:")
                || compact.starts_with("cc=")
                || compact.starts_with("cc:")
        })
}

/// Whether Visual Studio (its installer's vswhere, which vccexe asks)
/// is on this computer.
fn visual_studio_installed() -> bool {
    std::env::var_os("ProgramFiles(x86)")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map(PathBuf::from)
        .is_some_and(|p| {
            p.join("Microsoft Visual Studio")
                .join("Installer")
                .join("vswhere.exe")
                .is_file()
        })
}

/// config.nims with its runtime lines up to date (`None`: no change).
fn config_text(old: Option<&str>, runtime: &Runtime) -> Option<String> {
    let lines = runtime_lines(runtime);
    let Some(old) = old else {
        return Some(format!(
            "# Made by Final Forge.  The lines between `rust-studio:` are Final Forge's;\n# the rest of the file is yours.\n\n{lines}"
        ));
    };
    let norm = old.replace("\r\n", "\n");
    let new = match (norm.find(RUNTIME_MARKER), norm.find(END_MARKER)) {
        (Some(a), Some(b)) if b > a => {
            let end = b
                + END_MARKER.len()
                + norm[b + END_MARKER.len()..]
                    .find('\n')
                    .map_or(norm.len() - b - END_MARKER.len(), |i| i + 1);
            format!("{}{lines}{}", &norm[..a], &norm[end..])
        }
        _ => format!("{}\n{lines}", norm.trim_end()),
    };
    let new = if old.contains("\r\n") {
        new.replace('\n', "\r\n")
    } else {
        new
    };
    (new != old).then_some(new)
}

/// Brings `dir/config.nims` up to date; whether it was written.
fn write_config(dir: &Path, runtime: &Runtime) -> std::io::Result<bool> {
    let path = dir.join("config.nims");
    let old = forms::read_if_exists(&path)?;
    match config_text(old.as_deref(), runtime) {
        Some(t) => forms::save_unit(&path, &t).map(|_| true),
        None => Ok(false),
    }
}

// ---- the code: a scanner for Nim ------------------------------------------------

const NIM_KEYWORDS: &[&str] = &[
    "addr",
    "and",
    "as",
    "asm",
    "bind",
    "block",
    "break",
    "case",
    "cast",
    "concept",
    "const",
    "continue",
    "converter",
    "defer",
    "discard",
    "distinct",
    "div",
    "do",
    "elif",
    "else",
    "end",
    "enum",
    "except",
    "export",
    "finally",
    "for",
    "from",
    "func",
    "if",
    "import",
    "in",
    "include",
    "interface",
    "is",
    "isnot",
    "iterator",
    "let",
    "macro",
    "method",
    "mixin",
    "mod",
    "nil",
    "not",
    "notin",
    "object",
    "of",
    "or",
    "out",
    "proc",
    "ptr",
    "raise",
    "ref",
    "return",
    "shl",
    "shr",
    "static",
    "template",
    "try",
    "tuple",
    "type",
    "using",
    "var",
    "when",
    "while",
    "xor",
    "yield",
];

/// `name` as Nim writes it: backquoted when it is a keyword.
pub fn nim_ident(name: &str) -> String {
    if NIM_KEYWORDS.iter().any(|k| nim_eq(k, name)) {
        format!("`{name}`")
    } else {
        name.to_string()
    }
}

/// Whether two identifiers are the same to Nim: the first letter as it
/// is, the rest without case or underscores.
pub fn nim_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_matches('`'), b.trim_matches('`'));
    a.chars().next() == b.chars().next() && ccl::event::method_key(a) == ccl::event::method_key(b)
}

/// For every byte of `text`: whether it is code (not a comment, a
/// string or a character literal).  Knows `#` and `#[ ]#` comments
/// (nested), `"""` strings, raw strings (`r"..."`, `fmt"..."`) and `'c'`
/// (but not a literal's type suffix, `1'i32`).
pub fn code_mask(text: &str) -> Vec<bool> {
    let b = text.as_bytes();
    let mut mask = vec![true; b.len()];
    let mut i = 0;
    let is_ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    while i < b.len() {
        match b[i] {
            b'#' if b.get(i + 1) == Some(&b'[')
                || (b.get(i + 1) == Some(&b'#') && b.get(i + 2) == Some(&b'[')) =>
            {
                // A block comment, nested.
                let start = i;
                let mut depth = 0;
                while i < b.len() {
                    if b[i] == b'#' && b.get(i + 1) == Some(&b'[') {
                        depth += 1;
                        i += 2;
                    } else if b[i] == b']' && b.get(i + 1) == Some(&b'#') {
                        depth -= 1;
                        i += 2;
                        // `]##` ends a doc block comment.
                        if b.get(i) == Some(&b'#') && depth == 0 {
                            i += 1;
                        }
                        if depth == 0 {
                            break;
                        }
                    } else {
                        i += 1;
                    }
                }
                mask[start..i.min(b.len())]
                    .iter_mut()
                    .for_each(|m| *m = false);
            }
            b'#' => {
                let start = i;
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                mask[start..i].iter_mut().for_each(|m| *m = false);
            }
            b'"' if b[i..].starts_with(b"\"\"\"") => {
                let start = i;
                i += 3;
                while i < b.len() && !(b[i..].starts_with(b"\"\"\"") && b.get(i + 3) != Some(&b'"'))
                {
                    i += 1;
                }
                i = (i + 3).min(b.len());
                mask[start..i].iter_mut().for_each(|m| *m = false);
            }
            b'"' => {
                // Raw when an identifier is glued to it (`r"..."`, `fmt"..."`).
                let raw = i > 0 && is_ident(b[i - 1]);
                let start = i;
                i += 1;
                while i < b.len() && b[i] != b'\n' {
                    if raw && b[i] == b'"' && b.get(i + 1) == Some(&b'"') {
                        i += 2;
                        continue;
                    }
                    if !raw && b[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b[i] == b'"' {
                        i += 1;
                        break;
                    }
                    i += 1;
                }
                let end = i.min(b.len());
                mask[start..end].iter_mut().for_each(|m| *m = false);
            }
            b'\'' if !(i > 0 && is_ident(b[i - 1])) => {
                // A character literal: `'a'`, `'\n'`, `'\''`.
                let start = i;
                let mut j = i + 1;
                if b.get(j) == Some(&b'\\') {
                    j += 2;
                    while j < b.len() && b[j] != b'\'' && b[j] != b'\n' {
                        j += 1;
                    }
                } else {
                    // One (UTF-8) character.
                    j += text[j.min(text.len())..]
                        .chars()
                        .next()
                        .map_or(0, char::len_utf8);
                }
                if b.get(j) == Some(&b'\'') {
                    i = j + 1;
                    mask[start..i].iter_mut().for_each(|m| *m = false);
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
    mask
}

/// A top-level proc of a unit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NimProc {
    /// Its name, without backquotes.
    pub name: String,
    /// Where its name is, in bytes (backquotes included).
    pub name_at: std::ops::Range<usize>,
    /// The 0-based line of `proc`.
    pub line: usize,
    /// Its parameters' text (between the parentheses).
    pub params: String,
    /// Byte offset just after its `=`.
    pub body_start: usize,
    /// The 0-based line after its body.
    pub end_line: usize,
}

/// The byte offset of each line's start.
fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect()
}

/// The top-level procs (`proc`, `func`, `method`) with a body.
pub fn procs(text: &str) -> Vec<NimProc> {
    let mask = code_mask(text);
    let b = text.as_bytes();
    let starts = line_starts(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let line_of = |at: usize| starts.partition_point(|&s| s <= at) - 1;
    // A line with code: its indentation; `None` for blank and comment lines.
    let code_indent = |l: usize| -> Option<usize> {
        let s = starts[l];
        let line = lines[l];
        let ind = line.len() - line.trim_start().len();
        let has = line.trim_end().len() > ind && mask.get(s + ind).copied().unwrap_or(false);
        has.then_some(ind)
    };
    let mut out = Vec::new();
    let mut l = 0;
    while l < lines.len() {
        let line = lines[l];
        let kw = ["proc ", "func ", "method "]
            .iter()
            .find(|k| line.starts_with(**k))
            .copied();
        let Some(kw) = kw.filter(|_| mask.get(starts[l]).copied().unwrap_or(false)) else {
            l += 1;
            continue;
        };
        let mut at = starts[l] + kw.len();
        while at < b.len() && b[at] == b' ' {
            at += 1;
        }
        let name_start = at;
        let name: String = if b.get(at) == Some(&b'`') {
            let end = text[at + 1..].find('`').map_or(at + 1, |e| at + 1 + e);
            let n = text[at + 1..end].to_string();
            at = end + 1;
            n
        } else {
            let n: String = text[at..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            at += n.len();
            n
        };
        let name_at = name_start..at;
        // Up to the `=` at depth 0 (parameters, return type, pragmas).
        let mut depth = 0i32;
        let (mut open, mut close, mut eq) = (None, None, None);
        let mut i = at;
        while i < b.len() {
            if !mask[i] {
                i += 1;
                continue;
            }
            match b[i] {
                b'(' | b'[' | b'{' => {
                    if b[i] == b'(' && depth == 0 && open.is_none() {
                        open = Some(i);
                    }
                    depth += 1;
                }
                b')' | b']' | b'}' => {
                    depth -= 1;
                    if b[i] == b')' && depth == 0 && close.is_none() && open.is_some() {
                        close = Some(i);
                    }
                }
                b'=' if depth == 0
                    && b.get(i + 1) != Some(&b'=')
                    && (i == 0 || !b"=<>!".contains(&b[i - 1])) =>
                {
                    eq = Some(i);
                    break;
                }
                b'\n' if depth == 0 => {
                    // The signature goes on only on an indented line.
                    let next = line_of(i) + 1;
                    if next >= lines.len() || code_indent(next).is_some_and(|ind| ind == 0) {
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        let Some(eq) = eq else {
            l += 1;
            continue;
        };
        let params = match (open, close) {
            (Some(o), Some(c)) if c < eq => text[o + 1..c].to_string(),
            _ => String::new(),
        };
        // The body: the lines after the `=` indented, blank or comments,
        // without the blank and unindented comment lines at its end.
        let eq_line = line_of(eq);
        let mut end = eq_line + 1;
        let mut k = eq_line + 1;
        while k < lines.len() {
            match code_indent(k) {
                Some(0) => break,
                Some(_) => end = k + 1,
                None => {
                    let t = lines[k];
                    if !t.trim().is_empty() && !t.starts_with([' ', '\t']) {
                        // A comment at the margin: past the body if nothing indented follows.
                    } else if !t.trim().is_empty() {
                        end = k + 1;
                    }
                }
            }
            k += 1;
        }
        // An indented comment after the last statement belongs to the body
        // only when more of it follows: `end` already stops at the last
        // line counted.
        out.push(NimProc {
            name,
            name_at,
            line: l,
            params,
            body_start: eq + 1,
            end_line: end,
        });
        l = end.max(l + 1);
    }
    out
}

/// The `(name, type)` of each parameter (`a, b: int` gives both).
pub fn proc_params(params: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut pending: Vec<String> = Vec::new();
    let mut depth = 0;
    let mut cur = String::new();
    let mut parts = Vec::new();
    for ch in params.chars() {
        match ch {
            '[' | '(' | '{' => depth += 1,
            ']' | ')' | '}' => depth -= 1,
            ';' | ',' if depth == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(ch);
    }
    parts.push(cur);
    for p in parts {
        let p = p.trim();
        if p.is_empty() {
            continue;
        }
        match p.split_once(':') {
            Some((n, t)) => {
                let t = t.split('=').next().unwrap_or("").trim().to_string();
                for name in pending
                    .drain(..)
                    .chain(std::iter::once(n.trim().to_string()))
                {
                    out.push((name.trim_matches('`').to_string(), t.clone()));
                }
            }
            None => pending.push(p.split('=').next().unwrap_or("").trim().to_string()),
        }
    }
    out
}

/// The proc for form method `method` (`button1Click`, or `Button1Click`
/// of an older form).
fn handler_proc(text: &str, method: &str) -> Option<NimProc> {
    let name = forms::camel(method);
    let mut found = procs(text);
    found.retain(|p| nim_eq(&p.name, &name));
    // An overload for another type may come first.
    let at = found
        .iter()
        .position(|p| p.params.trim_start().starts_with("self"))
        .unwrap_or(0);
    (at < found.len()).then(|| found.swap_remove(at))
}

/// Whether `p`'s body has code: anything but comments and one `discard`.
fn body_has_code(text: &str, p: &NimProc) -> bool {
    let mask = code_mask(text);
    let starts = line_starts(text);
    let end = starts.get(p.end_line).copied().unwrap_or(text.len());
    let code: String = text[p.body_start..end]
        .char_indices()
        .map(|(i, c)| if mask[p.body_start + i] { c } else { ' ' })
        .collect();
    let words: Vec<&str> = code.split_whitespace().collect();
    !(words.is_empty() || words == ["discard"])
}

/// The code occurrences of identifier `name` (as Nim compares them), backquotes
/// included.
fn ident_words(text: &str, mask: &[bool], name: &str) -> Vec<std::ops::Range<usize>> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if mask[i]
            && (c.is_ascii_alphabetic() || c == b'_' || c == b'`')
            && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
        {
            let quoted = c == b'`';
            let s = if quoted { i + 1 } else { i };
            let mut e = s;
            while e < b.len() && (b[e].is_ascii_alphanumeric() || b[e] == b'_') {
                e += 1;
            }
            let end = if quoted && b.get(e) == Some(&b'`') {
                e + 1
            } else {
                e
            };
            if e > s && nim_eq(&text[s..e], name) {
                out.push(i..end);
            }
            i = end.max(i + 1);
            continue;
        }
        i += 1;
    }
    out
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The type of a parameter as it is written, without `var`.
fn plain_type(ty: &str) -> &str {
    ty.trim().trim_start_matches("var ").trim()
}

/// The words of `text` that are handler `p`: its name (and its forward
/// declaration's), and the calls on a parameter of the form's type, `self.name(...)`
/// and `name(self, ...)`.  Nim tells procs of one name apart by their first argument,
/// so a call on anything else may be another proc.
fn handler_words(text: &str, p: &NimProc) -> Vec<std::ops::Range<usize>> {
    let mask = code_mask(text);
    let params = proc_params(&p.params);
    let form = params.first().map_or("", |(_, t)| plain_type(t));
    let starts = line_starts(text);
    let receivers: Vec<forms::Receiver> = procs(text)
        .iter()
        .flat_map(|q| {
            let scope = q.body_start..starts.get(q.end_line).copied().unwrap_or(text.len());
            proc_params(&q.params)
                .into_iter()
                .filter(|(_, t)| !form.is_empty() && plain_type(t) == form)
                .map(move |(name, _)| forms::Receiver {
                    name,
                    scope: scope.clone(),
                })
        })
        .filter(|r| !rebinds(text, &mask, r))
        .collect();
    let mut words = ident_words(text, &mask, &p.name);
    words.retain(|w| {
        let before = text[..w.start].trim_end();
        let after = &text[w.end..];
        let declared = ["proc", "func", "method"]
            .iter()
            .any(|k| before.ends_with(k));
        if w.start == p.name_at.start {
            true
        } else if declared {
            // Only the forward declaration of this very proc.
            let open = w.end + after.find('(').unwrap_or(0);
            after.trim_start_matches('*').trim_start().starts_with('(')
                && forms::closing(text, &mask, open).is_some_and(|close| {
                    proc_params(&text[open + 1..close])
                        .first()
                        .is_some_and(|(_, t)| !form.is_empty() && plain_type(t) == form)
                })
        } else if before.ends_with('.') {
            forms::on_receiver(text, w.start, &receivers, is_ident_char)
                && (params.len() == 1 || is_call(after))
        } else {
            // `name(self, ...)`.
            after.strip_prefix('(').is_some_and(|args| {
                let first = args.trim_start();
                let rest = first.trim_start_matches(is_ident_char);
                rest.trim_start().starts_with([',', ')'])
                    && receivers.iter().any(|r| {
                        r.name == first[..first.len() - rest.len()] && r.scope.contains(&w.start)
                    })
            })
        }
    });
    words
}

/// Whether a call's arguments follow: `(...)`, or `self.save sender` without them.
fn is_call(after: &str) -> bool {
    const OPERATORS: &[&str] = &[
        "and", "or", "xor", "not", "in", "notin", "is", "isnot", "of", "as", "div", "mod", "shl",
        "shr", "do",
    ];
    if after.starts_with('(') {
        return true;
    }
    let Some(args) = after.strip_prefix(' ') else {
        return false;
    };
    let word = &args[..args.len() - args.trim_start_matches(is_ident_char).len()];
    args.starts_with('"') || !word.is_empty() && !OPERATORS.contains(&word)
}

/// Whether the proc declares another `r.name` of its own (`let self = ...`, `for self
/// in ...`, a nested proc's parameter).
fn rebinds(text: &str, mask: &[bool], r: &forms::Receiver) -> bool {
    ident_words(text, mask, &r.name)
        .into_iter()
        .filter(|w| r.scope.contains(&w.start))
        .any(|w| {
            let before = text[..w.start].trim_end();
            let after = text[w.end..].trim_start_matches(' ');
            let declared = ["let", "var", "const", "for"]
                .iter()
                .any(|k| before.ends_with(k));
            let typed = after.strip_prefix(':').is_some_and(|t| {
                t.starts_with(' ') && !t.trim_start_matches(' ').starts_with(['\r', '\n'])
            });
            let assigned = after.starts_with('=') && !after.starts_with("==");
            !before.ends_with('.') && (declared || typed || assigned)
        })
}

// ---- the form units ---------------------------------------------------------------

/// Nim's form units (see the module docs).
pub struct NimUnits;

/// The marker before the unit's `bindHandlers` line.
const BIND_MARKER: &str =
    "# rust-studio: the form's create, binding the handlers above to its events (keep it last)";

/// The generated module of unit `unit` (`unit1.nim` → `unit1_form.nim`).
pub fn form_module_path(unit: &Path) -> PathBuf {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    unit.with_file_name(format!("{stem}_form.nim"))
}

/// The form's type a form module declares (`type Form1* = object of`).
fn form_type_in(module_text: &str) -> Option<String> {
    module_text.lines().find_map(|l| {
        l.trim()
            .strip_prefix("type ")
            .and_then(|r| r.split_once("* = object of"))
            .map(|(n, _)| n.trim().trim_matches('`').to_string())
    })
}

/// The type of form `form`: its name, unless a class of the bindings has
/// it (a form called `Form`).
fn form_type_for(form: &str) -> String {
    if forms::is_bound(form) || form == "App" || form.is_empty() {
        format!("{form}Controls")
    } else {
        form.to_string()
    }
}

/// The form type of unit `unit`: its form module's, else its form's name.
fn unit_form_type(unit: &Path, form: &str) -> String {
    std::fs::read_to_string(form_module_path(unit))
        .ok()
        .and_then(|t| form_type_in(&t))
        .unwrap_or_else(|| form_type_for(form))
}

/// The text of the form module of `unit` for its form `info`, with the
/// form's type `ty` and the designer's `fields` (`(name, CCL type)`; they
/// add components the saved `.rfm` lacks yet).  An inherited form's type
/// is of its ancestor's (`object of Form1`, imported from the ancestor's
/// unit, so its components and handlers are the descendant's too) and it
/// loads the chain of `.rfm` texts.  A frame's module registers it as a
/// class (`registerClasses`, from `bindHandlers` at the end of its unit);
/// a form holding a frame of the project imports the frame's unit.
fn form_module_text(
    unit: &Path,
    ty: &str,
    info: &forms::RfmInfo,
    fields: &[(String, String)],
    ancestor: Option<&forms::AncestorUnit>,
) -> std::io::Result<String> {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let rfm_name = forms::form_file_of(unit)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let unit_name = unit
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let rfm_const = format!("{stem}Rfm");
    let root_class = forms::bound_name(&info.root_class).unwrap_or("Form");
    let mut comps: Vec<(String, String)> = info
        .components
        .iter()
        .map(|c| (c.name.clone(), c.class.clone()))
        .collect();
    for (n, t) in fields {
        if !comps.iter().any(|(c, _)| c.eq_ignore_ascii_case(n)) {
            comps.push((n.clone(), t.rsplit("::").next().unwrap_or(t).to_string()));
        }
    }
    // An inherited form: the ancestor's components are its type's already.
    let ancestor_ty = ancestor.map(|a| {
        let unit = unit.with_file_name(format!("{}.nim", a.module));
        unit_form_type(&unit, &a.form)
    });
    if let Some(a) = ancestor {
        comps.retain(|(n, _)| !a.has(n));
    }
    let frame = forms::is_frame(info) && ancestor.is_none();
    // The project's frames the form holds: (class, unit module, type).
    let dir = unit.parent().unwrap_or(Path::new("."));
    let mut held: Vec<(String, String, String)> = Vec::new();
    for (_, class) in &comps {
        if held.iter().any(|(c, _, _)| c.eq_ignore_ascii_case(class)) {
            continue;
        }
        if let Some((module, file)) = forms::frame_unit(dir, class)? {
            let fty = unit_form_type(&self_unit_path(&file), class);
            held.push((class.clone(), module, fty));
        }
    }
    let form = if info.root.is_empty() { ty } else { &info.root };
    let mut s = format!(
        "## The form {form} ({rfm_name}), generated by Final Forge from the designer:\n\
         ## do not edit it, it is rewritten when the form changes.  The form's\n\
         ## handlers are in {unit_name}.\n\n\
         import cclform\n\
         export cclform\n"
    );
    for (_, module, _) in &held {
        s.push_str(&format!("import {module}  # a frame this form holds\n"));
    }
    match (ancestor, &ancestor_ty) {
        (Some(a), Some(aty)) => s.push_str(&format!(
            "import {m}\nexport {m}\n\n\
             type {ty}* = object of {aty}\n  ## The form, inheriting {af} ({m}.nim): its components and handlers\n  ## are this form's too; `self.button1` is its component `button1`.\n\n\
             const {rfm_const}* = staticRead(\"{rfm_name}\")\n  ## The form's text, as the designer saved it (what it changes of {af}).\n",
            m = a.module,
            af = a.form,
        )),
        _ if frame => s.push_str(&format!(
            "\ntype {ty}* = object of Component\n  ## The frame {form}, a user component the project's forms hold: `self`\n  ## is the instance an event is in, `self.button1` its component `button1`.\n\n\
             const {rfm_const}* = staticRead(\"{rfm_name}\")\n  ## The frame's text, as the designer saved it.\n"
        )),
        _ => s.push_str(&format!(
            "\ntype {ty}* = object of {root_class}\n  ## The form: `self.button1` is its component `button1`.\n\n\
             const {rfm_const}* = staticRead(\"{rfm_name}\")\n  ## The form's text, as the designer saved it.\n"
        )),
    }
    // What the form loads: its text, after its ancestors'; how it binds
    // its handlers (an inherited form: its ancestor's first).
    let create = match (ancestor, &ancestor_ty) {
        (Some(a), Some(aty)) => {
            let inherited: Vec<String> = a
                .files
                .iter()
                .map(|f| format!("staticRead(\"{f}\")"))
                .collect();
            s.push_str(&format!("const {stem}Chain* = [{}, {rfm_const}]\n  ## The texts the form loads: its ancestors' first.\n", inherited.join(", ")));
            format!(
                "cclCreateInheritedProc({ty}, {aty}, {stem}Chain, {rfm_const}, {}, \"{unit_name}\")",
                inherited.join(" & \"\\n\" & ")
            )
        }
        _ => format!("cclCreateProc({ty}, {rfm_const}, {rfm_const}, \"{unit_name}\")"),
    };
    if !comps.is_empty() {
        s.push('\n');
    }
    for (name, class) in &comps {
        let id = nim_ident(name);
        if let Some((_, module, fty)) = held.iter().find(|(c, _, _)| c.eq_ignore_ascii_case(class))
        {
            s.push_str(&format!("proc {id}*(self: {ty}): {fty} = {fty}(raw: self.raw, id: self.find(\"{name}\").id)\n  ## The frame {class} `{name}` ({module}.nim): `self.{name}.button1`.\n"));
            continue;
        }
        match forms::typed_class(class) {
            Some(c) => s.push_str(&format!("proc {id}*(self: {ty}): {c} = as{c}(self.find(\"{name}\"))\n  ## The {c} `{name}`.\n")),
            None => s.push_str(&format!("proc {id}*(self: {ty}): Component = self.find(\"{name}\")\n  ## `{name}`, a {class} (a class the bindings have no type for: its properties by name, `self.{name}[\"Caption\"]`).\n")),
        }
    }
    let mut seen: Vec<String> = ancestor.map(|a| a.classes.clone()).unwrap_or_default();
    let mut reg = match &ancestor_ty {
        Some(aty) => format!("  {aty}.registerClasses(app)\n"),
        None => String::new(),
    };
    let mut statements = ancestor_ty.is_some();
    for c in std::iter::once(info.root_class.clone())
        .filter(|_| ancestor.is_none() && !frame)
        .chain(comps.iter().map(|(_, c)| c.clone()))
        .filter(|c| !c.is_empty())
    {
        if seen.iter().any(|x| x.eq_ignore_ascii_case(&c)) {
            continue;
        }
        seen.push(c.clone());
        if let Some((_, module, _)) = held.iter().find(|(h, _, _)| h.eq_ignore_ascii_case(&c)) {
            reg.push_str(&format!(
                "  # {c}: a frame of the project ({module}.nim registers it)\n"
            ));
            continue;
        }
        statements = true;
        match forms::typed_class(&c) {
            Some(b) => reg.push_str(&format!("  app.register({b})\n")),
            None => reg.push_str(&format!(
                "  app.registerClass(\"{c}\")  # by name: links every class\n"
            )),
        }
    }
    if !statements {
        reg.push_str("  discard app\n");
    }
    if frame {
        s.push_str(&format!("\nproc registerInnerClasses*(T: typedesc[{ty}]; app: App) =\n  ## Registers the classes inside the frame (only they are linked in).\n{reg}"));
        s.push_str(&format!(
            "\ntemplate bindHandlers*(T: typedesc[{ty}]) {{.dirty.}} =\n  ## Defines `{ty}.registerClasses(app)`, which registers the frame as a\n  ## class the forms can hold, each method its .rfm names bound to the proc\n  ## of that name in {unit_name} (written at its end, so it sees the procs\n  ## above it).\n  cclFrameProc({ty}, {rfm_const}, {rfm_const}, \"{unit_name}\")\n"
        ));
        return Ok(s);
    }
    s.push_str(&format!("\nproc registerClasses*(T: typedesc[{ty}]; app: App) =\n  ## Registers the classes the form uses (only they are linked in).\n{reg}"));
    s.push_str(&format!(
        "\ntemplate bindHandlers*(T: typedesc[{ty}]) {{.dirty.}} =\n  ## Defines `{ty}.create(app)`, which loads the form with each method its\n  ## .rfm names bound to the proc of that name in {unit_name} (written at\n  ## its end, so it sees the procs above it).\n  {create}\n"
    ));
    Ok(s)
}

/// The unit of the form in `rfm` (`frame1.rfm` → `frame1.nim`).
fn self_unit_path(rfm: &Path) -> PathBuf {
    NimUnits.unit_path(rfm)
}

/// The text of a new unit for the form of type `ty` (`form`, saved as
/// `rfm_name`).
fn unit_text(stem: &str, form: &str, ty: &str, rfm_name: &str) -> String {
    format!(
        "## Event handlers of {form} ({rfm_name}).\n\
         ##\n\
         ## Final Forge adds a proc here when you double-click an event; the rest\n\
         ## of the file is yours.  The form's components are in {stem}_form.nim,\n\
         ## which Final Forge keeps in step with the designer: `self.button1` is\n\
         ## the button.\n\n\
         import {stem}_form\n\
         export {stem}_form\n\n\
         {BIND_MARKER}\n\
         bindHandlers({ty})\n"
    )
}

/// The 0-based line where new handlers go: before the `bindHandlers`
/// line (and its marker), else at the end.
fn insert_line(text: &str) -> usize {
    let lines: Vec<&str> = text.lines().collect();
    match lines.iter().rposition(|l| l.starts_with("bindHandlers(")) {
        Some(i) if i > 0 && lines[i - 1].starts_with("# rust-studio:") => i - 1,
        Some(i) => i,
        None => lines.len(),
    }
}

impl NimUnits {
    /// Writes the form module of `unit` (and the unit when missing).
    fn write_module(
        &self,
        unit: &Path,
        form: &str,
        fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        let (_, info) = forms::unit_form(unit, form)?;
        let ty = unit_form_type(unit, form);
        let ancestor = forms::AncestorUnit::of(&forms::form_file_of(unit))?;
        let module = form_module_text(unit, &ty, &info, fields, ancestor.as_ref())?;
        let (text, mut changed) = forms::unit_or_new(unit, || {
            let stem = unit
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let rfm_name = forms::form_file_of(unit)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            unit_text(&stem, form, &ty, &rfm_name)
        })?;
        changed |= forms::write_if_changed(&form_module_path(unit), &module)?;
        // The unit ends with its form's create.
        if !text.lines().any(|l| l.starts_with("bindHandlers(")) {
            let eol = forms::eol_of(&text);
            let mut t = text.trim_end().to_string();
            t.push_str(&format!(
                "{eol}{eol}{BIND_MARKER}{eol}bindHandlers({ty}){eol}"
            ));
            forms::save_unit(unit, &t)?;
            changed = true;
        }
        Ok(changed)
    }

    /// The syntax of the main module's lists.
    fn main_syntax() -> MainSyntax {
        MainSyntax {
            comment: "#",
            module_line: |m| format!("import {m}"),
            parse_module: |l| {
                l.strip_prefix("import ")
                    .map(|m| m.split('#').next().unwrap_or("").trim().to_string())
                    .filter(|m| !m.is_empty() && !m.contains([',', ' ']))
            },
            register_lines: |m, f, _| vec![format!("{m}.{f}.registerClasses(app)")],
            create_line: |m, f| format!("discard {m}.{f}.create(app)"),
        }
    }

    /// The text of a new main module listing `units`.
    fn main_text(units: &[MainUnit]) -> String {
        let (modules, body) = Self::main_syntax().lists(units, "");
        format!(
            "## Created by Final Forge: the program and its forms (the project file,\n\
             ## Delphi's .dpr).  Final Forge keeps the lists between its `rust-studio:`\n\
             ## lines; the rest is yours.\n\n\
             {modules}\n\
             # Only the classes the forms use are registered, and so linked in.\n\
             let app = newApp()\n\
             {body}\
             app.run()\n"
        )
    }

    /// The main-module entry of the form `rfm`.
    fn main_unit(&self, rfm: &Path, form: &str) -> std::io::Result<MainUnit> {
        Ok(MainUnit {
            module: crate::designer::codegen::unit_module(rfm),
            form: unit_form_type(&self.unit_path(rfm), form),
            auto_create: forms::Listing::of(rfm)?.auto_create,
        })
    }
}

impl FormUnits for NimUnits {
    fn lowercase_names(&self) -> bool {
        true
    }
    fn unit_path(&self, rfm: &Path) -> PathBuf {
        let module = crate::designer::codegen::unit_module(rfm);
        rfm.with_file_name(format!("{module}.nim"))
    }
    fn handler_name(&self, method: &str) -> String {
        forms::camel(method)
    }
    fn new_unit(&self, form: &str, rfm: &str) -> String {
        let rfm = Path::new(rfm);
        let stem = crate::designer::codegen::unit_module(rfm);
        let rfm_name = rfm
            .file_name()
            .map(|f| f.to_string_lossy().to_string())
            .unwrap_or_default();
        unit_text(&stem, form, &form_type_for(form), &rfm_name)
    }
    fn sync_components(
        &self,
        unit: &Path,
        form: &str,
        fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        self.write_module(unit, form, fields)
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
        if !unit.exists() || !form_module_path(unit).exists() {
            self.write_module(unit, form, &[])?;
        }
        let text = std::fs::read_to_string(unit)?;
        if let Some(p) = handler_proc(&text, method) {
            // The first line of its body after its doc comment (1-based).
            let lines: Vec<&str> = text.lines().collect();
            let first = (p.line + 1..p.end_line.max(p.line + 1))
                .find(|&i| {
                    !lines
                        .get(i)
                        .is_some_and(|l| l.trim_start().starts_with("##"))
                })
                .unwrap_or(p.line);
            return Ok(first + 1);
        }
        forms::unit_form(unit, form)?;
        let name = forms::camel(method);
        let ty = unit_form_type(unit, form);
        let sender = forms::typed_class_of_type(sender).unwrap_or_else(|| "Component".into());
        let args = forms::args_name(args)
            .map(|a| format!("; args: {a}"))
            .unwrap_or_default();
        let note = if name == method {
            String::new()
        } else {
            format!(" (`{method}` in the form)")
        };
        let eol = forms::eol_of(&text);
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        let at = insert_line(&text);
        let mut stub = Vec::new();
        if at > 0 && !lines[at - 1].trim().is_empty() {
            stub.push(String::new());
        }
        stub.push(format!(
            "proc {}(self: {ty}; sender: {sender}{args}) =",
            nim_ident(&name)
        ));
        stub.push(format!("  ## Handles `{event}`{note}."));
        stub.push("  discard".into());
        let body = at + stub.len();
        stub.push(String::new());
        lines.splice(at..at, stub);
        forms::save_unit(unit, &forms::join_lines(&lines, eol, &text))?;
        // Its module's create binds it once the .rfm names it.
        self.write_module(unit, form, &[])?;
        Ok(body)
    }
    fn rename_handler(&self, unit: &Path, old: &str, new: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some(p) = handler_proc(&text, old) else {
            return Ok(false);
        };
        if handler_proc(&text, new).is_some() {
            return Ok(false);
        }
        let new_name = forms::camel(new);
        let out = forms::respell(&text, handler_words(&text, &p), &nim_ident(&new_name))
            .replace(&format!(" (`{old}` in the form)"), "");
        if out == text {
            return Ok(false);
        }
        forms::save_unit(unit, &out)?;
        Ok(true)
    }
    fn handler_has_code(&self, unit: &Path, method: &str) -> bool {
        let Ok(text) = std::fs::read_to_string(unit) else {
            return false;
        };
        handler_proc(&text, method).is_some_and(|p| body_has_code(&text, &p))
    }
    fn remove_handler(&self, unit: &Path, method: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some(p) = handler_proc(&text, method) else {
            return Ok(false);
        };
        if body_has_code(&text, &p) {
            return Ok(false);
        }
        let lines: Vec<&str> = text.lines().collect();
        let mut start = p.line;
        if start > 0 && lines[start - 1].trim().is_empty() {
            start -= 1;
        }
        let out: Vec<String> = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < start || *i >= p.end_line)
            .map(|(_, l)| l.to_string())
            .collect();
        forms::save_unit(unit, &forms::join_lines(&out, forms::eol_of(&text), &text))?;
        Ok(true)
    }
    fn handlers(&self, text: &str) -> Vec<UnitHandler> {
        procs(text)
            .into_iter()
            .filter_map(|p| {
                let params = proc_params(&p.params);
                (params.first()?.0 == "self").then(|| {
                    let ty = |n: &str| params.iter().find(|(k, _)| k == n).map(|(_, t)| t.clone());
                    let sender = ty("sender")
                        .filter(|s| s != "Component")
                        .unwrap_or_else(|| "dyn Component".into());
                    let args =
                        ty("args").map_or_else(|| "()".to_string(), |a| forms::ccl_args_of(&a));
                    UnitHandler {
                        method: p.name.clone(),
                        sender,
                        args,
                    }
                })
            })
            .collect()
    }
    fn handler_line(&self, text: &str, method: &str) -> Option<usize> {
        handler_proc(text, method).map(|p| p.line)
    }
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf> {
        let src = dir.join("src");
        std::fs::create_dir_all(&src)?;
        let name = package_ident(dir);
        if nimble_path(dir).is_none() {
            std::fs::write(
                dir.join(format!("{name}.nimble")),
                nimble_file(&name, "A program made with Final Forge"),
            )?;
        }
        let runtime = Runtime::for_project(dir);
        let _ = runtime.seed();
        write_config(dir, &runtime)?;
        let rfm = src.join("unit1.rfm");
        let main = main_module(dir);
        if !main.exists() {
            let unit = MainUnit {
                module: "unit1".into(),
                form: form_type_for(form),
                auto_create: true,
            };
            std::fs::write(&main, Self::main_text(&[unit]))?;
        }
        let unit = self.unit_path(&rfm);
        if !unit.exists() {
            std::fs::write(&unit, self.new_unit(form, &rfm.to_string_lossy()))?;
        }
        Ok(rfm)
    }
    fn ensure_project_files(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
    ) -> std::io::Result<Vec<PathBuf>> {
        let mut written = Vec::new();
        if nimble_path(dir).is_none() {
            let name = package_ident(dir);
            let p = dir.join(format!("{name}.nimble"));
            std::fs::write(&p, nimble_file(&name, "A program made with Final Forge"))?;
            written.push(p);
        }
        let runtime = Runtime::for_project(dir);
        let _ = runtime.seed();
        if write_config(dir, &runtime)? {
            written.push(dir.join("config.nims"));
        }
        let unit = self.unit_path(rfm);
        if !unit.exists() || !form_module_path(&unit).exists() {
            self.write_module(&unit, form, &[])?;
            written.push(unit.clone());
        }
        let main = main_module(dir);
        let in_src = rfm
            .parent()
            .is_some_and(|p| super::same_file(p, main.parent().unwrap_or(dir)));
        let entry = self.main_unit(rfm, form)?;
        if !main.exists() && in_src {
            std::fs::write(&main, Self::main_text(&[entry]))?;
            written.push(main);
        } else if in_src && let Ok(old) = std::fs::read_to_string(&main) {
            let first = forms::Listing::of(rfm)?.data_module;
            if let Some(new) = Self::main_syntax().add_unit(&old, &entry, first) {
                forms::save_unit(&main, &new)?;
                written.push(main);
            }
        }
        Ok(written)
    }
    fn main_file(&self, dir: &Path) -> Option<PathBuf> {
        Some(main_module(dir))
    }
    fn project_units(&self, main_text: &str) -> Vec<String> {
        Self::main_syntax().modules(main_text)
    }
    fn add_project_unit(
        &self,
        dir: &Path,
        rfm: &Path,
        form: &str,
        first: bool,
    ) -> std::io::Result<bool> {
        let main = main_module(dir);
        let Ok(old) = std::fs::read_to_string(&main) else {
            return Ok(false);
        };
        match Self::main_syntax().add_unit(&old, &self.main_unit(rfm, form)?, first) {
            Some(new) => forms::save_unit(&main, &new).map(|_| true),
            None => Ok(false),
        }
    }
    fn remove_project_unit(&self, main_text: &str, module: &str) -> Option<String> {
        Self::main_syntax().remove_unit(main_text, module)
    }
    fn generated_files(&self, unit: &Path) -> Vec<PathBuf> {
        vec![form_module_path(unit)]
    }
}

/// The handlers of the Skia / Material Gallery (see `common::GALLERY_HANDLERS`); components in lower case.
fn fill_gallery(text: &str) -> String {
    let t = text.replacen(
        "proc filledButtonClick(",
        "var clicks = 0\n\nproc filledButtonClick(",
        1,
    );
    let t = super::common::replace_after(
        &t,
        "proc filledButtonClick(",
        "  discard\n",
        "  inc clicks\n  self.appBar.caption = \"Filled clicked \" & $clicks & \"x\"\n",
    );
    let t = super::common::replace_after(
        &t,
        "proc darkSwitchChange(",
        "  discard\n",
        "  # The Material look, dark or light (a runtime built for Skia).\n  discard ccl_material_dark(self.raw, int32(self.darkSwitch.getBool(\"On\")))\n",
    );
    super::common::replace_after(
        &t,
        "proc navSelect(",
        "  discard\n",
        "  const pages = [\"Material\", \"Modern\", \"Classic\", \"Data\", \"Dialogs\"]\n  self.appBar.caption = pages[args.value]\n",
    )
}

/// The demo's click handler filled in (a `clicks` variable before the proc, the counting body); components in lower case.
fn fill_demo(text: &str) -> String {
    text.replacen(
        "proc button1Click(self: Form1; sender: Button) =\n  ## Handles `OnClick`.\n  discard\n",
        "var clicks = 0\n\nproc button1Click(self: Form1; sender: Button) =\n  ## Handles `OnClick`.\n  inc clicks\n  self.label1.caption = \"Clicked \" & $clicks & \" time\" & (if clicks == 1: \"\" else: \"s\")\n",
        1,
    )
}

/// Gives the form of a template `OnCreate = form1Create` (the name the designer gives the handler) and writes the handler:
/// it sets `target`'s caption (`self` for the form), the way properties are set in Nim.
fn add_on_create(rfm: &Path, target: &str, caption: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(rfm)?;
    std::fs::write(
        rfm,
        text.replacen(
            "  Caption = 'Form1'\n",
            "  Caption = 'Form1'\n  OnCreate = form1Create\n",
            1,
        ),
    )?;
    let unit = NimUnits.unit_path(rfm);
    NimUnits.add_handler(&unit, "Form1", "form1Create", "OnCreate", "()", "Form")?;
    let body = format!(
        "  # Runs when the form is created.  A property is set by assigning to it:\n  # this is how properties are set in Nim.\n  {target}.caption = \"{caption}\"\n"
    );
    let t = std::fs::read_to_string(&unit)?;
    std::fs::write(
        &unit,
        t.replacen(
            "## Handles `OnCreate`.\n  discard\n",
            &format!("## Handles `OnCreate`.\n{body}"),
            1,
        ),
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_set_a_property_in_oncreate() {
        crate::register();
        for (key, set) in [
            (
                "nim_button_demo",
                "self.label1.caption = \"Set by OnCreate\"",
            ),
            (
                "nim_application",
                "self.caption = \"Form1 - set by OnCreate\"",
            ),
        ] {
            let d = scratch(key);
            let rfm = Nim.create_from_template(key, &d).unwrap();
            let form = std::fs::read_to_string(&rfm).unwrap();
            assert!(
                form.contains("  Caption = 'Form1'\n  OnCreate = form1Create\n"),
                "{form}"
            );
            let unit = std::fs::read_to_string(NimUnits.unit_path(&rfm)).unwrap();
            assert!(
                unit.contains("proc form1Create(self: Form1; sender: Form) =")
                    && unit.contains(set),
                "{unit}"
            );
            assert!(
                key != "nim_button_demo"
                    || (unit.contains("proc button1Click")
                        && unit.contains("self.label1.caption = \"Clicked \"")),
                "{unit}"
            );
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn names_components_in_lower_case() {
        assert!(NimUnits.lowercase_names());
        assert!(
            super::super::common::button_demo_rfm(NimUnits.lowercase_names())
                .contains("object button1: Button")
        );
    }

    #[test]
    fn the_mask_knows_nim_comments_and_strings() {
        crate::register();
        let text = "x = \"a # b\" # c\n#[ block #[ nested ]# ]# y\nz = r\"C:\\\" & '#' & 1'i32\nw = \"\"\"tri\n\" \"\"\" & v";
        let m = code_mask(text);
        let code: String = text
            .char_indices()
            .filter(|(i, _)| m[*i])
            .map(|(_, c)| c)
            .collect();
        assert!(
            code.contains("x = ") && !code.contains("a # b") && !code.contains(" c"),
            "{code}"
        );
        assert!(code.contains(" y") && !code.contains("nested"), "{code}");
        assert!(code.contains("z = r") && !code.contains("C:"), "{code}");
        assert!(code.contains("1'i32") && !code.contains("'#'"), "{code}");
        assert!(code.contains(" & v") && !code.contains("tri"), "{code}");
    }

    const UNIT: &str = "## Handlers.\n\nimport unit1_form\nexport unit1_form\n\nproc button1Click(self: Form1; sender: Button) =\n  ## Handles `OnClick`.\n  discard\n\nproc edit1KeyDown(self: Form1; sender: Edit; args: KeyArgs) =\n  if args.key == 13:\n    # Enter\n    self.Button1.click()\n\n# a note\nproc helper(a, b: int): int = a + b\n\nproc `type`(self: Form1; sender: Component) = discard\n\n# rust-studio: x\nbindHandlers(Form1)\n";

    #[test]
    fn procs_and_their_bodies_are_found() {
        crate::register();
        let ps = procs(UNIT);
        let names: Vec<&str> = ps.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["button1Click", "edit1KeyDown", "helper", "type"]);
        assert_eq!((ps[0].line, ps[0].end_line), (5, 8));
        assert_eq!(
            (ps[1].line, ps[1].end_line),
            (9, 13),
            "the comment inside is the body's"
        );
        assert_eq!(
            proc_params(&ps[2].params),
            [
                ("a".to_string(), "int".to_string()),
                ("b".into(), "int".into())
            ]
        );
        assert!(
            !body_has_code(UNIT, &ps[0])
                && body_has_code(UNIT, &ps[1])
                && body_has_code(UNIT, &ps[2])
                && !body_has_code(UNIT, &ps[3])
        );
        let hs = NimUnits.handlers(UNIT);
        assert_eq!(hs.len(), 3, "{hs:?}");
        assert_eq!(
            hs[0],
            UnitHandler {
                method: "button1Click".into(),
                sender: "Button".into(),
                args: "()".into()
            }
        );
        assert_eq!(hs[1].args, "KeyArgs");
        assert_eq!(hs[2].sender, "dyn Component");
        assert_eq!(NimUnits.handler_line(UNIT, "Button1Click"), Some(5));
        assert_eq!(
            NimUnits.handler_line(UNIT, "button1_click"),
            Some(5),
            "Nim ignores underscores"
        );
        assert_eq!(insert_line(UNIT), 19);
        assert_eq!(nim_ident("type"), "`type`");
        // Forward declarations have no body; a file may end anywhere.
        assert!(
            procs("proc f(a: int)\n").is_empty()
                && procs("proc f(a: int").is_empty()
                && procs("proc").is_empty()
        );
        assert_eq!(
            procs("proc f(a: int,\n       b: int) =\n  discard").len(),
            1
        );
        assert!(nim_eq("button1Click", "button1_click") && !nim_eq("Button1Click", "button1Click"));
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-nim-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_unit_gets_stubs_renames_and_loses_empty_handlers() {
        crate::register();
        let d = scratch("unit");
        let rfm = d.join("unit1.rfm");
        std::fs::write(&rfm, "object Form1: Form\n  object Button1: Button\n    OnClick = button1Click\n  end\n  object Edit1: Edit\n    OnKeyDown = edit1KeyDown\n  end\n  object Gauge1: NoSuchGauge\n  end\nend\n").unwrap();
        let unit = NimUnits.unit_path(&rfm);
        assert!(unit.ends_with("unit1.nim"));
        NimUnits
            .sync_components(&unit, "Form1", &[("Memo1".into(), "Memo".into())])
            .unwrap();
        let module = std::fs::read_to_string(form_module_path(&unit)).unwrap();
        assert!(module.contains("type Form1* = object of Form"), "{module}");
        assert!(
            module.contains("const unit1Rfm* = staticRead(\"unit1.rfm\")"),
            "{module}"
        );
        assert!(
            module.contains("cclCreateProc(Form1, unit1Rfm, unit1Rfm, \"unit1.nim\")"),
            "{module}"
        );
        if !forms::bound_classes().is_empty() {
            assert!(
                module.contains(
                    "proc Button1*(self: Form1): Button = asButton(self.find(\"Button1\"))"
                ),
                "{module}"
            );
            assert!(
                module.contains("proc Memo1*(self: Form1): Memo"),
                "unsaved components too: {module}"
            );
            assert!(
                module.contains("proc Gauge1*(self: Form1): Component"),
                "{module}"
            );
            assert!(
                module.contains("app.register(Button)")
                    && module.contains("app.registerClass(\"NoSuchGauge\")"),
                "{module}"
            );
        }
        let line = NimUnits
            .add_handler(&unit, "Form1", "button1Click", "OnClick", "()", "Button")
            .unwrap();
        let line2 = NimUnits
            .add_handler(
                &unit,
                "Form1",
                "edit1KeyDown",
                "OnKeyDown",
                "KeyArgs",
                "Edit",
            )
            .unwrap();
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(text.contains("proc button1Click(self: Form1; sender: Button) =\n  ## Handles `OnClick`.\n  discard\n"), "{text}");
        assert!(
            text.contains("proc edit1KeyDown(self: Form1; sender: Edit; args: KeyArgs) ="),
            "{text}"
        );
        assert!(
            text.trim_end().ends_with("bindHandlers(Form1)"),
            "the create stays last: {text}"
        );
        assert_eq!(text.lines().nth(line - 1).unwrap().trim(), "discard");
        assert_eq!(text.lines().nth(line2 - 1).unwrap().trim(), "discard");
        assert_eq!(
            NimUnits
                .add_handler(&unit, "Form1", "Button1Click", "OnClick", "()", "Button")
                .unwrap(),
            line,
            "once"
        );
        // Renamed: the proc and its uses.
        std::fs::write(&unit, text.replace("bindHandlers(Form1)", "proc other(self: Form1) =\n  self.edit1KeyDown(default(Edit), default(KeyArgs))\n\nbindHandlers(Form1)")).unwrap();
        assert!(
            NimUnits
                .rename_handler(&unit, "edit1KeyDown", "edit1Enter")
                .unwrap()
        );
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(
            text.contains("proc edit1Enter(self: Form1; sender: Edit; args: KeyArgs)")
                && text.contains("self.edit1Enter(default")
                && !text.contains("edit1KeyDown"),
            "{text}"
        );
        assert!(!NimUnits.rename_handler(&unit, "noSuch", "other").unwrap());
        // Removed only when empty.
        assert!(!NimUnits.handler_has_code(&unit, "button1Click"));
        assert!(NimUnits.remove_handler(&unit, "button1Click").unwrap());
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(!text.contains("button1Click"), "{text}");
        std::fs::write(
            &unit,
            text.replace(
                "args: KeyArgs) =\n  ## Handles `OnKeyDown`.\n  discard",
                "args: KeyArgs) =\n  ## Handles `OnKeyDown`.\n  echo args.key",
            ),
        )
        .unwrap();
        assert!(NimUnits.handler_has_code(&unit, "edit1Enter"));
        assert!(!NimUnits.remove_handler(&unit, "edit1Enter").unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_project_is_a_nimble_package_listing_its_forms() {
        crate::register();
        let d = scratch("proj").join("my-app");
        std::fs::create_dir_all(&d).unwrap();
        let rfm = NimUnits.create_project(&d, "Form1").unwrap();
        std::fs::write(&rfm, crate::lang::NEW_FORM_RFM).unwrap();
        NimUnits
            .sync_components(&NimUnits.unit_path(&rfm), "Form1", &[])
            .unwrap();
        NimUnits.ensure_project_files(&d, &rfm, "Form1").unwrap();
        assert!(Nim.is_project(&d));
        let nimble = std::fs::read_to_string(d.join("my_app.nimble")).unwrap();
        assert!(
            nimble.contains("bin           = @[\"my_app\"]")
                && nimble.contains("binDir        = \"bin\""),
            "{nimble}"
        );
        assert_eq!(
            executable(&d),
            d.join("bin")
                .join(format!("my_app{}", std::env::consts::EXE_SUFFIX))
        );
        let main = std::fs::read_to_string(d.join("src").join("my_app.nim")).unwrap();
        assert!(
            main.contains("import unit1\n# rust-studio: end of modules")
                && main.contains("unit1.Form1.registerClasses(app)")
                && main.contains("discard unit1.Form1.create(app)\n# rust-studio: end\napp.run()"),
            "{main}"
        );
        let config = std::fs::read_to_string(d.join("config.nims")).unwrap();
        assert!(
            config.contains(RUNTIME_MARKER) && config.contains("cclLibDir="),
            "{config}"
        );
        assert_eq!(
            config_text(Some(&config), &Runtime::for_project(&d)),
            None,
            "up to date"
        );
        let mine = format!("{config}switch(\"define\", \"mine\")\n");
        assert_eq!(
            config_text(Some(&mine), &Runtime::for_project(&d)),
            None,
            "the rest is yours"
        );
        // A second form joins the main module.
        let rfm2 = d.join("src").join("unit2.rfm");
        std::fs::write(&rfm2, "object Form2: Form\nend\n").unwrap();
        NimUnits
            .sync_components(&NimUnits.unit_path(&rfm2), "Form2", &[])
            .unwrap();
        NimUnits.ensure_project_files(&d, &rfm2, "Form2").unwrap();
        let main = std::fs::read_to_string(d.join("src").join("my_app.nim")).unwrap();
        assert_eq!(NimUnits.project_units(&main), ["unit1", "unit2"]);
        assert!(main.contains("discard unit2.Form2.create(app)"), "{main}");
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }

    #[test]
    fn nimble_output_is_read() {
        crate::register();
        let d = Path::new("/p");
        let m = parse_nim_line(
            d,
            " Nim Output /p/src/unit1.nim(8, 25) Error: undeclared identifier: 'x'",
        )
        .unwrap();
        assert_eq!(
            (m.level.as_str(), m.line, m.column, m.file.as_deref()),
            ("error", 8, 25, Some(Path::new("/p/src/unit1.nim")))
        );
        let w = parse_nim_line(d, "        ... (55, 14) Warning: unit1.nim: the form names label1Click, but there is no proc [User]").unwrap();
        assert_eq!((w.level.as_str(), w.file.clone()), ("warning", None));
        assert!(w.text.starts_with("unit1.nim: the form names label1Click"));
        let c = parse_nim_line(d, "        ... /p/src/a.nim(3, 1) Hint: 'y' is declared but not used [XDeclaredButNotUsed]").unwrap();
        assert_eq!(c.level, "hint");
        for noise in [
            "      Info: using /usr/sbin/nim for compilation",
            "   Building nim1/nim1 using c backend",
            "    Error:  Build failed for the package: nim1",
            "        ...  (7, 6): 'defined'",
        ] {
            assert_eq!(parse_nim_line(d, noise), None, "{noise}");
        }
    }

    #[test]
    fn windows_paths_and_the_msvc_settings() {
        crate::register();
        let rt = Runtime {
            root: PathBuf::from(
                r"C:\Users\Jo Smith\AppData\Local\FinalForge\ccl-runtime\windows-x86_64-1",
            ),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        let lines = runtime_lines(&rt);
        assert!(lines.contains("const cclRuntime = \"C:/Users/Jo Smith/AppData/Local/FinalForge/ccl-runtime/windows-x86_64-1\"") && !lines.contains('\\'), "{lines}");
        assert!(
            lines.contains("when defined(windows):")
                && lines.contains("switch(\"cc\", \"vcc\")")
                && lines.contains("switch(\"passC\", \"/MD\")"),
            "{lines}"
        );
        // nimble on Windows prints absolute paths with a drive letter.
        let m = parse_nim_line(Path::new(r"C:\p"), r" Nim Output C:\Users\Jo Smith\p (1)\src\unit1.nim(8, 25) Error: undeclared identifier: 'x'").unwrap();
        assert_eq!((m.line, m.column, m.level.as_str()), (8, 25, "error"));
        assert!(
            m.file
                .unwrap()
                .ends_with(r"C:\Users\Jo Smith\p (1)\src\unit1.nim")
        );
        // A single file compiled against the runtime: the same, as switches.
        let s = runtime_switches(&rt);
        assert!(
            s[0].starts_with("--path:") && s[1].starts_with("-d:cclLibDir="),
            "{s:?}"
        );
        assert_eq!(s.contains(&"--cc:vcc".to_string()), cfg!(windows), "{s:?}");
        // A project that chooses its C compiler keeps it.
        assert!(
            sets_c_compiler(&runtime_lines(&rt))
                && sets_c_compiler("--cc:clang\n")
                && sets_c_compiler("cc = gcc\n")
        );
        assert!(!sets_c_compiler(
            "# switch(\"cc\", \"vcc\")\nswitch(\"define\", \"x\")\n--app:gui\n"
        ));
    }

    #[test]
    fn inherited_forms_and_frames_get_their_modules() {
        crate::register();
        let d = scratch("inherit").join("src");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("unit1.rfm"), "object Form1: Form\n  object Button1: Button\n    OnClick = button1Click\n  end\nend\n").unwrap();
        std::fs::write(d.join("frame1.rfm"), "object Frame1: Frame\n  object Button1: Button\n    OnClick = button1Click\n  end\n  object Label1: Label\n  end\nend\n").unwrap();
        std::fs::write(d.join("unit2.rfm"), "inherited Form2: Form1\n  inherited Button1: Button\n    Caption = 'Two'\n  end\n  object Edit1: Edit\n  end\n  object Frame11: Frame1\n  end\nend\n").unwrap();
        for (rfm, form) in [
            ("unit1.rfm", "Form1"),
            ("frame1.rfm", "Frame1"),
            ("unit2.rfm", "Form2"),
        ] {
            NimUnits
                .sync_components(&NimUnits.unit_path(&d.join(rfm)), form, &[])
                .unwrap();
        }
        let frame = std::fs::read_to_string(d.join("frame1_form.nim")).unwrap();
        assert!(
            frame.contains("type Frame1* = object of Component")
                && frame.contains("proc registerInnerClasses*(T: typedesc[Frame1]; app: App) =")
                && frame.contains("cclFrameProc(Frame1, frame1Rfm, frame1Rfm, \"frame1.nim\")"),
            "{frame}"
        );
        assert!(
            !frame.contains("app.register(Frame)"),
            "the frame is registered as its own class: {frame}"
        );
        let heir = std::fs::read_to_string(d.join("unit2_form.nim")).unwrap();
        assert!(
            heir.contains("import unit1\nexport unit1")
                && heir.contains("type Form2* = object of Form1")
                && heir.contains("const unit2Chain* = [staticRead(\"unit1.rfm\"), unit2Rfm]"),
            "{heir}"
        );
        assert!(heir.contains("cclCreateInheritedProc(Form2, Form1, unit2Chain, unit2Rfm, staticRead(\"unit1.rfm\"), \"unit2.nim\")"), "{heir}");
        assert!(
            heir.contains("  Form1.registerClasses(app)\n")
                && !heir.contains("registerClass(\"Form1\")"),
            "the ancestor's classes through it: {heir}"
        );
        assert!(heir.contains("import frame1  # a frame this form holds") && heir.contains("proc Frame11*(self: Form2): Frame1 = Frame1(raw: self.raw, id: self.find(\"Frame11\").id)") && heir.contains("# Frame1: a frame of the project (frame1.nim registers it)"), "{heir}");
        if !forms::bound_classes().is_empty() {
            assert!(
                heir.contains("proc Edit1*(self: Form2): Edit") && !heir.contains("proc Button1*"),
                "only its own components: {heir}"
            );
        }
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }
}

#[cfg(test)]
mod rename_tests {
    #[test]
    fn the_skia_gallery_template_is_a_designed_form_with_handlers_and_an_android_target() {
        use crate::lang::FormUnits;
        crate::register();
        // KEEP_GALLERY_DIR=<folder>: makes the project there and leaves it (to build it by hand).
        let keep = std::env::var_os("KEEP_GALLERY_DIR").map(std::path::PathBuf::from);
        let d = keep.clone().unwrap_or_else(|| {
            std::env::temp_dir()
                .join(format!("rs-nim-gal-{}", std::process::id()))
                .join("gallery")
        });
        let _ = std::fs::remove_dir_all(if keep.is_some() {
            &d
        } else {
            d.parent().unwrap()
        });
        std::fs::create_dir_all(&d).unwrap();
        let rfm = crate::lang::by_id("nim")
            .unwrap()
            .create_from_template("nim_skia_gallery", &d)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&rfm).unwrap(),
            crate::lang::common::gallery_rfm(true)
        );
        let unit = std::fs::read_to_string(super::NimUnits.unit_path(&rfm)).unwrap();
        for h in [
            "proc filledButtonClick(",
            "proc darkSwitchChange(",
            "proc navSelect(",
        ] {
            assert!(unit.contains(h), "{h}\n{unit}");
        }
        assert!(
            unit.contains("inc clicks")
                && unit.contains("ccl_material_dark")
                && unit.contains("pages[args.value]")
                && !unit.contains("  discard\n"),
            "{unit}"
        );
        let form =
            std::fs::read_to_string(super::form_module_path(&super::NimUnits.unit_path(&rfm)))
                .unwrap();
        assert!(
            form.contains("appBar") && form.contains("MdAppBar"),
            "{form}"
        );
        assert!(crate::lang::capi::wants_skia(&d));
        assert!(
            std::fs::read_to_string(super::main_module(&d))
                .unwrap()
                .contains("newApp(widgetset = \"skia\")")
        );
        assert!(
            d.join("android/AndroidManifest.xml").is_file()
                && d.join("src/android_shim.c").is_file()
        );
        let ps = std::fs::read_to_string(d.join("build-android.ps1")).unwrap();
        assert!(
            ps.contains("--noMain:on")
                && ps.contains(&format!("src\\{}.nim", super::package_ident(&d))),
            "{ps}"
        );
        if keep.is_none() {
            let _ = std::fs::remove_dir_all(d.parent().unwrap());
        }
    }

    #[test]
    fn saving_the_scratch_project_renames_nim_packages() {
        crate::register();
        let base = std::env::temp_dir().join(format!("rs-copy-n-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // Nim: the package, its program and main module.
        let (from, to) = (
            base.join("n").join("project1"),
            base.join("n").join("My App"),
        );
        std::fs::create_dir_all(&from).unwrap();
        crate::lang::by_id("nim")
            .unwrap()
            .create_from_template("nim_application", &from)
            .unwrap();
        std::fs::create_dir_all(from.join("bin")).unwrap();
        crate::designer::codegen::copy_project(&from, &to).unwrap();
        assert!(!to.join("bin").exists() && to.join("src").join("my_app.nim").is_file());
        assert!(
            std::fs::read_to_string(to.join("my_app.nimble"))
                .unwrap()
                .contains("bin           = @[\"my_app\"]")
        );
        let _ = std::fs::remove_dir_all(&base);
    }
}
