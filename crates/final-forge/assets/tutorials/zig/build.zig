//! The build script of the Zig Tour (written for Zig 0.17.0).
//!
//! `zig build` runs the `build` function below. It does not compile anything
//! by itself: it *declares* a graph of steps (compile this, install that, run
//! those tests) and the build runner then executes the steps you ask for, in
//! parallel and with caching. Lesson 24 walks through this file line by line.
//!
//! Every lesson in `lessons/` is its own little program. For a lesson whose
//! file is `lessons/lesson05_functions.zig` this script declares:
//!
//!   zig build                          builds every lesson into zig-out/bin
//!   zig build lesson05_functions       builds (installs) only that lesson
//!   zig build run-lesson05_functions   builds and runs it
//!   zig build test-lesson05_functions  runs that lesson's tests
//!   zig build test                     runs the tests of every lesson
//!
//! Final Forge uses exactly these names: F9 runs `zig build <lesson>` and then
//! starts `zig-out/bin/<lesson>`, Check Lesson runs `zig build test-<lesson>`,
//! and the Test Explorer runs `zig build test --summary all`.
//!
//! Try `zig build --help` to see every step and option listed.

const std = @import("std");

/// One entry per lesson. `name` is the file stem: the file is
/// `lessons/<name>.zig`, the executable and the step are called `<name>`.
const Lesson = struct {
    name: []const u8,
    /// The C interop lesson needs libc, a C source file and a translated C
    /// header; every other lesson is pure Zig.
    uses_c: bool = false,
};

/// The lessons, in order. Keep this list in sync with tour.toml.
const lessons = [_]Lesson{
    .{ .name = "lesson01_hello" },
    .{ .name = "lesson02_values" },
    .{ .name = "lesson03_numbers" },
    .{ .name = "lesson04_control_flow" },
    .{ .name = "lesson05_functions" },
    .{ .name = "lesson06_arrays_slices" },
    .{ .name = "lesson07_pointers" },
    .{ .name = "lesson08_strings" },
    .{ .name = "lesson09_structs" },
    .{ .name = "lesson10_enums_unions" },
    .{ .name = "lesson11_optionals" },
    .{ .name = "lesson12_errors" },
    .{ .name = "lesson13_defer" },
    .{ .name = "lesson14_comptime" },
    .{ .name = "lesson15_allocators" },
    .{ .name = "lesson16_containers" },
    .{ .name = "lesson17_packed_extern" },
    .{ .name = "lesson18_builtins" },
    .{ .name = "lesson19_vectors" },
    .{ .name = "lesson20_c_interop", .uses_c = true },
    .{ .name = "lesson21_threads" },
    .{ .name = "lesson22_io_async" },
    .{ .name = "lesson23_testing" },
    .{ .name = "lesson24_build_system" },
    .{ .name = "lesson25_capstone" },
};

pub fn build(b: *std.Build) void {
    // Standard options every Zig project offers:
    //   -Dtarget=x86_64-linux-gnu   cross-compile for another system
    //   -Doptimize=fast             debug (default), safe, fast, small
    //   --release[=fast|safe|small]  shorthand for an optimized build
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});

    // A custom option: `zig build test -Dtest-filter=sum` only runs the tests
    // whose name contains "sum" (lesson 23 explains test filters).
    const test_filters = b.option(
        []const []const u8,
        "test-filter",
        "Only run the tests whose name contains this text (can be repeated)",
    ) orelse &.{};

    // `zig build test` depends on the test run of every lesson.
    const test_all = b.step("test", "Run the tests of every lesson");

    for (lessons) |lesson| {
        // A module is a set of Zig source files plus the settings used to
        // compile them (target, optimize mode, imports, C sources...).
        const module = b.createModule(.{
            .root_source_file = b.path(b.fmt("lessons/{s}.zig", .{lesson.name})),
            .target = target,
            .optimize = optimize,
            // `true` links libc; `null` means "only if something needs it".
            .link_libc = if (lesson.uses_c) true else null,
        });
        if (lesson.uses_c) addCInterop(b, module, target, optimize);

        // The executable, installed by the default step (plain `zig build`).
        const exe = b.addExecutable(.{ .name = lesson.name, .root_module = module });
        b.installArtifact(exe);

        // `zig build <lesson>`: install only this executable.
        const install_one = b.addInstallArtifact(exe, .{});
        const build_step = b.step(lesson.name, b.fmt("Build {s} into zig-out/bin", .{lesson.name}));
        build_step.dependOn(&install_one.step);

        // `zig build run-<lesson>`: build it, then run it.
        const run = b.addRunArtifact(exe);
        run.step.dependOn(&install_one.step);
        run.addPassthruArgs(); // `zig build run-x -- a b` passes a b to the program
        const run_step = b.step(b.fmt("run-{s}", .{lesson.name}), b.fmt("Build and run {s}", .{lesson.name}));
        run_step.dependOn(&run.step);

        // `zig build test-<lesson>`: compile the lesson's test blocks into a
        // test executable and run it. The test binary shares the module (and
        // so the C sources) with the executable.
        const tests = b.addTest(.{
            .name = lesson.name,
            .root_module = module,
            .filters = test_filters,
        });
        const run_tests = b.addRunArtifact(tests);
        const test_step = b.step(b.fmt("test-{s}", .{lesson.name}), b.fmt("Run the tests of {s}", .{lesson.name}));
        test_step.dependOn(&run_tests.step);
        test_all.dependOn(&run_tests.step);
    }
}

/// Lesson 20 talks to C. Zig 0.17 has no `@cImport` builtin any more: a C
/// header is translated to Zig by a build step (the same engine as the
/// `zig translate-c` command) and the result becomes a module that the lesson
/// imports with `@import("greet_c")`. The C implementation file is compiled by
/// Zig's bundled C compiler and linked into the same executable.
fn addCInterop(
    b: *std.Build,
    module: *std.Build.Module,
    target: std.Build.ResolvedTarget,
    optimize: std.builtin.Optimize,
) void {
    const translated = b.addTranslateC(.{
        .root_source_file = b.path("c/greet.h"),
        .target = target,
        .optimize = optimize,
    });
    module.addImport("greet_c", translated.createModule());
    module.addIncludePath(b.path("c"));
    module.addCSourceFile(.{ .file = b.path("c/greet.c"), .flags = &.{"-std=c99"} });
}
