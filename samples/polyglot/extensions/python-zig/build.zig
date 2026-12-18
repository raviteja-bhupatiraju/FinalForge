//! `zig build` makes the Python module zig-out/lib/python_zig.so (python_zig.pyd on
//! Windows); `zig build test` builds it and runs tests/ with pytest.
//!
//! Options: -Dpython=<interpreter> (python3; python on Windows) runs the
//! tests; on Windows it also finds python3.lib in that Python's `libs`
//! folder (-Dpython-libs=<folder of python3.lib> says where otherwise).

const std = @import("std");
const builtin = @import("builtin");

pub fn build(b: *std.Build) void {
    // Windows: the MSVC ABI, which python.org's Python is built with.
    const target = b.standardTargetOptions(.{ .default_target = if (builtin.os.tag == .windows) .{ .abi = .msvc } else .{} });
    const optimize = b.standardOptimizeOption(.{});
    const windows = target.result.os.tag == .windows;
    const python = b.option([]const u8, "python", "the Python that runs the tests") orelse (if (windows) "python" else "python3");

    const mod = b.createModule(.{
        .root_source_file = b.path("src/python_zig.zig"),
        .target = target,
        .optimize = optimize,
    });
    if (windows) {
        // python3.lib: the stable ABI's functions, from python3.dll.
        if (b.option([]const u8, "python-libs", "the folder of python3.lib (Windows)")) |libs|
            mod.addLibraryPath(.{ .cwd_relative = libs })
        else {
            // The `libs` folder of the Python that runs the tests.
            const prefix = std.mem.trim(u8, b.run(&.{ python, "-c", "import sys; print(sys.base_prefix)" }), &std.ascii.whitespace);
            mod.addLibraryPath(.{ .cwd_relative = b.pathJoin(&.{ prefix, "libs" }) });
        }
        mod.linkSystemLibrary("python3", .{});
    }
    const lib = b.addLibrary(.{ .name = "python_zig", .linkage = .dynamic, .root_module = mod });
    // Elsewhere the CPython functions are not linked: they are found in
    // the interpreter that loads the module.
    lib.linker_allow_shlib_undefined = true;

    // Installed under the name `import python_zig` looks for.
    const install = b.addInstallFileWithDir(lib.getEmittedBin(), .lib, if (windows) "python_zig.pyd" else "python_zig.so");
    b.getInstallStep().dependOn(&install.step);

    // `zig build test`: pytest, with the module (copied under its import
    // name into a folder of the build cache) on Python's path.
    const staged = b.addWriteFiles();
    _ = staged.addCopyFile(lib.getEmittedBin(), if (windows) "python_zig.pyd" else "python_zig.so");
    // (The folder is an argument of a small script: pytest's own `pythonpath` option
    // would split a Windows path at its backslashes.)
    const pytest = b.addSystemCommand(&.{ python, "-c", "import sys, pytest; sys.path.insert(0, sys.argv[1]); sys.exit(pytest.main(['tests', '-p', 'no:cacheprovider']))" });
    pytest.addDirectoryArg(staged.getDirectory());
    pytest.has_side_effects = true;
    b.step("test", "Build the module and run its pytest tests").dependOn(&pytest.step);
}
