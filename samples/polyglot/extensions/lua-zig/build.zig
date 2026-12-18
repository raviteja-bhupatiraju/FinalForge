//! `zig build` makes the Lua module zig-out/lib/lua_zig.so (lua_zig.dll on
//! Windows), for Lua 5.4 and 5.5 alike; `zig build test` runs
//! tests/test.lua against it with each of them that is installed
//! (-Dlua=<interpreter> chooses one).

const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const windows = target.result.os.tag == .windows;

    const mod = b.createModule(.{
        .root_source_file = b.path("src/root.zig"),
        .target = target,
        .optimize = optimize,
    });
    // Windows resolves a DLL's functions when it is linked: Lua's import
    // library (-Dlua-lib=C:/lua/lua54.lib, or lua55.lib), which ties the
    // DLL to that Lua.  Elsewhere they are left to the interpreter that
    // loads the module.
    if (b.option([]const u8, "lua-lib", "Lua's library to link (Windows: lua54.lib or lua55.lib)")) |lib|
        mod.addObjectFile(.{ .cwd_relative = lib });

    const lib = b.addLibrary(.{ .linkage = .dynamic, .name = "lua_zig", .root_module = mod });
    lib.linker_allow_shlib_undefined = true;
    // Lua looks for `lua_zig.so` (`lua_zig.dll`), not liblua_zig.so.
    const ext = if (windows) ".dll" else ".so";
    const install = b.addInstallFileWithDir(lib.getEmittedBin(), .lib, b.fmt("lua_zig{s}", .{ext}));
    b.getInstallStep().dependOn(&install.step);

    // `zig build test`: the Lua tests, run in a folder that holds the module
    // under the name Lua looks for (LUA_CPATH=./?.so), with each Lua found:
    // 5.5 and 5.4 (by their versioned names), else `lua`.
    const folder = b.addWriteFiles();
    _ = folder.addCopyFile(lib.getEmittedBin(), b.fmt("lua_zig{s}", .{ext}));
    const test_step = b.step("test", "Run the Lua tests (with every Lua 5.4 and 5.5 found)");
    var luas: [2][]const u8 = undefined;
    var count: usize = 0;
    if (b.option([]const u8, "lua", "the Lua interpreter (5.4 or 5.5) to test with")) |lua| {
        luas[0] = lua;
        count = 1;
    } else {
        for ([_][]const []const u8{ &.{ "lua5.5", "lua55" }, &.{ "lua5.4", "lua54" } }) |names| {
            if (b.findProgram(.{ .names = names })) |lua| {
                luas[count] = lua;
                count += 1;
            }
        }
        if (count == 0) {
            luas[0] = b.findProgram(.{ .names = &.{"lua"} }) orelse "lua";
            count = 1;
        }
    }
    for (luas[0..count]) |lua| {
        const run = b.addSystemCommand(&.{lua});
        run.addFileArg(b.path("tests/test.lua"));
        run.setCwd(folder.getDirectory());
        run.setEnvironmentVariable("LUA_CPATH", b.fmt("./?{s};;", .{ext}));
        test_step.dependOn(&run.step);
    }
}
