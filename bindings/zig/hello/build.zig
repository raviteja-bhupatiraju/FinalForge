//! zig build -Doptimize=ReleaseSmall -Dccl-lib=$HOME/ccl-target/release
//! CCL_SELFTEST=1 zig build run

const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const ccl_lib = b.option([]const u8, "ccl-lib", "directory of libccl.a") orelse "../../../target/release";

    // The binding: ccl.zig + the generated classes.
    const ccl = b.createModule(.{
        .root_source_file = b.path("../ccl/ccl.zig"),
        .target = target,
        .optimize = optimize,
    });

    // hello (Form, Edit, Button, Label, ListBox) and tour (methods,
    // typed event arguments, a paint handler).
    var hello_mod: ?*std.Build.Module = null;
    for ([_][]const u8{ "hello", "tour" }) |name| {
        const exe_mod = b.createModule(.{
            .root_source_file = b.path(b.fmt("src/{s}.zig", .{if (std.mem.eql(u8, name, "hello")) "main" else name})),
            .target = target,
            .optimize = optimize,
            .link_libc = true,
        });
        exe_mod.addImport("ccl", ccl);
        // CCL, statically: the Rust staticlib and what it needs from the system
        // (rustc --print native-static-libs).  GTK is loaded at run time.
        const lib_name = if (target.result.os.tag == .windows) "ccl.lib" else "libccl.a";
        exe_mod.addObjectFile(.{ .cwd_relative = b.pathJoin(&.{ ccl_lib, lib_name }) });
        if (target.result.os.tag == .windows) {
            for ([_][]const u8{ "kernel32", "user32", "gdi32", "comctl32", "comdlg32", "shell32", "ole32", "uuid", "msimg32", "winspool", "ws2_32", "userenv", "bcrypt", "ntdll", "advapi32", "dbghelp" }) |l|
                exe_mod.linkSystemLibrary(l, .{});
        } else {
            for ([_][]const u8{ "dl", "gcc_s", "util", "rt", "pthread", "m" }) |l|
                exe_mod.linkSystemLibrary(l, .{});
        }
        const exe = b.addExecutable(.{ .name = name, .root_module = exe_mod });
        b.installArtifact(exe);
        const run = b.addRunArtifact(exe);
        b.step(b.fmt("run-{s}", .{name}), b.fmt("Run {s}", .{name})).dependOn(&run.step);
        if (hello_mod == null) {
            hello_mod = exe_mod;
            b.step("run", "Run hello").dependOn(&run.step);
        }
    }
    const exe_mod = hello_mod.?;

    // `zig build check`: semantic analysis without linking; zls runs it on
    // save (enable_build_on_save) to report type errors.
    const check_exe = b.addExecutable(.{ .name = "hello-check", .root_module = exe_mod });
    b.step("check", "Check for compile errors").dependOn(&check_exe.step);
}
