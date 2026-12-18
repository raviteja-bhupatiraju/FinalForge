//! C and C++ in the IDE (the language itself: `crate::lang::cpp`):
//!
//! * Tools > Options > C/C++: the default C and C++ standards (C23 and
//!   C++23 unless chosen), clangd's options (clang-tidy, background index,
//!   header insertion, completion style, precompiled headers, jobs, query
//!   drivers, extra arguments) and the fallback format style.  They apply
//!   to clangd ([`crate::lang::cpp::settings`]); changes restart it;
//! * Project > C/C++ Settings: the project's standards, compiler, extra
//!   flags, include folders, defines and sanitizers (saved in
//!   `.rust-studio/cpp.json`; they become the project's generated
//!   `.clangd` and the CMake configure arguments);
//! * Tools > C/C++: Switch Header/Source (`Alt+O`, clangd's
//!   `textDocument/switchSourceHeader`), CMake Configure (writes
//!   `compile_commands.json` into `build/`), Clean, CTest, `bear` for Make
//!   projects, Create `.clang-format`, Install clangd;
//! * a CMake project without a compilation database is configured when its
//!   first C/C++ file opens, and clangd restarts to read it.
//!
//! Build, Run, Debug need nothing here: they are the language's
//! ([`crate::lang::cpp::Cpp`]).

use std::path::{Path, PathBuf};

use super::*;
use crate::lang::cpp as cpplang;
use crate::lang::cpp::CppSettings;
use ccl::stdctrls::CheckBox;

pub const SWITCH: &str = "Cpp.SwitchHeaderSource";
pub const PROJECT_SETTINGS: &str = "Cpp.ProjectSettings";
pub const CONFIGURE: &str = "Cpp.CMakeConfigure";
pub const CLEAN: &str = "Cpp.CMakeClean";
pub const CTEST: &str = "Cpp.CTest";
pub const BEAR: &str = "Cpp.Bear";
pub const CLANG_FORMAT: &str = "Cpp.CreateClangFormat";
pub const INSTALL_CLANGD: &str = "Cpp.InstallClangd";
pub const TOOLCHAIN: &str = "Cpp.SetUpToolchain";

const M: &str = "&Tools/C&++";

const COMMANDS: &[CommandSpec] = &[
    // F4 is Run to Cursor; Alt+O is what clangd's editor extensions use.
    CommandSpec::new(SWITCH, "&Switch Header/Source")
        .menu(M)
        .group(1)
        .key("Alt+O")
        .context("Switch Header/Source"),
    CommandSpec::new(PROJECT_SETTINGS, "C/C++ Project &Settings...")
        .menu("&Project")
        .group(60),
    CommandSpec::new(CONFIGURE, "CMake: &Configure (compile_commands.json)")
        .menu(M)
        .group(2),
    CommandSpec::new(CLEAN, "CMake: C&lean").menu(M).group(2),
    CommandSpec::new(CTEST, "CTest: &Run Tests")
        .menu(M)
        .group(2),
    CommandSpec::new(BEAR, "Make: Generate compile_commands.json (&bear)")
        .menu(M)
        .group(3),
    CommandSpec::new(CLANG_FORMAT, "Create .clang-&format...")
        .menu(M)
        .group(4),
    CommandSpec::new(INSTALL_CLANGD, "&Install or Update clangd")
        .menu(M)
        .group(5),
    CommandSpec::new(TOOLCHAIN, "Set up C++ &toolchain...")
        .menu(M)
        .group(5),
];

// ---- settings ---------------------------------------------------------------------

const SET_C_STD: &str = "cpp.c_std";
const SET_CPP_STD: &str = "cpp.cpp_std";
const SET_TIDY: &str = "cpp.clang_tidy";
const SET_INDEX: &str = "cpp.background_index";
const SET_PCH: &str = "cpp.pch_memory";
const SET_WARNINGS: &str = "cpp.warnings";
const SET_AUTO: &str = "cpp.auto_configure";
const SET_INSERTION: &str = "cpp.header_insertion";
const SET_STYLE: &str = "cpp.completion_style";
const SET_JOBS: &str = "cpp.jobs";
const SET_LOG: &str = "cpp.log";
const SET_QUERY: &str = "cpp.query_driver";
const SET_ARGS: &str = "cpp.extra_args";
const SET_FORMAT: &str = "cpp.format_style";
const SET_CHECKS: &str = "cpp.tidy_checks";

/// The C/C++ settings in the IDE's feature settings.
pub fn settings_of(values: &FeatureSettings) -> CppSettings {
    let get = |k: &str| values.get(k).unwrap_or("").to_string();
    let d = CppSettings::default();
    CppSettings {
        c_std: get(SET_C_STD),
        cpp_std: get(SET_CPP_STD),
        clang_tidy: values.get_bool(SET_TIDY, d.clang_tidy),
        background_index: values.get_bool(SET_INDEX, d.background_index),
        header_insertion: values
            .get(SET_INSERTION)
            .map_or(d.header_insertion, str::to_string),
        completion_style: values
            .get(SET_STYLE)
            .map_or(d.completion_style, str::to_string),
        pch_in_memory: values.get_bool(SET_PCH, d.pch_in_memory),
        jobs: get(SET_JOBS).parse().unwrap_or(0),
        log: values.get(SET_LOG).map_or(d.log, str::to_string),
        query_driver: get(SET_QUERY),
        extra_args: get(SET_ARGS),
        format_style: values
            .get(SET_FORMAT)
            .map_or(d.format_style, str::to_string),
        tidy_checks: get(SET_CHECKS),
        warnings: values.get_bool(SET_WARNINGS, d.warnings),
    }
}

/// The items of a standard box: "Default" then the standards.
fn standard_items(all: &[&str], default: &str) -> Vec<String> {
    std::iter::once(format!("Default ({default})"))
        .chain(all.iter().map(|s| s.to_string()))
        .collect()
}

fn index_of(all: &[&str], value: &str) -> i32 {
    all.iter()
        .position(|s| *s == value)
        .map_or(0, |i| i as i32 + 1)
}

fn bool_value(on: bool, default: bool) -> &'static str {
    if on == default {
        ""
    } else if on {
        "true"
    } else {
        "false"
    }
}

#[derive(Default)]
pub struct CppOptions {
    c_std: Option<Handle<ComboBox>>,
    cpp_std: Option<Handle<ComboBox>>,
    insertion: Option<Handle<ComboBox>>,
    style: Option<Handle<ComboBox>>,
    log: Option<Handle<ComboBox>>,
    format: Option<Handle<ComboBox>>,
    edits: Vec<(&'static str, Handle<Edit>)>,
    checks: Vec<(&'static str, bool, Handle<CheckBox>)>,
}

const INSERTION: [(&str, &str); 2] = [
    (
        "iwyu",
        "Include what you use: add the #include of a completed name",
    ),
    ("never", "Never add #includes"),
];
const STYLES: [(&str, &str); 2] = [
    (
        "detailed",
        "Detailed: one entry per overload, with its signature",
    ),
    ("bundled", "Bundled: overloads in one entry"),
];
const LOGS: [&str; 3] = ["error", "info", "verbose"];

impl OptionsPage for CppOptions {
    fn caption(&self) -> &str {
        "C/C++"
    }

    fn build(&mut self, app: &mut App, page: &mut OptionsPageBuilder, values: &FeatureSettings) {
        let s = settings_of(values);
        let get = |k: &str| values.get(k).unwrap_or("").to_string();
        page.text(app, "C and C++ use clangd for completion, hover, go to definition, diagnostics, clang-tidy, formatting (.clang-format) and refactoring. The paths of the compiler and clangd are on the Languages page; Project > C/C++ Settings sets one project's standard and flags.");
        page.group(app, "Language standard");
        self.c_std = Some(page.combo(
            app,
            "&C standard:",
            standard_items(cpplang::C_STANDARDS, cpplang::DEFAULT_C),
            index_of(cpplang::C_STANDARDS, &s.c_std),
            Width::Fixed(260),
        ));
        self.cpp_std = Some(page.combo(
            app,
            "C&++ standard:",
            standard_items(cpplang::CPP_STANDARDS, cpplang::DEFAULT_CPP),
            index_of(cpplang::CPP_STANDARDS, &s.cpp_std),
            Width::Fixed(260),
        ));
        let c = page.check(
            app,
            "Warnings in generated flags (-Wall -Wextra)",
            s.warnings,
        );
        self.checks.push((SET_WARNINGS, true, c));
        page.note(app, "Used by projects without a compile_commands.json (a generated .clangd gives clangd the flags) and by new projects. A CMake or Meson project has the standard of its own build files; Project > C/C++ Settings passes a standard chosen there to CMake. The newest standards need GCC 14 or Clang 18 (older compilers get their draft names, c2x and c++2b, or the newest standard they have).");
        page.group(app, "clangd");
        for (key, caption, on) in [
            (
                SET_TIDY,
                "Run &clang-tidy (diagnostics with quick fixes)",
                s.clang_tidy,
            ),
            (
                SET_INDEX,
                "Index the whole project in the &background (references and rename across files)",
                s.background_index,
            ),
            (
                SET_PCH,
                "Keep precompiled headers in &memory (faster; uses RAM)",
                s.pch_in_memory,
            ),
        ] {
            let c = page.check(app, caption, on);
            self.checks.push((key, true, c));
        }
        let at = INSERTION
            .iter()
            .position(|(v, _)| *v == s.header_insertion)
            .unwrap_or(0) as i32;
        self.insertion = Some(page.combo(
            app,
            "Header &insertion:",
            INSERTION.iter().map(|(_, l)| l.to_string()).collect(),
            at,
            Width::Fixed(420),
        ));
        let at = STYLES
            .iter()
            .position(|(v, _)| *v == s.completion_style)
            .unwrap_or(0) as i32;
        self.style = Some(page.combo(
            app,
            "Completion &style:",
            STYLES.iter().map(|(_, l)| l.to_string()).collect(),
            at,
            Width::Fixed(420),
        ));
        let at = LOGS.iter().position(|v| *v == s.log).unwrap_or(0) as i32;
        self.log = Some(page.combo(
            app,
            "Log le&vel:",
            LOGS.iter().map(|s| s.to_string()).collect(),
            at,
            Width::Fixed(160),
        ));
        for (key, label, hint) in [
            (
                SET_JOBS,
                "&Jobs (-j):",
                "Automatic (three quarters of the cores)",
            ),
            (
                SET_QUERY,
                "&Query drivers:",
                "Automatic (the usual folders of gcc, g++ and clang): globs of the compilers clangd may ask for their include folders",
            ),
            (
                SET_CHECKS,
                "clang-tidy c&hecks:",
                "bugprone-*,performance-*,... (used when the project has no .clang-tidy)",
            ),
            (
                SET_ARGS,
                "E&xtra arguments:",
                "for example --limit-results=200 --enable-config",
            ),
        ] {
            let e = page.edit(app, label, &get(key), Width::Fill);
            app[e].set_text_hint(hint);
            self.edits.push((key, e));
        }
        page.group(app, "Formatting and projects");
        let at = cpplang::FORMAT_STYLES
            .iter()
            .position(|v| *v == s.format_style)
            .unwrap_or(0) as i32;
        self.format = Some(
            page.combo(
                app,
                "Style without a .clang-&format:",
                cpplang::FORMAT_STYLES
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
                at,
                Width::Fixed(200),
            ),
        );
        let on = values.get_bool(SET_AUTO, true);
        let c = page.check(app, "Configure CMake projects when they open (writes build/compile_commands.json for clangd)", on);
        self.checks.push((SET_AUTO, true, c));
        page.note(app, "Changes restart clangd. Format Document and Format Selection use clangd's clang-format; Tools > C/C++ > Create .clang-format writes one.");
    }

    fn apply(&mut self, app: &App, values: &mut FeatureSettings) {
        for (key, e) in &self.edits {
            values.set(key, app[*e].text().trim());
        }
        let pick = |c: Option<Handle<ComboBox>>| c.map_or(-1, |c| app[c].item_index());
        let std_value = |c: Option<Handle<ComboBox>>, all: &[&str]| {
            usize::try_from(pick(c) - 1)
                .ok()
                .and_then(|i| all.get(i))
                .map_or("", |s| *s)
                .to_string()
        };
        values.set(SET_C_STD, std_value(self.c_std, cpplang::C_STANDARDS));
        values.set(SET_CPP_STD, std_value(self.cpp_std, cpplang::CPP_STANDARDS));
        let from =
            |c: Option<Handle<ComboBox>>, all: &[(&'static str, &'static str)], default: &str| {
                usize::try_from(pick(c))
                    .ok()
                    .and_then(|i| all.get(i))
                    .map_or("", |(v, _)| if *v == default { "" } else { *v })
            };
        values.set(SET_INSERTION, from(self.insertion, &INSERTION, "iwyu"));
        values.set(SET_STYLE, from(self.style, &STYLES, "detailed"));
        values.set(
            SET_LOG,
            usize::try_from(pick(self.log))
                .ok()
                .and_then(|i| LOGS.get(i))
                .map_or("", |v| if *v == "error" { "" } else { *v }),
        );
        values.set(
            SET_FORMAT,
            usize::try_from(pick(self.format))
                .ok()
                .and_then(|i| cpplang::FORMAT_STYLES.get(i))
                .map_or("", |v| if *v == "LLVM" { "" } else { *v }),
        );
        for (key, default, c) in &self.checks {
            values.set(key, bool_value(app[*c].checked(), *default));
        }
        cpplang::set_settings(settings_of(values));
    }
}

// ---- the feature -------------------------------------------------------------------

#[derive(Default)]
pub struct CppFeature {
    /// Projects configured (or tried) this session.
    configured: Vec<PathBuf>,
    /// The build that runs is a configure: clangd restarts when it ends.
    configuring: bool,
    warned: bool,
}

fn reply(
    f: impl FnOnce(&mut CppFeature, &mut Ide, &mut App, Result<serde_json::Value, String>) + 'static,
) -> super::super::lsp::LspReply {
    Box::new(move |ide, app, r| {
        ide.with_feature::<CppFeature, _>(app, |feat, ide, app| f(feat, ide, app, r));
    })
}

impl CppFeature {
    fn sync(&mut self, ide: &Ide) -> bool {
        let new = settings_of(&ide.settings.features);
        let changed = cpplang::settings() != new;
        cpplang::set_settings(new);
        changed
    }

    /// The C/C++ project to act on: the open project when it is one, else the one above the active file.
    fn project(ide: &Ide, app: &App) -> Option<PathBuf> {
        let open = ide
            .project_root
            .clone()
            .filter(|r| crate::lang::of_project(r).is_some_and(|l| l.id() == cpplang::ID));
        open.or_else(|| {
            ide.active_path(app)
                .and_then(|p| crate::lang::find_project(&p))
                .filter(|(_, l)| l.id() == cpplang::ID)
                .map(|(d, _)| d)
        })
    }

    /// Alt+O: the header of a source, the source of a header (clangd's `textDocument/switchSourceHeader`).
    fn switch(&mut self, ide: &mut Ide, app: &mut App) {
        // Alt+O in a file of a language with a switch command of its own (OCaml's .ml and .mli) runs that.
        if let Some(cmd) = ide
            .active_path(app)
            .and_then(|p| crate::lang::for_path(&p).and_then(|l| l.switch_command(&p)))
        {
            ide.execute(app, IdeCommand::Ext(ExtCommand(cmd)));
            return;
        }
        let Some(path) = ide.active_path(app).filter(|p| cpplang::is_cpp_file(p)) else {
            ide.set_status(app, "Switch Header/Source: open a C or C++ file first.");
            return;
        };
        let (p2, p3) = (path.clone(), path.clone());
        let sent = ide.lsp_request_for(
            app,
            &path,
            move |c| {
                c.request_raw(
                    "textDocument/switchSourceHeader",
                    serde_json::json!({ "uri": crate::lsp::path_to_uri(&p2).to_string() }),
                )
            },
            reply(move |f, ide, app, r| f.switched(ide, app, &p3, r)),
        );
        if !sent {
            // No clangd: the neighbor with the usual name.
            let other = guess_counterpart(&ide.active_path(app).unwrap_or_default());
            match other {
                Some(o) => {
                    ide.open_file(app, &o, None);
                }
                None => ide.set_status(app, "Switch Header/Source needs clangd (Tools > C/C++ > Install or Update clangd), and found no file of the same name."),
            }
        }
    }

    fn switched(
        &mut self,
        ide: &mut Ide,
        app: &mut App,
        from: &Path,
        r: Result<serde_json::Value, String>,
    ) {
        let target = r
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .and_then(|u| u.parse::<lsp_types::Uri>().ok())
            .and_then(|u| crate::lsp::uri_to_path(&u))
            .or_else(|| guess_counterpart(from));
        match target {
            Some(t) if t.is_file() => {
                ide.open_file(app, &t, None);
            }
            _ => ide.set_status(
                app,
                "Switch Header/Source: there is no matching file for this one.",
            ),
        }
    }

    fn cmake_project(ide: &mut Ide, app: &mut App) -> Option<PathBuf> {
        let Some(root) = Self::project(ide, app).filter(|r| r.join("CMakeLists.txt").is_file())
        else {
            ide.set_status(
                app,
                "Open a CMake project (a folder with CMakeLists.txt) first.",
            );
            return None;
        };
        if cpplang::find_tool("cmake", "").is_none() {
            toolchain_dialog(
                ide,
                app,
                crate::lang::cpp_toolchain::Missing {
                    needs: vec![crate::lang::cpp_toolchain::Need::CMake],
                    tool: String::new(),
                },
            );
            return None;
        }
        Some(root)
    }

    fn compiler(ide: &Ide, root: &Path) -> PathBuf {
        let project = cpplang::CppProject::load(root);
        cpplang::find_compiler(&project.compiler)
            .or_else(|| ide.toolchain_of(&crate::lang::cpp::Cpp))
            .unwrap_or_else(|| PathBuf::from("c++"))
    }

    /// CMake: configure with the compilation database on, then write the `.clangd` and restart clangd.
    /// Without cmake or a compiler nothing runs: the toolchain dialog says what to install.
    fn configure(&mut self, ide: &mut Ide, app: &mut App, quiet: bool) {
        let Some(root) = Self::project(ide, app).filter(|r| r.join("CMakeLists.txt").is_file())
        else {
            ide.set_status(
                app,
                "Open a CMake project (a folder with CMakeLists.txt) first.",
            );
            return;
        };
        let compiler = Self::compiler(ide, &root);
        match cpplang::configure_steps(&root, &compiler) {
            Err(m) => {
                if !quiet {
                    toolchain_dialog(ide, app, m);
                } else {
                    ide.set_status(app, "C++ toolchain not found: Tools > C++ > Set up C++ toolchain... says what to install.");
                }
            }
            Ok((steps, command)) => {
                if ide.run_steps_in_messages(app, &root, "CMake configure", &command, steps) {
                    self.configuring = true;
                    if quiet {
                        ide.set_status(
                            app,
                            "Configuring CMake for clangd (build/compile_commands.json)...",
                        );
                    }
                }
            }
        }
    }

    fn clean(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::cmake_project(ide, app) else {
            return;
        };
        let build = root.join(cpplang::cmake_build_dir(false));
        let args: Vec<String> = [
            "--build",
            cpplang::cmake_build_dir(false),
            "--target",
            "clean",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let cmake = cpplang::find_tool("cmake", "").unwrap_or_else(|| "cmake".into());
        let step = cpplang::cc_step(&cmake, &args, &root, &build);
        ide.run_steps_in_messages(
            app,
            &root,
            "CMake clean",
            &crate::workflow::command_line("cmake", &args),
            vec![step],
        );
    }

    fn ctest(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::cmake_project(ide, app) else {
            return;
        };
        let build = cpplang::cmake_build_dir(false);
        let Some(ctest) = cpplang::find_tool("ctest", "") else {
            ide.set_status(app, "ctest was not found (it comes with CMake).");
            return;
        };
        if !root.join(build).join("CMakeCache.txt").is_file() {
            ide.set_status(app, "Build the project first (F9 or Ctrl+F9): CTest runs the tests of the build folder.");
            return;
        }
        let args: Vec<String> = [
            "--test-dir",
            build,
            "--output-on-failure",
            "-j",
            "4",
            "-C",
            "Debug",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let step = cpplang::cc_step(&ctest, &args, &root, &root.join(build));
        ide.run_steps_in_messages(
            app,
            &root,
            "CTest",
            &crate::workflow::command_line("ctest", &args),
            vec![step],
        );
    }

    /// Make projects: `bear -- make` (or `compiledb make`) records the compile commands.
    fn bear(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::project(ide, app) else {
            ide.set_status(app, "Open a C/C++ project first.");
            return;
        };
        let tools = cpplang::Tools::find();
        let make = tools.make.unwrap_or_else(|| "make".into());
        let (program, args): (PathBuf, Vec<String>) = if let Some(bear) =
            cpplang::find_tool("bear", "")
        {
            (
                bear,
                vec!["--".into(), make.to_string_lossy().to_string(), "-B".into()],
            )
        } else if let Some(c) = cpplang::find_tool("compiledb", "") {
            (c, vec!["-n".into(), "make".into()])
        } else {
            ide.set_status(app, "Neither bear nor compiledb was found: install one (sudo apt install bear, brew install bear, pip install compiledb), or use CMake or Meson, which write compile_commands.json themselves.");
            return;
        };
        let step = cpplang::cc_step(&program, &args, &root, &root);
        if ide.run_steps_in_messages(
            app,
            &root,
            "Generate compile_commands.json",
            &crate::workflow::command_line("bear", &args),
            vec![step],
        ) {
            self.configuring = true;
        }
    }

    fn create_clang_format(&mut self, ide: &mut Ide, app: &mut App) {
        let Some(root) = Self::project(ide, app).or_else(|| ide.project_root.clone()) else {
            ide.set_status(app, "Open a project first.");
            return;
        };
        let file = root.join(".clang-format");
        let initial = cpplang::settings().format_style;
        let Some(style) = crate::designer::ide::code::input_dialog(
            app,
            "Create .clang-format",
            &format!("Base style ({}):", cpplang::FORMAT_STYLES.join(", ")),
            &initial,
        ) else {
            return;
        };
        let style = cpplang::FORMAT_STYLES
            .iter()
            .find(|s| s.eq_ignore_ascii_case(style.trim()))
            .copied()
            .unwrap_or("LLVM");
        if file.exists() {
            let ok = app.message_dlg(
                "Create .clang-format",
                &format!("{} exists. Replace it?", file.display()),
                MsgDlgType::Confirmation,
                MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
            );
            if ok != ModalResult::Yes {
                return;
            }
        }
        match std::fs::write(&file, cpplang::clang_format_text(style, 4, 100)) {
            Ok(()) => {
                ide.open_file(app, &file, None);
                ide.set_status(
                    app,
                    format!(
                        "Wrote {}: Format Document (Shift+Alt+F) uses it.",
                        file.display()
                    ),
                );
            }
            Err(e) => ide.set_status(app, format!("Could not write .clang-format: {e}")),
        }
    }

    fn install_clangd(&mut self, ide: &mut Ide, app: &mut App) {
        ide.install_language_part(
            app,
            cpplang::ID,
            crate::lang::install::Part::Server,
            "clangd gives C and C++ their IntelliSense.",
            None,
            None,
        );
    }

    /// Warns once when the clangd found is older than recommended.
    fn check_clangd(&mut self, ide: &mut Ide, app: &mut App) {
        if self.warned {
            return;
        }
        self.warned = true;
        let paths = ide.settings.tool_paths(cpplang::ID);
        if let Some(exe) = cpplang::find_clangd(&paths.server)
            && let Some(w) = crate::lang::program_version(&exe, &["--version"])
                .and_then(|l| cpplang::clangd_warning(&l))
        {
            ide.add_output(app, w.clone());
            ide.set_status(app, w);
        }
    }

    /// A CMake project without a compilation database is configured once per session.
    fn auto_configure(&mut self, ide: &mut Ide, app: &mut App, file: &Path) {
        if !ide.settings.features.get_bool(SET_AUTO, true) || !cpplang::is_cpp_file(file) {
            return;
        }
        let Some((root, lang)) = crate::lang::find_project(file) else {
            return;
        };
        if lang.id() != cpplang::ID
            || !root.join("CMakeLists.txt").is_file()
            || self.configured.contains(&root)
            || cpplang::find_compile_commands(&root).is_some()
            || ide.building
        {
            return;
        }
        self.configured.push(root);
        if cpplang::find_tool("cmake", "").is_some() {
            self.configure(ide, app, true);
        }
    }
}

/// The file beside `path` with the same name and the other kind of extension, when there is one.
pub fn guess_counterpart(path: &Path) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_string_lossy().to_string();
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let is_header = cpplang::HEADERS.contains(&ext.as_str());
    let others: &[&str] = if is_header {
        &["cpp", "cc", "cxx", "c", "c++", "cp"]
    } else {
        &["h", "hpp", "hh", "hxx", "h++"]
    };
    let dir = path.parent()?;
    let mut dirs = vec![dir.to_path_buf()];
    if let Some(parent) = dir.parent() {
        for sub in if is_header {
            ["src", "source", "lib"]
        } else {
            ["include", "inc", "headers"]
        } {
            dirs.push(parent.join(sub));
        }
        if let Some(name) = dir.file_name() {
            // include/proj/x.hpp <-> src/x.cpp and the like.
            for sub in if is_header {
                ["src", "source", "lib"]
            } else {
                ["include", "inc", "headers"]
            } {
                dirs.push(parent.join(sub).join(name));
                if let Some(up) = parent.parent() {
                    dirs.push(up.join(sub));
                    dirs.push(up.join(sub).join(name));
                }
            }
        }
    }
    dirs.iter().find_map(|d| {
        others
            .iter()
            .map(|e| d.join(format!("{stem}.{e}")))
            .find(|p| p.is_file())
    })
}

impl IdeFeature for CppFeature {
    fn id(&self) -> &'static str {
        "cpp"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn options_pages(&self) -> Vec<Box<dyn OptionsPage>> {
        vec![Box::new(CppOptions::default())]
    }

    fn setup(&mut self, ide: &mut Ide, _app: &mut App) {
        self.sync(ide);
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            SWITCH => self.switch(ide, app),
            PROJECT_SETTINGS => project_settings(self, ide, app),
            CONFIGURE => self.configure(ide, app, false),
            CLEAN => self.clean(ide, app),
            CTEST => self.ctest(ide, app),
            BEAR => self.bear(ide, app),
            CLANG_FORMAT => self.create_clang_format(ide, app),
            INSTALL_CLANGD => self.install_clangd(ide, app),
            TOOLCHAIN => setup_toolchain(ide, app),
            _ => {}
        }
    }

    /// Build and Run of a C/C++ project look for the toolchain first.
    fn claim_command(&mut self, ide: &mut Ide, app: &mut App, cmd: IdeCommand) -> bool {
        if !matches!(cmd, IdeCommand::RunApp | IdeCommand::Compile) {
            return false;
        }
        let Some(root) = ide
            .project_root
            .clone()
            .filter(|r| crate::lang::of_project(r).is_some_and(|l| l.id() == cpplang::ID))
        else {
            return false;
        };
        let kind = cpplang::project_kind(&root);
        let d = crate::lang::cpp_toolchain::detect_here();
        let compiler_found =
            cpplang::find_compiler(&cpplang::CppProject::load(&root).compiler).is_some();
        match crate::lang::cpp_toolchain::preflight(&root, kind, &d, compiler_found) {
            Ok(_) => false,
            Err(m) => {
                toolchain_dialog(ide, app, m);
                true
            }
        }
    }

    fn on_event(&mut self, ide: &mut Ide, app: &mut App, ev: &IdeEvent) {
        match ev {
            IdeEvent::SettingsChanged | IdeEvent::SettingsFileAttached => {
                if self.sync(ide)
                    && ide
                        .project_root
                        .as_deref()
                        .and_then(crate::lang::of_project)
                        .is_some_and(|l| l.id() == cpplang::ID)
                {
                    ide.execute(app, IdeCommand::RestartLanguageServer);
                }
            }
            IdeEvent::FileOpened { path, .. } if cpplang::is_cpp_file(path) => {
                self.check_clangd(ide, app);
                self.auto_configure(ide, app, path);
            }
            IdeEvent::BuildFinished { success } => {
                // A build that stopped for a missing tool (the debugger's build, F9 when the preflight passed a moment ago).
                if !*success && let Some(m) = crate::lang::cpp_toolchain::take_last_missing() {
                    self.configuring = false;
                    toolchain_dialog(ide, app, m);
                    return;
                }
                if std::mem::take(&mut self.configuring) && *success {
                    ide.execute(app, IdeCommand::RestartLanguageServer);
                    ide.set_status(
                        app,
                        "compile_commands.json is written: clangd restarts and reads it.",
                    );
                }
            }
            _ => {}
        }
    }
}

// ---- Project > C/C++ Settings ---------------------------------------------------------

fn project_settings(f: &mut CppFeature, ide: &mut Ide, app: &mut App) {
    use ccl::forms::Form;
    use ccl::stdctrls::{Button, ComboBoxStyle, Label};
    use ccl::types::{ModalResult, Position};
    let Some(root) = CppFeature::project(ide, app).or_else(|| ide.project_root.clone()) else {
        ide.set_status(app, "Open a C or C++ project first.");
        return;
    };
    let global = cpplang::settings();
    let mut project = cpplang::CppProject::load(&root);
    let kind = cpplang::project_kind(&root);
    let (w, h) = (640, 470);
    let form = app.create_form::<Form>();
    {
        let fm = &mut app[form];
        fm.set_caption("C/C++ Project Settings");
        fm.set_size(w, h);
        fm.set_position(Position::MainFormCenter);
    }
    let fid = form.id();
    let label = |app: &mut App, text: &str, y: i32| {
        let l = app.create_control::<Label>(Some(fid), fid);
        app[l].set_caption(text);
        app[l].set_bounds(14, y + 4, 150, 18);
    };
    let edit = |app: &mut App, text: &str, y: i32| {
        let e = app.create_control::<Edit>(Some(fid), fid);
        app[e].set_text(text);
        app[e].set_bounds(170, y, w - 190, 23);
        e
    };
    let combo = |app: &mut App, items: Vec<String>, at: i32, y: i32| {
        let c = app.create_control::<ComboBox>(Some(fid), fid);
        app[c].set_style(ComboBoxStyle::DropDownList);
        app[c].items_mut().set_from_vec(items);
        app[c].set_item_index(at);
        app[c].ctl.set_bounds(170, y, 240, 23);
        c
    };
    let head = app.create_control::<Label>(Some(fid), fid);
    app[head].set_caption(format!(
        "{} project in {}. Saved in {}.",
        kind.name(),
        root.display(),
        cpplang::PROJECT_FILE
    ));
    app[head].set_bounds(14, 10, w - 28, 18);
    let mut y = 40;
    label(app, "Generator:", y);
    let gens = [
        "Automatic",
        "Ninja",
        "Unix Makefiles",
        "MinGW Makefiles",
        "NMake Makefiles",
        "Visual Studio (newest)",
    ];
    let gen_at = gens
        .iter()
        .position(|g| {
            *g == project.generator
                || (g.starts_with("Visual Studio")
                    && project.generator.starts_with("Visual Studio"))
        })
        .unwrap_or(0) as i32;
    let generator = combo(app, gens.iter().map(|g| g.to_string()).collect(), gen_at, y);
    let detected = app.create_control::<Label>(Some(fid), fid);
    app[detected].set_caption(detected_summary(&project.generator));
    app[detected].set_bounds(420, y + 4, w - 520, 18);
    let redetect = app.create_control::<Button>(Some(fid), fid);
    app[redetect].set_caption("Re-detect");
    app[redetect].set_bounds(w - 96, y, 82, 24);
    app[redetect].set_modal_result(ModalResult::Retry);
    y += 30;
    label(app, "C standard:", y);
    let c_std = combo(
        app,
        standard_items(cpplang::C_STANDARDS, global.c_standard()),
        index_of(cpplang::C_STANDARDS, &project.c_std),
        y,
    );
    y += 30;
    label(app, "C++ standard:", y);
    let cpp_std = combo(
        app,
        standard_items(cpplang::CPP_STANDARDS, global.cpp_standard()),
        index_of(cpplang::CPP_STANDARDS, &project.cpp_std),
        y,
    );
    y += 30;
    label(app, "Compiler:", y);
    let compiler = edit(app, &project.compiler, y);
    app[compiler].set_text_hint(
        "Automatic (clang++, g++, then c++) - used by builds without CMake's own choice",
    );
    y += 30;
    label(app, "Extra flags:", y);
    let flags = edit(app, &project.extra_flags, y);
    app[flags].set_text_hint("for example -fno-exceptions -O2");
    y += 30;
    label(app, "Include folders:", y);
    let includes = edit(app, &project.include_dirs.replace('\n', ";"), y);
    app[includes].set_text_hint("include;third_party/include (separate with ;)");
    y += 30;
    label(app, "Defines:", y);
    let defines = edit(app, &project.defines.replace('\n', ";"), y);
    app[defines].set_text_hint("DEBUG;VERSION=2 (separate with ;)");
    y += 34;
    let san = app.create_control::<CheckBox>(Some(fid), fid);
    app[san].set_caption("Build with AddressSanitizer and UndefinedBehaviorSanitizer");
    app[san].set_checked(project.sanitizers);
    app[san].set_bounds(170, y, w - 190, 20);
    y += 32;
    let note = app.create_control::<Label>(Some(fid), fid);
    app[note].set_word_wrap(true);
    let how = match kind {
        cpplang::Kind::CMake | cpplang::Kind::Meson => {
            "The build keeps the standard of its own files unless one is chosen here (then CMake is configured with it). clangd reads build/compile_commands.json."
        }
        _ => {
            "clangd gets these flags from a generated .clangd, and plain builds use them on the command line."
        }
    };
    app[note].set_caption(format!(
        "{how} Empty boxes use Tools > Options > C/C++. Saving restarts clangd."
    ));
    app[note].set_bounds(14, y, w - 28, 54);
    for (caption, result, x) in [
        ("OK", ModalResult::Ok, w - 190),
        ("Cancel", ModalResult::Cancel, w - 104),
    ] {
        let b = app.create_control::<Button>(Some(fid), fid);
        app[b].set_caption(caption);
        app[b].set_modal_result(result);
        app[b].set_default(result == ModalResult::Ok);
        app[b].set_cancel(result == ModalResult::Cancel);
        app[b].set_bounds(x, h - 84, 76, 26);
    }
    app.sync();
    let mut r = app.show_modal(fid);
    // Re-detect: the toolchain is looked for again and the line beside the box says what the project would use.
    while r == ModalResult::Retry {
        let at = app[generator].item_index().max(0) as usize;
        let g = if at == 0 {
            ""
        } else {
            gens.get(at).copied().unwrap_or("")
        };
        app[detected].set_caption(detected_summary(g));
        r = app.show_modal(fid);
    }
    if r == ModalResult::Ok {
        let at = app[generator].item_index().max(0) as usize;
        project.generator = match gens.get(at).copied() {
            Some("Automatic") | None => String::new(),
            Some(g) if g.starts_with("Visual Studio") => "Visual Studio".to_string(),
            Some(g) => g.to_string(),
        };
        let std_value = |app: &App, c: Handle<ComboBox>, all: &[&str]| {
            usize::try_from(app[c].item_index() - 1)
                .ok()
                .and_then(|i| all.get(i))
                .map_or("", |s| *s)
                .to_string()
        };
        project.c_std = std_value(app, c_std, cpplang::C_STANDARDS);
        project.cpp_std = std_value(app, cpp_std, cpplang::CPP_STANDARDS);
        project.compiler = app[compiler].text().trim().to_string();
        project.extra_flags = app[flags].text().trim().to_string();
        project.include_dirs = app[includes].text().trim().to_string();
        project.defines = app[defines].text().trim().to_string();
        project.sanitizers = app[san].checked();
    }
    app.destroy(form);
    if r != ModalResult::Ok {
        return;
    }
    if let Err(e) = project.save(&root) {
        ide.set_status(app, format!("Could not save the C/C++ settings: {e}"));
        return;
    }
    let info = cpplang::find_compiler(&project.compiler)
        .and_then(|c| crate::lang::program_version(&c, &["--version"]))
        .and_then(|l| cpplang::parse_compiler_version(&l));
    let note = match cpplang::write_clangd(&root, &project, &global, info) {
        Ok(_)
            if root.join(".clangd").is_file()
                && !std::fs::read_to_string(root.join(".clangd"))
                    .unwrap_or_default()
                    .starts_with("# Generated by Final Forge") =>
        {
            " Your own .clangd was kept: add the flags to it."
        }
        _ => "",
    };
    // A CMake project takes a chosen standard at the next configure.
    if kind == cpplang::Kind::CMake && project.has_standard() {
        f.configured.retain(|p| p != &root);
        f.configure(ide, app, false);
    } else {
        ide.execute(app, IdeCommand::RestartLanguageServer);
    }
    ide.set_status(
        app,
        format!(
            "C/C++ settings saved in {}; clangd restarts.{note}",
            cpplang::PROJECT_FILE
        ),
    );
}

// ---- the toolchain --------------------------------------------------------------------

/// What CMake would be configured with for the project's choice `generator`, in words.
fn detected_summary(generator: &str) -> String {
    use crate::lang::cpp_toolchain as tc;
    let d = tc::detect_here();
    match tc::choose(&d, generator, "", cfg!(windows)) {
        Ok(p) => format!("{} ({})", p.generator, p.compiler),
        Err(m) => format!(
            "missing: {}",
            m.needs
                .iter()
                .map(|n| format!("{n:?}"))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// Tools > C++ > Set up C++ toolchain...: what is found, and the dialog when something is missing.
fn setup_toolchain(ide: &mut Ide, app: &mut App) {
    use crate::lang::cpp_toolchain as tc;
    let d = tc::detect_here();
    let root = ide.project_root.clone();
    let user = root
        .as_deref()
        .map(cpplang::CppProject::load)
        .map(|p| p.generator)
        .unwrap_or_default();
    match tc::choose(&d, &user, "", cfg!(windows)) {
        Ok(p) => {
            let msg = format!(
                "{} (cmake {})",
                p.summary()
                    .replacen("Configuring with", "Toolchain found: generator", 1),
                d.cmake
                    .as_deref()
                    .map(|c| c.display().to_string())
                    .unwrap_or_default()
            );
            ide.add_output(app, msg.clone());
            ide.set_status(app, msg);
        }
        Err(m) => toolchain_dialog(ide, app, m),
    }
}

/// The recipe that installs what `need` names (`None`: only text, a package manager with sudo).
fn recipe_of(need: crate::lang::cpp_toolchain::Need) -> Option<&'static str> {
    use crate::lang::cpp_toolchain::Need;
    match need {
        Need::CMake => Some("cmake"),
        Need::Compiler => Some("cpp-compiler"),
        Need::BuildTool => Some("ninja"),
        Need::Meson => None,
    }
}

/// "C++ toolchain not found": what is missing, what to install, and a button for each install that
/// can be started from here (winget, brew), Download, Re-detect.  CMake is not run.
pub(super) fn toolchain_dialog(
    ide: &mut Ide,
    app: &mut App,
    mut missing: crate::lang::cpp_toolchain::Missing,
) {
    use crate::lang::cpp_toolchain as tc;
    use ccl::forms::Form;
    use ccl::stdctrls::{Button, Label};
    use ccl::types::{ModalResult, Position};
    loop {
        let (windows, macos) = (cfg!(windows), cfg!(target_os = "macos"));
        let text = missing.text(windows, macos);
        ide.add_message(
            app,
            format!(
                "{}: {}",
                tc::Missing::TITLE,
                text.lines().next().unwrap_or("")
            ),
            None,
        );
        // (caption, result, recipe key) of the install buttons that can run from here.
        let mut buttons: Vec<(String, ModalResult, Option<&'static str>)> = Vec::new();
        let results = [
            ModalResult::Yes,
            ModalResult::No,
            ModalResult::All,
            ModalResult::YesToAll,
        ];
        for need in &missing.needs {
            if let Some(key) = recipe_of(*need).filter(|k| {
                crate::lang::install::recipe(k).is_some_and(|r| {
                    !r.commands(crate::lang::install::Platform::current())
                        .is_empty()
                })
            }) {
                let caption = match key {
                    "cmake" if cfg!(target_os = "linux") => "Install CMake (home folder)",
                    "ninja" if cfg!(target_os = "linux") => "Install Ninja (home folder)",
                    "cmake" => "Install CMake",
                    "ninja" => "Install Ninja",
                    "cpp-compiler" if windows => "Install MinGW-w64 (GCC)",
                    _ => "Install a compiler",
                };
                buttons.push((
                    caption.to_string(),
                    results[buttons.len().min(3)],
                    Some(key),
                ));
            }
        }
        // Linux: the distribution's packages with administrator rights (polkit's prompt, or sudo in the terminal).
        if cfg!(target_os = "linux") && buttons.len() < 4 {
            buttons.push((
                "Install (administrator)...".into(),
                results[buttons.len().min(3)],
                Some("sysdeps"),
            ));
        }
        if windows
            && missing.needs.contains(&tc::Need::Compiler)
            && buttons.len() < 4
            && crate::lang::install::recipe("vs-buildtools").is_some()
        {
            buttons.push((
                "Install VS Build Tools".into(),
                results[buttons.len().min(3)],
                Some("vs-buildtools"),
            ));
        }
        let (w, h) = (680, 330);
        let form = app.create_form::<Form>();
        {
            let f = &mut app[form];
            f.set_caption(tc::Missing::TITLE);
            f.set_size(w, h);
            f.set_position(Position::MainFormCenter);
        }
        let fid = form.id();
        let l = app.create_control::<Label>(Some(fid), fid);
        app[l].set_caption(&text);
        app[l].set_word_wrap(true);
        app[l].set_bounds(14, 10, w - 28, h - 110);
        let mut x = 14;
        for (caption, result, _) in &buttons {
            let b = app.create_control::<Button>(Some(fid), fid);
            app[b].set_caption(caption);
            app[b].set_modal_result(*result);
            let bw = (caption.chars().count() as i32 * 8 + 24).max(110);
            app[b].set_bounds(x, h - 92, bw, 26);
            x += bw + 8;
        }
        let mut x = 14;
        for (caption, result, w2) in [
            ("Download page", ModalResult::NoToAll, 120),
            ("Re-detect", ModalResult::Retry, 100),
            ("Close", ModalResult::Cancel, 90),
        ] {
            let b = app.create_control::<Button>(Some(fid), fid);
            app[b].set_caption(caption);
            app[b].set_modal_result(result);
            app[b].set_default(result == ModalResult::Retry);
            app[b].set_cancel(result == ModalResult::Cancel);
            app[b].set_bounds(x, h - 56, w2, 26);
            x += w2 + 8;
        }
        app.sync();
        let r = app.show_modal(fid);
        app.destroy(form);
        match r {
            ModalResult::Retry => {
                // Look again (a new PATH needs a restart; winget's own folders are searched).
                let root = ide.project_root.clone();
                let user = root
                    .as_deref()
                    .map(cpplang::CppProject::load)
                    .map(|p| p.generator)
                    .unwrap_or_default();
                let d = tc::detect_here();
                match tc::choose(&d, &user, "", cfg!(windows)) {
                    Ok(p) => {
                        ide.set_status(
                            app,
                            p.summary()
                                .replacen("Configuring with", "Toolchain found:", 1),
                        );
                        return;
                    }
                    Err(m) => missing = m,
                }
            }
            ModalResult::NoToAll => {
                open_download("https://cmake.org/download/");
                if windows && missing.needs.contains(&tc::Need::Compiler) {
                    open_download(
                        "https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022",
                    );
                }
                return;
            }
            ModalResult::Cancel | ModalResult::Close | ModalResult::None => return,
            other => {
                if let Some((_, _, Some("sysdeps"))) = buttons.iter().find(|(_, r, _)| *r == other)
                {
                    let wanted: Vec<crate::sysdeps::Dep> = missing
                        .needs
                        .iter()
                        .filter_map(|n| tc::dep_of(*n))
                        .collect();
                    if ide.install_missing_tools(app, &wanted, "The C++ toolchain is incomplete.") {
                        ide.set_status(app, "Installed: build again (F9); Tools > C++ > Set up C++ toolchain... re-detects.");
                    }
                    return;
                }
                if let Some((_, _, Some(key))) = buttons.iter().find(|(_, r, _)| *r == other) {
                    let then: crate::designer::ide::features::setup::Then = Box::new(
                        |ide, app, ok| {
                            ide.set_status(app, if ok { "Installed: build again (F9); Tools > C++ > Set up C++ toolchain... re-detects." } else { "The installation did not finish: see Output." });
                        },
                    );
                    ide.install_recipe(app, key, "The C++ toolchain is incomplete.", Some(then));
                }
                return;
            }
        }
    }
}

/// Opens a download page in the browser (the shared opener: on Windows `ShellExecute`, so `cmd` never parses the URL).
fn open_download(url: &str) {
    let _ = ccl::utils::open_url(url);
}
