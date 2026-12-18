//! Zig: forms designed in Final Forge, programs built with `zig build`
//! against CCL's C ABI (the project's [`Runtime`]), zls in the editor (of
//! Zig's own version: see [`versions_match`]).
//!
//! A form's unit is two files beside its `.rfm`:
//!
//! * `unit1.zig`, the handlers (yours; Final Forge adds a function when an
//!   event is double-clicked) as functions of a `Handlers` struct, whose
//!   fields are the form's state: `pub fn button1Click(self: *Handlers,
//!   form: Form1, sender: cls.Button) !void`, with the event's typed
//!   arguments when it has some (`args: cls.KeyArgs`);
//! * `unit1_form.zig`, generated (Final Forge rewrites it when the form
//!   changes): the form's type with an accessor per component
//!   (`form.button1()`), `registerClasses` (only the classes the form uses
//!   are linked) and `create(app, &handlers)`, which binds each method the
//!   `.rfm` names to the function of that name, giving it what its
//!   parameters ask for (comptime).
//!
//! The project: `build.zig` (where the runtime is; a `check` step for
//! zls's build-on-save), `build.zig.zon`, `src/main.zig` that lists the
//! units and creates the forms ([`super::forms::MainSyntax`]).

use std::path::{Path, PathBuf};

use ccl::extra::CodeLanguage;
use serde_json::json;

use super::capi::Runtime;
use super::forms::{self, MainSyntax, MainUnit};
use super::{
    BuildCallback, Comments, FormUnits, Language, LanguageServer, ProjectTemplate, ToolPaths,
    Toolchain, UnitHandler,
};
use crate::designer::build::{BuildStep, Job};

/// Zig.
pub struct Zig;

const TEMPLATES: &[ProjectTemplate] = &[
    ProjectTemplate {
        lang: "zig",
        key: "zig_application",
        title: "Zig: Application",
        description: "An empty main form (Form1, 480 x 360, centered) with its paired unit and the program that shows it. A Zig program with one form, designed here like any form: its handlers are functions of a Handlers struct (unit1.zig), its components typed accessors (unit1_form.zig, kept in step with the designer). F9 builds it with zig build, CCL linked in statically, and runs it. Needs Zig and Rust (CCL's library is built for the project once); zls of Zig's version gives completion.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "zig",
        key: "zig_button_demo",
        title: "Zig: Button and Event Demo",
        description: "The empty form plus button1 (Click me) and label1 (Ready); the OnClick handler is already written in unit1.zig and counts the clicks in the label (Clicked 1 time), so F9 shows event handling working at once. Needs Zig and Rust, like Zig: Application.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "zig",
        key: "zig_skia_gallery",
        title: "Zig: Skia / Material Gallery",
        description: "The full control set in a form designed here (src/unit1.rfm): a Material app bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls, with handlers written in Zig (unit1.zig). It runs in a Skia window (Run target: Windows, Skia window). Needs Zig and Rust (CCL's library is built with Skia for the project once). Android is not available for Zig.",
        runs: true,
        form: true,
    },
    ProjectTemplate {
        lang: "zig",
        key: "zig_console",
        title: "Zig: Console Application",
        description: "A program without a window: hello world, its command-line arguments and an exit code. build.zig and src/main.zig. F9 builds it with zig build and runs it. Needs Zig on this computer; zls (of the same version as Zig) gives completion when it is installed.",
        runs: true,
        form: false,
    },
    ProjectTemplate {
        lang: "zig",
        key: "zig_library",
        title: "Zig: Library",
        description: "A reusable library with one documented function and a test. build.zig builds a static library from src/root.zig, whose test blocks zig build test (the Test Explorer) runs. Needs Zig on this computer.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "zig",
        key: "zig_shared_library",
        title: "Zig: Shared Library (C ABI)",
        description: "A shared library (a .so on Linux, a .dll on Windows) that any language with a C FFI can load. Eleven exported functions in src/root.zig (numbers, a buffer checksum, a stats struct with error codes, an opaque counter handle, a string the caller frees), a C header with the ownership rules, a C and a Python (ctypes) example, and a C test of the exports that zig build test runs beside the Zig tests. Needs Zig; a C compiler for the C example.",
        runs: false,
        form: false,
    },
    // Polyglot: Zig modules for interpreted languages (lang/polyglot.rs).
    ProjectTemplate {
        lang: "zig",
        key: "zig_python_extension",
        title: "Zig: Python Extension (C API)",
        description: "A native Python module written in Zig against CPython's stable C API (abi3, Python 3.11+, no headers needed): functions, a buffer read without copying with the GIL released, Python exceptions and a class made with PyType_FromSpec (methods, a property, __repr__); pytest tests. F9 builds it with zig build into zig-out/lib/<name>.so (.pyd on Windows); zig build test runs the tests. Needs Zig and Python 3.11+ with pytest.",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "zig",
        key: "zig_node_addon",
        title: "Zig: Node.js Addon (N-API)",
        description: "A native Node.js module written in Zig through Node-API, with no node-gyp or headers: src/napi.zig declares the Node-API functions it calls. Functions (wordCount, checksum of a Buffer read in place, stats), a Counter class whose native state the JavaScript object owns, and Zig errors thrown as JavaScript exceptions. zig build makes zig-out/lib/<name>.node, zig build test runs its node --test tests. Needs Zig and Node.js; on Windows the import library for node.exe is made for you (with zig dlltool).",
        runs: false,
        form: false,
    },
    ProjectTemplate {
        lang: "zig",
        key: "zig_lua_module",
        title: "Zig: Lua Module (C API)",
        description: "A Lua module (Lua 5.4 and 5.5, one build for both) written in Zig through Lua's C API, declared by hand: functions, a table in and out, an object (a userdata with a metatable) and Lua errors. zig build makes zig-out/lib/<name>.so; zig build test runs its Lua tests (tests/test.lua) with every Lua 5.5 and 5.4 installed. Needs Zig and Lua 5.4 or 5.5.",
        runs: false,
        form: false,
    },
];

impl Language for Zig {
    fn debug(&self) -> Option<&'static dyn super::debug::DebugSupport> {
        Some(&super::zig_debug::ZigDebug)
    }
    fn tests(&self) -> Option<&'static dyn super::testing::TestSupport> {
        Some(&crate::testing::zig::ZigTests)
    }
    fn deploy_facts(&self, dir: &Path, p: &mut crate::deploy::settings::ProjectInfo) {
        let zon = std::fs::read_to_string(dir.join("build.zig.zon")).unwrap_or_default();
        let field = |k: &str| {
            zon.split(&format!(".{k} = \""))
                .nth(1)
                .and_then(|r| r.split('"').next())
                .unwrap_or_default()
                .to_string()
        };
        p.name = exe_name(dir);
        p.version = field("version");
        p.uses_ccl =
            std::fs::read_to_string(dir.join("build.zig")).is_ok_and(|t| t.contains("ccl"));
    }
    fn build_line_parser(&self) -> Option<fn(&Path, &str) -> Option<super::BuildMessage>> {
        Some(parse_zig_line)
    }
    fn debug_program(&self, dir: &Path) -> Option<PathBuf> {
        let suffix = std::env::consts::EXE_SUFFIX;
        let bin = dir.join("zig-out").join("bin");
        let text = std::fs::read_to_string(dir.join("build.zig")).unwrap_or_default();
        let name = text
            .split(".name = \"")
            .nth(1)
            .and_then(|r| r.split('"').next())
            .map(str::to_string);
        name.map(|n| bin.join(format!("{n}{suffix}")))
            .filter(|p| p.is_file())
            .or_else(|| {
                std::fs::read_dir(&bin)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| {
                        p.is_file()
                            && (suffix.is_empty() || p.extension().is_some_and(|e| e == "exe"))
                    })
            })
    }
    fn after_project_rename(&self, dir: &Path) -> std::io::Result<()> {
        refresh_fingerprint(dir)
    }
    fn tool_present(&self, key: &str, paths: &ToolPaths) -> Option<bool> {
        Some(match key {
            "zig" => ZigCompiler.locate(&paths.toolchain).is_some(),
            "zls" => Zls.command(paths).is_some(),
            _ => return None,
        })
    }
    fn id(&self) -> &'static str {
        "zig"
    }
    fn name(&self) -> &'static str {
        "Zig"
    }
    fn uml_frontend(&self) -> Option<Box<dyn crate::model::Frontend>> {
        crate::model::symbols::frontend("zig")
    }
    fn extensions(&self) -> &'static [&'static str] {
        &["zig", "zon"]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &["build.zig"]
    }
    fn comments(&self) -> Comments {
        Comments {
            line: "//",
            block: None,
        }
    }
    fn highlighting(&self) -> CodeLanguage {
        CodeLanguage::Zig
    }
    fn toolchain(&self) -> Option<&dyn Toolchain> {
        Some(&ZigCompiler)
    }
    fn build_command_line(&self, profile: &str) -> String {
        format!("zig build -Doptimize={}", optimize_mode(profile))
    }
    fn build(
        &self,
        dir: &Path,
        profile: &str,
        program: &Path,
        on_event: BuildCallback,
    ) -> Option<Job> {
        let mut args = vec![
            "build".to_string(),
            format!("-Doptimize={}", optimize_mode(profile)),
        ];
        let mut steps = Vec::new();
        if uses_ccl(dir) {
            let runtime = Runtime::for_project(dir);
            let _ = runtime.seed();
            let reached = runtime_ref(dir, &runtime);
            let _ = write_build_zig_runtime(dir, &runtime, &reached.rel);
            if let Some(note) = reached.note {
                steps.push(BuildStep::Work {
                    status: note,
                    work: Box::new(|| Ok(())),
                });
            }
            steps.extend(runtime.steps(&super::cargo_program()));
            args.push(format!("-Dccl={}", runtime.root.to_string_lossy()));
            // The system libraries rustc named when it built the library,
            // read once the runtime's steps ran.
            let (program, dir) = (program.to_path_buf(), dir.to_path_buf());
            steps.push(BuildStep::Later(Box::new(move || {
                // (Windows: the program links ccl.dll, which needs none of them.)
                let libs = if cfg!(windows) {
                    String::new()
                } else {
                    zig_libs(&runtime.native_libs())
                };
                if !libs.is_empty() {
                    args.push(format!("-Dccl-libs={libs}"));
                }
                BuildStep::run(&program, &args, &dir, parse_zig_line)
            })));
        } else {
            steps.push(BuildStep::run(program, &args, dir, parse_zig_line));
        }
        let exe = dir.join("zig-out").join("bin").join(format!(
            "{}{}",
            exe_name(dir),
            std::env::consts::EXE_SUFFIX
        ));
        Some(crate::designer::build::start_steps(
            steps,
            Some(exe),
            on_event,
        ))
    }
    fn form_units(&self) -> Option<&dyn FormUnits> {
        Some(&ZigUnits)
    }
    fn templates(&self) -> &'static [ProjectTemplate] {
        TEMPLATES
    }
    fn create_from_template(&self, key: &str, dir: &Path) -> std::io::Result<PathBuf> {
        match key {
            "zig_button_demo" => {
                let rfm = super::common::button_demo(&ZigUnits, dir, fill_demo)?;
                add_on_create(&rfm, "try form.label1().setCaption(\"Set by OnCreate\");")?;
                super::common::form_notes(
                    dir,
                    "Zig",
                    true,
                    "src/unit1.zig",
                    "F9 builds it with `zig build`, CCL linked in statically, and runs it (the CCL runtime is built once per CCL).",
                    ".zig-cache/\nzig-out/\n",
                )?;
                Ok(rfm)
            }
            "zig_skia_gallery" => {
                let rfm = super::common::skia_gallery(&ZigUnits, dir, fill_gallery)?;
                super::common::form_notes(
                    dir,
                    "Zig",
                    false,
                    "src/unit1.zig",
                    "F9 builds it with `zig build` and runs it in a Skia window (the CCL runtime is built once with Skia; see docs/src/ccl/guides/skia-languages.markdown).",
                    ".zig-cache/\nzig-out/\n",
                )?;
                std::fs::write(dir.join("ccl-widgetset"), "skia\n")?;
                // The program asks for the Skia widgetset itself.
                let main = dir.join("src").join("main.zig");
                if let Ok(text) = std::fs::read_to_string(&main) {
                    std::fs::write(
                        &main,
                        text.replacen(
                            "ccl.App.init(.{})",
                            "ccl.App.init(.{ .widgetset = \"skia\" })",
                            1,
                        ),
                    )?;
                }
                Ok(rfm)
            }
            "zig_library" => {
                let name = crate::designer::codegen::package_name(dir);
                std::fs::create_dir_all(dir.join("src"))?;
                std::fs::write(
                    dir.join("build.zig"),
                    LIBRARY_BUILD_ZIG.replace("$NAME", &zig_package_ident(&name)),
                )?;
                std::fs::write(dir.join("build.zig.zon"), build_zig_zon(&name))?;
                std::fs::write(dir.join(".gitignore"), ".zig-cache/\nzig-out/\n")?;
                std::fs::write(
                    dir.join("README.md"),
                    format!(
                        "# {name}\n\nA Zig library made with Final Forge.\n\n- `zig build` makes zig-out/lib/lib{name}.a (the Test Explorer and `zig build test` run the tests in src/root.zig).\n- Other projects add it as a dependency and `@import(\"{name}\")`.\n"
                    ),
                )?;
                let root = dir.join("src").join("root.zig");
                std::fs::write(
                    &root,
                    "//! A library made by Final Forge.\n\nconst std = @import(\"std\");\n\n/// The sum of `a` and `b`.\npub fn add(a: i32, b: i32) i32 {\n    return a + b;\n}\n\ntest \"add\" {\n    try std.testing.expectEqual(@as(i32, 5), add(2, 3));\n    try std.testing.expectEqual(@as(i32, 0), add(-1, 1));\n}\n",
                )?;
                Ok(root)
            }
            "zig_application" => {
                let rfm = ZigUnits.create_project(dir, "Form1")?;
                if !rfm.exists() {
                    std::fs::write(&rfm, super::NEW_FORM_RFM)?;
                }
                let unit = ZigUnits.unit_path(&rfm);
                ZigUnits.sync_components(&unit, "Form1", &[])?;
                add_on_create(
                    &rfm,
                    "try form.form().setCaption(\"Form1 - set by OnCreate\");",
                )?;
                ZigUnits.ensure_project_files(dir, &rfm, "Form1")?;
                super::common::form_notes(
                    dir,
                    "Zig",
                    false,
                    "src/unit1.zig",
                    "F9 builds it with `zig build`, CCL linked in statically, and runs it (the CCL runtime is built once per CCL).",
                    ".zig-cache/\nzig-out/\n",
                )?;
                Ok(rfm)
            }
            "zig_console" => {
                let name = crate::designer::codegen::package_name(dir);
                std::fs::create_dir_all(dir.join("src"))?;
                std::fs::write(
                    dir.join("build.zig"),
                    CONSOLE_BUILD_ZIG.replace("$NAME", &name),
                )?;
                std::fs::write(dir.join("build.zig.zon"), build_zig_zon(&name))?;
                let main = dir.join("src").join("main.zig");
                std::fs::write(dir.join(".gitignore"), ".zig-cache/\nzig-out/\n")?;
                std::fs::write(
                    dir.join("README.md"),
                    format!(
                        "# {name}\n\nA Zig console program made with Final Forge.\n\n- F9 builds it with `zig build` and runs it; Run > Parameters sets the arguments.\n- `zig build run -- Ada` greets Ada; a failure (an error returned from main) exits with 1.\n"
                    ),
                )?;
                std::fs::write(&main, CONSOLE_MAIN_ZIG)?;
                Ok(main)
            }
            key if super::polyglot::has(key) => super::polyglot::create(key, dir),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("Zig has no template {key}"),
            )),
        }
    }
    fn server(&self) -> Option<&dyn LanguageServer> {
        Some(&Zls)
    }
    fn explain_server_failure(&self, reason: &str) -> Option<String> {
        explain_zls_failure(reason)
    }
}

/// The optimize mode of a configuration (`release` is ReleaseFast, one
/// named small ReleaseSmall, safe ReleaseSafe).
pub fn optimize_mode(profile: &str) -> &'static str {
    let p = profile.to_ascii_lowercase();
    if p.contains("small") {
        "ReleaseSmall"
    } else if p.contains("safe") {
        "ReleaseSafe"
    } else if p.contains("release") {
        "ReleaseFast"
    } else {
        "Debug"
    }
}

/// rustc's native libraries (`-lgcc_s -lutil`, `kernel32.lib`) as
/// `linkSystemLibrary` names, space separated (libc's own left out).
pub fn zig_libs(native: &str) -> String {
    native
        .split_whitespace()
        .filter_map(|w| w.strip_prefix("-l").or_else(|| w.strip_suffix(".lib")))
        .filter(|l| {
            !matches!(
                *l,
                "c" | "msvcrt" | "ucrt" | "vcruntime" | "legacy_stdio_definitions"
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the project in `dir` uses CCL (build.zig names the runtime).
fn uses_ccl(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("build.zig")).is_ok_and(|t| t.contains(RUNTIME_MARKER))
}

/// One line of `zig build` as a message: `path:l:c: error: ...`; its
/// summaries (`error: 1 compilation errors`) are status lines.
pub fn parse_zig_line(dir: &Path, line: &str) -> Option<super::BuildMessage> {
    let t = line.trim_start();
    if t.starts_with("error: ")
        && (t.ends_with("compilation errors")
            || t.ends_with("compilation error")
            || t.contains("the following")
            || t.starts_with("error: process exited"))
    {
        return None;
    }
    super::parse_build_line(dir, line)
}

const CONSOLE_BUILD_ZIG: &str = r#"//! `zig build` builds the program into zig-out/bin; `zig build run` runs it.

const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const exe = b.addExecutable(.{
        .name = "$NAME",
        .root_module = b.createModule(.{
            .root_source_file = b.path("src/main.zig"),
            .target = target,
            .optimize = optimize,
        }),
        // Debug builds go through LLVM: Zig's own x86-64 backend writes debug
        // information the debuggers (lldb-dap, CodeLLDB) do not fully read.
        // (The tag is `Debug` before Zig 0.17 and `debug` since.)
        .use_llvm = if (std.ascii.eqlIgnoreCase(@tagName(optimize), "debug")) true else null,
    });
    b.installArtifact(exe);

    const run = b.addRunArtifact(exe);
    // `zig build run -- Ada` passes its arguments on.
    run.addPassthruArgs();
    const run_step = b.step("run", "Run the program");
    run_step.dependOn(&run.step);

    // `zig build check`: compile errors without linking (zls runs it on save).
    const check = b.addExecutable(.{ .name = "$NAME", .root_module = exe.root_module });
    b.step("check", "Check for compile errors").dependOn(&check.step);

    // `zig build test`: the `test "name" { ... }` blocks (the Test Explorer runs it).
    const tests = b.addTest(.{ .root_module = exe.root_module });
    b.step("test", "Run the tests").dependOn(&b.addRunArtifact(tests).step);
}
"#;

const CONSOLE_MAIN_ZIG: &str = r#"//! A console program made by Final Forge.

const std = @import("std");

/// The greeting for `name`, written into `buf`.
fn greeting(buf: []u8, name: []const u8) ![]const u8 {
    return std.fmt.bufPrint(buf, "Hello, {s}!", .{name});
}

/// The first argument is who to greet; returning an error would exit with 1.
pub fn main(init: std.process.Init) !void {
    // (iterateAllocator: Windows reads its command line through an allocator.)
    var args = try init.minimal.args.iterateAllocator(init.gpa);
    defer args.deinit();
    _ = args.skip();
    var buf: [256]u8 = undefined;
    std.debug.print("{s}\n", .{try greeting(&buf, args.next() orelse "Zig")});
}

test "greeting" {
    var buf: [64]u8 = undefined;
    try std.testing.expectEqualStrings("Hello, Zig!", try greeting(&buf, "Zig"));
}
"#;

const LIBRARY_BUILD_ZIG: &str = r#"//! `zig build` makes the static library in zig-out/lib; `zig build test` runs the tests.

const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const mod = b.addModule("$NAME", .{
        .root_source_file = b.path("src/root.zig"),
        .target = target,
        .optimize = optimize,
    });
    const lib = b.addLibrary(.{ .name = "$NAME", .root_module = mod });
    b.installArtifact(lib);

    // `zig build check`: compile errors without linking (zls runs it on save).
    const check = b.addLibrary(.{ .name = "$NAME", .root_module = mod });
    b.step("check", "Check for compile errors").dependOn(&check.step);

    // `zig build test`: the `test "name" { ... }` blocks (the Test Explorer runs it).
    const tests = b.addTest(.{ .root_module = mod });
    b.step("test", "Run the tests").dependOn(&b.addRunArtifact(tests).step);
}
"#;

const RUNTIME_MARKER: &str = "// rust-studio: the CCL runtime";
const END_MARKER: &str = "// rust-studio: end";

/// build.zig of a project with forms.
const FORMS_BUILD_ZIG: &str = r#"//! Made by Final Forge.  `zig build` builds the program into zig-out/bin
//! (F9 in Final Forge builds and runs it); `zig build check` checks it
//! without linking (zls runs that on save).  The lines between
//! `rust-studio:` are Final Forge's; the rest is yours.

const std = @import("std");
const builtin = @import("builtin");

$RUNTIME
pub fn build(b: *std.Build) void {
    // Windows: MinGW's ABI (Zig brings its own libc, no Visual Studio is needed); the program calls
    // CCL in ccl.dll, which is copied beside it.
    const target = b.standardTargetOptions(.{ .default_target = if (builtin.os.tag == .windows) .{ .abi = .gnu } else .{} });
    const optimize = b.standardOptimizeOption(.{});
    const runtime = b.option([]const u8, "ccl", "the CCL runtime folder (its Zig binding and C ABI library)") orelse ccl_runtime;
    const windows = target.result.os.tag == .windows;

    const ccl = b.createModule(.{
        // (A path relative to the project when it is the runtime this file names: zls reads only those.)
        .root_source_file = if (ccl_runtime_rel.len > 0 and std.mem.eql(u8, runtime, ccl_runtime)) b.path(ccl_runtime_rel ++ "/zig/ccl.zig") else .{ .cwd_relative = b.pathJoin(&.{ runtime, "zig", "ccl.zig" }) },
        .target = target,
        .optimize = optimize,
    });
    const exe_mod = b.createModule(.{
        .root_source_file = b.path("src/main.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    exe_mod.addImport("ccl", ccl);
    // CCL: statically linked where there is a static library (Linux, macOS), as ccl.dll on Windows
    // (the static library there is built for Microsoft's C runtime, which MinGW's ABI does not have).
    if (windows) {
        exe_mod.addLibraryPath(.{ .cwd_relative = b.pathJoin(&.{ runtime, "lib", "dll" }) });
        exe_mod.linkSystemLibrary("ccl", .{});
        b.getInstallStep().dependOn(&b.addInstallBinFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, "lib", "dll", "ccl.dll" }) }, "ccl.dll").step);
    } else {
        exe_mod.addObjectFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, "lib", "libccl.a" }) });
    }
    const usual = if (windows) "" else "dl gcc_s util rt pthread m";
    const libs = b.option([]const u8, "ccl-libs", "the system libraries the CCL library needs") orelse usual;
    var it = std.mem.tokenizeAny(u8, libs, " \t\r\n");
    while (it.next()) |l| {
        if (std.mem.eql(u8, l, "stdc++")) {
            // The Skia runtime's C++ was built against the system libstdc++; Zig's own `stdc++` means its bundled libc++
            // (another ABI: `std::_Sp_counted_ptr_inplace` and the rest stay undefined), so link the system library by path.
            const out = b.run(&.{ "g++", "-print-file-name=libstdc++.so" });
            exe_mod.addObjectFile(.{ .cwd_relative = std.mem.trim(u8, out, " \t\r\n") });
        } else exe_mod.linkSystemLibrary(l, .{});
    }

    // Debug builds go through LLVM: Zig's own x86-64 backend writes debug
    // information the debuggers (lldb-dap, CodeLLDB) do not fully read.
    // (The optimize mode's tag is `Debug` before Zig 0.17 and `debug` since.)
    const exe = b.addExecutable(.{ .name = "$NAME", .root_module = exe_mod, .use_llvm = if (std.ascii.eqlIgnoreCase(@tagName(optimize), "debug")) true else null });
    // A windowed program: no console window opens with it.
    if (windows) exe.subsystem = .windows;
    // The C runtime starts it through main (a windowed program would look for WinMain).
    if (windows) exe.entry = .{ .symbol_name = "mainCRTStartup" };
    b.installArtifact(exe);

    const run = b.addRunArtifact(exe);
    run.step.dependOn(b.getInstallStep());
    b.step("run", "Run the program").dependOn(&run.step);

    // `zig build check`: compile errors without linking (zls runs it on save).
    const check = b.addExecutable(.{ .name = "$NAME", .root_module = exe_mod });
    b.step("check", "Check for compile errors").dependOn(&check.step);

    // `zig build test`: the `test "name" { ... }` blocks (the Test Explorer runs it).
    const tests = b.addTest(.{ .root_module = exe_mod });
    b.step("test", "Run the tests").dependOn(&b.addRunArtifact(tests).step);
}
"#;

/// `to` as a path relative to the folder `from` (`../../x`), with `/` separators; `None` where there
/// is none (another drive, or either path not absolute).
fn relative_path(from: &Path, to: &Path) -> Option<String> {
    use std::path::Component;
    if !from.is_absolute() || !to.is_absolute() {
        return None;
    }
    let (from, to) = (from.to_path_buf(), to.to_path_buf());
    let parts = |p: &Path| -> Vec<std::ffi::OsString> {
        p.components()
            .map(|c| c.as_os_str().to_os_string())
            .collect()
    };
    let same = |a: &std::ffi::OsString, b: &std::ffi::OsString| {
        if cfg!(windows) {
            a.to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy())
        } else {
            a == b
        }
    };
    let (f, t) = (parts(&from), parts(&to));
    if !matches!(
        from.components().next(),
        Some(Component::RootDir | Component::Prefix(_))
    ) {
        return None;
    }
    let common = f.iter().zip(&t).take_while(|(a, b)| same(a, b)).count();
    // The root (a drive, or `/`) must be shared.
    if common == 0 {
        return None;
    }
    let mut out: Vec<String> = vec!["..".into(); f.len() - common];
    out.extend(t[common..].iter().map(|c| c.to_string_lossy().into_owned()));
    Some(if out.is_empty() {
        ".".into()
    } else {
        out.join("/")
    })
}

/// How build.zig reaches the runtime's Zig binding for zls.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RuntimeRef {
    /// The binding's folder (it holds `zig/ccl.zig`) as a path relative to the project, with `/`; empty:
    /// there is none.
    pub rel: String,
    /// Something the user should know (a copy is used, or completion cannot work).
    pub note: Option<String>,
}

/// The project's hidden folder for what Final Forge keeps beside the sources, and what it keeps there for
/// the runtime: a link to it (a symlink, a junction on Windows) or, where none can be made, a copy of the
/// Zig binding.  Version control and deployments skip both (see [`ensure_ignore_file`]).
const PROJECT_DIR: &str = ".rust-studio";
const RUNTIME_LINK: &str = "ccl-runtime";
const RUNTIME_COPY: &str = "ccl-zig";

/// Makes `link` a link to the folder `to`: a symlink, or on Windows a junction (which needs no
/// privilege, works across local drives and has no API in std).
fn make_link(link: &Path, to: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(to, link)
    }
    #[cfg(windows)]
    {
        let mut cmd = std::process::Command::new("cmd");
        cmd.args(["/D", "/C", "mklink", "/J"])
            .arg(link)
            .arg(to)
            .stdin(std::process::Stdio::null());
        crate::workflow::hide_console(&mut cmd);
        let out = cmd.output()?;
        if out.status.success() {
            Ok(())
        } else {
            Err(std::io::Error::other(
                String::from_utf8_lossy(&out.stdout).trim().to_string(),
            ))
        }
    }
}

/// Whether `link` is a link to `to` now.
fn links_to(link: &Path, to: &Path) -> bool {
    match (std::fs::canonicalize(link), std::fs::canonicalize(to)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Keeps what Final Forge puts in `.rust-studio` for the runtime out of version control: the project's own
/// files there (run.toml, tasks.toml) stay.
fn ensure_ignore_file(folder: &Path) {
    let path = folder.join(".gitignore");
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    let mut text = have.clone();
    for line in [format!("/{RUNTIME_LINK}"), format!("/{RUNTIME_COPY}")] {
        if !have.lines().any(|l| l.trim() == line) {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&line);
            text.push('\n');
        }
    }
    if text != have
        && let Err(e) = std::fs::write(&path, text)
    {
        crate::workflow::report_problem("Zig", format!("Could not update {}: {e}", path.display()));
    }
}

/// The path build.zig gives zls for the runtime's binding, made now: a link inside the project (always a
/// relative path, on any drive), else the relative path to the runtime where one exists, else a copy of
/// the two Zig files, else none (the build itself still works: it uses the absolute path).
pub(crate) fn runtime_ref(dir: &Path, runtime: &Runtime) -> RuntimeRef {
    runtime_ref_by(dir, runtime, true, true)
}

/// [`runtime_ref`] with the link and the relative path switched off, to try the ways down.
fn runtime_ref_by(
    dir: &Path,
    runtime: &Runtime,
    link_allowed: bool,
    relative_allowed: bool,
) -> RuntimeRef {
    let folder = dir.join(PROJECT_DIR);
    let link = folder.join(RUNTIME_LINK);
    let rel_of = |name: &str| format!("{PROJECT_DIR}/{name}");
    let usable = match std::fs::symlink_metadata(&link) {
        Ok(m) if m.file_type().is_symlink() => {
            if links_to(&link, &runtime.root) {
                true
            } else {
                // The runtime moved (another CCL, a new cache folder): the link is renewed.
                let _ = std::fs::remove_dir(&link).or_else(|_| std::fs::remove_file(&link));
                false
            }
        }
        // A real folder of the user's by that name: left alone.
        Ok(_) => {
            return RuntimeRef {
                rel: String::new(),
                note: Some(format!(
                    "{} is a folder, not a link to the Final Forge runtime: ccl. completion is off. Rename or remove it.",
                    link.display()
                )),
            };
        }
        Err(_) => false,
    };
    if usable
        || (link_allowed
            && std::fs::create_dir_all(&folder)
                .and_then(|_| make_link(&link, &runtime.root))
                .is_ok()
            && links_to(&link, &runtime.root))
    {
        ensure_ignore_file(&folder);
        return RuntimeRef {
            rel: rel_of(RUNTIME_LINK),
            note: None,
        };
    }
    if let Some(rel) = relative_path(dir, &runtime.root).filter(|_| relative_allowed) {
        return RuntimeRef { rel, note: None };
    }
    // No link possible (a drive that cannot hold one, or no right to make it) and no relative path: a copy.
    let copy = folder.join(RUNTIME_COPY).join("zig");
    let copied = ["ccl.zig", "ccl_classes.zig"].iter().all(|f| {
        let from = runtime.zig_dir().join(f);
        from.is_file()
            && std::fs::create_dir_all(&copy).is_ok()
            && std::fs::read(&from)
                .and_then(|b| write_bytes_if_changed(&copy.join(f), &b))
                .is_ok()
    });
    if copied {
        ensure_ignore_file(&folder);
        return RuntimeRef {
            rel: rel_of(RUNTIME_COPY),
            note: Some(format!(
                "{} could not be linked to the Final Forge runtime, so completion reads a copy of its Zig binding in {PROJECT_DIR}/{RUNTIME_COPY} (renewed at each build).",
                dir.display()
            )),
        };
    }
    RuntimeRef { rel: String::new(), note: Some("ccl. completion needs the project and the Final Forge runtime on one drive, or a folder that can hold a link: neither is so here (building still works).".to_string()) }
}

fn write_bytes_if_changed(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if std::fs::read(path).is_ok_and(|b| b == bytes) {
        return Ok(());
    }
    std::fs::write(path, bytes)
}

/// The runtime lines of build.zig.  zls reads a module's source only through a path relative to the
/// project (`b.path`), not through the absolute one the build uses with `-Dccl=`, so the block also holds
/// where the binding is relative to the project's folder (`rel`, see [`runtime_ref`]).
fn runtime_block(runtime: &Runtime, rel: &str) -> String {
    let root = runtime.root.to_string_lossy().replace('\\', "/");
    format!(
        "{RUNTIME_MARKER} Final Forge builds for this project (zig build -Dccl=... overrides it)\nconst ccl_runtime = \"{root}\";\n// Where zls finds the module, relative to this folder (a link Final Forge keeps in .rust-studio; empty: none).\nconst ccl_runtime_rel = \"{rel}\";\n{END_MARKER}\n"
    )
}

/// The line of `ccl`'s module in build.zig made before zls could read it, and the line that replaces it.
const OLD_MODULE_ROOT: &str =
    ".root_source_file = .{ .cwd_relative = b.pathJoin(&.{ runtime, \"zig\", \"ccl.zig\" }) },";
const MODULE_ROOT: &str = ".root_source_file = if (ccl_runtime_rel.len > 0 and std.mem.eql(u8, runtime, ccl_runtime)) b.path(ccl_runtime_rel ++ \"/zig/ccl.zig\") else .{ .cwd_relative = b.pathJoin(&.{ runtime, \"zig\", \"ccl.zig\" }) },";

/// build.zig with its runtime lines up to date (`None`: no change, or
/// no such lines).
fn build_zig_with_runtime(text: &str, runtime: &Runtime, rel: &str) -> Option<String> {
    let norm = text.replace("\r\n", "\n");
    let a = norm.find(RUNTIME_MARKER)?;
    let b = a + norm[a..].find(END_MARKER)?;
    let end = b
        + END_MARKER.len()
        + norm[b + END_MARKER.len()..]
            .find('\n')
            .map_or(norm.len() - b - END_MARKER.len(), |i| i + 1);
    let new = format!(
        "{}{}{}",
        &norm[..a],
        runtime_block(runtime, rel),
        &norm[end..]
    );
    // Projects made before zls could read the module: it names the module's source by a path of the project.
    let new = new.replace(OLD_MODULE_ROOT, MODULE_ROOT);
    // Projects made before the Zig library: Zig would define Rust's helper
    // routines a second time.
    let new = new.replace("if (windows) \"ccl.lib\"", "if (windows) \"ccl_zig.lib\"");
    // Projects made before the DLL: MinGW's ABI and ccl.dll in place of the MSVC static library.
    let new = migrate_to_dll(&new);
    let new = if text.contains("\r\n") {
        new.replace('\n', "\r\n")
    } else {
        new
    };
    (new != text).then_some(new)
}

/// build.zig of a project made before Zig programs linked `ccl.dll` on Windows.
fn migrate_to_dll(text: &str) -> String {
    let mut s = text.to_string();
    for (old, new) in [
        ("    // Windows: the MSVC ABI, which the CCL library is built for.
", "    // Windows: MinGW's ABI (Zig brings its own libc); the program calls CCL in ccl.dll, which is copied beside it.
"),
        (".default_target = if (builtin.os.tag == .windows) .{ .abi = .msvc } else .{} });
    const optimize = b.standardOptimizeOption(.{});
    const runtime", ".default_target = if (builtin.os.tag == .windows) .{ .abi = .gnu } else .{} });
    const optimize = b.standardOptimizeOption(.{});
    const runtime"),
        ("    exe_mod.addObjectFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, \"lib\", if (windows) \"ccl_zig.lib\" else \"libccl.a\" }) });
", "    if (windows) {
        exe_mod.addLibraryPath(.{ .cwd_relative = b.pathJoin(&.{ runtime, \"lib\", \"dll\" }) });
        exe_mod.linkSystemLibrary(\"ccl\", .{});
        b.getInstallStep().dependOn(&b.addInstallBinFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, \"lib\", \"dll\", \"ccl.dll\" }) }, \"ccl.dll\").step);
    } else {
        exe_mod.addObjectFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, \"lib\", \"libccl.a\" }) });
    }
"),
        ("const usual = if (windows) \"kernel32 user32 gdi32 comctl32 comdlg32 shell32 ole32 oleaut32 uuid msimg32 winspool ws2_32 userenv bcrypt ntdll advapi32 dbghelp shcore dwmapi uxtheme\" else", "const usual = if (windows) \"\" else"),
    ] {
        s = s.replace(old, new);
    }
    s
}

fn write_build_zig_runtime(dir: &Path, runtime: &Runtime, rel: &str) -> std::io::Result<bool> {
    let path = dir.join("build.zig");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    match build_zig_with_runtime(&text, runtime, rel) {
        Some(t) => ccl::fsutil::write_atomic(path, t).map(|_| true),
        None => Ok(false),
    }
}

/// CRC-32 (IEEE), as Zig checks a package's fingerprint with.
fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A package fingerprint for `name`: a random id (low half) and the
/// name's checksum (high half), as `zig init` makes one.
fn fingerprint(name: &str) -> u64 {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
        ^ (std::process::id() as u64) << 17;
    let mut id = (seed ^ (seed >> 29)).wrapping_mul(0x9E37_79B9_7F4A_7C15) as u32;
    if id == 0 || id == u32::MAX {
        id = 1;
    }
    ((crc32(name.as_bytes()) as u64) << 32) | id as u64
}

/// A Zig identifier from a package's name (`my-app` → `my_app`).
fn zig_package_ident(name: &str) -> String {
    let mut s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    if s.chars().next().is_none_or(|c| c.is_ascii_digit()) {
        s.insert(0, 'p');
    }
    // A keyword (`test`, `error`, ...) is not an enum literal: `.name = .test` does not parse.
    const KEYWORDS: &[&str] = &[
        "addrspace",
        "align",
        "allowzero",
        "and",
        "anyframe",
        "anytype",
        "asm",
        "async",
        "await",
        "break",
        "callconv",
        "catch",
        "comptime",
        "const",
        "continue",
        "defer",
        "else",
        "enum",
        "errdefer",
        "error",
        "export",
        "extern",
        "fn",
        "for",
        "if",
        "inline",
        "linksection",
        "noalias",
        "noinline",
        "nosuspend",
        "opaque",
        "or",
        "orelse",
        "packed",
        "pub",
        "resume",
        "return",
        "struct",
        "suspend",
        "switch",
        "test",
        "threadlocal",
        "try",
        "union",
        "unreachable",
        "usingnamespace",
        "var",
        "volatile",
        "while",
    ];
    if KEYWORDS.contains(&s.as_str()) {
        s.insert(0, 'p');
    }
    // Zig refuses a package name of more than 32 characters.
    s.truncate(32);
    s
}

fn build_zig_zon(name: &str) -> String {
    let id = zig_package_ident(name);
    format!(
        ".{{\n    .name = .{id},\n    .version = \"0.1.0\",\n    .fingerprint = 0x{:016x},\n    .minimum_zig_version = \"0.15.0\",\n    .paths = .{{ \"build.zig\", \"build.zig.zon\", \"src\" }},\n}}\n",
        fingerprint(&id)
    )
}

/// A copied project's `build.zig.zon` with its fingerprint made for its
/// name (Zig refuses one that does not match: the checksum is the
/// name's); nothing without one.
pub fn refresh_fingerprint(dir: &Path) -> std::io::Result<()> {
    let path = dir.join("build.zig.zon");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    let name = text.lines().find_map(|l| {
        l.trim().strip_prefix(".name = .").map(|n| {
            n.trim_end_matches(',')
                .trim()
                .trim_start_matches('@')
                .trim_matches('"')
                .to_string()
        })
    });
    let Some(name) = name else { return Ok(()) };
    let out: Vec<String> = text
        .lines()
        .map(|l| match l.trim().strip_prefix(".fingerprint = 0x") {
            Some(v)
                if u64::from_str_radix(v.trim_end_matches(',').trim(), 16)
                    .is_ok_and(|f| (f >> 32) as u32 != crc32(name.as_bytes())) =>
            {
                let indent: String = l.chars().take_while(|c| c.is_whitespace()).collect();
                format!("{indent}.fingerprint = 0x{:016x},", fingerprint(&name))
            }
            _ => l.to_string(),
        })
        .collect();
    let new = forms::join_lines(&out, forms::eol_of(&text), &text);
    if new != text {
        ccl::fsutil::write_atomic(path, new)?;
    }
    Ok(())
}

/// The program's name: the first `.name = "..."` of `build.zig`, else the
/// folder's.
pub fn exe_name(dir: &Path) -> String {
    let text = std::fs::read_to_string(dir.join("build.zig")).unwrap_or_default();
    text.split(".name = \"")
        .nth(1)
        .and_then(|r| r.split('"').next())
        .map(str::to_string)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| crate::designer::codegen::package_name(dir))
}

/// The Zig compiler and build system.
pub struct ZigCompiler;

impl Toolchain for ZigCompiler {
    fn program(&self) -> &'static str {
        "zig"
    }
    fn locate(&self, configured: &str) -> Option<PathBuf> {
        super::locate_program(configured, "zig", &[])
    }
    fn version(&self, exe: &Path) -> Option<String> {
        super::program_version(exe, &["version"])
    }
    fn install_hint(&self) -> &'static str {
        if cfg!(target_os = "linux") {
            "Install Zig: Tools > Check Dependencies puts it in your home folder (or your package manager: Fedora and Arch package it), or https://ziglang.org/download."
        } else {
            "Install Zig: https://ziglang.org/download."
        }
    }
}

/// zls, Zig's language server.
pub struct Zls;

/// Every `zls` that could serve: on `PATH`, in order, and where people
/// put the ones they build or download.
fn zls_candidates() -> Vec<PathBuf> {
    let exe = format!("zls{}", std::env::consts::EXE_SUFFIX);
    let mut out: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(&exe))
                .filter(|p| p.is_file())
                .collect()
        })
        .unwrap_or_default();
    if let Some(h) = super::home_dir() {
        for d in [
            h.join(".local").join("bin"),
            h.join("bin"),
            h.join("zls").join("zig-out").join("bin"),
        ] {
            let p = d.join(&exe);
            if p.is_file() && !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out
}

/// `PATH` without the entries that are not readable folders: zls looks for `zig` in every one and gives up
/// at the first it cannot open (a Windows app-execution alias, a folder without access).
fn readable_path(path: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    let kept: Vec<PathBuf> = std::env::split_paths(path)
        .filter(|d| std::fs::read_dir(d).is_ok())
        .collect();
    std::env::join_paths(kept).ok()
}

/// zls's own configuration: the Zig the IDE builds with, so the two agree and zls need not search `PATH`.
fn zig_exe_config(zig: &Path) -> serde_json::Value {
    json!({ "zig_exe_path": zig.to_string_lossy() })
}

/// `zls.json` in the IDE's cache, for `--config-path` (zls reads it before the client answers anything);
/// rewritten only when its content changes.
fn zls_config_file(zig: &Path) -> Option<PathBuf> {
    write_zls_config(&super::capi::cache_root().join("zls"), zig)
}

fn write_zls_config(dir: &Path, zig: &Path) -> Option<PathBuf> {
    let file = dir.join("zls.json");
    let text = zig_exe_config(zig).to_string();
    if std::fs::read_to_string(&file).is_ok_and(|old| old == text) {
        return Some(file);
    }
    std::fs::create_dir_all(dir).ok()?;
    std::fs::write(&file, text).ok()?;
    Some(file)
}

/// The folder zls could not open, from its `failed to open entry in PATH '<folder>'` message.
fn unreadable_path_entry(text: &str) -> Option<&str> {
    let rest = text.split("failed to open entry in PATH '").nth(1)?;
    rest.split('\'').next()
}

fn explain_zls_failure(text: &str) -> Option<String> {
    unreadable_path_entry(text).map(|dir| {
        format!(
            "zls could not read the folder {dir} on PATH; remove it from PATH or set the Zig path in Tools > Options > Languages."
        )
    })
}

/// zls's settings; with `zig`, its `zig_exe_path` too.
fn zls_settings(zig: Option<&Path>) -> crate::lsp::ServerSettings {
    // Type errors on save come from a build step (`zig build check`).
    // `build.zig` is code: Restricted Mode does not build on save (LANG-02).
    let build = !crate::workflow::trust::restricted();
    let mut config = json!({ "enable_build_on_save": build, "build_on_save_step": "check", "enable_argument_placeholders": true, "warn_style": false });
    if let Some(zig) = zig {
        config["zig_exe_path"] = zig_exe_config(zig)["zig_exe_path"].clone();
    }
    crate::lsp::ServerSettings {
        initialization_options: config.clone(),
        section: "zls".into(),
        configuration: config,
    }
}

impl Zls {
    /// The configured zls, else the first found of Zig's version (zls serves its own Zig only), else the first found.
    fn found(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        if !paths.server.trim().is_empty() {
            return super::locate_program(&paths.server, "zls", &[]).map(|p| (p, Vec::new()));
        }
        let all = zls_candidates();
        let zig = ZigCompiler
            .locate(&paths.toolchain)
            .and_then(|z| ZigCompiler.version(&z));
        let matching = zig.and_then(|zig| {
            all.iter()
                .find(|z| {
                    super::program_version(z, &["--version"])
                        .is_some_and(|v| versions_match(&v, &zig))
                })
                .cloned()
        });
        matching
            .or_else(|| all.into_iter().next())
            .map(|p| (p, Vec::new()))
    }
}

impl LanguageServer for Zls {
    fn name(&self) -> &'static str {
        "zls"
    }
    /// [`Zls::found`], told which Zig to use (`--config-path`), and a `PATH` it can scan.
    fn command(&self, paths: &ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        let (program, _) = self.found(paths)?;
        let zig = ZigCompiler.locate(&paths.toolchain);
        let args = zig
            .as_deref()
            .and_then(zls_config_file)
            .map(|f| {
                vec![
                    "--config-path".to_string(),
                    f.to_string_lossy().into_owned(),
                ]
            })
            .unwrap_or_default();
        if let Some(path) = std::env::var_os("PATH").as_deref().and_then(readable_path) {
            crate::lsp::register_program_env(
                &program,
                vec![("PATH".into(), path.to_string_lossy().into_owned())],
            );
        }
        Some((program, args))
    }
    /// zls understands only the Zig of its own version.
    fn check(&self, program: &Path, paths: &ToolPaths) -> Result<(), String> {
        let zls = super::program_version(program, &["--version"])
            .ok_or_else(|| format!("{} did not say its version", program.display()))?;
        let Some(zig) = ZigCompiler
            .locate(&paths.toolchain)
            .and_then(|z| ZigCompiler.version(&z))
        else {
            return Ok(());
        };
        if versions_match(&zls, &zig) {
            Ok(())
        } else {
            Err(format!(
                "zls {zls} does not match zig {zig}: build or install zls {zig}, or set a matching one in Tools > Options > Languages."
            ))
        }
    }
    fn settings_for(&self, paths: &ToolPaths, _root: &Path) -> crate::lsp::ServerSettings {
        zls_settings(ZigCompiler.locate(&paths.toolchain).as_deref())
    }
    fn settings(&self) -> crate::lsp::ServerSettings {
        zls_settings(None)
    }
    fn not_found(&self) -> (String, String) {
        ("Zig: syntax only".into(), "zls was not found: Zig files are highlighted only (install zls of your Zig's version, or set it in Tools > Options > Languages).".into())
    }
}

/// Whether zls `zls` serves Zig `zig`: the same release
/// (`major.minor`), and for development builds the same build.
pub fn versions_match(zls: &str, zig: &str) -> bool {
    let (zls, zig) = (zls.trim(), zig.trim());
    if zls.contains("-dev") || zig.contains("-dev") {
        return zls.split('+').next() == zig.split('+').next();
    }
    let release = |v: &str| v.split('.').take(2).collect::<Vec<_>>().join(".");
    release(zls) == release(zig)
}

// ---- the code: a scanner for Zig --------------------------------------------------

const ZIG_KEYWORDS: &[&str] = &[
    "addrspace",
    "align",
    "allowzero",
    "and",
    "anyframe",
    "anytype",
    "asm",
    "break",
    "callconv",
    "catch",
    "comptime",
    "const",
    "continue",
    "defer",
    "else",
    "enum",
    "errdefer",
    "error",
    "export",
    "extern",
    "fn",
    "for",
    "if",
    "inline",
    "linksection",
    "noalias",
    "noinline",
    "nosuspend",
    "opaque",
    "or",
    "orelse",
    "packed",
    "pub",
    "resume",
    "return",
    "struct",
    "suspend",
    "switch",
    "test",
    "threadlocal",
    "try",
    "union",
    "unreachable",
    "var",
    "volatile",
    "while",
    "type",
];

/// `name` as Zig writes it (`@"type"` for a keyword).
pub fn zig_ident(name: &str) -> String {
    if ZIG_KEYWORDS.contains(&name) || name.is_empty() {
        format!("@\"{name}\"")
    } else {
        name.to_string()
    }
}

/// For every byte: whether it is code (not a `//` comment, a string, a
/// `\\` line string or a character literal).
pub fn code_mask(text: &str) -> Vec<bool> {
    let b = text.as_bytes();
    let mut mask = vec![true; b.len()];
    let mut i = 0;
    while i < b.len() {
        let (start, end) = match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => (
                i,
                b[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(b.len(), |p| i + p),
            ),
            b'\\' if b.get(i + 1) == Some(&b'\\') => (
                i,
                b[i..]
                    .iter()
                    .position(|&c| c == b'\n')
                    .map_or(b.len(), |p| i + p),
            ),
            q @ (b'"' | b'\'') => {
                let mut j = i + 1;
                while j < b.len() && b[j] != q && b[j] != b'\n' {
                    j += if b[j] == b'\\' { 2 } else { 1 };
                }
                (i, (j + 1).min(b.len()))
            }
            _ => {
                i += 1;
                continue;
            }
        };
        mask[start..end].iter_mut().for_each(|m| *m = false);
        i = end;
    }
    mask
}

/// A function of the unit's `Handlers`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZigFn {
    pub name: String,
    /// Where its name is, in bytes (`@"type"` whole).
    pub name_at: std::ops::Range<usize>,
    /// The 0-based line of `fn` (after its doc comment).
    pub line: usize,
    /// The 0-based first line of it, its doc comment included.
    pub start_line: usize,
    pub params: Vec<(String, String)>,
    /// Byte range of its body (inside the braces).
    pub body: (usize, usize),
    /// The 0-based line after its closing brace.
    pub end_line: usize,
}

/// The braces of `pub const Handlers = struct { ... }` (byte offsets of
/// `{` and `}`).
fn handlers_struct(text: &str, mask: &[bool]) -> Option<(usize, usize)> {
    let at = text.match_indices("Handlers").map(|(i, _)| i).find(|&i| {
        mask[i] && {
            let rest = text[i + "Handlers".len()..].trim_start();
            rest.strip_prefix('=')
                .is_some_and(|r| r.trim_start().starts_with("struct"))
        }
    })?;
    let open = at + text[at..].find('{')?;
    let b = text.as_bytes();
    let mut depth = 0;
    for i in open..b.len() {
        if !mask[i] {
            continue;
        }
        match b[i] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((open, i));
                }
            }
            _ => {}
        }
    }
    None
}

/// The functions of the unit's `Handlers`.
pub fn handler_fns(text: &str) -> Vec<ZigFn> {
    let mask = code_mask(text);
    let Some((open, close)) = handlers_struct(text, &mask) else {
        return Vec::new();
    };
    let b = text.as_bytes();
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |at: usize| starts.partition_point(|&s| s <= at) - 1;
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut depth = 0;
    let mut i = open + 1;
    while i < close {
        if !mask[i] {
            i += 1;
            continue;
        }
        match b[i] {
            b'{' | b'(' => depth += 1,
            b'}' | b')' => depth -= 1,
            b'f' if depth == 0
                && text[i..].starts_with("fn ")
                && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) =>
            {
                let mut at = i + 3;
                while b[at] == b' ' {
                    at += 1;
                }
                let name_start = at;
                let name = if text[at..].starts_with("@\"") {
                    let e = text[at + 2..].find('"').map_or(at + 2, |e| at + 2 + e);
                    let n = text[at + 2..e].to_string();
                    at = e + 1;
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
                let Some(po) = text[at..].find('(').map(|p| at + p) else {
                    break;
                };
                let mut d = 0;
                let mut pc = po;
                for (k, &c) in b.iter().enumerate().skip(po) {
                    if !mask[k] {
                        continue;
                    }
                    if c == b'(' {
                        d += 1;
                    } else if c == b')' {
                        d -= 1;
                        if d == 0 {
                            pc = k;
                            break;
                        }
                    }
                }
                let params = text[po + 1..pc]
                    .split(',')
                    .filter_map(|p| {
                        p.split_once(':').map(|(n, t)| {
                            (
                                n.trim().trim_start_matches("comptime ").to_string(),
                                t.trim().to_string(),
                            )
                        })
                    })
                    .collect();
                let Some(bo) = (pc..close).find(|&k| mask[k] && b[k] == b'{') else {
                    break;
                };
                let mut d = 0;
                let mut bc = bo;
                for (k, &c) in b.iter().enumerate().take(close).skip(bo) {
                    if !mask[k] {
                        continue;
                    }
                    if c == b'{' {
                        d += 1;
                    } else if c == b'}' {
                        d -= 1;
                        if d == 0 {
                            bc = k;
                            break;
                        }
                    }
                }
                let line = line_of(i);
                let mut start_line = line;
                while start_line > 0 && lines[start_line - 1].trim_start().starts_with("///") {
                    start_line -= 1;
                }
                out.push(ZigFn {
                    name,
                    name_at,
                    line,
                    start_line,
                    params,
                    body: (bo + 1, bc),
                    end_line: line_of(bc) + 1,
                });
                i = bc + 1;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn handler_fn(text: &str, method: &str) -> Option<ZigFn> {
    let name = forms::camel(method);
    handler_fns(text)
        .into_iter()
        .find(|f| f.name == name || ccl::event::same_method(&f.name, method))
}

/// The words of `text` that are handler `f`: its name, `self.name` for each parameter
/// of type `Handlers`, `Handlers.name`, and the bare name inside the struct (a
/// declaration of Zig's is in scope there, and no local may shadow it).
fn handler_words(text: &str, f: &ZigFn) -> Vec<std::ops::Range<usize>> {
    let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mask = code_mask(text);
    let inside = handlers_struct(text, &mask).map_or(0..0, |(open, close)| open..close);
    let mut receivers = forms::typed_params(text, &mask, "Handlers", &["*const", "*"], is_ident);
    receivers.push(forms::Receiver {
        name: "Handlers".into(),
        scope: 0..text.len(),
    });
    let bare = |w: &std::ops::Range<usize>| {
        let before = text[..w.start].trim_end();
        // `.save` is a member, `save:` a field or a label, `:save` a label.
        inside.contains(&w.start)
            && !before.ends_with('.')
            && !before.ends_with("fn")
            && !text[..w.start].ends_with(':')
            && !text[w.end..].starts_with(':')
    };
    let mut words = forms::whole_words(text, &mask, &f.name, is_ident);
    words.retain(|w| {
        w.start != f.name_at.start
            && (bare(w) || forms::on_receiver(text, w.start, &receivers, is_ident))
    });
    words.push(f.name_at.clone());
    words
}

/// Whether a function's body has code: anything but comments and the
/// `_ = name;` that silence unused parameters.
fn body_has_code(text: &str, f: &ZigFn) -> bool {
    let mask = code_mask(text);
    let code: String = text[f.body.0..f.body.1]
        .char_indices()
        .map(|(i, c)| if mask[f.body.0 + i] { c } else { ' ' })
        .collect();
    code.split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .any(|s| {
            let silenced = s
                .strip_prefix('_')
                .map(str::trim_start)
                .and_then(|r| r.strip_prefix('='))
                .is_some_and(|r| r.trim().chars().all(|c| c.is_alphanumeric() || c == '_'));
            !silenced
        })
}

// ---- the form units ---------------------------------------------------------------

/// Zig's form units (see the module docs).
pub struct ZigUnits;

/// The generated file of unit `unit` (`unit1.zig` → `unit1_form.zig`).
pub fn form_module_path(unit: &Path) -> PathBuf {
    let stem = unit
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    unit.with_file_name(format!("{stem}_form.zig"))
}

fn form_type_in(module_text: &str) -> Option<String> {
    module_text.lines().find_map(|l| {
        l.trim()
            .strip_prefix("pub const ")
            .and_then(|r| r.split_once(" = struct {"))
            .map(|(n, _)| n.trim().to_string())
    })
}

fn form_type_for(form: &str) -> String {
    if forms::is_bound(form) || form.is_empty() || ZIG_KEYWORDS.contains(&form) {
        format!("{form}Controls")
    } else {
        form.to_string()
    }
}

fn unit_form_type(unit: &Path, form: &str) -> String {
    std::fs::read_to_string(form_module_path(unit))
        .ok()
        .and_then(|t| form_type_in(&t))
        .unwrap_or_else(|| form_type_for(form))
}

/// The class type of a handler parameter's type (`cls.Button` →
/// `Button`).
fn class_of_param(t: &str) -> &str {
    t.trim()
        .trim_start_matches("ccl.classes.")
        .trim_start_matches("cls.")
}

/// The generated file's text.  An inherited form loads the chain of `.rfm`
/// texts (its ancestors' first), has accessors for the components of the
/// whole chain, and binds its ancestor's handlers (the `ancestor` field of
/// its `Handlers`) before its own, which override them.  A frame's file
/// registers it as a class the forms can hold (`registerClasses`, its
/// handlers bound as `<Frame>_<method>` with the frame instance as the
/// form); a form holding a frame of the project types it by the frame's
/// file.
fn form_module_text(
    unit: &Path,
    ty: &str,
    info: &forms::RfmInfo,
    fields: &[(String, String)],
    unit_handlers: &[String],
    ancestor: Option<&forms::AncestorUnit>,
) -> std::io::Result<String> {
    let rfm_name = forms::form_file_of(unit)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let unit_name = unit
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let ancestor_ty = ancestor
        .map(|a| unit_form_type(&unit.with_file_name(format!("{}.zig", a.module)), &a.form));
    // An inherited form is of its first ancestor's class.
    let first_class = ancestor
        .and_then(|a| a.classes.first().cloned())
        .unwrap_or_else(|| info.root_class.clone());
    let root_class = forms::bound_name(&first_class).unwrap_or("Form");
    let mut comps: Vec<(String, String)> = ancestor
        .map(|a| {
            a.components
                .iter()
                .map(|c| (c.name.clone(), c.class.clone()))
                .collect()
        })
        .unwrap_or_default();
    for c in &info.components {
        if !comps.iter().any(|(n, _)| n.eq_ignore_ascii_case(&c.name)) {
            comps.push((c.name.clone(), c.class.clone()));
        }
    }
    for (n, t) in fields {
        if !comps.iter().any(|(c, _)| c.eq_ignore_ascii_case(n)) {
            comps.push((n.clone(), t.rsplit("::").next().unwrap_or(t).to_string()));
        }
    }
    let frame = forms::is_frame(info) && ancestor.is_none();
    // The project's frames the form holds: (class, unit module, type).
    let dir = unit.parent().unwrap_or(Path::new("."));
    let mut held: Vec<(String, String, String)> = Vec::new();
    for (_, class) in &comps {
        if !held.iter().any(|(c, _, _)| c.eq_ignore_ascii_case(class))
            && let Some((module, file)) = forms::frame_unit(dir, class)?
        {
            let fty = unit_form_type(&ZigUnits.unit_path(&file), class);
            held.push((class.clone(), module, fty));
        }
    }
    let form = if info.root.is_empty() {
        ty
    } else {
        info.root.as_str()
    };
    let mut s = format!(
        "//! The form {form} ({rfm_name}), generated by Final Forge from the designer:\n\
         //! do not edit it, it is rewritten when the form changes.  The form's\n\
         //! handlers are `Handlers` in {unit_name}.\n\n\
         const ccl = @import(\"ccl\");\n\
         const cls = ccl.classes;\n\n"
    );
    // The form it inherits.
    if let (Some(a), Some(aty)) = (ancestor, &ancestor_ty) {
        s.push_str(&format!("/// The form {ty} inherits ({m}_form.zig): its handlers are bound first\n/// (`Handlers.ancestor`), this form's own override them.\nconst Ancestor = @import(\"{m}_form.zig\").{aty};\n\n", m = a.module));
    }
    // Registration.
    let mut seen: Vec<String> = ancestor.map(|a| a.classes.clone()).unwrap_or_default();
    let mut reg = if ancestor_ty.is_some() {
        "        try Ancestor.registerClasses(app);\n".to_string()
    } else {
        String::new()
    };
    for c in std::iter::once(info.root_class.clone())
        .filter(|_| ancestor.is_none() && !frame)
        .chain(comps.iter().map(|(_, c)| c.clone()))
    {
        if c.is_empty() || seen.iter().any(|x| x.eq_ignore_ascii_case(&c)) {
            continue;
        }
        seen.push(c.clone());
        if let Some((_, module, _)) = held.iter().find(|(h, _, _)| h.eq_ignore_ascii_case(&c)) {
            reg.push_str(&format!(
                "        // {c}: a frame of the project ({module}.zig: main.zig registers it).\n"
            ));
            continue;
        }
        match forms::typed_class(&c) {
            Some(b) => reg.push_str(&format!("        try cls.{b}.register(app);\n")),
            None => reg.push_str(&format!("        // By name: links every class.\n        try ccl.check(ccl.c.ccl_register_class(app.raw, \"{c}\"));\n")),
        }
    }
    if !frame && !reg.lines().any(|l| !l.trim_start().starts_with("//")) {
        reg.push_str("        _ = app;\n");
    }
    // What the form loads: its text, after its ancestors'.
    let (texts, load) = match ancestor {
        Some(a) => {
            let files: Vec<String> = a
                .files
                .iter()
                .chain(std::iter::once(&rfm_name))
                .map(|f| format!("@embedFile(\"{f}\")"))
                .collect();
            (
                format!(
                    "    /// The texts the form loads: its ancestors' first.\n    pub const rfms = [_][*:0]const u8{{ {} }};\n",
                    files.join(", ")
                ),
                "app.loadFormChain(&rfms)".to_string(),
            )
        }
        None => (String::new(), "app.loadForm(rfm)".to_string()),
    };
    let ancestor_bind = if ancestor_ty.is_some() {
        "        if (@hasField(H, \"ancestor\")) try Ancestor.bindHandlers(app, &handlers.ancestor);\n"
    } else {
        ""
    };
    // The methods to bind: the form's, and the unit's handlers.
    let mut methods: Vec<(String, String)> = info
        .methods
        .iter()
        .map(|m| (m.name.clone(), forms::camel(&m.name)))
        .collect();
    for h in unit_handlers {
        if !methods.iter().any(|(_, f)| f == h) {
            methods.push((h.clone(), h.clone()));
        }
    }
    let list = methods
        .iter()
        .map(|(m, f)| format!(".{{ \"{m}\", \"{f}\" }}"))
        .collect::<Vec<_>>()
        .join(", ");
    let bind_loop = |name: &str| {
        format!(
            "        inline for (.{{ {list} }}) |m| {{\n            if (@hasDecl(H, m[1])) try app.registerMethod({name}, handlers, Bind(H, m[1]).call);\n        }}\n"
        )
    };
    if frame {
        s.push_str(&format!(
            "/// The frame's handlers (`Handlers` of {unit_name}): one set for all its\n/// instances (`form`, a handler's second parameter, is the instance).\nvar frame_handlers: @import(\"{unit_name}\").Handlers = .{{}};\n\n\
             pub const {ty} = struct {{\n    base: ccl.Component,\n\n    pub const rfm = @embedFile(\"{rfm_name}\");\n\n\
             \x20   /// Registers the frame as a class the forms can hold (the classes\n    /// inside it, its handlers): before the forms that hold it are created.\n    pub fn registerClasses(app: *ccl.App) ccl.Error!void {{\n{reg}        try bindHandlers(app, &frame_handlers);\n        try app.registerFrame(\"{form}\", rfm);\n    }}\n\n\
             \x20   /// Registers the methods the frame's events name that `handlers` has,\n    /// as the frame's own (`{form}_<method>`).\n    pub fn bindHandlers(app: *ccl.App, handlers: anytype) ccl.Error!void {{\n        const H = @typeInfo(@TypeOf(handlers)).pointer.child;\n{}    }}\n\n\
             \x20   /// A frame instance (a form's component of this class).\n    pub fn from(comp: ccl.Component) {ty} {{\n        return .{{ .base = comp }};\n    }}\n",
            bind_loop(&format!("\"{form}_\" ++ m[0]"))
        ));
    } else {
        s.push_str(&format!(
            "pub const {ty} = struct {{\n    base: ccl.Component,\n\n    pub const rfm = @embedFile(\"{rfm_name}\");\n{texts}\n\
             \x20   /// Registers the classes the form uses (only they are linked in).\n    pub fn registerClasses(app: *ccl.App) ccl.Error!void {{\n{reg}    }}\n\n\
             \x20   /// Loads the form (hidden; the first form created is the main form,\n    /// `app.run()` shows it), each method its .rfm names bound to the\n    /// function of that name of `handlers` (a `*Handlers` of {unit_name}).\n\
             \x20   pub fn create(app: *ccl.App, handlers: anytype) ccl.Error!{ty} {{\n        try bindHandlers(app, handlers);\n        return .{{ .base = try {load} }};\n    }}\n\n\
             \x20   /// Registers the methods the form's events name that `handlers` has.\n    pub fn bindHandlers(app: *ccl.App, handlers: anytype) ccl.Error!void {{\n        const H = @typeInfo(@TypeOf(handlers)).pointer.child;\n{ancestor_bind}{}    }}\n\n\
             \x20   /// Shows the form.\n    pub fn show(self: {ty}) ccl.Error!void {{\n        return ccl.check(ccl.c.ccl_show_form(self.base.raw, self.base.id));\n    }}\n\
             \x20   /// The form as its class (`form.form().setCaption(\"...\")`).\n    pub fn form(self: {ty}) cls.{root_class} {{\n        return cls.{root_class}.from(self.base);\n    }}\n",
            bind_loop("m[0]")
        ));
    }
    if let (Some(a), Some(aty)) = (ancestor, &ancestor_ty) {
        s.push_str(&format!("    /// The form as the form it inherits ({}), for code written for that one.\n    pub fn inherited(self: {ty}) Ancestor {{\n        return .{{ .base = self.base }};\n    }}\n", a.form));
        let _ = aty;
    }
    for (name, class) in &comps {
        let id = zig_ident(name);
        if let Some((_, module, fty)) = held.iter().find(|(c, _, _)| c.eq_ignore_ascii_case(class))
        {
            s.push_str(&format!("    /// The frame {class} `{name}` ({module}.zig): `form.{name}().button1()`.\n    pub fn {id}(self: {ty}) @import(\"{module}_form.zig\").{fty} {{\n        return .{{ .base = self.base.find(\"{name}\") }};\n    }}\n"));
            continue;
        }
        match forms::typed_class(class).as_deref() {
            Some(c) => s.push_str(&format!("    /// The {c} `{name}`.\n    pub fn {id}(self: {ty}) cls.{c} {{\n        return cls.{c}.from(self.base.find(\"{name}\"));\n    }}\n")),
            None => s.push_str(&format!("    /// `{name}`, a {class} (a class the bindings have no type for: its\n    /// properties by name, `getStr(\"Caption\")`).\n    pub fn {id}(self: {ty}) ccl.Component {{\n        return self.base.find(\"{name}\");\n    }}\n")),
        }
    }
    // A frame's handlers get the frame instance the event is in.
    let this = if frame {
        ".{ .raw = ev.sender.raw, .id = ccl.c.ccl_frame_of(ev.sender.raw, ev.sender.id) }"
    } else {
        "ev.form()"
    };
    s.push_str(&format!(
        "\n    /// Calls handler `name` of `H` with what its parameters ask for: the\n    /// form, then the sender (a class, or `ccl.Component`) and the event's\n    /// arguments (`cls.KeyArgs`..., or the `ccl.Event` itself).\n\
         \x20   fn Bind(comptime H: type, comptime name: []const u8) type {{\n        return struct {{\n            fn call(h: *H, ev: ccl.Event) void {{\n                const f = @field(H, name);\n                const form_ = {ty}{{ .base = {this} }};\n                switch (comptime paramCount(f)) {{\n\
         \x20                   2 => ccl.handleResult(f(h, form_)),\n                    3 => ccl.handleResult(f(h, form_, arg(paramType(f, 2), ev))),\n                    4 => ccl.handleResult(f(h, form_, arg(paramType(f, 2), ev), arg(paramType(f, 3), ev))),\n\
         \x20                   else => @compileError(\"{unit_name}: \" ++ name ++ \" takes (self, form), (self, form, sender) or (self, form, sender, args)\"),\n                }}\n            }}\n        }};\n    }}\n\
         \x20   // A function's parameters (Zig 0.17 `param_types`; before, `params`).\n\
         \x20   fn paramCount(comptime f: anytype) usize {{\n        const info = @typeInfo(@TypeOf(f)).@\"fn\";\n        return if (@hasField(@TypeOf(info), \"param_types\")) info.param_types.len else info.params.len;\n    }}\n\
         \x20   fn paramType(comptime f: anytype, comptime i: usize) type {{\n        const info = @typeInfo(@TypeOf(f)).@\"fn\";\n        return if (@hasField(@TypeOf(info), \"param_types\")) info.param_types[i].? else info.params[i].type.?;\n    }}\n\
         \x20   fn arg(comptime T: type, ev: ccl.Event) T {{\n        if (T == ccl.Event) return ev;\n        if (T == ccl.Component) return ev.sender;\n        if (@hasDecl(T, \"of\")) return T.of(ev);\n        if (@hasDecl(T, \"from\")) return T.from(ev.sender);\n        @compileError(\"a handler parameter of type \" ++ @typeName(T) ++ \": a class, an argument type or ccl.Event was expected\");\n    }}\n}};\n"
    ));
    Ok(s)
}

fn unit_text(
    stem: &str,
    form: &str,
    ty: &str,
    rfm_name: &str,
    ancestor: Option<&forms::AncestorUnit>,
) -> String {
    let fields = match ancestor {
        Some(a) => format!(
            "    /// The handlers of {f}, the form this one inherits: its events run them\n    /// unless a function here of the same name overrides one.\n    ancestor: @import(\"{m}.zig\").Handlers = .{{}},\n",
            f = a.form,
            m = a.module
        ),
        None => String::new(),
    };
    format!(
        "//! Event handlers of {form} ({rfm_name}).\n\
         //!\n\
         //! Final Forge adds a function to `Handlers` when you double-click an\n\
         //! event; the rest of the file is yours.  The form's components are in\n\
         //! {stem}_form.zig, which Final Forge keeps in step with the designer:\n\
         //! `form.button1()` is the button.\n\n\
         const std = @import(\"std\");\n\
         const ccl = @import(\"ccl\");\n\
         const cls = ccl.classes;\n\
         pub const {ty} = @import(\"{stem}_form.zig\").{ty};\n\n\
         /// What {form}'s events call: a function per handler, taking `self`,\n\
         /// the form, and the sender (`cls.Button`, or `ccl.Component`) and the\n\
         /// event's arguments (`cls.KeyArgs`..., or `ccl.Event`) when it wants\n\
         /// them.  Its fields are the form's state.\n\
         pub const Handlers = struct {{\n\
         {fields}}};\n"
    )
}

impl ZigUnits {
    fn write_module(
        &self,
        unit: &Path,
        form: &str,
        fields: &[(String, String)],
    ) -> std::io::Result<bool> {
        let (_, info) = forms::unit_form(unit, form)?;
        let ty = unit_form_type(unit, form);
        let ancestor = forms::AncestorUnit::of(&forms::form_file_of(unit))?;
        let (text, mut changed) = forms::unit_or_new(unit, || {
            let stem = unit
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let rfm_name = forms::form_file_of(unit)
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default();
            unit_text(&stem, form, &ty, &rfm_name, ancestor.as_ref())
        })?;
        let handlers: Vec<String> = handler_fns(&text).into_iter().map(|f| f.name).collect();
        changed |= forms::write_if_changed(
            &form_module_path(unit),
            &form_module_text(unit, &ty, &info, fields, &handlers, ancestor.as_ref())?,
        )?;
        Ok(changed)
    }

    fn main_syntax() -> MainSyntax {
        MainSyntax {
            comment: "//",
            module_line: |m| format!("const {m} = @import(\"{m}.zig\");"),
            parse_module: |l| {
                l.strip_prefix("const ")
                    .and_then(|r| r.split_once(" = @import("))
                    .map(|(m, _)| m.trim().to_string())
            },
            register_lines: |m, f, created| {
                let mut v = vec![format!("try {m}.{f}.registerClasses(&app);")];
                if created {
                    v.push(format!("var {m}_handlers: {m}.Handlers = .{{}};"));
                }
                v
            },
            create_line: |m, f| format!("_ = try {m}.{f}.create(&app, &{m}_handlers);"),
        }
    }

    fn main_text(units: &[MainUnit]) -> String {
        let (modules, body) = Self::main_syntax().lists(units, "    ");
        format!(
            "//! Created by Final Forge: the program and its forms (the project file,\n\
             //! Delphi's .dpr).  Final Forge keeps the lists between its\n\
             //! `rust-studio:` lines; the rest is yours.\n\n\
             const std = @import(\"std\");\n\
             const ccl = @import(\"ccl\");\n\n\
             {modules}\n\
             pub fn main() !void {{\n\
             \x20   // Only the classes the forms use are registered, and so linked in.\n\
             \x20   var app = try ccl.App.init(.{{}});\n\
             \x20   defer app.deinit();\n\
             {body}\
             \x20   try app.run();\n\
             }}\n"
        )
    }

    fn main_unit(&self, rfm: &Path, form: &str) -> std::io::Result<MainUnit> {
        Ok(MainUnit {
            module: crate::designer::codegen::unit_module(rfm),
            form: unit_form_type(&self.unit_path(rfm), form),
            auto_create: forms::Listing::of(rfm)?.auto_create,
        })
    }
}

impl FormUnits for ZigUnits {
    fn lowercase_names(&self) -> bool {
        true
    }
    fn unit_path(&self, rfm: &Path) -> PathBuf {
        let module = crate::designer::codegen::unit_module(rfm);
        rfm.with_file_name(format!("{module}.zig"))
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
        unit_text(&stem, form, &form_type_for(form), &rfm_name, None)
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
        if !unit.exists() {
            self.write_module(unit, form, &[])?;
        }
        let text = std::fs::read_to_string(unit)?;
        if let Some(f) = handler_fn(&text, method) {
            return Ok(f.line + 2);
        }
        forms::unit_form(unit, form)?;
        let mask = code_mask(&text);
        let Some((_, close)) = handlers_struct(&text, &mask) else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "{} has no `pub const Handlers = struct {{ ... }}` for the form's handlers",
                    unit.display()
                ),
            ));
        };
        let name = forms::camel(method);
        let ty = unit_form_type(unit, form);
        let sender_ty = forms::typed_class_of_type(sender)
            .map_or_else(|| "ccl.Component".to_string(), |c| format!("cls.{c}"));
        let args_ty = forms::args_name(args).map(|a| {
            if a == "EventArgs" {
                "ccl.Event".to_string()
            } else {
                format!("cls.{a}")
            }
        });
        let mut params = format!("self: *Handlers, form: {ty}, sender: {sender_ty}");
        let mut silenced = vec!["self", "form", "sender"];
        if let Some(a) = &args_ty {
            params.push_str(&format!(", args: {a}"));
            silenced.push("args");
        }
        let note = if name == method {
            String::new()
        } else {
            format!(" (`{method}` in the form)")
        };
        let eol = forms::eol_of(&text);
        // Before the struct's closing brace, on a line of its own.
        let line_start = text[..close].rfind('\n').map_or(0, |i| i + 1);
        let (head, tail) = if text[line_start..close].trim().is_empty() {
            (&text[..line_start], &text[line_start..])
        } else {
            (&text[..close], &text[close..])
        };
        let inside_empty = head.trim_end().ends_with('{');
        let mut stub = String::new();
        if !head.ends_with('\n') {
            stub.push_str(eol);
        }
        if !inside_empty {
            stub.push_str(eol);
        }
        stub.push_str(&format!(
            "    /// Handles `{event}`{note}.{eol}    pub fn {}({params}) !void {{{eol}",
            zig_ident(&name)
        ));
        for p in &silenced {
            stub.push_str(&format!("        _ = {p};{eol}"));
        }
        stub.push_str(&format!("    }}{eol}"));
        let out = format!("{head}{stub}{tail}");
        forms::save_unit(unit, &out)?;
        self.write_module(unit, form, &[])?;
        Ok(handler_fn(&out, method).map_or(1, |f| f.line + 2))
    }
    fn rename_handler(&self, unit: &Path, old: &str, new: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some(f) = handler_fn(&text, old) else {
            return Ok(false);
        };
        if handler_fn(&text, new).is_some() {
            return Ok(false);
        }
        let (_, info) = forms::unit_form(unit, "")?;
        let new_name = zig_ident(&forms::camel(new));
        let out = forms::respell(&text, handler_words(&text, &f), &new_name)
            .replace(&format!(" (`{old}` in the form)"), "");
        forms::save_unit(unit, &out)?;
        self.write_module(unit, &info.root, &[])?;
        Ok(true)
    }
    fn handler_has_code(&self, unit: &Path, method: &str) -> bool {
        let Ok(text) = std::fs::read_to_string(unit) else {
            return false;
        };
        handler_fn(&text, method).is_some_and(|f| body_has_code(&text, &f))
    }
    fn remove_handler(&self, unit: &Path, method: &str) -> std::io::Result<bool> {
        let Some(text) = forms::read_if_exists(unit)? else {
            return Ok(false);
        };
        let Some(f) = handler_fn(&text, method) else {
            return Ok(false);
        };
        if body_has_code(&text, &f) {
            return Ok(false);
        }
        let lines: Vec<&str> = text.lines().collect();
        // With one blank line around it: the one before, else the one after.
        let (mut start, mut end) = (f.start_line, f.end_line);
        if start > 0 && lines[start - 1].trim().is_empty() {
            start -= 1;
        } else if lines.get(end).is_some_and(|l| l.trim().is_empty()) {
            end += 1;
        }
        let out: Vec<String> = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i < start || *i >= end)
            .map(|(_, l)| l.to_string())
            .collect();
        let (_, info) = forms::unit_form(unit, "")?;
        forms::save_unit(unit, &forms::join_lines(&out, forms::eol_of(&text), &text))?;
        self.write_module(unit, &info.root, &[])?;
        Ok(true)
    }
    fn handlers(&self, text: &str) -> Vec<UnitHandler> {
        handler_fns(text)
            .into_iter()
            .filter(|f| f.params.first().is_some_and(|(n, _)| n == "self") && f.params.len() >= 2)
            .map(|f| {
                let mut sender = "dyn Component".to_string();
                let mut args = "()".to_string();
                for (_, t) in f.params.iter().skip(2) {
                    let c = class_of_param(t);
                    if t.trim() == "ccl.Event" {
                        args = "EventArgs".into();
                    } else if c.ends_with("Args") {
                        args = forms::ccl_args_of(c);
                    } else if t.trim() != "ccl.Component" {
                        sender = c.to_string();
                    }
                }
                UnitHandler {
                    method: f.name,
                    sender,
                    args,
                }
            })
            .collect()
    }
    fn handler_line(&self, text: &str, method: &str) -> Option<usize> {
        handler_fn(text, method).map(|f| f.line)
    }
    fn create_project(&self, dir: &Path, form: &str) -> std::io::Result<PathBuf> {
        let src = dir.join("src");
        std::fs::create_dir_all(&src)?;
        let name = crate::designer::codegen::package_name(dir);
        let runtime = Runtime::for_project(dir);
        let _ = runtime.seed();
        if !dir.join("build.zig").exists() {
            std::fs::write(
                dir.join("build.zig"),
                FORMS_BUILD_ZIG.replace("$NAME", &name).replace(
                    "$RUNTIME",
                    &runtime_block(&runtime, &runtime_ref(dir, &runtime).rel),
                ),
            )?;
        }
        if !dir.join("build.zig.zon").exists() {
            std::fs::write(dir.join("build.zig.zon"), build_zig_zon(&name))?;
        }
        let rfm = src.join("unit1.rfm");
        let main = src.join("main.zig");
        if !main.exists() {
            std::fs::write(
                &main,
                Self::main_text(&[MainUnit {
                    module: "unit1".into(),
                    form: form_type_for(form),
                    auto_create: true,
                }]),
            )?;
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
        let name = crate::designer::codegen::package_name(dir);
        let runtime = Runtime::for_project(dir);
        let _ = runtime.seed();
        let build = dir.join("build.zig");
        let reached = runtime_ref(dir, &runtime);
        if !build.exists() {
            std::fs::write(
                &build,
                FORMS_BUILD_ZIG
                    .replace("$NAME", &name)
                    .replace("$RUNTIME", &runtime_block(&runtime, &reached.rel)),
            )?;
            written.push(build);
        } else if write_build_zig_runtime(dir, &runtime, &reached.rel)? {
            written.push(build);
        }
        if !dir.join("build.zig.zon").exists() {
            std::fs::write(dir.join("build.zig.zon"), build_zig_zon(&name))?;
            written.push(dir.join("build.zig.zon"));
        }
        let unit = self.unit_path(rfm);
        if !unit.exists() || !form_module_path(&unit).exists() {
            self.write_module(&unit, form, &[])?;
            written.push(unit.clone());
        }
        let main = dir.join("src").join("main.zig");
        let in_src = rfm
            .parent()
            .is_some_and(|p| super::same_file(p, &dir.join("src")));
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
        Some(dir.join("src").join("main.zig"))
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
        let main = dir.join("src").join("main.zig");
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

/// The demo's click handler filled in (a `clicks` field, the counting body); components in lower case.
fn fill_demo(text: &str) -> String {
    let t = text.replacen(
        "pub const Handlers = struct {\n",
        "pub const Handlers = struct {\n    clicks: u32 = 0,\n\n",
        1,
    );
    t.replacen(
        "pub fn button1Click(self: *Handlers, form: Form1, sender: cls.Button) !void {\n        _ = self;\n        _ = form;\n        _ = sender;\n    }\n",
        "pub fn button1Click(self: *Handlers, form: Form1, sender: cls.Button) !void {\n        _ = sender;\n        self.clicks += 1;\n        var buf: [64]u8 = undefined;\n        const caption = std.fmt.bufPrint(&buf, \"Clicked {d} time{s}\", .{ self.clicks, if (self.clicks == 1) \"\" else \"s\" }) catch \"Clicked\";\n        try form.label1().setCaption(caption);\n    }\n",
        1,
    )
}

/// The handlers of the Skia / Material Gallery (see `common::GALLERY_HANDLERS`); components in lower case.
fn fill_gallery(text: &str) -> String {
    let t = text.replacen(
        "pub const Handlers = struct {\n",
        "pub const Handlers = struct {\n    clicks: u32 = 0,\n\n",
        1,
    );
    let t = super::common::replace_after(
        &t,
        "pub fn filledButtonClick(",
        "        _ = self;\n        _ = form;\n        _ = sender;\n",
        "        _ = sender;\n        self.clicks += 1;\n        var buf: [64]u8 = undefined;\n        const caption = std.fmt.bufPrint(&buf, \"Filled clicked {d}x\", .{self.clicks}) catch \"Filled clicked\";\n        try form.appBar().setCaption(caption);\n",
    );
    let t = super::common::replace_after(
        &t,
        "pub fn darkSwitchChange(",
        "        _ = self;\n        _ = form;\n        _ = sender;\n",
        "        _ = self;\n        _ = sender;\n        // The Material look, dark or light (a runtime built for Skia).\n        try ccl.check(ccl.c.ccl_material_dark(form.base.raw, @intFromBool(try form.darkSwitch().on())));\n",
    );
    super::common::replace_after(
        &t,
        "pub fn navSelect(",
        "        _ = self;\n        _ = form;\n        _ = sender;\n        _ = args;\n",
        "        _ = self;\n        _ = sender;\n        const pages = [_][:0]const u8{ \"Material\", \"Modern\", \"Classic\", \"Data\", \"Dialogs\" };\n        try form.appBar().setCaption(pages[@intCast(try args.value())]);\n",
    )
}

/// Gives the form of a template `OnCreate = form1Create` (the name the designer gives the handler) and writes the handler:
/// it runs `setter` (a Zig statement setting a caption), the way properties are set in Zig.
fn add_on_create(rfm: &Path, setter: &str) -> std::io::Result<()> {
    let text = std::fs::read_to_string(rfm)?;
    std::fs::write(
        rfm,
        text.replacen(
            "  Caption = 'Form1'\n",
            "  Caption = 'Form1'\n  OnCreate = form1Create\n",
            1,
        ),
    )?;
    let unit = ZigUnits.unit_path(rfm);
    ZigUnits.add_handler(&unit, "Form1", "form1Create", "OnCreate", "()", "Form")?;
    let t = std::fs::read_to_string(&unit)?;
    let head = "pub fn form1Create(self: *Handlers, form: Form1, sender: cls.Form) !void {\n";
    let (Some(at), Some(len)) = (
        t.find(head),
        t.find(head).and_then(|a| t[a..].find("    }\n")),
    ) else {
        return Ok(());
    };
    let body = format!(
        "        // Runs when the form is created.  A property is set by calling its setter:\n        // this is how properties are set in Zig.\n        _ = self;\n        _ = sender;\n        {setter}\n"
    );
    std::fs::write(&unit, format!("{}{head}{body}{}", &t[..at], &t[at + len..]))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zls_does_not_build_on_save_when_restricted() {
        crate::workflow::trust::set_restricted(true);
        let shut = Zls.settings();
        crate::workflow::trust::set_restricted(false);
        let open = Zls.settings();
        assert_eq!(shut.configuration["enable_build_on_save"], false);
        assert_eq!(open.configuration["enable_build_on_save"], true);
    }

    #[test]
    fn zls_is_told_which_zig_to_use() {
        let s = zls_settings(Some(Path::new("/opt/zig/zig")));
        assert_eq!(s.initialization_options["zig_exe_path"], "/opt/zig/zig");
        assert_eq!(s.configuration["zig_exe_path"], "/opt/zig/zig");
        assert!(
            zls_settings(None)
                .configuration
                .get("zig_exe_path")
                .is_none()
        );
        assert_eq!(
            zig_exe_config(Path::new(r"C:\zig\zig.exe"))["zig_exe_path"],
            r"C:\zig\zig.exe"
        );
    }

    #[test]
    fn zls_gets_a_path_of_readable_folders_only() {
        let d = std::env::temp_dir().join(format!("ff-zls-path-{}", std::process::id()));
        let (good, file, gone) = (d.join("good"), d.join("file"), d.join("gone"));
        std::fs::create_dir_all(&good).unwrap();
        std::fs::write(&file, "x").unwrap();
        let joined = std::env::join_paths([&file, &good, &gone]).unwrap();
        let kept: Vec<PathBuf> = std::env::split_paths(&readable_path(&joined).unwrap()).collect();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(kept, vec![good]);
    }

    #[test]
    fn zls_reads_its_zig_from_a_config_file_that_is_kept() {
        let d = std::env::temp_dir().join(format!("ff-zls-cfg-{}", std::process::id()));
        let file = write_zls_config(&d, Path::new("/z/zig")).unwrap();
        let stamp = std::fs::metadata(&file).unwrap().modified().unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"zig_exe_path":"/z/zig"}"#
        );
        write_zls_config(&d, Path::new("/z/zig")).unwrap();
        assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), stamp);
        write_zls_config(&d, Path::new("/y/zig")).unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        assert!(text.contains("/y/zig"));
    }

    #[test]
    fn the_unreadable_path_entry_is_explained() {
        let said = r"zls: failed to open entry in PATH 'C:\Users\a\Codex\bin': error.Unexpected";
        assert_eq!(unreadable_path_entry(said), Some(r"C:\Users\a\Codex\bin"));
        let help = explain_zls_failure(said).unwrap();
        assert!(
            help.contains(r"folder C:\Users\a\Codex\bin on PATH")
                && help.contains("Tools > Options")
        );
        assert!(explain_zls_failure("some other error").is_none());
    }

    #[test]
    fn a_package_name_is_never_a_keyword() {
        assert_eq!(zig_package_ident("test"), "ptest");
        assert_eq!(zig_package_ident("my-app"), "my_app");
        assert_eq!(zig_package_ident("1st"), "p1st");
        assert!(build_zig_zon("error").contains(".name = .perror,"));
    }

    #[test]
    fn the_skia_gallery_template_is_a_designed_form_with_handlers() {
        crate::register();
        let d = std::env::temp_dir().join(format!("zig-gal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let rfm = Zig.create_from_template("zig_skia_gallery", &d).unwrap();
        let form = std::fs::read_to_string(&rfm).unwrap();
        let unit = std::fs::read_to_string(ZigUnits.unit_path(&rfm)).unwrap();
        let main = std::fs::read_to_string(d.join("src").join("main.zig")).unwrap();
        let marker = std::fs::read_to_string(d.join("ccl-widgetset")).unwrap();
        let wants = crate::lang::capi::wants_skia(&d);
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(form, crate::lang::common::gallery_rfm(true));
        assert!(wants && marker.trim() == "skia");
        assert!(main.contains("ccl.App.init(.{ .widgetset = \"skia\" })"));
        for want in [
            "self.clicks += 1",
            "ccl_material_dark(",
            "pages[",
            "setCaption(",
        ] {
            assert!(unit.contains(want), "{want} in {unit}");
        }
    }

    #[test]
    fn templates_set_a_property_in_oncreate() {
        crate::register();
        for (key, set) in [
            (
                "zig_button_demo",
                "try form.label1().setCaption(\"Set by OnCreate\");",
            ),
            (
                "zig_application",
                "try form.form().setCaption(\"Form1 - set by OnCreate\");",
            ),
        ] {
            let d =
                std::env::temp_dir().join(format!("rs-zig-oncreate-{key}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            let rfm = Zig.create_from_template(key, &d).unwrap();
            let form = std::fs::read_to_string(&rfm).unwrap();
            assert!(
                form.contains("  Caption = 'Form1'\n  OnCreate = form1Create\n"),
                "{form}"
            );
            let unit = std::fs::read_to_string(ZigUnits.unit_path(&rfm)).unwrap();
            assert!(
                unit.contains(
                    "pub fn form1Create(self: *Handlers, form: Form1, sender: cls.Form) !void {"
                ) && unit.contains(set),
                "{unit}"
            );
            assert!(
                key != "zig_button_demo"
                    || (unit.contains("pub fn button1Click")
                        && unit.contains("form.label1().setCaption(caption)")),
                "{unit}"
            );
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    #[test]
    fn names_components_in_lower_case() {
        assert!(ZigUnits.lowercase_names());
        assert!(
            super::super::common::button_demo_rfm(ZigUnits.lowercase_names())
                .contains("object button1: Button")
        );
    }

    #[test]
    fn zls_must_be_zigs_version() {
        crate::register();
        assert!(versions_match("0.17.0", "0.17.0"));
        assert!(versions_match("0.15.0", "0.15.1"));
        assert!(!versions_match("0.15.1", "0.17.0"));
        assert!(versions_match("0.16.0-dev.12+abc", "0.16.0-dev.12+def"));
        assert!(!versions_match("0.16.0-dev.12+abc", "0.16.0-dev.40+def"));
    }

    #[test]
    fn the_console_template_names_its_program() {
        crate::register();
        let dir = std::env::temp_dir()
            .join(format!("rs-zig-template-{}", std::process::id()))
            .join("hello-zig");
        let _ = std::fs::remove_dir_all(&dir);
        let main = Zig.create_from_template("zig_console", &dir).unwrap();
        assert!(main.ends_with("src/main.zig") || main.ends_with("src\\main.zig"));
        assert!(Zig.is_project(&dir));
        assert_eq!(exe_name(&dir), "hello-zig");
        let zon = std::fs::read_to_string(dir.join("build.zig.zon")).unwrap();
        assert!(zon.contains(".name = .hello_zig,"), "{zon}");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }

    #[test]
    fn the_package_fingerprint_is_zigs() {
        crate::register();
        // `zig init` suggested 0x19a29211c55d7abe for a package `zig1`.
        assert_eq!(crc32(b"zig1"), 0x19a2_9211);
        let f = fingerprint("zig1");
        assert_eq!(f >> 32, 0x19a2_9211);
        assert!(f as u32 != 0 && f as u32 != u32::MAX);
    }

    #[test]
    fn optimize_modes_link_libs_and_error_lines_are_translated_for_zig() {
        crate::register();
        assert_eq!(optimize_mode("debug"), "Debug");
        assert_eq!(optimize_mode("release"), "ReleaseFast");
        assert_eq!(optimize_mode("release-small"), "ReleaseSmall");
        assert_eq!(
            zig_libs("-lgcc_s -lutil -lrt -lpthread -lm -ldl -lc"),
            "gcc_s util rt pthread m dl"
        );
        assert_eq!(
            zig_libs("kernel32.lib advapi32.lib ntdll.lib /defaultlib:msvcrt"),
            "kernel32 advapi32 ntdll"
        );
        let d = Path::new("p");
        assert!(parse_zig_line(d, "error: 1 compilation errors").is_none());
        let m = parse_zig_line(
            d,
            "src/unit1.zig:16:38: error: use of undeclared identifier 'x'",
        )
        .unwrap();
        assert_eq!(
            (m.line, m.column, m.file.unwrap()),
            (16, 38, d.join("src/unit1.zig"))
        );
    }

    const UNIT: &str = "//! Handlers.\nconst ccl = @import(\"ccl\");\n\npub const Handlers = struct {\n    clicks: u32 = 0,\n\n    /// Handles `OnClick`.\n    pub fn button1Click(self: *Handlers, form: Form1, sender: cls.Button) !void {\n        _ = self;\n        _ = form; // the form\n        _ = sender;\n    }\n\n    pub fn edit1KeyDown(self: *Handlers, form: Form1, sender: cls.Edit, args: cls.KeyArgs) !void {\n        _ = sender;\n        if (try args.key() == 13) try form.Button1().component().click(); // \"}\"\n        self.clicks += 1;\n    }\n\n    fn helper(x: u32) u32 {\n        return x;\n    }\n\n    pub fn any(self: *Handlers, form: Form1, ev: ccl.Event) !void {\n        _ = self; _ = form; _ = ev;\n    }\n};\n";

    #[test]
    fn handlers_are_found_in_the_struct() {
        crate::register();
        let fs = handler_fns(UNIT);
        assert_eq!(
            fs.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(),
            ["button1Click", "edit1KeyDown", "helper", "any"]
        );
        assert_eq!((fs[0].start_line, fs[0].line, fs[0].end_line), (6, 7, 12));
        assert!(
            !body_has_code(UNIT, &fs[0])
                && body_has_code(UNIT, &fs[1])
                && !body_has_code(UNIT, &fs[3])
        );
        let hs = ZigUnits.handlers(UNIT);
        assert_eq!(hs.len(), 3, "{hs:?}");
        assert_eq!(
            hs[0],
            UnitHandler {
                method: "button1Click".into(),
                sender: "Button".into(),
                args: "()".into()
            }
        );
        assert_eq!(
            (hs[1].sender.as_str(), hs[1].args.as_str()),
            ("Edit", "KeyArgs")
        );
        assert_eq!(
            (hs[2].sender.as_str(), hs[2].args.as_str()),
            ("dyn Component", "EventArgs")
        );
        assert_eq!(ZigUnits.handler_line(UNIT, "Button1Click"), Some(7));
    }

    #[test]
    fn a_unit_gets_stubs_renames_and_loses_empty_handlers() {
        crate::register();
        let d = std::env::temp_dir().join(format!("rs-zig-unit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rfm = d.join("unit1.rfm");
        std::fs::write(&rfm, "object Form1: Form\n  object Button1: Button\n    OnClick = Button1Click\n  end\n  object Edit1: Edit\n    OnKeyDown = edit1KeyDown\n  end\nend\n").unwrap();
        let unit = ZigUnits.unit_path(&rfm);
        ZigUnits.sync_components(&unit, "Form1", &[]).unwrap();
        let module = std::fs::read_to_string(form_module_path(&unit)).unwrap();
        assert!(
            module.contains("pub const Form1 = struct {")
                && module.contains("@embedFile(\"unit1.rfm\")"),
            "{module}"
        );
        assert!(
            module.contains(
                ".{ \"Button1Click\", \"button1Click\" }, .{ \"edit1KeyDown\", \"edit1KeyDown\" }"
            ),
            "{module}"
        );
        if !forms::bound_classes().is_empty() {
            assert!(
                module.contains("pub fn Button1(self: Form1) cls.Button {")
                    && module.contains("try cls.Edit.register(app);"),
                "{module}"
            );
        }
        let l1 = ZigUnits
            .add_handler(&unit, "Form1", "Button1Click", "OnClick", "()", "Button")
            .unwrap();
        let l2 = ZigUnits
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
        assert!(text.contains("pub const Handlers = struct {\n    /// Handles `OnClick` (`Button1Click` in the form).\n    pub fn button1Click(self: *Handlers, form: Form1, sender: cls.Button) !void {\n        _ = self;\n        _ = form;\n        _ = sender;\n    }\n\n    /// Handles `OnKeyDown`.\n    pub fn edit1KeyDown(self: *Handlers, form: Form1, sender: cls.Edit, args: cls.KeyArgs) !void {"), "{text}");
        assert!(text.ends_with("    }\n};\n"), "{text}");
        assert_eq!(text.lines().nth(l1 - 1).unwrap().trim(), "_ = self;");
        assert_eq!(text.lines().nth(l2 - 1).unwrap().trim(), "_ = self;");
        assert_eq!(
            ZigUnits
                .add_handler(&unit, "Form1", "button1Click", "OnClick", "()", "Button")
                .unwrap(),
            l1,
            "once"
        );
        assert!(
            ZigUnits
                .rename_handler(&unit, "edit1KeyDown", "edit1Enter")
                .unwrap()
        );
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(
            text.contains("pub fn edit1Enter(") && !text.contains("edit1KeyDown"),
            "{text}"
        );
        let module = std::fs::read_to_string(form_module_path(&unit)).unwrap();
        assert!(
            module.contains("\"edit1Enter\""),
            "the module lists the unit's handlers: {module}"
        );
        assert!(ZigUnits.remove_handler(&unit, "Button1Click").unwrap());
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(
            !text.contains("button1Click")
                && text.contains("pub const Handlers = struct {\n    /// Handles `OnKeyDown`."),
            "{text}"
        );
        std::fs::write(
            &unit,
            text.replace(
                "        _ = args;\n",
                "        if (try args.key() == 13) {}\n",
            ),
        )
        .unwrap();
        assert!(ZigUnits.handler_has_code(&unit, "edit1Enter"));
        assert!(!ZigUnits.remove_handler(&unit, "edit1Enter").unwrap());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn saving_the_scratch_project_renames_zig_packages() {
        crate::register();
        let base = std::env::temp_dir().join(format!("rs-copy-nz-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // Zig: its zon's name and fingerprint follow; what zig built stays.
        let (from, to) = (
            base.join("z").join("project1"),
            base.join("z").join("My App"),
        );
        std::fs::create_dir_all(&from).unwrap();
        Zig.create_from_template("zig_application", &from).unwrap();
        std::fs::create_dir_all(from.join("zig-out").join("bin")).unwrap();
        crate::designer::codegen::copy_project(&from, &to).unwrap();
        assert!(!to.join("zig-out").exists());
        let zon = std::fs::read_to_string(to.join("build.zig.zon")).unwrap();
        assert!(zon.contains(".name = .my_app,"), "{zon}");
        let fp = zon
            .lines()
            .find_map(|l| l.trim().strip_prefix(".fingerprint = 0x"))
            .map(|v| u64::from_str_radix(v.trim_end_matches(','), 16).unwrap())
            .unwrap();
        assert_eq!((fp >> 32) as u32, crc32(b"my_app"));
        assert!(
            std::fs::read_to_string(to.join("build.zig"))
                .unwrap()
                .contains(".name = \"my_app\"")
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_project_lists_its_forms_in_main_zig() {
        crate::register();
        let d = std::env::temp_dir()
            .join(format!("rs-zig-proj-{}", std::process::id()))
            .join("my-app");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let rfm = Zig.create_from_template("zig_application", &d).unwrap();
        assert!(rfm.ends_with("unit1.rfm") && Zig.is_project(&d) && uses_ccl(&d));
        let build = std::fs::read_to_string(d.join("build.zig")).unwrap();
        assert!(
            build.contains(".name = \"my-app\"") && build.contains("const ccl_runtime = \""),
            "{build}"
        );
        let rt = Runtime::for_project(&d);
        assert!(
            d.join(".rust-studio")
                .join("ccl-runtime")
                .join("zig")
                .join("ccl.zig")
                .is_file(),
            "the project reaches the runtime through a link of its own"
        );
        assert!(
            build.contains("const ccl_runtime_rel = \".rust-studio/ccl-runtime\";"),
            "{build}"
        );
        assert_eq!(
            build_zig_with_runtime(&build, &rt, &runtime_ref(&d, &rt).rel),
            None,
            "up to date"
        );
        let main = std::fs::read_to_string(d.join("src").join("main.zig")).unwrap();
        assert!(
            main.contains("const unit1 = @import(\"unit1.zig\");\n// rust-studio: end of modules"),
            "{main}"
        );
        assert!(main.contains("    try unit1.Form1.registerClasses(&app);\n    var unit1_handlers: unit1.Handlers = .{};\n"), "{main}");
        assert!(main.contains("    _ = try unit1.Form1.create(&app, &unit1_handlers);\n    // rust-studio: end\n    try app.run();"), "{main}");
        let rfm2 = d.join("src").join("unit2.rfm");
        std::fs::write(&rfm2, "object Form2: Form\n  FormStyle = fsMDIChild\nend\n").unwrap();
        ZigUnits.ensure_project_files(&d, &rfm2, "Form2").unwrap();
        let main = std::fs::read_to_string(d.join("src").join("main.zig")).unwrap();
        assert_eq!(ZigUnits.project_units(&main), ["unit1", "unit2"]);
        assert!(
            main.contains("try unit2.Form2.registerClasses(&app);")
                && !main.contains("unit2_handlers"),
            "an MDI child is not created: {main}"
        );
        let rest = ZigUnits.remove_project_unit(&main, "unit2").unwrap();
        assert!(!rest.contains("unit2"), "{rest}");
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }

    #[test]
    fn a_build_zig_made_before_zls_could_read_the_module_is_brought_up_to_date() {
        crate::register();
        let rt = Runtime {
            root: PathBuf::from("/home/jo/.cache/final-forge/ccl-runtime/linux-x86_64-1"),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        let old = format!(
            "{RUNTIME_MARKER} Final Forge builds for this project\nconst ccl_runtime = \"/elsewhere\";\n{END_MARKER}\npub fn build() void {{\n    {OLD_MODULE_ROOT}\n}}\n"
        );
        let new = build_zig_with_runtime(&old, &rt, ".rust-studio/ccl-runtime").expect("changed");
        assert!(
            new.contains("const ccl_runtime_rel = \".rust-studio/ccl-runtime\";"),
            "{new}"
        );
        assert!(
            new.contains(MODULE_ROOT) && !new.contains(OLD_MODULE_ROOT),
            "{new}"
        );
        assert_eq!(
            build_zig_with_runtime(&new, &rt, ".rust-studio/ccl-runtime"),
            None,
            "and then up to date"
        );
        assert!(
            FORMS_BUILD_ZIG.contains(MODULE_ROOT),
            "new projects name the module's source by a path of the project"
        );
    }

    fn runtime_fixture(name: &str) -> (PathBuf, Runtime, PathBuf) {
        let base = std::env::temp_dir().join(format!("rs-zig-link-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("cache").join("runtime-1");
        std::fs::create_dir_all(root.join("zig")).unwrap();
        std::fs::write(
            root.join("zig").join("ccl.zig"),
            "pub const classes = @import(\"ccl_classes.zig\");\n",
        )
        .unwrap();
        std::fs::write(root.join("zig").join("ccl_classes.zig"), "// classes\n").unwrap();
        let dir = base.join("work").join("app");
        std::fs::create_dir_all(&dir).unwrap();
        (
            base,
            Runtime {
                root,
                packages: Vec::new(),
                skia: false,
                tui: false,
            },
            dir,
        )
    }

    #[test]
    fn a_project_reaches_the_runtime_through_a_link_of_its_own() {
        crate::register();
        let (base, rt, dir) = runtime_fixture("link");
        let r = runtime_ref(&dir, &rt);
        assert_eq!(
            (r.rel.as_str(), r.note.as_deref()),
            (".rust-studio/ccl-runtime", None)
        );
        let link = dir.join(".rust-studio").join("ccl-runtime");
        assert!(link.join("zig").join("ccl.zig").is_file() && links_to(&link, &rt.root));
        // Again: nothing to do.
        assert_eq!(runtime_ref(&dir, &rt), r);
        // Kept out of version control; the project's own files in the folder are not.
        let ignore = std::fs::read_to_string(dir.join(".rust-studio").join(".gitignore")).unwrap();
        assert!(
            ignore.lines().any(|l| l == "/ccl-runtime") && ignore.lines().any(|l| l == "/ccl-zig"),
            "{ignore}"
        );
        // The runtime moved (a new CCL, a new cache folder): the link is renewed, the old target untouched.
        let moved = Runtime {
            root: base.join("cache").join("runtime-2"),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        std::fs::create_dir_all(moved.root.join("zig")).unwrap();
        std::fs::write(moved.root.join("zig").join("ccl.zig"), "// two\n").unwrap();
        assert_eq!(runtime_ref(&dir, &moved).rel, ".rust-studio/ccl-runtime");
        assert_eq!(
            std::fs::read_to_string(link.join("zig").join("ccl.zig")).unwrap(),
            "// two\n"
        );
        assert!(
            rt.root.join("zig").join("ccl.zig").is_file(),
            "removing a link leaves its target"
        );
        // Copying a project (Save As) and deploying one skip the link.
        let to = base.join("copy");
        crate::designer::codegen::copy_project(&dir, &to).unwrap();
        assert!(!to.join(".rust-studio").join("ccl-runtime").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn without_a_link_the_project_uses_a_relative_path_then_a_copy_then_says_so() {
        crate::register();
        let (base, rt, dir) = runtime_fixture("ways");
        // No link: the relative path to the runtime (same drive).
        let r = runtime_ref_by(&dir, &rt, false, true);
        assert_eq!(r.rel, "../../cache/runtime-1");
        // No link and no relative path (another drive): a copy of the two files.
        let r = runtime_ref_by(&dir, &rt, false, false);
        assert_eq!(r.rel, ".rust-studio/ccl-zig");
        assert!(
            r.note.as_deref().is_some_and(|n| n.contains("copy")),
            "{r:?}"
        );
        assert!(
            dir.join(".rust-studio/ccl-zig/zig/ccl.zig").is_file()
                && dir
                    .join(".rust-studio/ccl-zig/zig/ccl_classes.zig")
                    .is_file()
        );
        // The copy follows the runtime.
        std::fs::write(rt.root.join("zig").join("ccl.zig"), "// newer\n").unwrap();
        runtime_ref_by(&dir, &rt, false, false);
        assert_eq!(
            std::fs::read_to_string(dir.join(".rust-studio/ccl-zig/zig/ccl.zig")).unwrap(),
            "// newer\n"
        );
        // Nothing to copy either: no path, and the message says what to do.
        std::fs::remove_file(rt.root.join("zig").join("ccl_classes.zig")).unwrap();
        let gone = Runtime {
            root: base.join("cache").join("nothing"),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        let r = runtime_ref_by(&dir, &gone, false, false);
        assert_eq!(r.rel, "");
        assert!(
            r.note.as_deref().is_some_and(|n| n.contains("one drive")),
            "{r:?}"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_of_the_users_where_the_link_goes_is_left_alone() {
        crate::register();
        let (base, rt, dir) = runtime_fixture("folder");
        let own = dir.join(".rust-studio").join("ccl-runtime");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("mine.txt"), "keep").unwrap();
        let r = runtime_ref(&dir, &rt);
        assert_eq!(r.rel, "");
        assert!(r.note.is_some() && own.join("mine.txt").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The case this exists for: the project and the runtime on different drives.  Needs another NTFS drive
    /// (E: here); ignored, since without one the test has nothing to show.
    #[cfg(windows)]
    #[test]
    #[ignore = "external: a second NTFS drive"]
    fn a_junction_reaches_the_runtime_across_drives() {
        crate::register();
        let other = ["E:\\", "D:\\", "F:\\"]
            .into_iter()
            .map(PathBuf::from)
            .find(|d| d.is_dir() && !std::env::temp_dir().starts_with(d));
        let other = other.expect("no second drive");
        let (base, rt, _) = runtime_fixture("junction");
        let dir = other
            .join(format!("rs-zig-junction-{}", std::process::id()))
            .join("app");
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        assert_eq!(
            relative_path(&dir, &rt.root),
            None,
            "no relative path across drives"
        );
        let r = runtime_ref(&dir, &rt);
        assert_eq!(
            (r.rel.as_str(), r.note.as_deref()),
            (".rust-studio/ccl-runtime", None),
            "{r:?}"
        );
        let link = dir.join(".rust-studio").join("ccl-runtime");
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "a junction counts as a link"
        );
        assert!(link.join("zig").join("ccl.zig").is_file());
        // Moving the runtime renews the junction.
        let moved = Runtime {
            root: base.join("cache").join("runtime-2"),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        std::fs::create_dir_all(moved.root.join("zig")).unwrap();
        std::fs::write(moved.root.join("zig").join("ccl.zig"), "// two\n").unwrap();
        assert_eq!(runtime_ref(&dir, &moved).rel, ".rust-studio/ccl-runtime");
        assert_eq!(
            std::fs::read_to_string(link.join("zig").join("ccl.zig")).unwrap(),
            "// two\n"
        );
        // Save As skips it; deleting the project removes the junction and not what it pointed at.
        let to = dir.parent().unwrap().join("copy");
        crate::designer::codegen::copy_project(&dir, &to).unwrap();
        assert!(!to.join(".rust-studio").join("ccl-runtime").exists());
        std::fs::remove_dir_all(dir.parent().unwrap()).unwrap();
        assert!(
            rt.root.join("zig").join("ccl.zig").is_file()
                && moved.root.join("zig").join("ccl.zig").is_file()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn windows_paths_in_build_zig() {
        crate::register();
        let rt = Runtime {
            root: PathBuf::from(
                r"C:\Users\Jo Smith\AppData\Local\FinalForge\ccl-runtime\windows-x86_64-1",
            ),
            packages: Vec::new(),
            skia: false,
            tui: false,
        };
        let block = runtime_block(&rt, ".rust-studio/ccl-runtime");
        assert!(block.contains("const ccl_runtime = \"C:/Users/Jo Smith/AppData/Local/FinalForge/ccl-runtime/windows-x86_64-1\";") && !block.contains('\\'), "{block}");
        assert!(
            block.contains("const ccl_runtime_rel = \".rust-studio/ccl-runtime\";"),
            "{block}"
        );
        // Another drive has no relative path to the runtime, which is why the project holds a link of its own.
        assert_eq!(relative_path(Path::new(r"D:\work\app"), &rt.root), None);
        assert!(runtime_block(&rt, "").contains("const ccl_runtime_rel = \"\";"));
        assert!(
            FORMS_BUILD_ZIG.contains(".abi = .gnu")
                && FORMS_BUILD_ZIG.contains("\"ccl\"")
                && FORMS_BUILD_ZIG.contains("addInstallBinFile"),
            "MinGW's ABI and the DLL on Windows"
        );
        let m = parse_zig_line(
            Path::new(r"C:\p"),
            r"C:\Users\Jo Smith\p (1)\src\main.zig:3:9: error: use of undeclared identifier 'x'",
        )
        .unwrap();
        assert_eq!((m.line, m.column, m.level.as_str()), (3, 9, "error"));
        assert!(
            m.file
                .unwrap()
                .ends_with(r"C:\Users\Jo Smith\p (1)\src\main.zig")
        );
        assert!(
            CONSOLE_BUILD_ZIG.contains("b.step(\"test\"")
                && FORMS_BUILD_ZIG.contains("b.step(\"test\""),
            "zig build test (the Test Explorer runs it)"
        );
        // Debug builds use LLVM (their variables show under LLDB); Release keeps Zig's choice.
        for t in [CONSOLE_BUILD_ZIG, FORMS_BUILD_ZIG] {
            assert!(t.contains(".use_llvm = if (std.ascii.eqlIgnoreCase(@tagName(optimize), \"debug\")) true else null"), "Debug builds use LLVM");
        }
    }

    #[test]
    fn inherited_forms_and_frames_get_their_files() {
        crate::register();
        let d = std::env::temp_dir()
            .join(format!("rs-zig-inherit-{}", std::process::id()))
            .join("src");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("unit1.rfm"), "object Form1: Form\n  object Button1: Button\n    OnClick = button1Click\n  end\nend\n").unwrap();
        std::fs::write(d.join("frame1.rfm"), "object Frame1: Frame\n  object Button1: Button\n    OnClick = button1Click\n  end\nend\n").unwrap();
        std::fs::write(d.join("unit2.rfm"), "inherited Form2: Form1\n  object Edit1: Edit\n  end\n  object Frame11: Frame1\n  end\nend\n").unwrap();
        for (rfm, form) in [
            ("unit1.rfm", "Form1"),
            ("frame1.rfm", "Frame1"),
            ("unit2.rfm", "Form2"),
        ] {
            ZigUnits
                .sync_components(&ZigUnits.unit_path(&d.join(rfm)), form, &[])
                .unwrap();
        }
        let frame = std::fs::read_to_string(d.join("frame1_form.zig")).unwrap();
        assert!(
            frame.contains("var frame_handlers: @import(\"frame1.zig\").Handlers = .{};")
                && frame.contains("try app.registerFrame(\"Frame1\", rfm);")
                && frame.contains("\"Frame1_\" ++ m[0]")
                && frame.contains("ccl.c.ccl_frame_of(ev.sender.raw, ev.sender.id)"),
            "{frame}"
        );
        let heir = std::fs::read_to_string(d.join("unit2_form.zig")).unwrap();
        assert!(heir.contains("const Ancestor = @import(\"unit1_form.zig\").Form1;") && heir.contains("pub const rfms = [_][*:0]const u8{ @embedFile(\"unit1.rfm\"), @embedFile(\"unit2.rfm\") };") && heir.contains("app.loadFormChain(&rfms)"), "{heir}");
        assert!(heir.contains("if (@hasField(H, \"ancestor\")) try Ancestor.bindHandlers(app, &handlers.ancestor);") && heir.contains("try Ancestor.registerClasses(app);"), "{heir}");
        assert!(
            heir.contains("pub fn Frame11(self: Form2) @import(\"frame1_form.zig\").Frame1 {")
                && heir.contains("pub fn Button1(self: Form2)")
                && heir.contains("pub fn Edit1(self: Form2)"),
            "{heir}"
        );
        let unit2 = std::fs::read_to_string(d.join("unit2.zig")).unwrap();
        assert!(
            unit2.contains("ancestor: @import(\"unit1.zig\").Handlers = .{},"),
            "{unit2}"
        );
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }

    /// A forms project made when Zig programs linked the MSVC static library is migrated to the DLL.
    #[test]
    fn an_msvc_forms_build_zig_is_migrated_to_the_dll() {
        let old = FORMS_BUILD_ZIG
            .replace(".abi = .gnu", ".abi = .msvc")
            .replace("    if (windows) {
        exe_mod.addLibraryPath(.{ .cwd_relative = b.pathJoin(&.{ runtime, \"lib\", \"dll\" }) });
        exe_mod.linkSystemLibrary(\"ccl\", .{});
        b.getInstallStep().dependOn(&b.addInstallBinFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, \"lib\", \"dll\", \"ccl.dll\" }) }, \"ccl.dll\").step);
    } else {
        exe_mod.addObjectFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, \"lib\", \"libccl.a\" }) });
    }
", "    exe_mod.addObjectFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, \"lib\", if (windows) \"ccl_zig.lib\" else \"libccl.a\" }) });
")
            .replace("const usual = if (windows) \"\" else", "const usual = if (windows) \"kernel32 user32 gdi32 comctl32 comdlg32 shell32 ole32 oleaut32 uuid msimg32 winspool ws2_32 userenv bcrypt ntdll advapi32 dbghelp shcore dwmapi uxtheme\" else");
        assert!(
            old.contains("ccl_zig.lib") && old.contains(".abi = .msvc"),
            "the old text is made"
        );
        let new = migrate_to_dll(&old);
        assert!(
            new.contains(".abi = .gnu")
                && new.contains("addInstallBinFile")
                && new.contains("linkSystemLibrary(\"ccl\"")
                && !new.contains("ccl_zig.lib")
                && !new.contains("kernel32"),
            "{new}"
        );
        // CCL in ccl.dll, which is copied beside it.", "MinGW's ABI (Zig brings its own libc); the program calls CCL in ccl.dll, which is copied beside it."));
    }
}
