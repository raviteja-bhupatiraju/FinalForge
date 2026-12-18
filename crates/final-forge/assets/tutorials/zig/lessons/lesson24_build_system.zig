//! Lesson 24: The build system: build.zig
//!
//! Zig builds Zig projects with Zig. Instead of a Makefile, CMakeLists.txt
//! or a TOML manifest with a plugin system, a project has a `build.zig`
//! file: an ordinary Zig program with a `pub fn build(b: *std.Build) void`
//! function. `zig build` compiles and runs it. The function does not compile
//! anything itself; it *declares a graph of steps* (compile this, install
//! that, run these tests, each depending on others). The build runner then
//! executes only the steps you asked for, in parallel, and caches results
//! so unchanged work is never repeated.
//!
//! This lesson reads the tour's own build.zig. Open it side by side
//! (it is in the tour's root folder) and follow along.
//!
//! 1. The lesson table
//! -------------------
//!     const Lesson = struct { name: []const u8, uses_c: bool = false };
//!     const lessons = [_]Lesson{ .{ .name = "lesson01_hello" }, ... };
//!
//! Plain Zig data. build.zig is normal code, so loops, structs and helper
//! functions are all available to describe a build.
//!
//! 2. Standard options
//! -------------------
//!     const target = b.standardTargetOptions(.{});
//!     const optimize = b.standardOptimizeOption(.{});
//!
//! These add the `-Dtarget=...` and `-Doptimize=...` options every Zig
//! project understands. Cross-compiling needs nothing installed:
//!
//!     zig build -Dtarget=x86_64-linux-gnu        a Linux executable
//!     zig build -Dtarget=aarch64-macos           an Apple Silicon one
//!     zig build -Dtarget=x86_64-windows-gnu      Windows
//!     zig build -Dtarget=wasm32-wasi             WebAssembly
//!
//! The optimize modes in 0.17 are `debug` (the default: safety checks, fast
//! compiles, debug info), `safe` (optimized, safety checks kept), `fast`
//! (optimized, no safety checks) and `small` (optimize for size):
//! `zig build -Doptimize=fast`, or `zig build --release=fast`. (Before 0.17
//! the names were Debug, ReleaseSafe, ReleaseFast and ReleaseSmall.)
//!
//! 3. A custom option
//! ------------------
//!     const test_filters = b.option([]const []const u8, "test-filter", "...") orelse &.{};
//!
//! `b.option(T, name, description)` declares `-Dname=value`; it returns null
//! when the user did not pass it. T can be bool, integers, floats, enums,
//! strings, string lists (a list option can be repeated) and more.
//! `zig build --help` lists every option with its description.
//!
//! 4. Modules
//! ----------
//!     const module = b.createModule(.{
//!         .root_source_file = b.path(b.fmt("lessons/{s}.zig", .{lesson.name})),
//!         .target = target, .optimize = optimize,
//!         .link_libc = if (lesson.uses_c) true else null,
//!     });
//!
//! A module is a root source file plus how to compile it: target, optimize
//! mode, imports, C sources, libraries. `b.path` makes a path relative to
//! the project root (a `LazyPath`, which can also refer to files generated
//! by other steps). `b.fmt` formats a string that lives as long as the build.
//! `createModule` is private to this package; `b.addModule("name", ...)`
//! would also publish it to packages that depend on us. One module imports
//! another with `module.addImport("name", other)` (or the `.imports` field),
//! and the code then writes `@import("name")`.
//!
//! 5. Executables and installing
//! -----------------------------
//!     const exe = b.addExecutable(.{ .name = lesson.name, .root_module = module });
//!     b.installArtifact(exe);
//!     const install_one = b.addInstallArtifact(exe, .{});
//!
//! `addExecutable` declares a compile step. `b.installArtifact(exe)` copies
//! the result to zig-out/bin as part of the default "install" step, which is
//! what a plain `zig build` runs. `b.addInstallArtifact` creates the same
//! kind of install step but does *not* attach it to the default step, so we
//! can hang it under a step of our own. (`addLibrary` and `addObject` exist
//! for libraries and object files.)
//!
//! 6. Named steps
//! --------------
//!     const build_step = b.step(lesson.name, "Build ... into zig-out/bin");
//!     build_step.dependOn(&install_one.step);
//!
//! `b.step(name, description)` creates a top-level step you run as
//! `zig build <name>`. Steps do nothing themselves; their dependencies do
//! the work. Final Forge's F9 runs `zig build lesson24_build_system`.
//!
//! 7. Running
//! ----------
//!     const run = b.addRunArtifact(exe);
//!     run.step.dependOn(&install_one.step);
//!     run.addPassthruArgs();
//!
//! A Run step executes a program. `addPassthruArgs` forwards everything after
//! `--` on the command line: `zig build run-lesson01_hello -- a b`.
//!
//! 8. Tests
//! --------
//!     const tests = b.addTest(.{ .name = lesson.name, .root_module = module, .filters = test_filters });
//!     const run_tests = b.addRunArtifact(tests);
//!     test_step.dependOn(&run_tests.step);
//!     test_all.dependOn(&run_tests.step);
//!
//! `addTest` compiles the module's test blocks into a test executable; it
//! does not run it. The Run step does. The same run step hangs below both
//! `test-<lesson>` and `test`, and the build runner runs it once.
//!
//! 9. C code
//! ---------
//!     const translated = b.addTranslateC(.{ .root_source_file = b.path("c/greet.h"), ... });
//!     module.addImport("greet_c", translated.createModule());
//!     module.addIncludePath(b.path("c"));
//!     module.addCSourceFile(.{ .file = b.path("c/greet.c"), .flags = &.{"-std=c99"} });
//!
//! translate-c turns a header into a Zig module (0.17 has no @cImport),
//! `addCSourceFile` compiles C with Zig's bundled clang, `link_libc = true`
//! links the C library (Zig ships libc for many targets, so even this
//! cross-compiles). See lesson 20.
//!
//! build.zig.zon
//! -------------
//! The package manifest, written in ZON (Zig Object Notation):
//!   .name                 the package name, an enum literal: `.zig_tour`
//!   .version              semantic version string
//!   .fingerprint          a unique id generated once by Zig; never change
//!                         it (zig build suggests one if it is missing)
//!   .minimum_zig_version  the oldest supported Zig
//!   .dependencies         other packages, each with `.url` + `.hash`
//!                         (written by `zig fetch --save <url>`), or a local
//!                         `.path`; `.lazy = true` fetches it only when used
//!   .paths                the files that belong to the package
//!
//! Using a dependency in build.zig looks like this:
//!
//!     const dep = b.dependency("some_lib", .{ .target = target, .optimize = optimize });
//!     module.addImport("some_lib", dep.module("some_lib"));
//!
//! Build options as code
//! ---------------------
//! `b.addOptions()` creates a generated Zig file of constants you choose
//! (`options.addOption(bool, "enable_logging", value)`), added to a module
//! with `module.addOptions("build_options", options)` and read with
//! `@import("build_options").enable_logging`. The tour does not use it, so
//! that every lesson also compiles alone with `zig test`.
//!
//! What a program can know about its build
//! ---------------------------------------
//! `@import("builtin")` is a module the compiler generates for every
//! compilation: the target, the optimize mode, whether this is a test build,
//! the Zig version... The code below prints it; try
//! `zig build run-lesson24_build_system -Doptimize=fast` or build with
//! `-Dtarget=x86_64-linux-gnu` and look at zig-out/bin.

const std = @import("std");
const builtin = @import("builtin");

pub fn main() void {
    std.debug.print("== This executable's build ==\n", .{});
    std.debug.print("zig version : {s}\n", .{builtin.zig_version_string});
    std.debug.print("optimize    : {t}\n", .{builtin.mode});
    std.debug.print("target      : {s}\n", .{describeTarget()});
    std.debug.print("libc linked : {}\n", .{builtin.link_libc});
    std.debug.print("single-threaded: {}, is_test: {}\n", .{ builtin.single_threaded, builtin.is_test });
    std.debug.print("safety checks on: {}\n", .{safetyChecked(builtin.mode)});

    std.debug.print("\n== Compile-time decisions from the target ==\n", .{});
    std.debug.print("this lesson's executable is called {s}\n", .{exeName("lesson24_build_system")});
    std.debug.print("pointer size: {d} bits, endianness: {t}\n", .{ @bitSizeOf(usize), builtin.cpu.arch.endian() });

    std.debug.print("\n== The steps build.zig declares for a lesson ==\n", .{});
    var buf: [4][64]u8 = undefined;
    for (stepNames(&buf, "lesson24_build_system")) |name| std.debug.print("  zig build {s}\n", .{name});
}

/// "x86_64-windows-gnu" style description of the compilation target.
fn describeTarget() []const u8 {
    return comptime @tagName(builtin.cpu.arch) ++ "-" ++ @tagName(builtin.os.tag) ++ "-" ++ @tagName(builtin.abi);
}

/// Debug and safe keep runtime safety checks; fast and small drop them.
fn safetyChecked(mode: std.builtin.OptimizeMode) bool {
    return switch (mode) {
        .debug, .safe => true,
        .fast, .small => false,
    };
}

/// The installed file name: Windows executables end in ".exe". Because
/// `builtin.os.tag` is comptime-known, the other branch is not even
/// compiled in.
fn exeName(comptime stem: []const u8) []const u8 {
    return if (builtin.os.tag == .windows) stem ++ ".exe" else stem;
}

/// The four step names build.zig creates for one lesson.
fn stepNames(buf: *[4][64]u8, stem: []const u8) [4][]const u8 {
    return .{
        std.fmt.bufPrint(&buf[0], "{s}", .{stem}) catch unreachable,
        std.fmt.bufPrint(&buf[1], "run-{s}", .{stem}) catch unreachable,
        std.fmt.bufPrint(&buf[2], "test-{s}", .{stem}) catch unreachable,
        std.fmt.bufPrint(&buf[3], "test", .{}) catch unreachable,
    };
}

// =====================================================================
// Tests
// =====================================================================

test "builtin describes the compilation" {
    try std.testing.expect(builtin.is_test);
    try std.testing.expect(describeTarget().len > 5);
    try std.testing.expectEqualStrings("0.17.0", builtin.zig_version_string[0..6]);
    try std.testing.expect(builtin.zig_version.minor == 17);
}

test "optimize modes" {
    try std.testing.expect(safetyChecked(.debug));
    try std.testing.expect(safetyChecked(.safe));
    try std.testing.expect(!safetyChecked(.fast));
    try std.testing.expect(!safetyChecked(.small));
}

test "step names" {
    var buf: [4][64]u8 = undefined;
    const names = stepNames(&buf, "lesson05_functions");
    try std.testing.expectEqualStrings("run-lesson05_functions", names[1]);
    try std.testing.expectEqualStrings("test-lesson05_functions", names[2]);
}

test "exe name follows the target" {
    const name = exeName("x");
    if (builtin.os.tag == .windows) {
        try std.testing.expectEqualStrings("x.exe", name);
    } else {
        try std.testing.expectEqualStrings("x", name);
    }
}

// =====================================================================
// Exercises
// =====================================================================

pub const Triple = struct {
    arch: []const u8,
    os: []const u8,
    abi: ?[]const u8,
};

/// Exercise 1.
/// TODO: split a target triple like "x86_64-linux-gnu" or "aarch64-macos"
/// at '-' into arch, os and an optional abi. Return error.InvalidTriple
/// when there are fewer than 2 or more than 3 parts, or a part is empty.
/// Hint: `std.mem.splitScalar(u8, s, '-')` and call `next()` up to 4 times.
pub fn parseTriple(s: []const u8) error{ Todo, InvalidTriple }!Triple {
    _ = s;
    return error.Todo;
}

/// Exercise 2.
/// TODO: parse the value of a `-Doptimize=` option into an OptimizeMode:
/// "debug", "safe", "fast", "small". Return error.UnknownMode otherwise.
/// Hint: `std.meta.stringToEnum(std.builtin.OptimizeMode, s)` returns null
/// for an unknown name; or compare with std.mem.eql.
pub fn parseOptimize(s: []const u8) error{ Todo, UnknownMode }!std.builtin.OptimizeMode {
    _ = s;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return the path where `zig build` installs an executable named
/// `stem` for the given OS, written into `buf`: "zig-out/bin/<stem>" plus
/// ".exe" when `os` is .windows.
/// Hint: `std.fmt.bufPrint(buf, "zig-out/bin/{s}{s}", .{ stem, suffix })`.
pub fn installPath(buf: []u8, stem: []const u8, os: std.Target.Os.Tag) error{ Todo, NoSpaceLeft }![]const u8 {
    _ = buf;
    _ = stem;
    _ = os;
    return error.Todo;
}

test "exercise 1: parseTriple" {
    const t = parseTriple("x86_64-linux-gnu") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqualStrings("x86_64", t.arch);
    try std.testing.expectEqualStrings("linux", t.os);
    try std.testing.expectEqualStrings("gnu", t.abi.?);
    const m = try parseTriple("aarch64-macos");
    try std.testing.expectEqualStrings("macos", m.os);
    try std.testing.expect(m.abi == null);
    try std.testing.expectError(error.InvalidTriple, parseTriple("wasm32"));
    try std.testing.expectError(error.InvalidTriple, parseTriple("a-b-c-d"));
    try std.testing.expectError(error.InvalidTriple, parseTriple("x86_64--gnu"));
}

test "exercise 2: parseOptimize" {
    const got = parseOptimize("fast") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqual(std.builtin.OptimizeMode.fast, got);
    try std.testing.expectEqual(std.builtin.OptimizeMode.debug, try parseOptimize("debug"));
    try std.testing.expectError(error.UnknownMode, parseOptimize("ReleaseFast"));
}

test "exercise 3: installPath" {
    var buf: [64]u8 = undefined;
    const got = installPath(&buf, "lesson01_hello", .windows) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqualStrings("zig-out/bin/lesson01_hello.exe", got);
    try std.testing.expectEqualStrings("zig-out/bin/tool", try installPath(&buf, "tool", .linux));
    var tiny: [4]u8 = undefined;
    try std.testing.expectError(error.NoSpaceLeft, installPath(&tiny, "tool", .linux));
}
