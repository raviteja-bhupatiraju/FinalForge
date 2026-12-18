//! A Lua module written in Zig: `local m = require("lua_zig")`.
//! tests/test.lua tests it (`zig build test`).
//!
//! Lua finds `lua_zig.so` on package.cpath and calls its `luaopen_lua_zig`, which
//! returns the module's table.  Every function Lua calls is a C function
//! `fn (L) c_int`: it reads its arguments from the Lua stack (1 is the
//! first), pushes its results and returns how many it pushed.
//!
//! Errors: `lua_error` and `luaL_check*` do not return, they longjmp back
//! into Lua (to the `pcall` that catches it).  Zig code in between is
//! skipped, `defer` and `errdefer` included, so a function raises only
//! when it holds nothing that needs cleaning up: here nothing is
//! allocated outside Lua.

const std = @import("std");

// ---- Lua's C API (lua.h, lauxlib.h): the part this module uses --------------
// Declared here, not linked: the interpreter that loads the module has
// these functions (on Windows the module links lua54.lib or lua55.lib, see
// build.zig).  Lua 5.4 and 5.5 declare all of them alike, so one build
// serves both; luaopen checks which one loaded it.

const State = opaque {};
const CFunction = *const fn (?*State) callconv(.c) c_int;
/// A name and a function, for luaL_setfuncs; a null entry ends the list.
const Reg = extern struct { name: ?[*:0]const u8, func: ?CFunction };

const LUA_TTABLE = 5;
/// LUAL_NUMSIZES: sizeof(lua_Integer) * 16 + sizeof(lua_Number).
const NUMSIZES = @sizeOf(i64) * 16 + @sizeOf(f64);

extern fn lua_version(L: ?*State) f64;
extern fn lua_settop(L: ?*State, idx: c_int) void;
extern fn lua_tolstring(L: ?*State, idx: c_int, len: ?*usize) ?[*]const u8;
extern fn lua_tonumberx(L: ?*State, idx: c_int, isnum: ?*c_int) f64;
extern fn lua_rawlen(L: ?*State, idx: c_int) u64;
extern fn lua_rawgeti(L: ?*State, idx: c_int, n: i64) c_int;
extern fn lua_pushinteger(L: ?*State, n: i64) void;
extern fn lua_pushnumber(L: ?*State, n: f64) void;
extern fn lua_pushlstring(L: ?*State, s: [*]const u8, len: usize) ?[*]const u8;
extern fn lua_createtable(L: ?*State, narr: c_int, nrec: c_int) void;
extern fn lua_setfield(L: ?*State, idx: c_int, k: [*:0]const u8) void;
extern fn lua_newuserdatauv(L: ?*State, size: usize, nuvalue: c_int) ?*anyopaque;
extern fn lua_error(L: ?*State) c_int;
extern fn luaL_checkversion_(L: ?*State, ver: f64, sz: usize) void;
extern fn luaL_checklstring(L: ?*State, arg: c_int, len: ?*usize) [*]const u8;
extern fn luaL_checktype(L: ?*State, arg: c_int, t: c_int) void;
extern fn luaL_optinteger(L: ?*State, arg: c_int, def: i64) i64;
extern fn luaL_checkudata(L: ?*State, arg: c_int, tname: [*:0]const u8) ?*anyopaque;
extern fn luaL_newmetatable(L: ?*State, tname: [*:0]const u8) c_int;
extern fn luaL_setmetatable(L: ?*State, tname: [*:0]const u8) void;
extern fn luaL_setfuncs(L: ?*State, l: [*]const Reg, nup: c_int) void;

/// Raises a Lua error with `msg` (copied onto the Lua stack first, so a
/// message in a stack buffer is fine).  Does not return.
fn raise(L: ?*State, msg: []const u8) noreturn {
    _ = lua_pushlstring(L, msg.ptr, msg.len);
    _ = lua_error(L);
    unreachable;
}

/// A string argument as a Zig slice: Lua's own bytes, nothing copied (valid
/// while the string is on the stack, that is during the call).
fn checkString(L: ?*State, arg: c_int) []const u8 {
    var len: usize = 0;
    const ptr = luaL_checklstring(L, arg, &len);
    return ptr[0..len];
}

// ---- the module's functions --------------------------------------------------

/// `word_count(text)`: how many words (separated by white space).
fn wordCount(L: ?*State) callconv(.c) c_int {
    var words = std.mem.tokenizeAny(u8, checkString(L, 1), " \t\r\n\x0b\x0c");
    var n: i64 = 0;
    while (words.next()) |_| n += 1;
    lua_pushinteger(L, n);
    return 1;
}

/// `checksum(s)`: the FNV-1a hash (32 bits) of the string's bytes.
fn checksum(L: ?*State) callconv(.c) c_int {
    var h: u32 = 0x811c9dc5;
    for (checkString(L, 1)) |b| h = (h ^ b) *% 0x01000193;
    lua_pushinteger(L, h);
    return 1;
}

/// `stats(t)`: a table of count, mean, min and max of the numbers of `t`;
/// an error when it is empty or holds something that is not a number.
fn stats(L: ?*State) callconv(.c) c_int {
    luaL_checktype(L, 1, LUA_TTABLE);
    const n = lua_rawlen(L, 1);
    if (n == 0) raise(L, "stats of an empty table");
    var sum: f64 = 0;
    var min = std.math.inf(f64);
    var max = -std.math.inf(f64);
    var i: i64 = 1;
    while (i <= n) : (i += 1) {
        _ = lua_rawgeti(L, 1, i); // pushes t[i]
        var isnum: c_int = 0;
        const x = lua_tonumberx(L, -1, &isnum);
        lua_settop(L, -2); // pops it
        if (isnum == 0) {
            var buf: [64]u8 = undefined;
            raise(L, std.fmt.bufPrint(&buf, "stats: element {d} is not a number", .{i}) catch "stats: not a number");
        }
        sum += x;
        min = @min(min, x);
        max = @max(max, x);
    }
    lua_createtable(L, 0, 4);
    lua_pushinteger(L, @intCast(n));
    lua_setfield(L, -2, "count");
    lua_pushnumber(L, sum / @as(f64, @floatFromInt(n)));
    lua_setfield(L, -2, "mean");
    lua_pushnumber(L, min);
    lua_setfield(L, -2, "min");
    lua_pushnumber(L, max);
    lua_setfield(L, -2, "max");
    return 1;
}

// ---- Counter: an object ------------------------------------------------------

/// A counter, kept in a full userdata: a block of memory Lua allocates and
/// collects.  It holds no pointers, so it needs no `__gc`; one that owned
/// native memory would free it in `__gc`.
const Counter = extern struct { value: i64, start: i64, step: i64 };

/// The metatable's name in the registry: `luaL_checkudata` checks that an
/// argument is one of ours, not any userdata.
const counter_meta = "lua_zig.Counter";

/// `Counter(start, step)` (0 and 1 when left out); an error when step is 0.
fn newCounter(L: ?*State) callconv(.c) c_int {
    const start = luaL_optinteger(L, 1, 0);
    const step = luaL_optinteger(L, 2, 1);
    if (step == 0) raise(L, "step must not be 0");
    const c: *Counter = @ptrCast(@alignCast(lua_newuserdatauv(L, @sizeOf(Counter), 0).?));
    c.* = .{ .value = start, .start = start, .step = step };
    luaL_setmetatable(L, counter_meta);
    return 1;
}

/// The counter a method is called on (`c:increment()` passes `c` first).
fn self(L: ?*State) *Counter {
    return @ptrCast(@alignCast(luaL_checkudata(L, 1, counter_meta).?));
}

/// `c:increment()`: adds the step; the new value.
fn increment(L: ?*State) callconv(.c) c_int {
    const c = self(L);
    c.value += c.step;
    lua_pushinteger(L, c.value);
    return 1;
}

/// `c:reset()`: back to the start value.
fn reset(L: ?*State) callconv(.c) c_int {
    const c = self(L);
    c.value = c.start;
    return 0;
}

/// `c:value()`: the current value.
fn value(L: ?*State) callconv(.c) c_int {
    lua_pushinteger(L, self(L).value);
    return 1;
}

/// `tostring(c)`.
fn toString(L: ?*State) callconv(.c) c_int {
    const c = self(L);
    var buf: [80]u8 = undefined;
    const s = std.fmt.bufPrint(&buf, "Counter(value={d}, step={d})", .{ c.value, c.step }) catch "Counter";
    _ = lua_pushlstring(L, s.ptr, s.len);
    return 1;
}

const functions = [_]Reg{
    .{ .name = "word_count", .func = wordCount },
    .{ .name = "checksum", .func = checksum },
    .{ .name = "stats", .func = stats },
    .{ .name = "Counter", .func = newCounter },
    .{ .name = null, .func = null },
};
const methods = [_]Reg{
    .{ .name = "increment", .func = increment },
    .{ .name = "reset", .func = reset },
    .{ .name = "value", .func = value },
    .{ .name = null, .func = null },
};

/// What `require("lua_zig")` calls: makes Counter's metatable and returns the
/// module's table.
export fn luaopen_lua_zig(L: ?*State) c_int {
    // Lua 5.4 or 5.5 (the C API this module uses is the same in both);
    // another Lua is refused with a clear error, not a crash.
    const version = lua_version(L);
    if (version < 504 or version > 505) {
        var buf: [80]u8 = undefined;
        raise(L, std.fmt.bufPrint(&buf, "lua_zig needs Lua 5.4 or 5.5, not {d}", .{version / 100}) catch "lua_zig needs Lua 5.4 or 5.5");
    }
    // The same numbers as this module's (64-bit integers, doubles), and one
    // Lua in the process.
    luaL_checkversion_(L, version, NUMSIZES);
    // The metatable: `__index` is the table of methods, `__tostring`.
    _ = luaL_newmetatable(L, counter_meta);
    lua_createtable(L, 0, methods.len - 1);
    luaL_setfuncs(L, &methods, 0);
    lua_setfield(L, -2, "__index");
    const meta = [_]Reg{ .{ .name = "__tostring", .func = toString }, .{ .name = null, .func = null } };
    luaL_setfuncs(L, &meta, 0);
    lua_settop(L, -2); // pops the metatable (the registry keeps it)
    // The module.
    lua_createtable(L, 0, functions.len - 1);
    luaL_setfuncs(L, &functions, 0);
    return 1;
}
