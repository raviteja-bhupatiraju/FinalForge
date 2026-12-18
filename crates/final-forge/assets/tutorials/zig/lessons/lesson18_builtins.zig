//! Lesson 18: A tour of the builtins
//!
//! Functions whose names start with `@` are *builtins*: operations provided
//! by the compiler itself rather than written in Zig. You have met many
//! already (`@import`, `@as`, `@intCast`, `@typeInfo`...). They exist for
//! things a library cannot do (inspect types, embed files, query the source
//! location) and for operations that map directly onto CPU instructions
//! (count leading zeros, population count, fused multiply-add).
//!
//! Builtins are not imported; they are always available. Many of them infer
//! their result type from where the result goes ("result location"): in
//! `const x: u8 = @intCast(big);` the destination type `u8` tells `@intCast`
//! what to produce. That is why you often see `@as(T, @intCast(v))` when
//! there is no typed destination.
//!
//! This lesson groups the most useful ones:
//!
//!   math:        @min @max @abs @sqrt @divTrunc @divFloor @divCeil @divExact
//!                @mod @rem @mulAdd and the float functions @floor @ceil ...
//!   bits:        @clz @ctz @popCount @byteSwap @bitReverse @shlWithOverflow
//!   overflow:    @addWithOverflow @subWithOverflow @mulWithOverflow
//!   types:       @TypeOf @typeName @sizeOf @alignOf @This @typeInfo
//!   conversion:  @as @intCast @truncate @floatFromInt @intFromFloat
//!                @intFromBool @intFromEnum @enumFromInt @bitCast
//!   names:       @tagName @errorName @field
//!   source:      @src @embedFile @import @compileError @compileLog
//!
//! Division deserves a note. For signed integers the `/` and `%` operators
//! only work when both operands are comptime-known and positive, because
//! there are several reasonable answers for negative numbers. You pick one:
//!   @divTrunc(-7, 2) == -3   rounds toward zero (C behavior)
//!   @divFloor(-7, 2) == -4   rounds toward negative infinity
//!   @divCeil(-7, 2)  == -3   rounds toward positive infinity
//!   @rem(-7, 2) == -1        remainder with the sign of the dividend (C %)
//!   @mod(-7, 2) == 1         modulus, always >= 0 for a positive divisor

const std = @import("std");

pub fn main() void {
    std.debug.print("== Math ==\n", .{});
    std.debug.print("@min(3, 7, -1) = {d}, @max(2.5, 1.0) = {d}\n", .{ @min(3, 7, -1), @max(2.5, 1.0) });
    std.debug.print("@abs(-12) = {d}, @sqrt(2.0) = {d:.4}\n", .{ @abs(@as(i32, -12)), @sqrt(@as(f64, 2.0)) });
    const a: i32 = -7;
    const b: i32 = 2;
    std.debug.print("-7 / 2: divTrunc {d}, divFloor {d}, divCeil {d}\n", .{ @divTrunc(a, b), @divFloor(a, b), @divCeil(a, b) });
    std.debug.print("-7 % 2: rem {d}, mod {d}\n", .{ @rem(a, b), @mod(a, b) });
    std.debug.print("@divExact(12, 4) = {d} (asserts there is no remainder)\n", .{@divExact(@as(u32, 12), 4)});
    std.debug.print("@mulAdd(f32, 2, 3, 1) = {d} (2*3+1 with one rounding)\n", .{@mulAdd(f32, 2, 3, 1)});
    std.debug.print("@floor(2.7) = {d}, @ceil(2.2) = {d}, @round(2.5) = {d}, @trunc(-2.7) = {d}\n", .{ @floor(@as(f32, 2.7)), @ceil(@as(f32, 2.2)), @round(@as(f32, 2.5)), @trunc(@as(f32, -2.7)) });

    std.debug.print("\n== Bits ==\n", .{});
    const v: u16 = 0b0000_0001_0110_0000;
    std.debug.print("v = 0b{b:0>16}\n", .{v});
    std.debug.print("@clz = {d} (leading zeros), @ctz = {d} (trailing zeros), @popCount = {d} (ones)\n", .{ @clz(v), @ctz(v), @popCount(v) });
    std.debug.print("log2 of 1024 via clz: {d}\n", .{log2Floor(1024)});
    const shl = @shlWithOverflow(@as(u8, 0b1100_0000), 1);
    std.debug.print("@shlWithOverflow(0b11000000, 1) = .{{ 0b{b:0>8}, overflow bit {d} }}\n", .{ shl[0], shl[1] });
    const mul = @mulWithOverflow(@as(u8, 20), 13);
    std.debug.print("@mulWithOverflow(u8 20, 13) = .{{ {d}, {d} }}\n", .{ mul[0], mul[1] });

    std.debug.print("\n== Types and sizes ==\n", .{});
    const x = 1.5 * 2;
    std.debug.print("@TypeOf(1.5 * 2) = {s}\n", .{@typeName(@TypeOf(x))});
    std.debug.print("@sizeOf: u8 {d}, u64 {d}, usize {d}, []u8 {d}, ?*u8 {d}, Pair {d}\n", .{ @sizeOf(u8), @sizeOf(u64), @sizeOf(usize), @sizeOf([]u8), @sizeOf(?*u8), @sizeOf(Pair) });
    std.debug.print("@alignOf(u64) = {d}, Pair.describe() = {s}\n", .{ @alignOf(u64), Pair.describe() });

    std.debug.print("\n== Conversions ==\n", .{});
    std.debug.print("@intFromBool(true) = {d}, @intFromEnum(.green) = {d}, @enumFromInt(2) = {t}\n", .{ @intFromBool(true), @backingInt(Color.green), @as(Color, @fromBackingInt(@intCast(2))) });
    std.debug.print("@truncate(0x1234) to u8 = 0x{x}, @floatFromInt(7) = {d}, @intFromFloat(9.99) = {d}\n", .{ @as(u8, @truncate(@as(u16, 0x1234))), @as(f32, @floatFromInt(@as(i32, 7))), @as(i32, @intFromFloat(@as(f64, 9.99))) });
    std.debug.print("@bitCast(f32 1.0) = 0x{x}\n", .{@as(u32, @bitCast(@as(f32, 1.0)))});

    std.debug.print("\n== Names ==\n", .{});
    std.debug.print("@tagName(.blue) = {s}, @errorName(error.NotFound) = {s}\n", .{ @tagName(Color.blue), @errorName(error.NotFound) });
    var p: Pair = .{ .left = 1, .right = 2 };
    @field(p, "right") = 20; // field chosen by a comptime string
    std.debug.print("after @field(p, \"right\") = 20: {any}\n", .{p});

    std.debug.print("\n== Source code ==\n", .{});
    const here = @src();
    std.debug.print("@src(): file {s}, line {d}, function {s}\n", .{ here.file, here.line, here.fn_name });
    std.debug.print("@embedFile(\"builtins_data.txt\") is {d} bytes; its lines:\n", .{data.len});
    var lines = std.mem.tokenizeScalar(u8, data, '\n');
    while (lines.next()) |line| std.debug.print("  {s}\n", .{std.mem.trimEnd(u8, line, "\r")});
    std.debug.print("sum of the numbers in the embedded file: {d}\n", .{embedded_sum});
}

const Color = enum { red, green, blue };

const Pair = struct {
    left: u32,
    right: u32,

    /// `@This()` is the innermost struct, enum or union being declared.
    fn describe() []const u8 {
        return @typeName(@This());
    }
};

/// floor(log2(n)) for n > 0: the index of the highest set bit.
fn log2Floor(n: u32) u32 {
    return 31 - @clz(n);
}

/// `@embedFile` returns the file's contents as a `*const [N:0]u8`, read at
/// compile time. The path is relative to this source file and must stay
/// inside the module's directory (here, `lessons/`). Great for test data,
/// shaders, templates and lookup tables.
const data = @embedFile("builtins_data.txt");

/// Even parsing the embedded file can happen at compile time.
const embedded_sum = blk: {
    var total: u32 = 0;
    var it = std.mem.tokenizeAny(u8, data, " \r\n");
    while (it.next()) |tok| {
        total += std.fmt.parseInt(u32, tok, 10) catch 0;
    }
    break :blk total;
};

// `@compileError("message")` stops compilation with your message when it is
// *analyzed*; inside a comptime branch that is never taken, nothing happens.
// `@compileLog(values...)` prints values during compilation (and then fails
// the build, so it is only for debugging).
fn onlyInts(comptime T: type) void {
    if (@typeInfo(T) != .int) @compileError("onlyInts wants an integer type, got " ++ @typeName(T));
}

// =====================================================================
// Tests
// =====================================================================

test "division builtins" {
    try std.testing.expectEqual(-3, @divTrunc(@as(i32, -7), 2));
    try std.testing.expectEqual(-4, @divFloor(@as(i32, -7), 2));
    try std.testing.expectEqual(-3, @divCeil(@as(i32, -7), 2));
    try std.testing.expectEqual(-1, @rem(@as(i32, -7), 2));
    try std.testing.expectEqual(1, @mod(@as(i32, -7), 2));
}

test "bit builtins" {
    try std.testing.expectEqual(3, @popCount(@as(u8, 0b1011)));
    try std.testing.expectEqual(10, log2Floor(1024));
    try std.testing.expectEqual(4, @ctz(@as(u32, 16)));
}

test "names and embedding" {
    onlyInts(u8);
    try std.testing.expectEqualStrings("green", @tagName(Color.green));
    try std.testing.expectEqual(6, embedded_sum);
    try std.testing.expect(std.mem.startsWith(u8, data, "alpha"));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return true when `n` is a power of two (1, 2, 4, 8, ...); 0 is not.
/// Hint: a power of two has exactly one bit set: `@popCount`.
pub fn isPowerOfTwo(n: u64) error{Todo}!bool {
    _ = n;
    return error.Todo;
}

/// Exercise 2.
/// TODO: convert a number of seconds (may be negative) into whole minutes,
/// rounding toward negative infinity, and the remaining seconds (always
/// 0..59). Return them as a tuple `.{ minutes, seconds }`.
/// Example: -61 -> .{ -2, 59 }.
/// Hint: `@divFloor` and `@mod`.
pub fn splitSeconds(total: i64) error{Todo}!struct { i64, i64 } {
    _ = total;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return the smallest power of two that is >= n, for 1 <= n <= 2^31.
/// Examples: 1 -> 1, 5 -> 8, 64 -> 64.
/// Hint: for n > 1 the answer is `1 << (32 - @clz(n - 1))`; watch the types
/// (the shift amount must be a u5 for a u32: use @intCast). Or loop.
pub fn nextPowerOfTwo(n: u32) error{Todo}!u32 {
    _ = n;
    return error.Todo;
}

test "exercise 1: isPowerOfTwo" {
    const got = isPowerOfTwo(64) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expect(got);
    try std.testing.expect(try isPowerOfTwo(1));
    try std.testing.expect(!try isPowerOfTwo(0));
    try std.testing.expect(!try isPowerOfTwo(96));
}

test "exercise 2: splitSeconds" {
    const got = splitSeconds(-61) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(-2, got[0]);
    try std.testing.expectEqual(59, got[1]);
    const t = try splitSeconds(125);
    try std.testing.expectEqual(2, t[0]);
    try std.testing.expectEqual(5, t[1]);
}

test "exercise 3: nextPowerOfTwo" {
    const got = nextPowerOfTwo(5) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(8, got);
    try std.testing.expectEqual(1, try nextPowerOfTwo(1));
    try std.testing.expectEqual(64, try nextPowerOfTwo(64));
    try std.testing.expectEqual(1 << 31, try nextPowerOfTwo((1 << 30) + 1));
}
