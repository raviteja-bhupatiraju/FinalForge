//! Rust project templates of File > New Items that are not CCL form
//! applications: a console program, libraries for Rust, C (with or
//! without a cbindgen header), Python (PyO3, with pytest tests), Node.js
//! (napi-rs), Lua (mlua) and the web (wasm-bindgen), a procedural macro; servers (a
//! REST API, TCP and WebSocket chats, a background service), command-line
//! tools (subcommands, SQLite, CSV, images, a static site, a calculator),
//! a terminal UI, an egui window and a macroquad game; and libraries that
//! show a technique (benchmarks, property tests, error types, serde,
//! async, rayon, scripting, plugins, a workspace).  Each is an ordinary
//! Cargo project with a README that says how to build and use it.

use std::path::{Path, PathBuf};

use super::android_forms;
use super::codegen;

/// A template.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Console,
    Library,
    CDynamicLibrary,
    CbindgenLibrary,
    PyO3Extension,
    WasmLibrary,
    ProcMacro,
    RestApi,
    CliTool,
    TcpChatServer,
    WebSocketServer,
    HttpClient,
    TerminalUi,
    Game2d,
    EguiDesktop,
    SqliteNotes,
    CsvProcessing,
    CargoWorkspace,
    Benchmarks,
    NodeAddon,
    LuaModule,
    BackgroundService,
    RhaiScripting,
    PluginHost,
    FileWatcher,
    ExpressionCalculator,
    ErrorLibrary,
    SerdeModel,
    AsyncLibrary,
    ParallelRayon,
    PropertyTests,
    ImageTool,
    StaticSite,
    AndroidBlank,
    AndroidList,
    AndroidGallery,
}

impl Template {
    pub const ALL: [Template; 36] = [
        Template::Console,
        Template::Library,
        Template::CDynamicLibrary,
        Template::CbindgenLibrary,
        Template::PyO3Extension,
        Template::WasmLibrary,
        Template::ProcMacro,
        Template::RestApi,
        Template::CliTool,
        Template::TcpChatServer,
        Template::WebSocketServer,
        Template::HttpClient,
        Template::TerminalUi,
        Template::Game2d,
        Template::EguiDesktop,
        Template::SqliteNotes,
        Template::CsvProcessing,
        Template::CargoWorkspace,
        Template::Benchmarks,
        Template::NodeAddon,
        Template::LuaModule,
        Template::BackgroundService,
        Template::RhaiScripting,
        Template::PluginHost,
        Template::FileWatcher,
        Template::ExpressionCalculator,
        Template::ErrorLibrary,
        Template::SerdeModel,
        Template::AsyncLibrary,
        Template::ParallelRayon,
        Template::PropertyTests,
        Template::ImageTool,
        Template::StaticSite,
        Template::AndroidBlank,
        Template::AndroidList,
        Template::AndroidGallery,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Template::Console => "Console Application",
            Template::Library => "Library",
            Template::CDynamicLibrary => "Dynamic Library (C ABI)",
            Template::CbindgenLibrary => "C Library with Header (cbindgen)",
            Template::PyO3Extension => "Python Extension (PyO3)",
            Template::WasmLibrary => "WebAssembly Library (wasm-bindgen)",
            Template::ProcMacro => "Procedural Macro",
            Template::RestApi => "REST API Server (axum)",
            Template::CliTool => "Command-Line Tool with Subcommands",
            Template::TcpChatServer => "TCP Chat Server (tokio)",
            Template::WebSocketServer => "WebSocket Chat Server (axum)",
            Template::HttpClient => "HTTP Client (reqwest)",
            Template::TerminalUi => "Terminal UI (ratatui)",
            Template::Game2d => "2D Game (macroquad)",
            Template::EguiDesktop => "Desktop GUI with egui (eframe)",
            Template::SqliteNotes => "SQLite Database Program (rusqlite)",
            Template::CsvProcessing => "CSV Data Processing (csv + serde)",
            Template::CargoWorkspace => "Cargo Workspace (library + program)",
            Template::Benchmarks => "Library with Benchmarks (criterion)",
            Template::NodeAddon => "Node.js Native Addon (napi-rs)",
            Template::LuaModule => "Lua Module (mlua)",
            Template::BackgroundService => "Background Service (tokio + tracing)",
            Template::RhaiScripting => "Scriptable Program (Rhai)",
            Template::PluginHost => "Plugin Host (libloading)",
            Template::FileWatcher => "File Watcher (notify)",
            Template::ExpressionCalculator => "Expression Calculator (parser + REPL)",
            Template::ErrorLibrary => "Library with Error Types (thiserror)",
            Template::SerdeModel => "Serde Data Model (JSON + TOML)",
            Template::AsyncLibrary => "Async Library (tokio)",
            Template::ParallelRayon => "Parallel Computing (rayon)",
            Template::PropertyTests => "Library with Property Tests (proptest)",
            Template::ImageTool => "Image Processing Tool (image)",
            Template::StaticSite => "Static Site Generator (Markdown)",
            Template::AndroidBlank => "Android App (CCL, Skia)",
            Template::AndroidList => "Android List App (CCL, Skia, designed form)",
            Template::AndroidGallery => "Android Gallery (CCL, Skia, all controls)",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Template::Console => {
                "A program without a window: hello world, its command-line arguments (parsed with clap) and an exit code (errors with anyhow). F9 builds and runs it (Run > Parameters sets its command line)."
            }
            Template::Library => {
                "A reusable library with one documented function and a test: a crate for other Rust crates; cargo test (the Test Explorer) runs the test."
            }
            Template::CDynamicLibrary => {
                "A dynamic library (.dll / .so / .dylib) whose extern \"C\" functions C, C++, C#, Python (ctypes) and others can call; a hand-written C header beside it."
            }
            Template::CbindgenLibrary => {
                "A C library (dynamic and static) whose header include/<name>.h cbindgen writes from the Rust code at every build, so the two never disagree."
            }
            Template::PyO3Extension => {
                "A native Python module written in Rust with PyO3: functions, a class and a Python exception; pytest tests and an example script. `maturin develop` builds and installs it into the current Python."
            }
            Template::WasmLibrary => {
                "A library for JavaScript in the browser or Node, through wasm-bindgen; `wasm-pack build` makes the npm package."
            }
            Template::ProcMacro => {
                "A procedural macro crate: a derive macro written with syn and quote, with a test that uses it."
            }
            Template::RestApi => {
                "An HTTP JSON API (axum and tokio) that creates, reads, updates and deletes to-do items kept in memory; the tests send requests to the router without a network."
            }
            Template::CliTool => {
                "A to-do list on the command line: clap subcommands, a TOML settings file read with serde, and tests that run the program as a user would."
            }
            Template::TcpChatServer => {
                "An async chat server (tokio): every line a client sends reaches the others; connect with telnet or nc. A test talks to it with two clients."
            }
            Template::WebSocketServer => {
                "A chat over WebSockets (axum) with the browser page it serves; a test connects two WebSocket clients."
            }
            Template::HttpClient => {
                "A program that calls a web API (GitHub's) with reqwest and tokio, several requests at once, and reads the JSON into Rust types."
            }
            Template::TerminalUi => {
                "A to-do list that runs in the terminal, drawn with ratatui and crossterm; run it in a terminal (cargo run)."
            }
            Template::Game2d => {
                "Breakout in a window, drawn with macroquad: paddle, ball, bricks, score and lives; the game logic is tested on its own."
            }
            Template::EguiDesktop => {
                "An immediate-mode GUI window (egui on eframe): a to-do list with a filter and a temperature converter."
            }
            Template::SqliteNotes => {
                "A notes program on SQLite (bundled: nothing to install): schema migrations, queries with parameters, tests on an in-memory database."
            }
            Template::CsvProcessing => {
                "Reads a CSV of sales into Rust structs, totals it by region and product, and writes a summary CSV; with tests."
            }
            Template::CargoWorkspace => {
                "A workspace of two crates sharing one Cargo.lock and target folder: a statistics library and the program that uses it, with tests in both."
            }
            Template::Benchmarks => {
                "A library whose functions criterion measures (cargo bench), comparing two implementations of each; tests check they agree."
            }
            Template::NodeAddon => {
                "A native Node.js module written in Rust with napi-rs: functions, an object, an exception and a class; JavaScript tests run with node --test."
            }
            Template::LuaModule => {
                "A Lua module written in Rust with mlua, for Lua 5.4 (the default feature) or 5.5 (feature lua55): functions, a table in and out, an object (a userdata with methods) and Lua errors; `cargo test` builds it and runs its Lua tests (tests/test.lua). The module takes Lua's functions from the interpreter that loads it."
            }
            Template::BackgroundService => {
                "A long-running program of async workers (tokio) that logs with tracing and shuts down cleanly on Ctrl+C."
            }
            Template::RhaiScripting => {
                "A program that runs Rhai scripts, which call the Rust functions and use the Rust types it registers: users extend it without recompiling."
            }
            Template::PluginHost => {
                "A program that loads plugins (dynamic libraries with a C interface) at run time with libloading, and a sample plugin, in one workspace."
            }
            Template::FileWatcher => {
                "Watches a folder (notify) and reports the files created, changed, renamed and removed, as it happens."
            }
            Template::ExpressionCalculator => {
                "A hand-written tokenizer and recursive-descent parser: arithmetic with precedence, variables and functions, in a read-eval-print loop; well tested."
            }
            Template::ErrorLibrary => {
                "A settings parser whose errors are an enum made with thiserror: messages, sources, `?` conversions and an error report; tests for each error."
            }
            Template::SerdeModel => {
                "Data types with serde attributes (renames, defaults, optional fields, tagged enums, a custom field format), read and written as JSON and TOML."
            }
            Template::AsyncLibrary => {
                "Async building blocks on tokio (bounded concurrency, retry with backoff, timeouts), tested with tokio's paused clock."
            }
            Template::ParallelRayon => {
                "Data parallelism with rayon: counts primes and draws the Mandelbrot set to an image file, timing one thread against all cores."
            }
            Template::PropertyTests => {
                "A run-length encoder whose tests state properties (decoding undoes encoding) that proptest checks on hundreds of random inputs."
            }
            Template::ImageTool => {
                "Resizes, blurs, grays, turns and mirrors pictures (PNG, JPEG, GIF, BMP) from the command line with the image crate."
            }
            Template::AndroidBlank => {
                "An Android app that is also a desktop program, made of a designed form: forms/MainForm.rfm has a Material app bar, content and a navigation bar, and opens in the Form Designer already styled (Material Light). Preview it as a phone, a tablet or a desktop window; build-android builds the APK without Gradle and starts it on the emulator or a device."
            }
            Template::AndroidList => {
                "An Android contacts list as a designed form: an app bar, a text field, list tiles and an add button, with the handlers in forms/MainForm.rs. Open forms/MainForm.rfm in the Form Designer; it runs on the desktop too."
            }
            Template::AndroidGallery => {
                "The CCL gallery as designed forms you can open and change: a navigation shell (bottom bar in portrait, rail in landscape) and a page each for the Material, Modern, Classic, Data and Dialog controls, and an All controls page that lists every visible control class CCL registers."
            }
            Template::StaticSite => {
                "Turns the Markdown pages in content/ into a website in site/ (pulldown-cmark): a page per file, an index, a style sheet."
            }
        }
    }

    /// Its name for the assistant's and MCP's `new_project` tool.
    pub fn key(self) -> &'static str {
        match self {
            Template::Console => "console",
            Template::Library => "library",
            Template::CDynamicLibrary => "c_dynamic_library",
            Template::CbindgenLibrary => "cbindgen_library",
            Template::PyO3Extension => "pyo3_extension",
            Template::WasmLibrary => "wasm_library",
            Template::ProcMacro => "proc_macro",
            Template::RestApi => "rest_api",
            Template::CliTool => "cli_tool",
            Template::TcpChatServer => "tcp_chat_server",
            Template::WebSocketServer => "websocket_server",
            Template::HttpClient => "http_client",
            Template::TerminalUi => "terminal_ui",
            Template::Game2d => "game_2d",
            Template::EguiDesktop => "egui_desktop",
            Template::SqliteNotes => "sqlite_notes",
            Template::CsvProcessing => "csv_processing",
            Template::CargoWorkspace => "cargo_workspace",
            Template::Benchmarks => "benchmarks",
            Template::NodeAddon => "node_addon",
            Template::LuaModule => "lua_module",
            Template::BackgroundService => "background_service",
            Template::RhaiScripting => "rhai_scripting",
            Template::PluginHost => "plugin_host",
            Template::FileWatcher => "file_watcher",
            Template::ExpressionCalculator => "expression_calculator",
            Template::ErrorLibrary => "error_library",
            Template::SerdeModel => "serde_model",
            Template::AsyncLibrary => "async_library",
            Template::ParallelRayon => "parallel_rayon",
            Template::PropertyTests => "property_tests",
            Template::ImageTool => "image_tool",
            Template::StaticSite => "static_site",
            Template::AndroidBlank => "android_blank",
            Template::AndroidList => "android_list",
            Template::AndroidGallery => "android_gallery",
        }
    }

    /// Whether F9 runs it (a program, not a library; the terminal UI
    /// needs a real terminal).
    pub fn runs(self) -> bool {
        !matches!(
            self,
            Template::Library
                | Template::CDynamicLibrary
                | Template::CbindgenLibrary
                | Template::PyO3Extension
                | Template::WasmLibrary
                | Template::ProcMacro
                | Template::TerminalUi
                | Template::Benchmarks
                | Template::NodeAddon
                | Template::LuaModule
                | Template::ErrorLibrary
                | Template::SerdeModel
                | Template::AsyncLibrary
                | Template::PropertyTests
                | Template::AndroidBlank
                | Template::AndroidList
                | Template::AndroidGallery
        )
    }

    /// The file opened when the project is made.
    pub fn main_file(self) -> &'static str {
        match self {
            Template::RestApi | Template::WebSocketServer => "src/lib.rs",
            Template::ExpressionCalculator => "src/calc.rs",
            Template::SqliteNotes => "src/db.rs",
            Template::AndroidBlank | Template::AndroidList => "forms/MainForm.rfm",
            Template::AndroidGallery => "forms/Shell.rfm",
            Template::TerminalUi => "src/main.rs",
            t if t.runs() => "src/main.rs",
            _ => "src/lib.rs",
        }
    }
}

fn manifest(name: &str, lib: &str, deps: &str, extra: &str) -> String {
    let mut t = format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n");
    if !lib.is_empty() {
        t.push_str(&format!("\n[lib]\n{lib}\n"));
    }
    t.push_str(&format!("\n[dependencies]\n{deps}"));
    if !extra.is_empty() {
        t.push_str(&format!("\n{extra}"));
    }
    // A project of its own, even when made inside another workspace.
    t.push_str("\n[workspace]\n");
    t
}

/// The crate's name as a Rust identifier (`my-lib` → `my_lib`).
fn ident(name: &str) -> String {
    name.replace('-', "_")
}

const TOKIO_FULL: &str = "tokio = { version = \"1\", features = [\"full\"] }\n";
const SERDE: &str = "serde = { version = \"1\", features = [\"derive\"] }\n";
const CLAP: &str = "clap = { version = \"4\", features = [\"derive\"] }\n";

/// Makes the template's project in `dir`: the path of its main file.
pub fn create(kind: Template, dir: &Path) -> std::io::Result<PathBuf> {
    let name = codegen::package_name(dir);
    let id = ident(&name);
    std::fs::create_dir_all(dir.join("src"))?;
    let write = |rel: &str, text: String| -> std::io::Result<()> {
        let p = dir.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(p, text)
    };
    // A file's text with the project's names in it.
    let fill = |text: &str| text.replace("$NAME", &name).replace("$ID", &id);
    write(".gitignore", "/target\n".into())?;
    match kind {
        Template::Console => {
            write(
                "Cargo.toml",
                manifest(&name, "", &format!("anyhow = \"1\"\n{CLAP}"), ""),
            )?;
            write("src/main.rs", CONSOLE.replace("$NAME", &name))?;
            write(
                "README.md",
                format!(
                    "# {name}\n\nA command-line program.\n\n    cargo run -- --help\n    cargo run -- World --times 2\n"
                ),
            )?;
        }
        Template::Library => {
            write("Cargo.toml", manifest(&name, "", "", ""))?;
            write("src/lib.rs", LIBRARY.replace("$ID", &id))?;
            write(
                "README.md",
                format!("# {name}\n\nA Rust library.\n\n    cargo test\n    cargo doc --open\n"),
            )?;
        }
        Template::CDynamicLibrary => {
            write(
                "Cargo.toml",
                manifest(&name, "crate-type = [\"cdylib\"]", "", ""),
            )?;
            write("src/lib.rs", C_LIB.to_string())?;
            write(
                &format!("include/{id}.h"),
                C_HEADER
                    .replace("$ID", &id)
                    .replace("$GUARD", &id.to_uppercase()),
            )?;
            write(
                "README.md",
                format!(
                    "# {name}\n\nA dynamic library with a C interface (`include/{id}.h`).\n\n    cargo build --release\n\nThe library is in `target/release` ({id}.dll, lib{id}.so or lib{id}.dylib).\n"
                ),
            )?;
        }
        Template::CbindgenLibrary => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "crate-type = [\"cdylib\", \"staticlib\", \"rlib\"]",
                    "",
                    "[build-dependencies]\ncbindgen = \"0.29\"\n",
                ),
            )?;
            write("src/lib.rs", CBINDGEN_LIB.to_string())?;
            write("build.rs", CBINDGEN_BUILD.replace("$ID", &id))?;
            write(
                "cbindgen.toml",
                format!(
                    "language = \"C\"\ninclude_guard = \"{}_H\"\nautogen_warning = \"/* Generated by cbindgen from src/lib.rs: do not edit. */\"\n",
                    id.to_uppercase()
                ),
            )?;
            write(
                "README.md",
                format!(
                    "# {name}\n\nA C library whose header cbindgen writes at every build.\n\n    cargo build --release\n\nThe header is `include/{id}.h`; the libraries are in `target/release`.\n"
                ),
            )?;
        }
        Template::AndroidBlank | Template::AndroidList | Template::AndroidGallery => {
            let label = name
                .split(['-', '_'])
                .filter(|w| !w.is_empty())
                .map(|w| w[..1].to_uppercase() + &w[1..])
                .collect::<Vec<_>>()
                .join(" ");
            let pkg = format!("dev.finalforge.{}", id.replace('_', ""));
            let fill = |text: &str| {
                text.replace("$NAME", &name)
                    .replace("$ID", &id)
                    .replace("$PKG", &pkg)
                    .replace("$LABEL", &label)
            };
            // The designed forms and their units (forms/Name.rfm beside forms/Name.rs).
            let app = ccl::App::headless();
            let specs = match kind {
                Template::AndroidList => android_forms::list(&label),
                Template::AndroidGallery => android_forms::gallery(&app),
                _ => android_forms::blank(&label),
            };
            let mut features = android_forms::write_forms(dir, &specs)?;
            let mut base = vec![
                "layout-core",
                "skia",
                "material",
                "icons",
                "per-control-styles",
            ];
            if kind == Template::AndroidGallery {
                base.push("ext-all");
            }
            base.extend(
                features
                    .drain(..)
                    .filter(|f| !matches!(*f, "icons" | "per-control-styles" | "material")),
            );
            base.sort_unstable();
            base.dedup();
            let ccl = codegen::ccl_crate_dir(&codegen::ccl_path());
            let list = base
                .iter()
                .map(|f| format!("\"{f}\""))
                .collect::<Vec<_>>()
                .join(", ");
            let deps = format!(
                "ccl = {{ path = \"{ccl}\", default-features = false, features = [{list}] }}
"
            );
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    &format!(
                        "name = \"{id}\"
crate-type = [\"cdylib\", \"rlib\"]"
                    ),
                    &deps,
                    "[profile.release]
opt-level = \"s\"
lto = true
strip = true
",
                ),
            )?;
            let lib = match kind {
                Template::AndroidList => ANDROID_LIST.to_string(),
                Template::AndroidGallery => ANDROID_GALLERY_LIB.replace(
                    "redirect_stdio_to_logcat(\"gallery\")",
                    "redirect_stdio_to_logcat(\"$ID\")",
                ),
                _ => ANDROID_BLANK.to_string(),
            };
            write("src/lib.rs", fill(&lib))?;
            write(&format!("src/bin/{name}.rs"), fill(ANDROID_DESKTOP))?;
            write("android/AndroidManifest.xml", fill(ANDROID_MANIFEST))?;
            write("build-android.ps1", ANDROID_BUILD_PS1.to_string())?;
            write("build-android.sh", ANDROID_BUILD_SH.to_string())?;
            std::fs::create_dir_all(dir.join("android"))?;
            std::fs::write(dir.join("android/ccl-host.dex"), ANDROID_HOST_DEX)?;
            for (path, text) in ANDROID_RES {
                let file = dir.join("android/res").join(path);
                std::fs::create_dir_all(file.parent().unwrap())?;
                std::fs::write(file, text)?;
            }
            write(
                "README.md",
                fill(if kind == Template::AndroidGallery {
                    ANDROID_GALLERY_README
                } else {
                    ANDROID_README
                }),
            )?;
        }
        Template::PyO3Extension => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    &format!("name = \"{id}\"\ncrate-type = [\"cdylib\"]"),
                    "pyo3 = { version = \"0.30\", features = [\"extension-module\", \"abi3-py39\"] }\n",
                    "",
                ),
            )?;
            write("src/lib.rs", PYO3_LIB.replace("$ID", &id))?;
            write("tests/test_module.py", PYO3_TEST.replace("$ID", &id))?;
            write("example.py", PYO3_EXAMPLE.replace("$ID", &id))?;
            write(
                "pyproject.toml",
                format!(
                    "[build-system]\nrequires = [\"maturin>=1.0,<2.0\"]\nbuild-backend = \"maturin\"\n\n[project]\nname = \"{name}\"\nrequires-python = \">=3.9\"\nversion = \"0.1.0\"\n\n[project.optional-dependencies]\ntest = [\"pytest\"]\n\n[tool.maturin]\nfeatures = [\"pyo3/extension-module\"]\n\n[tool.pytest.ini_options]\ntestpaths = [\"tests\"]\n"
                ),
            )?;
            write(
                ".gitignore",
                "/target\n/.venv\n__pycache__/\n.pytest_cache/\n*.so\n*.pyd\n".into(),
            )?;
            write("README.md", fill(PYO3_README))?;
        }
        Template::WasmLibrary => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "crate-type = [\"cdylib\", \"rlib\"]",
                    "wasm-bindgen = \"0.2\"\n",
                    "",
                ),
            )?;
            write("src/lib.rs", WASM_LIB.to_string())?;
            write(
                "README.md",
                format!(
                    "# {name}\n\nA WebAssembly library for JavaScript.\n\n    cargo install wasm-pack\n    wasm-pack build --target web\n\nThen, in a page: `import init, {{ greet }} from './pkg/{id}.js'; await init(); greet('World');`\n"
                ),
            )?;
        }
        Template::ProcMacro => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "proc-macro = true",
                    "proc-macro2 = \"1\"\nquote = \"1\"\nsyn = \"2\"\n",
                    "",
                ),
            )?;
            write("src/lib.rs", PROC_MACRO.to_string())?;
            write("tests/describe.rs", PROC_MACRO_TEST.replace("$ID", &id))?;
            write(
                "README.md",
                format!(
                    "# {name}\n\nA derive macro: `#[derive(Describe)]` gives a type `fn describe() -> &'static str`.\n\n    cargo test\n"
                ),
            )?;
        }
        Template::RestApi => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    &format!("axum = \"0.8\"\n{SERDE}{TOKIO_FULL}"),
                    "[dev-dependencies]\nhttp-body-util = \"0.1\"\nserde_json = \"1\"\ntower = { version = \"0.5\", features = [\"util\"] }\n",
                ),
            )?;
            write("src/lib.rs", fill(REST_LIB))?;
            write("src/main.rs", fill(REST_MAIN))?;
            write("tests/api.rs", fill(REST_TEST))?;
            write("README.md", fill(REST_README))?;
        }
        Template::CliTool => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    &format!("anyhow = \"1\"\n{CLAP}{SERDE}toml = \"1\"\n"),
                    "",
                ),
            )?;
            write("src/main.rs", fill(CLI_MAIN))?;
            write("tests/cli.rs", fill(CLI_TEST))?;
            write(".gitignore", "/target\n/tasks.toml\n".into())?;
            write("README.md", fill(CLI_README))?;
        }
        Template::TcpChatServer => {
            write("Cargo.toml", manifest(&name, "", TOKIO_FULL, ""))?;
            write("src/main.rs", fill(TCP_CHAT))?;
            write("README.md", fill(TCP_CHAT_README))?;
        }
        Template::WebSocketServer => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    &format!("axum = {{ version = \"0.8\", features = [\"ws\"] }}\n{TOKIO_FULL}"),
                    "[dev-dependencies]\nfutures-util = { version = \"0.3\", features = [\"sink\"] }\ntokio-tungstenite = \"0.30\"\n",
                ),
            )?;
            write("src/lib.rs", fill(WS_LIB))?;
            write("src/main.rs", fill(WS_MAIN))?;
            write("static/index.html", fill(WS_PAGE))?;
            write("tests/chat.rs", fill(WS_TEST))?;
            write("README.md", fill(WS_README))?;
        }
        Template::HttpClient => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    &format!(
                        "anyhow = \"1\"\nreqwest = {{ version = \"0.13\", features = [\"json\"] }}\n{SERDE}tokio = {{ version = \"1\", features = [\"macros\", \"rt-multi-thread\"] }}\n"
                    ),
                    "[dev-dependencies]\nserde_json = \"1\"\n",
                ),
            )?;
            write("src/main.rs", fill(HTTP_CLIENT))?;
            write("README.md", fill(HTTP_CLIENT_README))?;
        }
        Template::TerminalUi => {
            write(
                "Cargo.toml",
                manifest(&name, "", "ratatui = \"0.30\"\n", ""),
            )?;
            write("src/main.rs", fill(TUI))?;
            write("README.md", fill(TUI_README))?;
        }
        Template::Game2d => {
            write(
                "Cargo.toml",
                manifest(&name, "", "macroquad = \"0.4\"\n", ""),
            )?;
            write("src/main.rs", fill(GAME))?;
            write("README.md", fill(GAME_README))?;
        }
        Template::EguiDesktop => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    "eframe = { version = \"0.37\", default-features = false, features = [\"accesskit\", \"clipboard\", \"default_fonts\", \"glow\", \"wayland\", \"x11\"] }\n",
                    "",
                ),
            )?;
            write("src/main.rs", fill(EGUI))?;
            write("README.md", fill(EGUI_README))?;
        }
        Template::SqliteNotes => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    &format!(
                        "anyhow = \"1\"\n{CLAP}rusqlite = {{ version = \"0.40\", features = [\"bundled\"] }}\n"
                    ),
                    "",
                ),
            )?;
            write("src/main.rs", fill(SQLITE_MAIN))?;
            write("src/db.rs", fill(SQLITE_DB))?;
            write(".gitignore", "/target\n*.db\n".into())?;
            write("README.md", fill(SQLITE_README))?;
        }
        Template::CsvProcessing => {
            write(
                "Cargo.toml",
                manifest(&name, "", &format!("csv = \"1\"\n{SERDE}"), ""),
            )?;
            write("src/main.rs", fill(CSV_MAIN))?;
            write("data/sales.csv", CSV_DATA.to_string())?;
            write(".gitignore", "/target\n/summary.csv\n".into())?;
            write("README.md", fill(CSV_README))?;
        }
        Template::CargoWorkspace => {
            write("Cargo.toml", fill(WORKSPACE_TOML))?;
            write("crates/core/Cargo.toml", fill(WORKSPACE_CORE_TOML))?;
            write("crates/core/src/lib.rs", fill(WORKSPACE_CORE))?;
            write("src/main.rs", fill(WORKSPACE_MAIN))?;
            write("tests/cli.rs", fill(WORKSPACE_TEST))?;
            write("README.md", fill(WORKSPACE_README))?;
        }
        Template::Benchmarks => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    "",
                    "[dev-dependencies]\ncriterion = \"0.8\"\n\n[[bench]]\nname = \"compare\"\nharness = false\n",
                ),
            )?;
            write("src/lib.rs", fill(BENCH_LIB))?;
            write("benches/compare.rs", fill(BENCH_BENCH))?;
            write("README.md", fill(BENCH_README))?;
        }
        Template::NodeAddon => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "crate-type = [\"cdylib\"]",
                    "napi = \"3\"\nnapi-derive = \"3\"\n",
                    "[build-dependencies]\nnapi-build = \"2\"\n",
                ),
            )?;
            write(
                "build.rs",
                "fn main() {\n    napi_build::setup();\n}\n".into(),
            )?;
            write("src/lib.rs", fill(NODE_LIB))?;
            write("package.json", fill(NODE_PACKAGE))?;
            write("__test__/addon.test.mjs", fill(NODE_TEST))?;
            write(
                ".gitignore",
                "/target\n/node_modules\n*.node\n/index.js\n/index.d.ts\n".into(),
            )?;
            write("README.md", fill(NODE_README))?;
        }
        // Its files are shared with the Zig and Nim modules' (lang/polyglot.rs).
        Template::LuaModule => return crate::lang::polyglot::create("lua_module", dir),
        Template::BackgroundService => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    &format!(
                        "{TOKIO_FULL}tracing = \"0.1\"\ntracing-subscriber = {{ version = \"0.3\", features = [\"env-filter\"] }}\n"
                    ),
                    "[dev-dependencies]\ntokio = { version = \"1\", features = [\"test-util\"] }\n",
                ),
            )?;
            write("src/main.rs", fill(SERVICE))?;
            write("README.md", fill(SERVICE_README))?;
        }
        Template::RhaiScripting => {
            write("Cargo.toml", manifest(&name, "", "rhai = \"1\"\n", ""))?;
            write("src/main.rs", fill(RHAI_MAIN))?;
            write("scripts/main.rhai", fill(RHAI_SCRIPT))?;
            write("README.md", fill(RHAI_README))?;
        }
        Template::PluginHost => {
            write("Cargo.toml", fill(PLUGIN_HOST_TOML))?;
            write("src/main.rs", fill(PLUGIN_HOST))?;
            write("plugins/greeter/Cargo.toml", fill(PLUGIN_TOML))?;
            write("plugins/greeter/src/lib.rs", fill(PLUGIN_LIB))?;
            write("README.md", fill(PLUGIN_README))?;
        }
        Template::FileWatcher => {
            write("Cargo.toml", manifest(&name, "", "notify = \"8\"\n", ""))?;
            write("src/main.rs", fill(WATCHER))?;
            write("README.md", fill(WATCHER_README))?;
        }
        Template::ExpressionCalculator => {
            write("Cargo.toml", manifest(&name, "", "", ""))?;
            write("src/main.rs", fill(CALC_MAIN))?;
            write("src/calc.rs", fill(CALC))?;
            write("README.md", fill(CALC_README))?;
        }
        Template::ErrorLibrary => {
            write("Cargo.toml", manifest(&name, "", "thiserror = \"2\"\n", ""))?;
            write("src/lib.rs", fill(ERROR_LIB))?;
            write("examples/load.rs", fill(ERROR_EXAMPLE))?;
            write("README.md", fill(ERROR_README))?;
        }
        Template::SerdeModel => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    &format!("{SERDE}serde_json = \"1\"\ntoml = \"1\"\n"),
                    "",
                ),
            )?;
            write("src/lib.rs", fill(SERDE_LIB))?;
            write("examples/convert.rs", fill(SERDE_EXAMPLE))?;
            write("project.toml", SERDE_SAMPLE.to_string())?;
            write("README.md", fill(SERDE_README))?;
        }
        Template::AsyncLibrary => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    "tokio = { version = \"1\", features = [\"macros\", \"rt\", \"sync\", \"time\"] }\n",
                    "[dev-dependencies]\ntokio = { version = \"1\", features = [\"macros\", \"rt-multi-thread\", \"test-util\"] }\n",
                ),
            )?;
            write("src/lib.rs", fill(ASYNC_LIB))?;
            write("README.md", fill(ASYNC_README))?;
        }
        Template::ParallelRayon => {
            write("Cargo.toml", manifest(&name, "", "rayon = \"1\"\n", ""))?;
            write("src/main.rs", fill(RAYON))?;
            write(".gitignore", "/target\n*.pgm\n".into())?;
            write("README.md", fill(RAYON_README))?;
        }
        Template::PropertyTests => {
            write(
                "Cargo.toml",
                manifest(&name, "", "", "[dev-dependencies]\nproptest = \"1\"\n"),
            )?;
            write("src/lib.rs", fill(PROPTEST_LIB))?;
            write(".gitignore", "/target\n/proptest-regressions\n".into())?;
            write("README.md", fill(PROPTEST_README))?;
        }
        Template::ImageTool => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    &format!(
                        "anyhow = \"1\"\n{CLAP}image = {{ version = \"0.25\", default-features = false, features = [\"bmp\", \"gif\", \"jpeg\", \"png\", \"rayon\"] }}\n"
                    ),
                    "",
                ),
            )?;
            write("src/main.rs", fill(IMAGE))?;
            write(".gitignore", "/target\n/out.png\n".into())?;
            write("README.md", fill(IMAGE_README))?;
        }
        Template::StaticSite => {
            write(
                "Cargo.toml",
                manifest(
                    &name,
                    "",
                    "pulldown-cmark = { version = \"0.13\", default-features = false, features = [\"html\"] }\n",
                    "",
                ),
            )?;
            write("src/main.rs", fill(SITE_MAIN))?;
            write("templates/page.html", fill(SITE_PAGE))?;
            write("templates/style.css", SITE_STYLE.to_string())?;
            write("content/index.md", fill(SITE_INDEX))?;
            write("content/getting-started.md", fill(SITE_GETTING_STARTED))?;
            write("content/markdown.md", SITE_MARKDOWN.to_string())?;
            write(".gitignore", "/target\n/site\n".into())?;
            write("README.md", fill(SITE_README))?;
        }
    }
    Ok(dir.join(kind.main_file()))
}

const CONSOLE: &str = include_str!("../../templates/console/console.rs");

const LIBRARY: &str = include_str!("../../templates/library/library.rs");

const C_LIB: &str = include_str!("../../templates/c/c_lib.rs");

const C_HEADER: &str = include_str!("../../templates/c/c_header.h");

const CBINDGEN_LIB: &str = include_str!("../../templates/cbindgen/cbindgen_lib.rs");

const CBINDGEN_BUILD: &str = include_str!("../../templates/cbindgen/cbindgen_build.rs");

const PYO3_LIB: &str = include_str!("../../templates/pyo3/pyo3_lib.rs");

const PYO3_TEST: &str = include_str!("../../templates/pyo3/pyo3_test.py");

const PYO3_EXAMPLE: &str = include_str!("../../templates/pyo3/pyo3_example.py");

const PYO3_README: &str = include_str!("../../templates/pyo3/pyo3_readme.md");

const WASM_LIB: &str = include_str!("../../templates/wasm/wasm_lib.rs");

const PROC_MACRO: &str = include_str!("../../templates/proc_macro/proc_macro.rs");

const PROC_MACRO_TEST: &str = include_str!("../../templates/proc_macro/proc_macro_test.rs");

const REST_LIB: &str = include_str!("../../templates/rest/rest_lib.rs");

const REST_MAIN: &str = include_str!("../../templates/rest/rest_main.rs");

const REST_TEST: &str = include_str!("../../templates/rest/rest_test.rs");

const REST_README: &str = include_str!("../../templates/rest/rest_readme.md");

const CLI_MAIN: &str = include_str!("../../templates/cli/cli_main.rs");

const CLI_TEST: &str = include_str!("../../templates/cli/cli_test.rs");

const CLI_README: &str = include_str!("../../templates/cli/cli_readme.md");

const TCP_CHAT: &str = include_str!("../../templates/tcp_chat/tcp_chat.rs");

const TCP_CHAT_README: &str = include_str!("../../templates/tcp_chat/tcp_chat_readme.md");

const WS_LIB: &str = include_str!("../../templates/ws/ws_lib.rs");

const WS_MAIN: &str = include_str!("../../templates/ws/ws_main.rs");

const WS_PAGE: &str = include_str!("../../templates/ws/ws_page.html");

const WS_TEST: &str = include_str!("../../templates/ws/ws_test.rs");

const WS_README: &str = include_str!("../../templates/ws/ws_readme.md");

const HTTP_CLIENT: &str = include_str!("../../templates/http_client/http_client.rs");

const HTTP_CLIENT_README: &str = include_str!("../../templates/http_client/http_client_readme.md");

const TUI: &str = include_str!("../../templates/tui/tui.rs");

const TUI_README: &str = include_str!("../../templates/tui/tui_readme.md");

const GAME: &str = include_str!("../../templates/game/game.rs");

const GAME_README: &str = include_str!("../../templates/game/game_readme.md");

const EGUI: &str = include_str!("../../templates/egui/egui.rs");

const EGUI_README: &str = include_str!("../../templates/egui/egui_readme.md");

const SQLITE_MAIN: &str = include_str!("../../templates/sqlite/sqlite_main.rs");

const SQLITE_DB: &str = include_str!("../../templates/sqlite/sqlite_db.rs");

const SQLITE_README: &str = include_str!("../../templates/sqlite/sqlite_readme.md");

const CSV_MAIN: &str = include_str!("../../templates/csv/csv_main.rs");

const CSV_DATA: &str = "date,region,product,units,unit_price
2026-01-05,North,Widget,12,2.50
2026-01-05,South,Gadget,3,19.99
2026-01-06,East,Widget,7,2.50
2026-01-07,North,Gizmo,2,45.00
2026-01-08,West,Gadget,5,19.99
2026-01-09,South,Widget,20,2.40
2026-01-12,East,Gizmo,1,45.00
2026-01-13,North,Widget,8,2.50
2026-01-14,West,Widget,15,2.45
2026-01-15,South,Gadget,4,18.50
";

const CSV_README: &str = include_str!("../../templates/csv/csv_readme.md");

const WORKSPACE_TOML: &str = include_str!("../../templates/workspace/workspace_toml.toml");

const WORKSPACE_CORE_TOML: &str =
    include_str!("../../templates/workspace/workspace_core_toml.toml");

const WORKSPACE_CORE: &str = include_str!("../../templates/workspace/workspace_core.rs");

const WORKSPACE_MAIN: &str = include_str!("../../templates/workspace/workspace_main.rs");

const WORKSPACE_TEST: &str = include_str!("../../templates/workspace/workspace_test.rs");

const WORKSPACE_README: &str = include_str!("../../templates/workspace/workspace_readme.md");

const BENCH_LIB: &str = include_str!("../../templates/bench/bench_lib.rs");

const BENCH_BENCH: &str = include_str!("../../templates/bench/bench_bench.rs");

const BENCH_README: &str = include_str!("../../templates/bench/bench_readme.md");

const NODE_LIB: &str = include_str!("../../templates/node/node_lib.rs");

const NODE_PACKAGE: &str = include_str!("../../templates/node/node_package.json");

const NODE_TEST: &str = include_str!("../../templates/node/node_test.js");

const NODE_README: &str = include_str!("../../templates/node/node_readme.md");

const SERVICE: &str = include_str!("../../templates/service/service.rs");

const SERVICE_README: &str = include_str!("../../templates/service/service_readme.md");

const RHAI_MAIN: &str = include_str!("../../templates/rhai/rhai_main.rs");

const RHAI_SCRIPT: &str = include_str!("../../templates/rhai/rhai_script.rhai");

const RHAI_README: &str = include_str!("../../templates/rhai/rhai_readme.md");

const PLUGIN_HOST_TOML: &str = include_str!("../../templates/plugin/plugin_host_toml.toml");

const PLUGIN_HOST: &str = include_str!("../../templates/plugin/plugin_host.rs");

const PLUGIN_TOML: &str = include_str!("../../templates/plugin/plugin_toml.toml");

const PLUGIN_LIB: &str = include_str!("../../templates/plugin/plugin_lib.rs");

const PLUGIN_README: &str = include_str!("../../templates/plugin/plugin_readme.md");

const WATCHER: &str = include_str!("../../templates/watcher/watcher.rs");

const WATCHER_README: &str = include_str!("../../templates/watcher/watcher_readme.md");

const CALC_MAIN: &str = include_str!("../../templates/calc/calc_main.rs");

const CALC: &str = include_str!("../../templates/calc/calc.rs");

const CALC_README: &str = include_str!("../../templates/calc/calc_readme.md");

const ERROR_LIB: &str = include_str!("../../templates/error/error_lib.rs");

const ERROR_EXAMPLE: &str = include_str!("../../templates/error/error_example.rs");

const ERROR_README: &str = include_str!("../../templates/error/error_readme.md");

const SERDE_LIB: &str = include_str!("../../templates/serde/serde_lib.rs");

const SERDE_EXAMPLE: &str = include_str!("../../templates/serde/serde_example.rs");

const SERDE_SAMPLE: &str = include_str!("../../templates/serde/serde_sample.toml");

const SERDE_README: &str = include_str!("../../templates/serde/serde_readme.md");

const ASYNC_LIB: &str = include_str!("../../templates/async/async_lib.rs");

const ASYNC_README: &str = include_str!("../../templates/async/async_readme.md");

const RAYON: &str = include_str!("../../templates/rayon/rayon.rs");

const RAYON_README: &str = include_str!("../../templates/rayon/rayon_readme.md");

const PROPTEST_LIB: &str = include_str!("../../templates/proptest/proptest_lib.rs");

const PROPTEST_README: &str = include_str!("../../templates/proptest/proptest_readme.md");

const IMAGE: &str = include_str!("../../templates/image/image.rs");

const IMAGE_README: &str = include_str!("../../templates/image/image_readme.md");

const SITE_MAIN: &str = include_str!("../../templates/site/site_main.rs");

const SITE_PAGE: &str = include_str!("../../templates/site/site_page.html");

const SITE_STYLE: &str = include_str!("../../templates/site/site_style.css");

const SITE_INDEX: &str = include_str!("../../templates/site/site_index.md");

const SITE_GETTING_STARTED: &str = include_str!("../../templates/site/site_getting_started.md");

const SITE_MARKDOWN: &str = include_str!("../../templates/site/site_markdown.md");

const SITE_README: &str = include_str!("../../templates/site/site_readme.md");

const ANDROID_BLANK: &str = include_str!("../../templates/android/blank_lib.rs");
const ANDROID_LIST: &str = include_str!("../../templates/android/list_lib.rs");
/// The sample gallery's `lib.rs` (the same project as the sample).
const ANDROID_GALLERY_LIB: &str = include_str!("../../../../samples/android/gallery/src/lib.rs");
const ANDROID_GALLERY_README: &str = include_str!("../../templates/android/gallery_readme.md");
const ANDROID_DESKTOP: &str = include_str!("../../templates/android/desktop_main.rs");
const ANDROID_MANIFEST: &str = include_str!("../../templates/android/AndroidManifest.xml");
/// The Android host's Java half that new Android projects get (`android/ccl-host.dex`).
pub fn android_host_dex() -> &'static [u8] {
    ANDROID_HOST_DEX
}

/// The Java half of the Android host (system bars, pickers, the input method bridge), built by `src/widgetsets/skia/android_host/build-dex.ps1`.
const ANDROID_HOST_DEX: &[u8] =
    include_bytes!("../../../ccl/src/widgetsets/skia/android_host/ccl-host.dex");
/// The default Android resources (theme, launcher icon), also what the build scripts use when a project has none.
const ANDROID_RES: [(&str, &str); 4] = [
    (
        "values/ccl_theme.xml",
        include_str!("../../../ccl/src/widgetsets/skia/android_host/res/values/ccl_theme.xml"),
    ),
    (
        "values-night/ccl_theme.xml",
        include_str!(
            "../../../ccl/src/widgetsets/skia/android_host/res/values-night/ccl_theme.xml"
        ),
    ),
    (
        "drawable/ic_launcher_foreground.xml",
        include_str!(
            "../../../ccl/src/widgetsets/skia/android_host/res/drawable/ic_launcher_foreground.xml"
        ),
    ),
    (
        "mipmap-anydpi-v26/ic_launcher.xml",
        include_str!(
            "../../../ccl/src/widgetsets/skia/android_host/res/mipmap-anydpi-v26/ic_launcher.xml"
        ),
    ),
];
const ANDROID_BUILD_PS1: &str = include_str!("../../templates/android/build-android.ps1");
const ANDROID_BUILD_SH: &str = include_str!("../../templates/android/build-android.sh");
const ANDROID_README: &str = include_str!("../../templates/android/readme.md");

// `templates_build` (cargo test of every template) lives in `final-forge`'s suite
// (tests/suite/rust_builds.rs): the Rust code generation that writes the Cargo.toml is
// registered there, not here.

#[cfg(test)]
mod android_tests {
    use super::*;

    #[test]
    fn android_templates_write_a_project_with_its_names() {
        for (t, key, main) in [
            (
                Template::AndroidBlank,
                "android_blank",
                "forms/MainForm.rfm",
            ),
            (Template::AndroidList, "android_list", "forms/MainForm.rfm"),
            (
                Template::AndroidGallery,
                "android_gallery",
                "forms/Shell.rfm",
            ),
        ] {
            assert_eq!(t.key(), key);
            assert!(!t.runs(), "F9 does not run an Android app");
            let dir = std::env::temp_dir()
                .join(format!("ccl-android-{}-{}", key, std::process::id()))
                .join("my-phone-app");
            let made = create(t, &dir).unwrap();
            assert!(made.ends_with(main) && made.is_file(), "{made:?}");
            let cargo = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
            assert!(
                cargo.contains("name = \"my_phone_app\"")
                    && cargo.contains("\"skia\"")
                    && cargo.contains("\"material\"")
                    && cargo.contains("\"per-control-styles\"")
                    && cargo.contains("cdylib"),
                "{cargo}"
            );
            let manifest =
                std::fs::read_to_string(dir.join("android/AndroidManifest.xml")).unwrap();
            assert!(
                manifest.contains("package=\"dev.finalforge.myphoneapp\"")
                    && manifest.contains("android:value=\"my_phone_app\""),
                "{manifest}"
            );
            assert!(manifest.contains("My Phone App"));
            let lib = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
            assert!(!lib.contains('$'), "a placeholder is left in lib.rs");
            assert!(
                lib.contains("fn android_main") && lib.contains("::create("),
                "{lib}"
            );
            assert!(
                dir.join("src/bin/my-phone-app.rs").is_file()
                    && dir.join("build-android.ps1").is_file()
                    && dir.join("build-android.sh").is_file()
            );
            // The forms are designed ones: a `.rfm` with the style, the Material classes and no placeholder.
            let rfm = std::fs::read_to_string(dir.join(main)).unwrap();
            assert!(
                rfm.contains("StyleName = 'Material Light'")
                    && rfm.contains(": MdAppBar")
                    && !rfm.contains('$'),
                "{rfm}"
            );
            assert!(
                std::fs::read_dir(dir.join("forms"))
                    .unwrap()
                    .filter(|e| e
                        .as_ref()
                        .unwrap()
                        .path()
                        .extension()
                        .is_some_and(|x| x == "rfm"))
                    .count()
                    >= if t == Template::AndroidGallery { 7 } else { 1 }
            );
            let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        }
    }
}
