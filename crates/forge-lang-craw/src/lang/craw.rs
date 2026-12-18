//! Craw: a Python-like language that transpiles to Rust
//! (<https://github.com/raviteja-bhupatiraju/Craw>).  Final Forge treats
//! it as a language of its own:
//!
//! * `.craw` sources and `.crawform` designer forms; a project is a folder
//!   with a `craw.toml` (`name`, `entry`; made by File > New > Other), and
//!   a loose `.craw` file runs on its own;
//! * highlighting by a line scanner ([`super::craw_highlight`]) that
//!   the language server's semantic tokens refine;
//! * `craw lsp` (stdio) for completion, hover, signature help, go to
//!   definition, references, rename, symbols, folding, formatting, inlay
//!   hints, code actions, call hierarchy and diagnostics; the `craw/*`
//!   requests for forms and the project (`features/craw.rs`);
//! * F9 / Ctrl+F9: Debug uses the interpreter by default; Release or the
//!   compiled run mode uses `craw build [--debug] <entry>` and runs the program;
//!   Run > Run Without Compiling runs the interpreter (`craw repl`) instead;
//!   Craw: REPL opens `craw repl` in a terminal;
//! * debugging with `craw dap` (the interpreter under the debugger:
//!   [`super::craw_debug`]).
//!
//! The tools are one executable, `craw`, with the modes `repl`, `lsp` and `dap`; an older Craw
//! has the executables `crawler`, `craw-lsp` and `craw-dap` beside a `craw` without modes, and
//! these are used when no `craw` is found, or when one of them is beside the `craw` found and that
//! `craw` does not answer `craw repl --capabilities` ([`super::craw_tools`]).
//!
//! Where the tools are: the path set in Tools > Options > Languages (the
//! compiler `craw`; the older executables are looked for
//! beside it), else the `CRAW_BIN_DIR` environment variable, the folder
//! the installer bundles them in (`craw\` beside the IDE's program on
//! Windows, `craw/` elsewhere), the `PATH` and `~/.cargo/bin`.  `craw`
//! needs `rustc` to compile; the interpreter, the server and the debugger
//! do not.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ccl::extra::CodeLanguage;
use serde_json::json;

use super::craw_tools::{self, Mode};
use super::{
    BuildCallback, BuildMessage, Comments, Language, LanguageServer, ProjectTemplate, ToolPaths,
    Toolchain, parse_build_line,
};
use crate::designer::build::{BuildStep, Job, LineKind};

/// Craw.
pub struct Craw;

/// The project file.
pub const PROJECT_FILE: &str = "craw.toml";

const TEMPLATES: &[ProjectTemplate] = &[
    ProjectTemplate {
        lang: "craw",
        key: "craw_application",
        title: "Craw: Application",
        description: "An empty main form (Form1, 480 x 360, centered) with its paired unit and the program that shows it. A Craw program with one empty form: main.crawform (Form1, ready for components from the palette) and main.craw (its event handlers and the program, which loads the form with ui.load_form and shows a real window). The form opens in the visual designer (Alt+F12 shows its text); double-click an event there to write its handler. F9 builds and runs it.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_button_demo",
        title: "Craw: Button and Event Demo",
        description: "The empty form plus button1 (Click me) and label1 (Ready); the click handler is already written in main.craw and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working at once. Needs the Craw tools and, to compile, Rust, like Craw: Application.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_console",
        title: "Craw: Console Application",
        description: "A program without a window (hello world; a function, a data class, pipes and a comprehension): craw.toml and src/main.craw (a function, a data class, pipes and a comprehension). F9 runs it in the interpreter by default; Release or the compiled run mode builds it with craw build (Craw writes Rust and rustc compiles it). craw lsp gives completion, hover, diagnostics, rename and the rest. Needs the Craw tools (craw) and, to compile, Rust.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_library",
        title: "Craw: Library",
        description: "A reusable library with one function and a test. craw.toml, src/<name>.craw (the library) and src/test_<name>.craw, whose def test_* functions the Test Explorer runs. Needs the Craw tools (craw) and, to compile, Rust.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_shared_library",
        title: "Craw: Shared Library (C ABI)",
        description: "A shared library that C, Rust, Python (ctypes) or C# can call: a .dll on Windows, a .so on Linux. src/mathlib.craw holds the functions (add, fib, is_prime, dot of two arrays, a string function, a counter behind an opaque handle), src/rust/c_api.rs the extern \"C\" layer that exports them (status codes, out pointers, a free function for strings and handles), include/mathlib.h the C header, examples/c/main.c and examples/python/use.py the callers, and scripts/build.sh and build.ps1 the build. craw has no library mode, so Build (F9) runs the script: craw build checks the project, then rustc compiles the generated Rust as a cdylib. Nothing runs; the library lands in dist/. Needs the Craw tools and Rust.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_python_extension_pyo3",
        title: "Craw: Python Extension (PyO3)",
        description: "A native Python module whose functions and class are written in Craw and exposed with PyO3, the Craw counterpart of the Rust Python Extension template. src/craw_ext.craw holds word_count, checksum (FNV-1a), stats (a dict; ValueError for an empty list or a non-number) and the state functions of a Counter class, src/rust/py_api.rs the #[pymodule], #[pyfunction]s and an unsendable #[pyclass] that call them, src/rust/registry.rs the registry that connects the two, tests/test_module.py the pytest tests, and scripts/build.sh and build.ps1 the build. craw has no library mode, so Build (F9) runs the script: craw build builds pyo3 (craw.toml [dependencies]) and checks the project, then rustc compiles the generated Rust as a cdylib. Nothing runs; the module lands in dist/ as craw_ext.so (craw_ext.pyd on Windows). Needs the Craw tools, Rust and Python 3.9 or newer.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_components",
        title: "Craw: Components and Forms",
        description: "A Craw program with components: src/ui.craw (Control, Form and Button with published properties and a Click event), src/main.crawform (the form: objects, properties and event wiring, checked by craw lsp) and src/main.craw, which builds the form and presses the button. F9 runs it.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_android_app",
        title: "Craw: Android App",
        description: "A Material app for Android phones and a Skia window on the desktop, designed in the form designer: main.crawform (an app bar, a navigation bar, cards, a list tile, switches, a check box, a text field, a slider, a progress bar, segmented buttons and a floating action button, aligned and anchored so it adapts to the screen, Material Light) and main.craw (its handlers, plus a Rust interop card: inline rust: blocks and functions of rust/helpers.rs). Pick the target in the Run target box (This Computer (Skia window), or an Android device or emulator) and press F9. Needs the Craw tools, Rust, cargo-ndk, the Android SDK and CCL's Android library (see ANDROID.md of Craw).",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_android_gallery",
        title: "Craw: Android Gallery (all controls)",
        description: "The whole control set as designed forms, for Android and a Skia window: Shell.crawform (the navigation shell) and one form per page (Material, Modern, Classic, Data, Dialogs, All controls; the same forms as the Rust gallery, as .crawform), loaded by main.craw. The All page ends with a Rust interop section: inline rust: blocks and functions of rust/helpers.rs computing live values. Pick the target in the Run target box and press F9.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_skia_gallery",
        title: "Craw: Skia / Material Gallery",
        description: "The full control set in a form designed here (main.crawform): a Material app bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls, with handlers written in Craw (main.craw): the Filled button counts its clicks in the app bar, the switch turns the dark theme on and off, the navigation bar names its page. It runs in a Skia window (Run target: This Computer (Skia window); ccl-widgetset says so, so CCL's library is built with Skia for the project once). Needs the Craw tools and Rust.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_control_gallery",
        title: "Craw: Control Gallery (all controls)",
        description: "The CCL Component Gallery in Craw, for the default desktop window (native Windows or GTK, not Skia): all 29 pages of the Rust gallery in its 12 categories, from Basics to Packages, as designed forms (Shell.crawform for the window, one .crawform per page). main.craw puts each page into its tab, makes the data of the data pages (a CSV file, JSON files and a SQLite file in the temporary folder, through a rust: block), and handles the events as the Rust gallery does where Craw can (the others write into the status line). What Craw's classes cannot hold is left out: the Gantt chart's tasks, the paint box and draw grid drawing, icons and the standard action classes' own behavior. Needs the Craw tools and Rust.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_rust_interop",
        title: "Craw: Rust Interop",
        description: "Craw and Rust in one program: main.crawform (a form whose buttons run Rust), main.craw (handlers with inline rust: blocks and ®( ) expressions, and calls to the functions of src/rust/helpers.rs: a checksum, a struct with methods, a HashMap, Rust-side formatting), plus buttons that show Craw's own features: data classes with gather/mask and match, pipes and composition, lazy generators, templates and macros, Ok/Err and ??, components with events, and matrices with slicing and src/rust/helpers.rs, a module of the program. Inline Rust and the Rust file get rust-analyzer's completion, hover, go to definition and error checking. F9 builds and runs it. Needs the Craw tools, Rust and rust-analyzer.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_login_sample",
        title: "Craw: Login Form (sample)",
        description: "A sample, not the starting point of an application (that is Craw: Application, an empty form): main.crawform (a sign-in form of the standard ui components) and main.craw (its event handlers and the program, which loads the form with ui.load_form and shows a real window). The form opens in the visual designer (Alt+F12 shows its text); double-click an event there to write its handler. F9 builds and runs it.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "craw",
        key: "craw_benchmark_lab",
        title: "Craw: Benchmark Lab (sample)",
        description: "A GUI benchmark suite with actual Craw/Rust snippets, six workloads, warmups, repeated timing statistics, checksum validation and CSV export. Runs samples between UI events and supports cancellation. Measures the current execution mode, including interop call overhead. Needs updated Craw tools, Rust and the Craw UI library.",
        runs: true,
        form: true,
    },
];

impl Language for Craw {
    fn custom_highlighter(
        &self,
        path: &Path,
    ) -> Option<Box<dyn ccl::extra::codeedit::Highlighter>> {
        custom_highlighter(path)
    }
    fn run_env(&self, toolchain: &str, dir: &Path) -> Vec<(String, String)> {
        run_env_in(toolchain, dir)
    }
    fn extra_tool(&self, spec_id: &str, configured: &str) -> Option<PathBuf> {
        (spec_id == "craw-ui")
            .then(|| find_ccl_lib(configured))
            .flatten()
    }
    fn is_library_tool(&self, spec_id: &str) -> bool {
        spec_id == "craw-ui"
    }
    fn tour_env(&self, tool: &Path) -> Option<Vec<(String, String)>> {
        // `craw run` runs rustc: the Rust toolchain's folder is on the path; the tools' folder and CCL's library, for lessons that `import ui` (lesson 21).
        let mut env = run_env(&tool.to_string_lossy());
        env.extend(rust_path().map(|p| ("PATH".to_string(), p)));
        Some(env)
    }
    fn debug(&self) -> Option<&'static dyn super::debug::DebugSupport> {
        Some(&super::craw_debug::CrawDebug)
    }
    fn entry_form(&self, dir: &Path) -> Option<PathBuf> {
        let text = std::fs::read_to_string(entry_of(dir)?).ok()?;
        let name = entry_form_name(&text)?;
        Some(dir.join(name)).filter(|p| p.is_file())
    }
    fn add_form_to_project(&self, dir: &Path) -> Option<std::io::Result<PathBuf>> {
        Some(super::craw_forms::add_form_to_project(dir))
    }
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "craw" => {
                CrawCompiler.locate(&paths.toolchain).is_some() && CrawLsp.command(paths).is_some()
            }
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        "craw"
    }
    fn name(&self) -> &'static str {
        "Craw"
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        crate::model::symbols::frontend("craw")
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["craw", "crawform"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &[PROJECT_FILE]
    }
    /// A `craw.toml`, or the `tour.toml` of the Craw tour.
    fn is_project(&self, dir: &Path) -> bool {
        dir.join(PROJECT_FILE).is_file()
            || std::fs::read_to_string(dir.join(super::tours::MARKER))
                .ok()
                .and_then(|t| super::tours::parse(&t))
                .is_some_and(|t| t.language == "craw")
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "#",
            block: None,
        }
    }
    /// Python's grammar is the base (comment keys, brackets, indentation
    /// folds); the editor replaces its colors with
    /// [`super::craw_highlight`]'s ([`custom_highlighter`]).
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Python
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&CrawCompiler)
    }
    fn build_command_line(&self, profile: &str) -> String {
        if is_release(profile) {
            "craw build".into()
        } else if super::craw_modes::run_mode() == super::craw_modes::RunMode::Interpreted {
            "craw repl (the Craw interpreter: nothing to compile)".into()
        } else {
            "craw build --debug".into()
        }
    }
    fn build(
        &self,
        dir: &Path,
        profile: &str,
        program: &Path,
        on_event: BuildCallback,
    ) -> Option<Job> {
        let entry = entry_for_build(dir);
        let Some(entry) = entry else {
            let steps = vec![BuildStep::Work {
                status: format!("Looking for the entry file of {}", dir.display()),
                work: Box::new(|| {
                    Err(
                        "no .craw entry file: add `entry = \"src/main.craw\"` to craw.toml"
                            .to_string(),
                    )
                }),
            }];
            return Some(crate::designer::build::start_steps(steps, None, on_event));
        };
        use super::craw_modes as modes;
        let release = is_release(profile);
        let runtime = project_runtime(dir);
        let mut steps = runtime.as_ref().map(runtime_steps).unwrap_or_default();
        // A shared library or a Python extension is built by its script (never interpreted, never run).
        if let Some(library) = super::craw_shared_library::steps(dir, program, release)
            .or_else(|| super::craw_python_extension_pyo3::steps(dir, program, release))
        {
            steps.extend(library);
            return Some(crate::designer::build::start_steps(steps, None, on_event));
        }
        let configured = program.to_string_lossy().to_string();
        let crawler = find_interpreter(&configured);
        let wanted = if modes::requires_compilation(dir, &entry)
            && !crawler
                .as_ref()
                .is_some_and(|(p, lead)| super::craw_capabilities::supports_rust_interop(p, lead))
        {
            if !release && modes::run_mode() == modes::RunMode::Interpreted {
                steps.push(modes::note_step(
                    "Rust interop requires compilation: using craw build --debug.".into(),
                ));
            }
            modes::RunMode::Compiled
        } else {
            modes::run_mode()
        };
        match modes::effective(wanted, release, crawler.is_some()) {
            Ok(modes::RunMode::Interpreted) => {
                if let Some((crawler, lead)) = crawler {
                    let (mut run, launcher) = modes::steps(
                        dir,
                        &entry,
                        (&crawler, &lead),
                        &run_env_for(&configured, runtime.as_ref()),
                    );
                    steps.append(&mut run);
                    return Some(crate::designer::build::start_steps(
                        steps,
                        Some(launcher),
                        on_event,
                    ));
                }
            }
            Ok(modes::RunMode::Compiled) => {}
            Err(why) => steps.push(modes::note_step(why)),
        }
        steps.extend(build_steps(dir, program, &entry, release));
        // A program with forms is a window program on Windows: Craw writes console programs, so no console window opens only once the header says so.
        if cfg!(windows) && modes::is_gui_project(dir, &entry) {
            steps.push(modes::gui_step(program_of(&entry)));
        }
        Some(crate::designer::build::start_steps(
            steps,
            Some(program_of(&entry)),
            on_event,
        ))
    }
    fn templates(&self) -> &'static [ProjectTemplate] {
        TEMPLATES
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        let name = project_name(dir);
        std::fs::create_dir_all(dir.join("src"))?;
        std::fs::write(dir.join(PROJECT_FILE), project_file(&name))?;
        let ignore = dir.join(".gitignore");
        if !ignore.exists() {
            std::fs::write(ignore, ".craw/\n")?;
        }
        let main = dir.join("src").join("main.craw");
        match key {
            "craw_console" => {
                std::fs::write(&main, CONSOLE_MAIN)?;
                std::fs::write(
                    dir.join("README.md"),
                    format!(
                        "# {name}\n\nA Craw console program made with Final Forge.\n\n- F9 runs it in the interpreter by default. Release or the compiled run mode uses `craw build` and runs the compiled program.\n"
                    ),
                )?;
            }
            "craw_library" => {
                let ident = name.replace('-', "_");
                std::fs::write(
                    dir.join(PROJECT_FILE),
                    project_file(&name).replace("src/main.craw", &format!("src/{ident}.craw")),
                )?;
                let lib = dir.join("src").join(format!("{ident}.craw"));
                std::fs::write(
                    &lib,
                    "# A library made by Final Forge.\n\ndef add(a, b):\n    # The sum of a and b.\n    return a + b\n",
                )?;
                std::fs::write(
                    dir.join("src").join(format!("test_{ident}.craw")),
                    format!(
                        "import {ident}\n\ndef test_add():\n    assert {ident}.add(2, 3) == 5\n    assert {ident}.add(-1, 1) == 0\n"
                    ),
                )?;
                std::fs::write(
                    dir.join("README.md"),
                    format!(
                        "# {name}\n\nA Craw library made with Final Forge.\n\n- src/{ident}.craw is the library; other programs `import {ident}`.\n- src/test_{ident}.craw holds its tests: the Test Explorer runs each `def test_*`.\n"
                    ),
                )?;
                return Ok(lib);
            }
            "craw_shared_library" => return super::craw_shared_library::write(dir, &name),
            "craw_python_extension_pyo3" => {
                return super::craw_python_extension_pyo3::write(dir, &name);
            }
            "craw_benchmark_lab" => {
                std::fs::write(
                    dir.join(PROJECT_FILE),
                    project_file(&name).replace("src/main.craw", "main.craw"),
                )?;
                for (path, text) in [
                    (
                        "main.craw",
                        include_str!("../../templates/benchmark_lab/main.craw"),
                    ),
                    (
                        "main.crawform",
                        include_str!("../../templates/benchmark_lab/main.crawform"),
                    ),
                    (
                        "kernels.craw",
                        include_str!("../../templates/benchmark_lab/kernels.craw"),
                    ),
                    (
                        "rust/helpers.rs",
                        include_str!("../../templates/benchmark_lab/rust/helpers.rs"),
                    ),
                    (
                        "README.md",
                        include_str!("../../templates/benchmark_lab/README.md"),
                    ),
                ] {
                    let destination = dir.join(path);
                    if let Some(parent) = destination.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                    std::fs::write(destination, text)?;
                }
                return Ok(dir.join("main.crawform"));
            }
            "craw_application" | "craw_button_demo" | "craw_login_sample" | "craw_rust_interop" => {
                let (form, code) = match key {
                    "craw_application" => {
                        (super::craw_forms::EMPTY_FORM, super::craw_forms::EMPTY_MAIN)
                    }
                    "craw_button_demo" => (
                        super::craw_forms::BUTTON_DEMO_FORM,
                        super::craw_forms::BUTTON_DEMO_MAIN,
                    ),
                    "craw_rust_interop" => (
                        super::craw_forms::RUST_INTEROP_FORM,
                        super::craw_forms::RUST_INTEROP_MAIN,
                    ),
                    _ => (super::craw_forms::LOGIN_FORM, super::craw_forms::LOGIN_MAIN),
                };
                // The program runs in the project's folder, where `ui.load_form("main.crawform")` finds the form.
                let mut project = project_file(&name).replace("src/main.craw", "main.craw");
                if key == "craw_rust_interop" {
                    project.push_str(super::craw_forms::RUST_INTEROP_DEPENDENCIES);
                }
                std::fs::write(dir.join(PROJECT_FILE), project)?;
                std::fs::write(dir.join("main.crawform"), form)?;
                std::fs::write(dir.join("main.craw"), code)?;
                if key == "craw_rust_interop" {
                    // The program's Rust file: a module of the generated crate (`from rust.helpers import ...`).
                    std::fs::create_dir_all(dir.join("src").join("rust"))?;
                    std::fs::write(
                        dir.join("src").join("rust").join("helpers.rs"),
                        super::craw_forms::RUST_INTEROP_HELPERS,
                    )?;
                }
                let _ = std::fs::remove_dir(dir.join("src"));
                if key != "craw_login_sample" {
                    super::common::form_notes(
                        dir,
                        "Craw",
                        key == "craw_button_demo",
                        "main.craw",
                        if key == "craw_rust_interop" {
                            "F9 builds it with `craw build` and runs it; Run > Run Without Compiling uses the interpreter. `main.crawform` is the form.\n- `craw.toml` lists Rust crates under `[dependencies]` (`sha2`, `regex`): the first build downloads them from crates.io, so it needs an internet connection. The \"Crates\" button uses them from `src/rust/helpers.rs`, from an inline `rust:` block and from Craw."
                        } else {
                            "F9 builds it with `craw build` and runs it; Run > Run Without Compiling uses the interpreter. `main.crawform` is the form."
                        },
                        ".craw/\n",
                    )?;
                }
                return Ok(dir.join("main.crawform"));
            }
            "craw_skia_gallery" => {
                std::fs::write(
                    dir.join(PROJECT_FILE),
                    project_file(&name).replace("src/main.craw", "main.craw"),
                )?;
                std::fs::write(dir.join("main.crawform"), SKIA_GALLERY_FORM)?;
                std::fs::write(dir.join("main.craw"), SKIA_GALLERY_MAIN)?;
                std::fs::write(dir.join("ccl-widgetset"), "skia\n")?;
                let _ = std::fs::remove_dir(dir.join("src"));
                super::common::form_notes(
                    dir,
                    "Craw",
                    false,
                    "main.craw",
                    "F9 builds it with `craw build` and runs it in a Skia window (the CCL runtime is built once with Skia; `ccl-widgetset` says so). `main.crawform` is the form.",
                    ".craw/\n",
                )?;
                return Ok(dir.join("main.crawform"));
            }
            "craw_control_gallery" => {
                std::fs::write(
                    dir.join(PROJECT_FILE),
                    project_file(&name).replace("src/main.craw", "main.craw"),
                )?;
                for (file, text) in super::craw_control_gallery::FORMS {
                    std::fs::write(dir.join(file), text)?;
                }
                std::fs::write(dir.join("main.craw"), super::craw_control_gallery::MAIN)?;
                let _ = std::fs::remove_dir(dir.join("src"));
                super::common::form_notes(
                    dir,
                    "Craw",
                    false,
                    "main.craw",
                    "F9 builds it with `craw build` and runs it; Run > Run Without Compiling uses the interpreter. `Shell.crawform` is the window, and each page form is one page of the gallery.",
                    ".craw/\n",
                )?;
                return Ok(dir.join("Shell.crawform"));
            }
            "craw_android_app" | "craw_android_gallery" => {
                std::fs::write(
                    dir.join(PROJECT_FILE),
                    project_file(&name).replace("src/main.craw", "main.craw"),
                )?;
                let _ = std::fs::remove_dir(dir.join("src"));
                return super::craw_android::create_template(key, dir, &name);
            }
            "craw_components" => {
                std::fs::write(dir.join("src").join("ui.craw"), UI_CRAW)?;
                std::fs::write(dir.join("src").join("main.crawform"), MAIN_FORM)?;
                std::fs::write(&main, COMPONENTS_MAIN)?;
            }
            _ => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Unsupported,
                    format!("Craw has no template {key}"),
                ));
            }
        }
        Ok(main)
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&CrawLsp)
    }
    /// A form's code is the `.craw` of the same name (`craw_forms::CrawUnits`).
    fn form_units(&self) -> Option<&dyn super::FormUnits> {
        Some(&super::craw_forms::CrawUnits)
    }
    /// A Rust file of the project's `rust/` (or `src/rust/`) folder: rust-analyzer reads it as a module of the
    /// program's shadow crate, `.craw/shadow` beside the entry (made by `craw shadow`).
    fn rust_root_for(&self, path: &Path) -> Option<PathBuf> {
        rust_root_of(path)
    }
    fn is_rust_module(&self, path: &Path) -> bool {
        is_rust_module(path)
    }
    fn lsp_language_id(&self, path: &Path) -> &'static str {
        if is_form(path) { "crawform" } else { "craw" }
    }
    /// `def test_*` functions and `class TestX` methods, run by the interpreter.
    fn tests(&self) -> Option<&'static dyn super::testing::TestSupport> {
        Some(&super::craw_tests::CrawTests)
    }
}

/// The Craw project and entry of a Rust file in the project's `rust/` (or `src/rust/`) folder, without making anything.
fn rust_module_project(path: &Path) -> Option<(PathBuf, PathBuf)> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rs"))
    {
        return None;
    }
    let project = path
        .ancestors()
        .skip(1)
        .find(|d| d.join(PROJECT_FILE).is_file())?;
    let entry = entry_of(project)?;
    let entry_dir = entry.parent()?;
    let in_rust_folder = [
        entry_dir.join("rust"),
        entry_dir.join("src").join("rust"),
        project.join("rust"),
        project.join("src").join("rust"),
    ]
    .iter()
    .any(|d| path.starts_with(d));
    in_rust_folder.then(|| (project.to_path_buf(), entry))
}

/// Whether `path` is a Rust module of a Craw program (its shadow crate reads it), whatever else the project is.
pub fn is_rust_module(path: &Path) -> bool {
    rust_module_project(path).is_some()
}

/// The shadow crate folder for a project Rust file (`craw shadow` makes it): see [`Language::rust_root_for`].
pub fn rust_root_of(path: &Path) -> Option<PathBuf> {
    let (project, entry) = rust_module_project(path)?;
    let project = project.as_path();
    let entry_dir = entry.parent()?;
    let shadow = entry_dir.join(".craw").join("shadow");
    // Made fresh (about a second): the folder list of rust-project.json and the program's Rust must be current.
    if let Some(craw) = find_tool("craw", "") {
        let mut cmd = std::process::Command::new(craw);
        cmd.arg("shadow")
            .arg(&entry)
            .arg(&shadow)
            .current_dir(project)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        if let Some(p) = rust_path() {
            cmd.env("PATH", p);
        }
        crate::workflow::hide_console(&mut cmd);
        let _ = cmd.status();
    }
    (shadow.join("rust-project.json").is_file() || shadow.join("Cargo.toml").is_file())
        .then_some(shadow)
}

fn is_release(profile: &str) -> bool {
    profile.to_ascii_lowercase().contains("release")
}

/// The form file named by the last top-level `ui.load_form("X.crawform")` of a program (the one it shows).
fn entry_form_name(text: &str) -> Option<String> {
    text.lines()
        .rev()
        .filter(|l| !l.starts_with([' ', '\t', '#']))
        .find_map(|l| {
            let rest = &l[l.find("load_form(\"")? + "load_form(\"".len()..];
            let name = &rest[..rest.find('"')?];
            name.to_ascii_lowercase()
                .ends_with(".crawform")
                .then(|| name.to_string())
        })
}

/// Whether `path` is a designer form (`.crawform`).
pub fn is_form(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("crawform"))
}

/// Whether `path` is a Craw source file (not a form).
pub fn is_source(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("craw"))
}

/// The highlighter the editor uses for Craw file `path`, instead of the
/// Python grammar's colors (`None`: not a Craw file).
pub fn custom_highlighter(path: &Path) -> Option<Box<dyn ccl::extra::codeedit::Highlighter>> {
    if is_form(path) {
        Some(Box::new(super::craw_highlight::CrawFormHighlighter))
    } else if is_source(path) {
        Some(Box::new(super::craw_highlight::CrawHighlighter))
    } else {
        None
    }
}

// ---- projects ---------------------------------------------------------------------

/// A name for the project in `dir` (its folder's, as a valid file stem).
pub fn project_name_of(dir: &Path) -> String {
    project_name(dir)
}

fn project_name(dir: &Path) -> String {
    let n = crate::designer::codegen::package_name(dir);
    if n.is_empty() { "craw_app".into() } else { n }
}

fn project_file(name: &str) -> String {
    format!(
        "# A Craw project: Final Forge builds `entry` with `craw build` and runs it.\n[project]\nname = \"{name}\"\nentry = \"src/main.craw\"\n"
    )
}

/// A field of `craw.toml`'s `[project]` table, unquoted.
pub(super) fn project_field(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| {
            v.split('#')
                .next()
                .unwrap_or("")
                .trim()
                .trim_matches('"')
                .to_string()
        })
    })
}

/// The entry file of the project in `dir`: `entry` of its `craw.toml`,
/// else `src/main.craw`, `main.craw`, or the only `.craw` file there.
pub fn entry_of(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join(PROJECT_FILE)).unwrap_or_default();
    if let Some(e) = project_field(&text, "entry").filter(|e| !e.is_empty()) {
        return Some(dir.join(e));
    }
    for rel in ["src/main.craw", "main.craw"] {
        if dir.join(rel).is_file() {
            return Some(dir.join(rel));
        }
    }
    // A Craw tour has lessons, not a main program: building it builds the first lesson (as the other languages' tours do).
    let first_lesson = std::fs::read_to_string(dir.join(super::tours::MARKER))
        .ok()
        .and_then(|t| super::tours::parse(&t))
        .filter(|t| t.language == "craw")
        .and_then(|t| t.lessons.first().map(|l| dir.join(&l.file)))
        .filter(|p| p.is_file());
    if first_lesson.is_some() {
        return first_lesson;
    }
    let only: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_source(p))
        .collect();
    (only.len() == 1).then(|| only[0].clone())
}

/// The program `craw build` makes of `entry`: `.craw/<stem>` beside it.
pub fn program_of(entry: &Path) -> PathBuf {
    let stem = entry
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "main".into());
    entry
        .parent()
        .unwrap_or(Path::new("."))
        .join(".craw")
        .join(format!("{stem}{}", std::env::consts::EXE_SUFFIX))
}

static ENTRY_OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The next [`Language::build`] builds `entry` (a loose `.craw` file run
/// with F9) instead of the project's entry file.
pub fn set_entry_override(entry: Option<PathBuf>) {
    *ENTRY_OVERRIDE.lock().unwrap_or_else(|e| e.into_inner()) = entry;
}

/// The entry file the next build or debug run uses: a loose file's
/// override (taken), else the project's.
pub fn entry_for_build(dir: &Path) -> Option<PathBuf> {
    // LANG-16: the override belongs to the folder of the loose file; a build of any
    // other folder drops it instead of building the stray file.
    take_entry_override()
        .filter(|e| {
            e.parent().is_some_and(|p| {
                p == dir
                    || matches!((p.canonicalize(), dir.canonicalize()), (Ok(a), Ok(b)) if a == b)
            })
        })
        .or_else(|| entry_of(dir))
}

fn take_entry_override() -> Option<PathBuf> {
    ENTRY_OVERRIDE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
}

/// The steps of `craw build [--debug] <entry>` in `dir`: its
/// `file:line:col: error: message` lines are compiler messages (rustc's
/// own, about the Rust Craw wrote into `.craw/`, too).
pub fn build_steps(dir: &Path, craw: &Path, entry: &Path, release: bool) -> Vec<BuildStep> {
    let mut args = vec!["build".to_string()];
    if !release {
        args.push("--debug".into());
    }
    args.push(entry.to_string_lossy().to_string());
    // craw runs rustc: the Rust toolchain's folder is on the path it gets.
    let env = rust_path()
        .map(|p| vec![("PATH".to_string(), p)])
        .unwrap_or_default();
    vec![BuildStep::Run {
        program: craw.to_path_buf(),
        args,
        dir: dir.to_path_buf(),
        env,
        read: Box::new(|root, line| {
            let plain = String::from_utf8_lossy(&super::strip_ansi(line.as_bytes())).to_string();
            match super::parse_build_line(root, &plain) {
                Some(m) => LineKind::Message(m),
                None => LineKind::Status(plain.trim_start().to_string()),
            }
        }),
        on_line: None,
    }]
}

/// `PATH` with the Rust toolchain's folder (cargo and rustc) in front.
pub fn rust_path() -> Option<String> {
    let bin = crate::designer::toolchain::cargo_bin_dir().filter(|d| d.is_dir())?;
    let mut dirs = vec![bin];
    dirs.extend(
        std::env::var_os("PATH")
            .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    std::env::join_paths(dirs)
        .ok()
        .map(|p| p.to_string_lossy().to_string())
}

// ---- runtime errors ---------------------------------------------------------------------

/// Reads the stderr of a running Craw program (the interpreter `craw repl`, or
/// a program `craw build` made), line by line, for its runtime error report:
///
/// ```text
/// src/main.craw:7:13: error: IndexError: list index out of range (index 5, length 3)
/// 7 |     return xs[5]
///   |              ^
///   at third (src/main.craw:7:13)
///   at <module> (src/main.craw:10:7)
/// ```
///
/// The first line has the shape of a compile error, so it is a message of
/// its own (the error, at the failing statement); each `at` line is a note
/// at the place that called down (`... N more frames` is a note without a
/// place). The source excerpt goes into the error's detail.
#[derive(Default)]
pub struct RuntimeErrorReader {
    error: Option<BuildMessage>,
    excerpt: Vec<String>,
    frames: Vec<(String, BuildMessage)>,
    elided: Option<String>,
}

impl RuntimeErrorReader {
    /// One line of the program's error output; the messages of a report it
    /// completes (or of a compile error it is).
    pub fn line(&mut self, dir: &Path, line: &str) -> Vec<BuildMessage> {
        let t = line.trim_end();
        if self.error.is_some() {
            if is_excerpt_line(t) {
                self.excerpt.push(t.to_string());
                return Vec::new();
            }
            if let Some((name, at)) = parse_frame_line(dir, t) {
                self.frames.push((name, at));
                return Vec::new();
            }
            if let Some(rest) = t
                .trim_start()
                .strip_prefix("... ")
                .filter(|r| r.ends_with("more frames"))
            {
                self.elided = Some(format!("... {rest}"));
                return Vec::new();
            }
        }
        // Anything else ends the report in progress, and may begin another.
        let out = self.finish();
        if let Some(m) = parse_build_line(dir, t)
            .filter(|m| m.file.as_deref().is_some_and(is_source) && m.is_error())
        {
            self.error = Some(m);
        }
        out
    }

    /// The report in progress, complete (call when the program ends).
    pub fn finish(&mut self) -> Vec<BuildMessage> {
        let Some(mut error) = self.error.take() else {
            return Vec::new();
        };
        let frames = std::mem::take(&mut self.frames);
        let excerpt = std::mem::take(&mut self.excerpt);
        let elided = self.elided.take();
        let mut detail = excerpt.join("\n");
        for (name, at) in &frames {
            detail.push_str(&format!(
                "\n  at {name} ({}:{}:{})",
                at.file
                    .as_deref()
                    .map(|f| f.display().to_string())
                    .unwrap_or_default(),
                at.line,
                at.column
            ));
        }
        error.detail = detail;
        let mut out = vec![error.clone()];
        for (i, (name, at)) in frames.into_iter().enumerate() {
            // The innermost frame is the error's own place.
            if i == 0 && at.file == error.file && at.line == error.line {
                continue;
            }
            out.push(BuildMessage {
                level: "note".into(),
                text: format!("at {name}"),
                ..at
            });
        }
        if let Some(e) = elided {
            out.push(BuildMessage {
                level: "note".into(),
                text: e,
                file: None,
                line: 0,
                column: 0,
                detail: String::new(),
            });
        }
        out
    }
}

/// `7 |     return xs[5]` and `  |              ^`: the excerpt of a report.
fn is_excerpt_line(t: &str) -> bool {
    let t = t.trim_start();
    match t.split_once('|') {
        Some((gutter, _)) => gutter.trim().chars().all(|c| c.is_ascii_digit()),
        None => false,
    }
}

/// `  at third (src/main.craw:7:13)` as the function and a note at the place.
fn parse_frame_line(dir: &Path, t: &str) -> Option<(String, BuildMessage)> {
    let rest = t.strip_prefix("  at ")?;
    let (name, place) = rest.rsplit_once(" (")?;
    let place = place.strip_suffix(')')?;
    let mut parts = place.rsplitn(3, ':');
    let (col, line, file) = (parts.next()?, parts.next()?, parts.next()?);
    let (col, line): (usize, usize) = (col.parse().ok()?, line.parse().ok()?);
    let path = Path::new(file);
    let file = if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    };
    Some((
        name.to_string(),
        BuildMessage {
            level: "note".into(),
            text: String::new(),
            file: Some(file),
            line,
            column: col,
            detail: String::new(),
        },
    ))
}

// ---- the tools -----------------------------------------------------------------------

/// The folders the Craw tools are installed in, best first: the
/// `CRAW_BIN_DIR` variable, the installer's `craw` folder beside the IDE,
/// Cargo's (`cargo install` puts them there) and `~/.craw/bin`.
pub fn tool_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(d) = std::env::var_os("CRAW_BIN_DIR").filter(|d| !d.is_empty()) {
        dirs.push(PathBuf::from(d));
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        dirs.push(exe_dir.join("craw"));
        dirs.push(exe_dir);
    }
    dirs.extend(crate::designer::toolchain::cargo_bin_dir());
    if let Some(h) = super::home_dir() {
        dirs.push(h.join(".craw").join("bin"));
    }
    dirs
}

/// Craw executable `name` (`craw`, or an older folder's `crawler`, `craw-lsp`, `craw-dap`): beside
/// the configured compiler `configured_craw` when that is set, else in
/// [`tool_dirs`], else on the `PATH`.
pub fn find_tool(name: &str, configured_craw: &str) -> Option<PathBuf> {
    let exe = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let configured = configured_craw.trim();
    if !configured.is_empty() {
        let craw = super::find_on_path(configured)?;
        if name == "craw" {
            return Some(craw);
        }
        return craw.parent().map(|d| d.join(&exe)).filter(|p| p.is_file());
    }
    // `CRAW_BIN_DIR` is an explicit choice; otherwise the newest copy wins (an old `cargo install`
    // in ~/.cargo/bin must not hide the installer's newer tools, nor the reverse).
    let mut found: Vec<PathBuf> = tool_dirs()
        .iter()
        .map(|d| d.join(&exe))
        .filter(|p| p.is_file())
        .collect();
    if let Some(p) = super::find_on_path(name)
        && !found.contains(&p)
    {
        found.push(p);
    }
    if let Some(d) = std::env::var_os("CRAW_BIN_DIR").filter(|d| !d.is_empty())
        && let Some(p) = found.iter().find(|p| p.parent() == Some(Path::new(&d)))
    {
        return Some(p.clone());
    }
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let mut best: Option<PathBuf> = None;
    for p in found {
        if best.as_ref().is_none_or(|b| modified(&p) > modified(b)) {
            best = Some(p);
        }
    }
    best
}

/// `path` with its modified date (`2026-10-27`), for messages that say which tool was used.
pub fn describe_tool(path: &Path) -> String {
    let days = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| (d.as_secs() / 86400) as i64);
    match days {
        Some(z) => {
            // civil-from-days
            let z = z + 719468;
            let era = z.div_euclid(146097);
            let doe = z.rem_euclid(146097);
            let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
            let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
            let mp = (5 * doy + 2) / 153;
            let d = doy - (153 * mp + 2) / 5 + 1;
            let m = if mp < 10 { mp + 3 } else { mp - 9 };
            let y = yoe + era * 400 + i64::from(m <= 2);
            format!("{} (dated {y:04}-{m:02}-{d:02})", path.display())
        }
        None => path.display().to_string(),
    }
}

// ---- the UI runtime (`import ui`) ------------------------------------------------------

/// The file name of CCL's C library, which a Craw program that imports `ui` loads
/// with dlopen / LoadLibrary (Craw's `docs/ui-library.md`).
pub use super::capi::ccl_lib_name;

/// Where CCL's C library for Craw programs is, best first: `CRAW_CCL_LIB`, beside the Craw
/// tools (the folder, its `lib` and `craw` subfolders and its parent: where Craw's own search
/// looks), the prebuilt runtime the installer carries (`ccl-runtime/<os>-<arch>/lib/dll/`, so a
/// Craw folder without its own copy serves), then the CCL runtime the IDE builds for Nim and Zig
/// projects (`lib/` or `lib/dll/` of a runtime folder of the cache; the newest).
pub fn find_ccl_lib(configured_craw: &str) -> Option<PathBuf> {
    let name = ccl_lib_name();
    if let Some(f) = std::env::var_os("CRAW_CCL_LIB")
        .map(PathBuf::from)
        .filter(|f| f.is_file())
    {
        return Some(f);
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    let tool_dir =
        find_tool("craw", configured_craw).and_then(|c| c.parent().map(Path::to_path_buf));
    for d in tool_dir.into_iter().chain(tool_dirs()) {
        for sub in [d.clone(), d.join("lib"), d.join("craw")] {
            dirs.push(sub);
        }
        if let Some(p) = d.parent() {
            dirs.push(p.to_path_buf());
            dirs.push(p.join("lib"));
        }
    }
    if let Some(lib) = super::capi_cache::find_prebuilt().map(|p| p.lib_dir()) {
        dirs.push(lib.join("dll"));
        dirs.push(lib);
    }
    if let Some(f) = dirs.iter().map(|d| d.join(name)).find(|f| f.is_file()) {
        return Some(f);
    }
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    std::fs::read_dir(super::capi::cache_root())
        .ok()?
        .flatten()
        .flat_map(|e| {
            [
                e.path().join("lib").join(name),
                e.path().join("lib").join("dll").join(name),
            ]
        })
        .filter(|f| f.is_file())
        .max_by_key(|f| modified(f))
}

/// The CCL runtime a Craw project needs beyond the default one: made with the component packages
/// its forms and `import charts` use (the Charts package), or with the Skia or terminal widgetset
/// when the Run target is one. `None`: the default runtime serves.
pub fn project_runtime(dir: &Path) -> Option<super::capi::Runtime> {
    let rt = super::capi::Runtime::for_project(dir);
    (!rt.packages.is_empty() || rt.skia || rt.tui).then_some(rt)
}

/// The shared library of `rt` that Craw programs load (`CRAW_CCL_LIB`).
pub fn runtime_lib_file(rt: &super::capi::Runtime) -> PathBuf {
    if cfg!(windows) {
        rt.dll_file()
    } else {
        rt.lib_dir().join(ccl_lib_name())
    }
}

/// The steps that prepare `rt` (cached: nothing runs when it is up to date), led by a status line
/// that says which packages go in.
pub fn runtime_steps(rt: &super::capi::Runtime) -> Vec<BuildStep> {
    let names: Vec<String> = rt
        .packages
        .iter()
        .map(|p| {
            if p.name == "ccl-charts" {
                "Charts".to_string()
            } else {
                p.name.clone()
            }
        })
        .collect();
    let _ = rt.seed();
    let status = if names.is_empty() {
        format!(
            "Preparing the CCL runtime with the {} widgetset",
            if rt.skia { "Skia" } else { "terminal" }
        )
    } else {
        format!(
            "Preparing the CCL runtime with the {} package{}",
            names.join(", "),
            if names.len() == 1 { "" } else { "s" }
        )
    };
    let mut steps = vec![BuildStep::Work {
        status,
        work: Box::new(|| Ok(())),
    }];
    steps.extend(rt.steps(&super::cargo_program()));
    steps
}

/// [`run_env`] for the program or script of the project in `dir`: when the project uses component
/// packages (a chart), `CRAW_CCL_LIB` is the runtime the IDE built with them.
pub fn run_env_in(configured_craw: &str, dir: &Path) -> Vec<(String, String)> {
    run_env_for(configured_craw, project_runtime(dir).as_ref())
}

/// [`run_env_in`] with the project's runtime already known.
pub fn run_env_for(
    configured_craw: &str,
    runtime: Option<&super::capi::Runtime>,
) -> Vec<(String, String)> {
    let mut env = run_env(configured_craw);
    if std::env::var_os("CRAW_CCL_LIB").is_none_or(|h| h.is_empty())
        && let Some(rt) = runtime
    {
        let lib = runtime_lib_file(rt);
        if lib.is_file() {
            env.retain(|(k, _)| k != "CRAW_CCL_LIB");
            env.push((
                "CRAW_CCL_LIB".to_string(),
                lib.to_string_lossy().to_string(),
            ));
        }
    }
    env
}

/// The environment a Craw program runs in under the IDE: no colors, `CRAW_HOME` (the folder of
/// the Craw tools, where programs look for `lib/ui.craw` and the library) and `CRAW_CCL_LIB`
/// (CCL's C library, when one is found), so `import ui` works from F9 and from the interpreter.
pub fn run_env(configured_craw: &str) -> Vec<(String, String)> {
    let mut env = vec![("NO_COLOR".to_string(), "1".to_string())];
    if std::env::var_os("CRAW_HOME").is_none_or(|h| h.is_empty())
        && let Some(dir) =
            find_tool("craw", configured_craw).and_then(|c| c.parent().map(Path::to_path_buf))
    {
        env.push(("CRAW_HOME".to_string(), dir.to_string_lossy().to_string()));
    }
    if std::env::var_os("CRAW_CCL_LIB").is_none_or(|h| h.is_empty())
        && let Some(lib) = find_ccl_lib(configured_craw)
    {
        env.push((
            "CRAW_CCL_LIB".to_string(),
            lib.to_string_lossy().to_string(),
        ));
    }
    env
}

/// The compiler driver: `craw`.
pub struct CrawCompiler;

impl Toolchain for CrawCompiler {
    fn program(&self) -> &'static str {
        "craw"
    }
    fn locate(&self, configured: &str) -> Option<PathBuf> {
        find_tool("craw", configured)
    }
    fn install_hint(&self) -> &'static str {
        "Install the Craw tools (craw, with craw repl, craw lsp and craw dap): cargo install --git https://github.com/raviteja-bhupatiraju/Craw (they go to ~/.cargo/bin), or set the path of craw in Tools > Options > Languages. The Windows installer bundles them in the craw folder beside Final Forge."
    }
}

/// `craw lsp`.
pub struct CrawLsp;

impl LanguageServer for CrawLsp {
    fn name(&self) -> &'static str {
        "Craw"
    }
    /// The configured server (a path, or a command line), else the one
    /// beside the compiler, else the first found.
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        let configured = paths.server.trim();
        if !configured.is_empty() {
            // A path (it may hold spaces), else a command line.
            if let Some(program) = super::find_on_path(configured) {
                let lead = craw_tools::mode_args(&program, Mode::Lsp);
                return Some((program, lead));
            }
            let mut words = configured.split_whitespace();
            let program = super::find_on_path(words.next()?)?;
            return Some((program, words.map(str::to_string).collect()));
        }
        find_mode(Mode::Lsp, &paths.toolchain)
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        let config = json!({
            "diagnostics": { "unresolved": true, "unused": true },
            "inlayHints": { "parameterNames": { "enable": true }, "typeHints": { "enable": true }, "returnTypeHints": { "enable": true } },
            // Inline Rust and the project's Rust files are checked by rust-analyzer (`clippy` when Tools > Options > Rust says so).
            "rust": { "enable": true, "check": crate::workflow::lint::check_command() }
        });
        crate::lsp::ServerSettings {
            initialization_options: config.clone(),
            section: "craw".into(),
            configuration: config,
        }
    }
    /// Any folder will do: Craw has no manifest it needs.
    fn needs_project(&self) -> bool {
        false
    }
    fn not_found(&self) -> (String, String) {
        ("Craw: not found (click for install help)".into(), "craw lsp was not found: Craw files are highlighted only (cargo install the Craw tools, or set the path in Tools > Options > Languages).".into())
    }
}

/// The program and leading arguments that run Craw tool `mode`: `craw lsp`, or an older Craw's
/// `craw-lsp` ([`craw_tools::choose`]).
pub fn find_mode(mode: Mode, configured_craw: &str) -> Option<(PathBuf, Vec<String>)> {
    let program = craw_tools::choose(
        find_tool("craw", configured_craw),
        find_tool(mode.legacy_name(), configured_craw),
        Path::is_file,
        super::craw_capabilities::knows_modes,
    )?;
    let lead = craw_tools::mode_args(&program, mode);
    Some((program, lead))
}

/// `craw dap`, the debug adapter.
pub fn find_dap(configured_craw: &str) -> Option<(PathBuf, Vec<String>)> {
    find_mode(Mode::Dap, configured_craw)
}

/// `craw repl`, the interpreter and REPL.
pub fn find_interpreter(configured_craw: &str) -> Option<(PathBuf, Vec<String>)> {
    find_mode(Mode::Repl, configured_craw)
}

// ---- templates -------------------------------------------------------------------------

const CONSOLE_MAIN: &str = r#"# A Craw program made by Final Forge.
# F9 uses the interpreter by default; Release or the compiled run mode uses craw build.

data Point(x, y = 0)

def norm2(p):
    return p.x * p.x + p.y * p.y

def greet(name):
    return f"Hello, {name}!"

print(greet("Craw"))

points = [Point(1, 2), Point(3, 4), Point(5)]
squares = [norm2(p) for p in points]
print("squared norms:", squares)

# Pipes pass a value on: x |> f is f(x).
[1, 2, 3, 4] |> sum |> print
"#;

/// The Skia / Material Gallery: the form every language's gallery shares, as a `.crawform` (generated by
/// `templates/skia_gallery/make_crawform.py`), and its handlers.
const SKIA_GALLERY_FORM: &str = include_str!("../../templates/skia_gallery/main.crawform");
const SKIA_GALLERY_MAIN: &str = include_str!("../../templates/skia_gallery/main.craw");

const UI_CRAW: &str = r#"# Components: classes the designer (.crawform files) can use.
# `published` properties show in the form; `event` is a multicast event.

component Control:
    published property caption = ""
    published property width = 100
    name = ""
    children = None
    event Click(sender)
    def init(self):
        self.children = []
    def add_child(self, c):
        self.children.append(c)
    def press(self):
        self.Click(self)

component Form extends Control:
    published property title = ""

component Button extends Control:
    published property default = False

# Handlers named in main.crawform (`on Click = ok_click`).
def ok_click(sender):
    print("clicked:", sender.caption)
"#;

const MAIN_FORM: &str = "# The main window.\nobject MainForm: Form\n    title = \"Demo\"\n\n    object OkButton: Button\n        caption = \"OK\"\n        on Click = ok_click\n";

const COMPONENTS_MAIN: &str = r#"from ui import *

# Build what main.crawform describes (craw/formGenerate writes this code for you).
form = Form()
form.title = "Demo"
ok = Button()
ok.caption = "OK"
ok.Click += ok_click
form.add_child(ok)

ok.press()
print(form.title, len(form.children))
"#;

#[cfg(test)]
mod tests {
    #[test]
    fn a_stray_entry_override_is_dropped_for_another_folder() {
        // LANG-16
        let other = std::env::temp_dir().join("ff-craw-other-folder");
        let loose = std::env::temp_dir()
            .join("ff-craw-loose-folder")
            .join("a.craw");
        set_entry_override(Some(loose.clone()));
        assert_ne!(entry_for_build(&other), Some(loose.clone()));
        assert_ne!(
            entry_for_build(loose.parent().unwrap()),
            Some(loose.clone()),
            "the override is gone after one build"
        );
        set_entry_override(Some(loose.clone()));
        assert_eq!(entry_for_build(loose.parent().unwrap()), Some(loose));
    }

    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rs-craw-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn craw_files_and_projects_are_recognised() {
        crate::register();
        let l = super::super::for_path(Path::new("a/main.craw")).unwrap();
        assert_eq!(l.id(), "craw");
        assert_eq!(
            super::super::for_path(Path::new("ui.CRAWFORM")).map(|l| l.id()),
            Some("craw")
        );
        assert_eq!(Craw.lsp_language_id(Path::new("ui.crawform")), "crawform");
        assert_eq!(Craw.lsp_language_id(Path::new("m.craw")), "craw");
        let dir = scratch("proj");
        assert!(!Craw.is_project(&dir));
        Craw.create_from_template("craw_console", &dir).unwrap();
        assert!(Craw.is_project(&dir));
        assert_eq!(super::super::of_project(&dir).map(|l| l.id()), Some("craw"));
        assert_eq!(entry_of(&dir), Some(dir.join("src/main.craw")));
        assert!(dir.join(".gitignore").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn templates_make_their_files() {
        crate::register();
        let prog = "def f(n):\n    return ui.load_form(\"Inner.crawform\")\n# ui.load_form(\"c.crawform\")\nshell = ui.load_form(\"Shell.crawform\")\n";
        assert_eq!(entry_form_name(prog).as_deref(), Some("Shell.crawform"));
        assert_eq!(entry_form_name("x = 1\n"), None);
        let dir = scratch("tpl");
        let main = Craw.create_from_template("craw_components", &dir).unwrap();
        assert_eq!(main, dir.join("src/main.craw"));
        for f in [
            "craw.toml",
            "src/ui.craw",
            "src/main.crawform",
            "src/main.craw",
        ] {
            assert!(dir.join(f).is_file(), "{f}");
        }
        assert!(Craw.create_from_template("nope", &dir).is_err());
        assert_eq!(
            TEMPLATES.iter().map(|t| t.key).collect::<Vec<_>>(),
            [
                "craw_application",
                "craw_button_demo",
                "craw_console",
                "craw_library",
                "craw_shared_library",
                "craw_python_extension_pyo3",
                "craw_components",
                "craw_android_app",
                "craw_android_gallery",
                "craw_skia_gallery",
                "craw_control_gallery",
                "craw_rust_interop",
                "craw_login_sample",
                "craw_benchmark_lab"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skia_gallery_template_is_the_shared_gallery_form_with_craw_handlers() {
        crate::register();
        let dir = scratch("skia_gallery");
        let open = Craw
            .create_from_template("craw_skia_gallery", &dir)
            .unwrap();
        assert_eq!(open, dir.join("main.crawform"));
        assert_eq!(entry_of(&dir), Some(dir.join("main.craw")));
        let form = std::fs::read_to_string(&open).unwrap();
        for part in [
            "object Form1: Form",
            "object AppBar: MdAppBar",
            "object Nav: MdNavBar",
            "object Stage: ScrollBox",
            "on Click = filled_button_click",
            "on Change = dark_switch_change",
            "on Select = nav_select",
        ] {
            assert!(form.contains(part), "{part}");
        }
        let code = std::fs::read_to_string(dir.join("main.craw")).unwrap();
        for part in [
            "def filled_button_click(",
            "def dark_switch_change(",
            "def nav_select(",
        ] {
            assert!(code.contains(part), "{part}");
        }
        assert!(super::super::capi::wants_skia(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn benchmark_template_creates_a_form_project_with_both_implementations() {
        crate::register();
        let dir = scratch("benchmark");
        let open = Craw
            .create_from_template("craw_benchmark_lab", &dir)
            .unwrap();
        assert_eq!(open, dir.join("main.crawform"));
        assert_eq!(entry_of(&dir), Some(dir.join("main.craw")));
        for file in [
            "craw.toml",
            "main.craw",
            "main.crawform",
            "kernels.craw",
            "rust/helpers.rs",
            "README.md",
        ] {
            assert!(
                dir.join(file).is_file(),
                "missing benchmark project file: {file}"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn shared_library_template_has_the_c_layer_the_header_and_both_callers() {
        crate::register();
        let dir = scratch("shared_library");
        let open = Craw
            .create_from_template("craw_shared_library", &dir)
            .unwrap();
        assert_eq!(open, dir.join("src/mathlib.craw"));
        assert_eq!(entry_of(&dir), Some(dir.join("src/mathlib.craw")));
        for file in [
            "craw.toml",
            "README.md",
            "src/mathlib.craw",
            "src/rust/c_api.rs",
            "include/mathlib.h",
            "examples/c/main.c",
            "examples/python/use.py",
            "scripts/build.sh",
            "scripts/build.ps1",
        ] {
            assert!(
                dir.join(file).is_file(),
                "missing shared library file: {file}"
            );
        }
        assert!(super::super::craw_shared_library::is_shared_library(&dir));
        let template = TEMPLATES
            .iter()
            .find(|t| t.key == "craw_shared_library")
            .unwrap();
        assert!(!template.runs && !template.form);
        // Every exported C function is declared in the header and used by the Python example.
        let header = std::fs::read_to_string(dir.join("include/mathlib.h")).unwrap();
        let python = std::fs::read_to_string(dir.join("examples/python/use.py")).unwrap();
        let layer = std::fs::read_to_string(dir.join("src/rust/c_api.rs")).unwrap();
        let exported: Vec<String> = layer
            .match_indices("extern \"C\" fn ")
            .map(|(at, m)| {
                layer[at + m.len()..]
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect()
            })
            .collect();
        assert!(exported.len() >= 10, "{exported:?}");
        // Each Craw function the C layer calls is in the one export! list of mathlib.craw.
        let craw = std::fs::read_to_string(dir.join("src/mathlib.craw")).unwrap();
        let list = craw
            .split("c_api::export!(")
            .nth(1)
            .unwrap()
            .split(')')
            .next()
            .unwrap();
        let called: Vec<&str> = layer
            .match_indices("invoke(\"")
            .map(|(at, m)| layer[at + m.len()..].split('"').next().unwrap())
            .collect();
        assert!(called.len() >= 6, "{called:?}");
        for name in called {
            assert!(
                list.split(',').any(|e| e.trim() == name),
                "{name} is not in export!"
            );
            assert!(
                craw.contains(&format!("def {name}(")),
                "{name} is not defined"
            );
        }
        for name in &exported {
            assert!(
                header.contains(&format!("{name}(")),
                "{name} is not in the header"
            );
            assert!(
                python.contains(name.as_str()),
                "{name} is not used by use.py"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn python_extension_template_has_the_module_the_tests_and_the_scripts() {
        crate::register();
        let dir = scratch("python_extension");
        let open = Craw
            .create_from_template("craw_python_extension_pyo3", &dir)
            .unwrap();
        assert_eq!(open, dir.join("src/craw_ext.craw"));
        assert_eq!(entry_of(&dir), Some(dir.join("src/craw_ext.craw")));
        for file in [
            "craw.toml",
            "README.md",
            ".gitignore",
            "src/craw_ext.craw",
            "src/rust/py_api.rs",
            "src/rust/registry.rs",
            "src/rust/bits.rs",
            "tests/test_module.py",
            "tests/conftest.py",
            "scripts/build.sh",
            "scripts/build.ps1",
        ] {
            assert!(
                dir.join(file).is_file(),
                "missing Python extension file: {file}"
            );
        }
        assert!(super::super::craw_python_extension_pyo3::is_python_extension(&dir));
        let manifest = std::fs::read_to_string(dir.join("craw.toml")).unwrap();
        assert!(manifest.contains("[dependencies]") && manifest.contains("pyo3"));
        let template = TEMPLATES
            .iter()
            .find(|t| t.key == "craw_python_extension_pyo3")
            .unwrap();
        assert!(!template.runs && !template.form);
        let layer = std::fs::read_to_string(dir.join("src/rust/py_api.rs")).unwrap();
        assert!(layer.contains("#[pymodule]") && layer.contains("#[pyclass(unsendable)]"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_chart_in_a_craw_project_needs_the_charts_runtime() {
        crate::register();
        use super::super::capi::{
            Runtime, craw_imports_charts, packages_of_project, packages_of_text,
        };
        assert!(craw_imports_charts("import ui\nimport charts\n"));
        assert!(craw_imports_charts("import ui, charts  # both\n"));
        assert!(craw_imports_charts("from charts import Chart\n"));
        assert!(!craw_imports_charts(
            "import ui\n# import charts\nprint(\"import charts\")\nimport chartsx\n"
        ));
        let charts = crate::designer::packages::default_package_dir("charts");
        assert!(
            charts.join("Cargo.toml").is_file(),
            "no packages/charts beside CCL"
        );
        let form = "object F: Form\n    object C: Chart\n        title = \"x\"\n        object S: Series\n            kind = \"bar\"\n";
        assert_eq!(
            packages_of_text("crawform", form)
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["ccl-charts"]
        );
        assert!(packages_of_text("crawform", "object F: Form\n    object B: Button\n").is_empty());
        assert_eq!(packages_of_text("craw", "import charts\n").len(), 1);
        assert!(packages_of_text("craw", "import ui\n").is_empty());
        // A project: the form alone, the import alone, and neither.
        let dir = scratch("charts-pk");
        std::fs::write(dir.join("a.crawform"), form).unwrap();
        assert_eq!(packages_of_project(&dir).len(), 1);
        std::fs::remove_file(dir.join("a.crawform")).unwrap();
        std::fs::write(dir.join("main.craw"), "import ui\nimport charts\n").unwrap();
        assert_eq!(packages_of_project(&dir).len(), 1);
        std::fs::write(dir.join("main.craw"), "import ui\n").unwrap();
        assert!(packages_of_project(&dir).is_empty());
        assert!(
            project_runtime(&dir).is_none(),
            "no packages: the default runtime serves"
        );
        std::fs::write(dir.join("main.craw"), "import charts\n").unwrap();
        let rt = project_runtime(&dir).expect("a runtime with the package");
        assert_eq!(rt.packages.len(), 1);
        // The program runs against that runtime once it is built.
        if std::env::var_os("CRAW_CCL_LIB").is_none_or(|v| v.is_empty()) {
            let lib = runtime_lib_file(&rt);
            let find = |env: &[(String, String)]| {
                env.iter()
                    .find(|(k, _)| k == "CRAW_CCL_LIB")
                    .map(|(_, v)| PathBuf::from(v))
            };
            let own = Runtime {
                root: dir.join("rt"),
                packages: rt.packages.clone(),
                skia: false,
                tui: false,
            };
            let lib = if lib.is_file() {
                lib
            } else {
                runtime_lib_file(&own)
            };
            let rt = if lib.starts_with(&own.root) { own } else { rt };
            std::fs::create_dir_all(lib.parent().unwrap()).unwrap();
            let had = lib.is_file();
            if !had {
                std::fs::write(&lib, b"x").unwrap();
            }
            assert_eq!(
                find(&run_env_for("", Some(&rt))),
                Some(lib.clone()),
                "F9 and Debug export the runtime with the chart"
            );
            assert_ne!(
                find(&run_env_for("", None)),
                Some(lib.clone()),
                "a project without packages gets the default one"
            );
            if !had {
                std::fs::remove_file(&lib).unwrap();
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_entry_follows_craw_toml() {
        crate::register();
        let dir = scratch("entry");
        std::fs::write(
            dir.join(PROJECT_FILE),
            "[project]\nname = \"x\"\nentry = \"app/start.craw\"  # here\n",
        )
        .unwrap();
        assert_eq!(entry_of(&dir), Some(dir.join("app/start.craw")));
        std::fs::write(dir.join(PROJECT_FILE), "[project]\nname = \"x\"\n").unwrap();
        assert_eq!(entry_of(&dir), None);
        std::fs::write(dir.join("only.craw"), "").unwrap();
        assert_eq!(entry_of(&dir), Some(dir.join("only.craw")));
        let p = program_of(&dir.join("src/main.craw"));
        assert_eq!(
            p,
            dir.join("src/.craw")
                .join(format!("main{}", std::env::consts::EXE_SUFFIX))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_build_command_follows_the_profile() {
        use super::super::craw_modes::{RunMode, set_run_mode};
        crate::register();
        // Debug runs in the interpreter by default (nothing to compile); Release is always compiled.
        set_run_mode(RunMode::Interpreted);
        assert!(
            Craw.build_command_line("dev").starts_with("craw repl"),
            "{}",
            Craw.build_command_line("dev")
        );
        assert_eq!(Craw.build_command_line("release"), "craw build");
        set_run_mode(RunMode::Compiled);
        assert_eq!(Craw.build_command_line("dev"), "craw build --debug");
        assert_eq!(Craw.build_command_line("release"), "craw build");
        set_run_mode(RunMode::Interpreted);
    }

    #[test]
    fn craws_error_lines_are_compiler_messages() {
        crate::register();
        let dir = Path::new("proj");
        let m = super::super::parse_build_line(
            dir,
            "src/bad.craw:1:8: error: expected expression, found end of line",
        )
        .unwrap();
        assert_eq!((m.line, m.column, m.level.as_str()), (1, 8, "error"));
        assert_eq!(m.file, Some(dir.join("src/bad.craw")));
    }

    #[test]
    fn a_runtime_error_report_becomes_an_error_and_notes_for_the_stack() {
        crate::register();
        let dir = Path::new("proj");
        let report = "src/main.craw:7:13: error: IndexError: list index out of range (index 5, length 3)\n7 |     return xs[5]\n  |              ^\n  at third (src/main.craw:7:13)\n  at outer (src/main.craw:5:9)\n  at <module> (lib/util.craw:10:7)\n";
        let mut r = RuntimeErrorReader::default();
        let mut out = Vec::new();
        for l in report.lines() {
            out.extend(r.line(dir, l));
        }
        out.extend(r.finish());
        assert_eq!(out.len(), 3, "{out:?}");
        let e = &out[0];
        assert_eq!((e.level.as_str(), e.line, e.column), ("error", 7, 13));
        assert_eq!(
            e.text,
            "IndexError: list index out of range (index 5, length 3)"
        );
        assert_eq!(e.file, Some(dir.join("src/main.craw")));
        let outer = format!("at outer ({}:5:9)", dir.join("src/main.craw").display());
        assert!(
            e.detail.contains("return xs[5]") && e.detail.contains(&outer),
            "{}",
            e.detail
        );
        // The innermost frame is the error itself: notes start at the caller.
        assert_eq!(
            (
                out[1].level.as_str(),
                out[1].text.as_str(),
                out[1].line,
                out[1].column
            ),
            ("note", "at outer", 5, 9)
        );
        assert_eq!(
            (out[2].text.as_str(), out[2].file.clone()),
            ("at <module>", Some(dir.join("lib/util.craw")))
        );
    }

    #[test]
    fn a_long_stack_keeps_its_elision_note() {
        crate::register();
        let dir = Path::new("p");
        let mut r = RuntimeErrorReader::default();
        let mut out = Vec::new();
        for l in [
            "a.craw:1:1: error: RecursionError: too deep",
            "1 | def f(): f()",
            "  | ^",
            "  at f (a.craw:1:1)",
            "  at f (a.craw:1:9)",
            "  ... 5985 more frames",
            "  at <module> (a.craw:3:1)",
        ] {
            out.extend(r.line(dir, l));
        }
        out.extend(r.finish());
        let texts: Vec<&str> = out.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "RecursionError: too deep",
                "at f",
                "at <module>",
                "... 5985 more frames"
            ]
        );
        assert_eq!(out[3].file, None);
    }

    #[test]
    fn program_output_and_other_files_are_not_reports() {
        crate::register();
        let dir = Path::new("p");
        let mut r = RuntimeErrorReader::default();
        for l in [
            "hello",
            "  at home (5 minutes)",
            "src/lib.rs:3:1: error: not a craw file",
            "warning: x",
        ] {
            assert!(r.line(dir, l).is_empty(), "{l}");
        }
        assert!(r.finish().is_empty());
        // Two reports in a row: the first ends where the second begins.
        let a = r.line(dir, "a.craw:1:1: error: first");
        assert!(a.is_empty());
        let b = r.line(dir, "b.craw:2:2: error: second");
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].text, "first");
        assert_eq!(r.finish()[0].text, "second");
    }

    #[test]
    fn the_tools_are_found_beside_the_configured_compiler() {
        crate::register();
        let dir = scratch("tools");
        let exe = |n: &str| dir.join(format!("{n}{}", std::env::consts::EXE_SUFFIX));
        let words = |w: &[&str]| w.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        std::fs::write(exe("craw"), "").unwrap();
        let craw = exe("craw").to_string_lossy().to_string();
        assert_eq!(find_tool("craw", &craw), Some(exe("craw")));
        assert_eq!(find_tool("crawler", &craw), None, "not installed beside it");
        let paths = ToolPaths {
            toolchain: craw.clone(),
            server: String::new(),
        };
        // One `craw`: its modes.
        assert_eq!(
            CrawLsp.command(&paths),
            Some((exe("craw"), words(&["lsp"])))
        );
        assert_eq!(
            find_interpreter(&craw),
            Some((exe("craw"), words(&["repl"])))
        );
        assert_eq!(find_dap(&craw), Some((exe("craw"), words(&["dap"]))));
        // An older Craw: its `craw-lsp` beside the `craw`, which has no modes, and no `crawler`.
        std::fs::write(exe("craw-lsp"), "").unwrap();
        assert_eq!(find_tool("craw-lsp", &craw), Some(exe("craw-lsp")));
        assert_eq!(CrawLsp.command(&paths), Some((exe("craw-lsp"), Vec::new())));
        assert_eq!(find_interpreter(&craw), None, "not installed beside it");
        let paths = ToolPaths {
            toolchain: String::new(),
            server: exe("craw").to_string_lossy().to_string(),
        };
        assert_eq!(
            CrawLsp.command(&paths),
            Some((exe("craw"), words(&["lsp"]))),
            "a configured craw is run as craw lsp"
        );
        let paths = ToolPaths {
            toolchain: String::new(),
            server: format!("{} --log", exe("craw-lsp").display()),
        };
        // A server given with arguments is that command line.
        assert!(
            CrawLsp
                .command(&paths)
                .is_none_or(|(p, args)| p == exe("craw-lsp") && args == ["--log"])
        );
        assert!(find_tool("craw", "rs-no-such-craw-xyz").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
