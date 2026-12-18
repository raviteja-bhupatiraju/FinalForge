//! `zig build` makes the shared library (zig-out/lib/libshared_zig.so; on Windows
//! zig-out/bin/shared_zig.dll with the import library zig-out/lib/shared_zig.lib) and
//! copies include/shared_zig.h to zig-out/include.  `zig build test` runs the
//! Zig tests in src/root.zig and tests/abi.c, a C program linked against
//! the library.  Cross-build: `zig build -Dtarget=x86_64-windows-gnu`.

const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});

    // libc: the library allocates its strings and handles with malloc.
    const mod = b.createModule(.{
        .root_source_file = b.path("src/root.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    const lib = b.addLibrary(.{ .name = "shared_zig", .linkage = .dynamic, .root_module = mod });
    b.installArtifact(lib);
    b.getInstallStep().dependOn(&b.addInstallFile(b.path("include/shared_zig.h"), "include/shared_zig.h").step);

    const test_step = b.step("test", "Run the Zig tests and the C ABI test");
    test_step.dependOn(&b.addRunArtifact(b.addTest(.{ .root_module = mod })).step);

    // tests/abi.c calls the exported functions through the header.
    const abi = b.addExecutable(.{
        .name = "abi",
        .root_module = b.createModule(.{ .target = target, .optimize = optimize, .link_libc = true }),
    });
    abi.root_module.addCSourceFile(.{ .file = b.path("tests/abi.c"), .flags = &.{"-std=c11"} });
    abi.root_module.addIncludePath(b.path("include"));
    abi.root_module.linkLibrary(lib);
    test_step.dependOn(&b.addRunArtifact(abi).step);
}
