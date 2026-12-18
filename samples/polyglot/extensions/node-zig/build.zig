//! node-zig: a Node.js addon in Zig.
//!
//!   zig build              the addon: zig-out/lib/node_zig.node (index.js loads it)
//!   zig build -Doptimize=ReleaseFast   the same, optimized and small
//!   zig build test         builds it, then its JavaScript tests (node --test)
//!   zig build unit         the Zig tests of the logic (no Node needed)
//!
//! Windows: Node-API's functions are in node.exe, so the addon links an import
//! library for it.  The build makes one from the functions src/napi.zig declares
//! (`zig dlltool`); `-Dnode-lib=C:/path/node.lib` uses Node's own instead
//! (https://nodejs.org/dist/<version>/win-x64/node.lib).

const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const node_lib = b.option([]const u8, "node-lib", "Windows: node.lib, the import library of node.exe");

    const mod = b.createModule(.{
        .root_source_file = b.path("src/addon.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    // A shared library whose napi_* symbols stay undefined: the node
    // process that loads it defines them.
    const lib = b.addLibrary(.{ .name = "node_zig", .linkage = .dynamic, .root_module = mod });
    lib.linker_allow_shlib_undefined = true;
    if (target.result.os.tag == .windows) {
        if (node_lib) |path| mod.addObjectFile(.{ .cwd_relative = path }) else mod.addObjectFile(nodeImportLibrary(b));
    }
    // Node loads a shared library named *.node.
    const install = b.addInstallFileWithDir(lib.getEmittedBin(), .lib, "node_zig.node");
    b.getInstallStep().dependOn(&install.step);

    const node_test = b.addSystemCommand(&.{ "node", "--test", "test/addon.test.mjs" });
    node_test.step.dependOn(b.getInstallStep());
    b.step("test", "Build the addon and run its JavaScript tests").dependOn(&node_test.step);

    // The logic alone (src/logic.zig knows nothing of Node).
    const unit = b.addTest(.{ .root_module = b.createModule(.{
        .root_source_file = b.path("src/logic.zig"),
        .target = target,
        .optimize = optimize,
    }) });
    b.step("unit", "Run the Zig tests of the logic").dependOn(&b.addRunArtifact(unit).step);
}

/// Windows: an import library for node.exe with the functions src/napi.zig declares
/// (`pub extern fn napi_...`), made by `zig dlltool` from a .def file the build writes.
fn nodeImportLibrary(b: *std.Build) std.Build.LazyPath {
    var def: std.ArrayList(u8) = .empty;
    def.appendSlice(b.allocator, "LIBRARY node.exe\nEXPORTS\n") catch @panic("OOM");
    var lines = std.mem.splitScalar(u8, @embedFile("src/napi.zig"), '\n');
    while (lines.next()) |line| {
        const rest = std.mem.trimStart(u8, line, " ");
        const prefix = "pub extern fn ";
        if (!std.mem.startsWith(u8, rest, prefix)) continue;
        const name = rest[prefix.len..][0 .. std.mem.indexOfScalar(u8, rest[prefix.len..], '(') orelse continue];
        def.print(b.allocator, "{s}\n", .{name}) catch @panic("OOM");
    }
    const def_file = b.addWriteFiles().add("node.def", def.items);
    const dlltool = b.addSystemCommand(&.{ b.graph.zig_exe, "dlltool", "-m", "i386:x86-64", "-d" });
    dlltool.addFileArg(def_file);
    dlltool.addArg("-l");
    return dlltool.addOutputFileArg("node.lib");
}
