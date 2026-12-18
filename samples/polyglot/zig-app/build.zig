//! Made by Final Forge.  `zig build` builds the program into zig-out/bin
//! (F9 in Final Forge builds and runs it); `zig build check` checks it
//! (zls runs that on save); `zig build selftest` runs it headless.
//!
//! Besides CCL, the program uses rustkit (../rustkit), a Rust library:
//! `cargo build` makes it first, Zig translates its C header (which
//! cbindgen wrote) into the module `rustkit_h`, and the program links it as
//! a shared library.  Outside Final Forge, `-Dccl=<folder>` names a CCL
//! runtime (lib/ with libccl.a, zig/ with the binding).

const std = @import("std");
const builtin = @import("builtin");

// rust-studio: the CCL runtime Final Forge builds for this project (its Zig binding and C ABI library)
const ccl_runtime = "";
// rust-studio: end

pub fn build(b: *std.Build) void {
    // Windows: MinGW's ABI (Zig brings its own libc, no Visual Studio is needed); the program
    // calls CCL in ccl.dll, which is copied beside it.
    const target = b.standardTargetOptions(.{ .default_target = if (builtin.os.tag == .windows) .{ .abi = .gnu } else .{} });
    const optimize = b.standardOptimizeOption(.{});
    const runtime = b.option([]const u8, "ccl", "the CCL runtime folder") orelse ccl_runtime;

    const ccl = b.createModule(.{
        .root_source_file = .{ .cwd_relative = b.pathJoin(&.{ runtime, "zig", "ccl.zig" }) },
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
    // CCL: statically linked where there is a static library (Linux, macOS), as ccl.dll on Windows.
    const windows = target.result.os.tag == .windows;
    if (windows) {
        exe_mod.addLibraryPath(.{ .cwd_relative = b.pathJoin(&.{ runtime, "lib", "dll" }) });
        exe_mod.linkSystemLibrary("ccl", .{});
        b.getInstallStep().dependOn(&b.addInstallBinFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, "lib", "dll", "ccl.dll" }) }, "ccl.dll").step);
    } else {
        exe_mod.addObjectFile(.{ .cwd_relative = b.pathJoin(&.{ runtime, "lib", "libccl.a" }) });
    }
    const usual = if (windows) "" else "dl gcc_s util rt pthread m";
    const libs = b.option([]const u8, "ccl-libs", "the system libraries the CCL library needs (Final Forge passes what rustc said)") orelse usual;
    var it = std.mem.tokenizeAny(u8, libs, " \t\r\n");
    while (it.next()) |l| exe_mod.linkSystemLibrary(l, .{});

    // rustkit: cargo builds it (and writes include/rustkit.h) ...
    const cargo = b.addSystemCommand(&.{ "cargo", "build", "--release", "--manifest-path" });
    cargo.addFileArg(b.path("../rustkit/Cargo.toml"));
    // ... Zig translates the header into a module ...
    const header = b.addTranslateC(.{
        .root_source_file = b.path("../rustkit/include/rustkit.h"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    header.step.dependOn(&cargo.step);
    exe_mod.addImport("rustkit_h", header.createModule());
    // ... and the program links the shared library where cargo put it
    // (CARGO_TARGET_DIR, or ../rustkit/target), found again at run time
    // through the rpath.  On Windows rustkit.dll goes beside the program.
    const rustkit_dir: []const u8 = if (b.option([]const u8, "rustkit-lib", "the folder of the rustkit library")) |dir|
        dir
    else if (b.graph.environ_map.get("CARGO_TARGET_DIR")) |dir|
        b.pathJoin(&.{ dir, "release" })
    else
        "../rustkit/target/release";
    const rustkit_lib: std.Build.LazyPath = .{ .cwd_relative = rustkit_dir };
    exe_mod.addLibraryPath(rustkit_lib);
    if (windows) {
        exe_mod.addObjectFile(rustkit_lib.path(b, "rustkit.dll.lib"));
    } else {
        exe_mod.linkSystemLibrary("rustkit", .{ .preferred_link_mode = .dynamic });
        exe_mod.addRPath(rustkit_lib);
    }

    const exe = b.addExecutable(.{ .name = "zig_app", .root_module = exe_mod });
    exe.step.dependOn(&cargo.step);
    if (windows) exe.subsystem = .windows;
    // The C runtime starts it through main (a windowed program would look for WinMain).
    if (windows) exe.entry = .{ .symbol_name = "mainCRTStartup" };
    b.installArtifact(exe);
    // Windows: rustkit.dll beside the program (ccl.dll was installed above).
    if (windows) b.getInstallStep().dependOn(&b.addInstallBinFile(rustkit_lib.path(b, "rustkit.dll"), "rustkit.dll").step);

    const run = b.addRunArtifact(exe);
    run.step.dependOn(b.getInstallStep());
    b.step("run", "Run the program").dependOn(&run.step);

    const selftest = b.addRunArtifact(exe);
    selftest.setEnvironmentVariable("CCL_TEST_WIDGETSET", "nogui");
    // Run from the build cache, on Windows the program finds its DLLs through the path.
    if (windows) selftest.setEnvironmentVariable("PATH", b.fmt("{s};{s};{s}", .{ b.pathJoin(&.{ runtime, "lib", "dll" }), b.pathResolve(&.{rustkit_dir}), b.graph.environ_map.get("PATH") orelse "" }));
    b.step("selftest", "Run the program headless: its checks").dependOn(&selftest.step);

    // `zig build check`: compile errors without linking (zls runs it on save).
    const check = b.addExecutable(.{ .name = "zig_app", .root_module = exe_mod });
    b.step("check", "Check for compile errors").dependOn(&check.step);
}
