//! Lesson 19: SIMD vectors
//!
//! Modern CPUs can apply one instruction to several values at once: SIMD,
//! "single instruction, multiple data" (SSE/AVX on x86, NEON on ARM). In C
//! you reach for compiler intrinsics that differ for every CPU. Zig has a
//! portable vector type built into the language:
//!
//!   @Vector(4, f32)     four f32 lanes, processed together
//!
//! Arithmetic, comparison and bitwise operators work *element-wise* on
//! vectors: `a + b` adds lane by lane, `a < b` gives a `@Vector(4, bool)`.
//! The compiler maps this to the best instructions of the target CPU and
//! falls back to ordinary code where there is no SIMD unit, so the same
//! source works everywhere (`-Dtarget=...` and `-Dcpu=...` choose what is
//! available).
//!
//! The vector builtins:
//!
//!   @splat(x)                      every lane = x (type from result location)
//!   @reduce(.Add, v)               combine all lanes into one scalar
//!                                  (.Add .Mul .Min .Max .And .Or .Xor)
//!   @shuffle(E, a, b, mask)        build a vector from lanes of a and b;
//!                                  mask index i >= 0 picks a[i], ~i picks b[i]
//!   @select(E, pred, a, b)         lane-wise `if pred then a else b`
//!
//! Vectors coerce to and from arrays of the same length and element type,
//! can be indexed (`v[2]`) and destructured (`const x, const y = v;`).
//! `std.simd` has helpers such as `suggestVectorLength`, `join`,
//! `firstTrue`, `countTrues`, `reverseOrder` and `prefixScan`.
//!
//! A typical pattern for processing a long slice: handle `N` elements at a
//! time as a vector, then the leftover tail with a scalar loop.

const std = @import("std");

const V4 = @Vector(4, f32);

pub fn main() void {
    std.debug.print("== Element-wise operations ==\n", .{});
    const a: V4 = .{ 1, 2, 3, 4 };
    const b: V4 = .{ 10, 20, 30, 40 };
    std.debug.print("a + b  = {any}\n", .{a + b});
    std.debug.print("a * b  = {any}\n", .{a * b});
    std.debug.print("b / a  = {any}\n", .{b / a});
    std.debug.print("@sqrt(a) = {any}\n", .{@sqrt(a)});
    const twos: V4 = @splat(2);
    std.debug.print("a * @splat(2) = {any}\n", .{a * twos});
    std.debug.print("a[2] = {d}\n", .{a[2]});

    std.debug.print("\n== Comparisons, @select and @reduce ==\n", .{});
    const values: @Vector(6, i32) = .{ 5, -3, 8, -1, 0, 7 };
    const zero: @Vector(6, i32) = @splat(0);
    const negative = values < zero;
    std.debug.print("values < 0 = {any}\n", .{negative});
    std.debug.print("@select(abs) = {any}\n", .{@select(i32, negative, -values, values)});
    std.debug.print("sum {d}, product {d}, min {d}, max {d}\n", .{ @reduce(.Add, values), @reduce(.Mul, values), @reduce(.Min, values), @reduce(.Max, values) });
    std.debug.print("any negative? {}, all negative? {}\n", .{ @reduce(.Or, negative), @reduce(.And, negative) });
    std.debug.print("std.simd.countTrues = {d}, firstTrue = {?d}\n", .{ std.simd.countTrues(negative), std.simd.firstTrue(negative) });

    std.debug.print("\n== @shuffle ==\n", .{});
    const letters: @Vector(4, u8) = "abcd".*;
    const reversed = @shuffle(u8, letters, undefined, @Vector(4, i32){ 3, 2, 1, 0 });
    const arr: [4]u8 = reversed; // vector -> array coercion
    std.debug.print("reverse \"abcd\" = {s}\n", .{&arr});
    const nums: @Vector(4, u8) = "1234".*;
    const mixed = @shuffle(u8, letters, nums, @Vector(4, i32){ 0, ~@as(i32, 0), 1, ~@as(i32, 1) });
    std.debug.print("interleave \"abcd\" and \"1234\" = {s}\n", .{&@as([4]u8, mixed)});

    std.debug.print("\n== Arrays <-> vectors ==\n", .{});
    const array = [4]f32{ 0.5, 1.5, 2.5, 3.5 };
    const vec: V4 = array; // array -> vector
    const x, const y, _, _ = vec;
    std.debug.print("destructured x = {d}, y = {d}; doubled = {any}\n", .{ x, y, vec * twos });
    std.debug.print("suggested f32 vector length on this CPU: {?d}\n", .{std.simd.suggestVectorLength(f32)});

    std.debug.print("\n== Dot product of slices ==\n", .{});
    var xs: [11]f32 = undefined;
    var ys: [11]f32 = undefined;
    for (&xs, &ys, 0..) |*xi, *yi, i| {
        xi.* = @floatFromInt(i);
        yi.* = 2;
    }
    std.debug.print("simd dot = {d}, scalar dot = {d}\n", .{ dot(&xs, &ys), dotScalar(&xs, &ys) });
}

/// Dot product using 4-lane vectors for the bulk and a scalar loop for the
/// tail. Slicing with comptime-known length (`xs[i..][0..4]`) gives a
/// pointer to an array, which dereferences to an array that coerces to a
/// vector.
fn dot(xs: []const f32, ys: []const f32) f32 {
    std.debug.assert(xs.len == ys.len);
    var acc: V4 = @splat(0);
    var i: usize = 0;
    while (i + 4 <= xs.len) : (i += 4) {
        const vx: V4 = xs[i..][0..4].*;
        const vy: V4 = ys[i..][0..4].*;
        acc += vx * vy;
    }
    var total = @reduce(.Add, acc);
    while (i < xs.len) : (i += 1) total += xs[i] * ys[i];
    return total;
}

fn dotScalar(xs: []const f32, ys: []const f32) f32 {
    var total: f32 = 0;
    for (xs, ys) |p, q| total += p * q;
    return total;
}

// =====================================================================
// Tests
// =====================================================================

test "element-wise math" {
    const a: @Vector(3, i32) = .{ 1, 2, 3 };
    const b: @Vector(3, i32) = .{ 4, 5, 6 };
    const sum: [3]i32 = a + b;
    try std.testing.expectEqualSlices(i32, &.{ 5, 7, 9 }, &sum);
    try std.testing.expectEqual(32, @reduce(.Add, a * b));
}

test "select and shuffle" {
    const v: @Vector(4, i32) = .{ -1, 2, -3, 4 };
    const clamped: [4]i32 = @select(i32, v < @as(@Vector(4, i32), @splat(0)), @as(@Vector(4, i32), @splat(0)), v);
    try std.testing.expectEqualSlices(i32, &.{ 0, 2, 0, 4 }, &clamped);
    const swapped: [2]i32 = @shuffle(i32, v, undefined, @Vector(2, i32){ 1, 0 });
    try std.testing.expectEqualSlices(i32, &.{ 2, -1 }, &swapped);
}

test "dot product" {
    const xs = [_]f32{ 1, 2, 3, 4, 5, 6 };
    const ys = [_]f32{ 1, 1, 1, 1, 1, 1 };
    try std.testing.expectApproxEqAbs(21, dot(&xs, &ys), 1e-6);
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return the element-wise maximum of `a` and `b`.
/// Hint: `@select(f32, a > b, a, b)` (or the `@max` builtin, which also
/// works on vectors).
pub fn maxLanes(a: V4, b: V4) error{Todo}!V4 {
    _ = a;
    _ = b;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return the sum of all elements of `xs`, processing 8 at a time
/// with `@Vector(8, i32)` and the remaining tail with a scalar loop.
/// Hint: copy the shape of `dot` above.
pub fn sumSimd(xs: []const i32) error{Todo}!i64 {
    _ = xs;
    return error.Todo;
}

/// Exercise 3.
/// TODO: count how many bytes of `text` equal `needle`, 16 bytes at a time:
/// compare a `@Vector(16, u8)` against `@splat(needle)` and count the trues
/// (`std.simd.countTrues` or `@popCount` of a bitcast); finish the tail with
/// a scalar loop.
/// Hint: `const chunk: @Vector(16, u8) = text[i..][0..16].*;`
pub fn countByte(text: []const u8, needle: u8) error{Todo}!usize {
    _ = text;
    _ = needle;
    return error.Todo;
}

test "exercise 1: maxLanes" {
    const got = maxLanes(.{ 1, 5, -2, 8 }, .{ 3, 4, -1, 8 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual([4]f32{ 3, 5, -1, 8 }, @as([4]f32, got));
}

test "exercise 2: sumSimd" {
    var xs: [21]i32 = undefined;
    for (&xs, 1..) |*x, i| x.* = @intCast(i);
    const got = sumSimd(&xs) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(231, got);
    try std.testing.expectEqual(0, try sumSimd(&.{}));
}

test "exercise 3: countByte" {
    const text = "the quick brown fox jumps over the lazy dog, then the end";
    const got = countByte(text, 'e') catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(std.mem.countScalar(u8, text, 'e'), got);
    try std.testing.expectEqual(0, try countByte("abc", 'z'));
}
