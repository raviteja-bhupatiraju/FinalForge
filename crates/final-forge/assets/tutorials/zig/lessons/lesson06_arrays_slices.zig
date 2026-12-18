//! Lesson 06: Arrays, slices and sentinel-terminated data
//!
//! Zig separates three ideas that C blurs together:
//!   * An **array** `[N]T` is a value with a compile-time length N. It is
//!     copied on assignment, like a struct. `arr.len` is comptime-known.
//!   * A **slice** `[]T` (or `[]const T`) is a pointer plus a runtime
//!     length: a view into an array or heap memory. Indexing is
//!     bounds-checked in Debug and ReleaseSafe (out of bounds is illegal
//!     behavior and panics). Slices are what functions usually take.
//!   * A **sentinel-terminated** type ends with a known value after the last
//!     element: `[N:0]u8`, `[:0]u8`, `[*:0]const u8`. That is how Zig talks
//!     to C strings without losing the length information it has.
//!
//! Slicing syntax: `a[start..end]` (end excluded), `a[start..]` to the end,
//! and `a[start..][0..len]` to take `len` items. When start and end are
//! comptime-known, slicing an array gives a *pointer to an array* `*[n]T`,
//! which coerces to a slice.
//!
//! Compile-time only: `a ++ b` concatenates arrays whose lengths are known
//! at compile time (string literals included). Older Zig versions also had
//! `a ** n` to repeat an array; **0.17 no longer has `**`**. Use
//! `@splat(value)` to fill an array with one value, or build it in a
//! comptime block.

const std = @import("std");

pub fn main() void {
    std.debug.print("== Arrays ==\n", .{});
    arrays();

    std.debug.print("\n== Slices ==\n", .{});
    slices();

    std.debug.print("\n== Compile-time concatenation and @splat ==\n", .{});
    comptimeArrays();

    std.debug.print("\n== Multi-dimensional arrays ==\n", .{});
    multiDim();

    std.debug.print("\n== Sentinel-terminated data ==\n", .{});
    sentinels();

    std.debug.print("\n== @memcpy and @memset ==\n", .{});
    memOps();
}

// =====================================================================
// Arrays
// =====================================================================
//
// `[_]T{ ... }` lets the compiler count the elements. Arrays are values:
// `var b = a;` copies all elements, and comparing with std.mem.eql or
// testing.expectEqual compares contents.

fn arrays() void {
    const a = [_]i32{ 10, 20, 30, 40 };
    var b = a; // a full copy
    b[0] = 99;
    std.debug.print("a = {any}, b = {any}, a.len = {d}\n", .{ a, b, a.len });
    const zeros: [5]u8 = @splat(0);
    std.debug.print("zeros = {any}\n", .{zeros});
    var total: i32 = 0;
    for (a) |x| total += x;
    std.debug.print("sum(a) = {d}, sumSlice = {d}\n", .{ total, sumSlice(&a) });
}

// =====================================================================
// Slices
// =====================================================================
//
// `&array` is a pointer to the array, `*[4]i32`, which coerces to `[]i32`
// or `[]const i32`. `[]const T` means you may not modify the elements
// through this slice; it accepts both const and mutable data, so prefer it
// for parameters that only read.

fn sumSlice(xs: []const i32) i32 {
    var s: i32 = 0;
    for (xs) |x| s += x;
    return s;
}

fn slices() void {
    var data = [_]i32{ 1, 2, 3, 4, 5, 6 };
    const all: []i32 = &data;
    const middle = all[2..4]; // elements 2 and 3
    const tail = all[3..];
    std.debug.print("middle = {any}, tail = {any}\n", .{ middle, tail });
    middle[0] = 300; // writes through to `data`
    std.debug.print("data after middle[0] = 300: {any}\n", .{data});

    // With a runtime start index, `all[start..]` is a slice whose length is
    // only known at run time. Slicing that by a comptime length, as in
    // `[0..2]`, gives a pointer to an array of exactly 2 items again.
    var start: usize = 1;
    start += 1;
    const rest = all[start..];
    const two = rest[0..2]; // two items from `start`
    std.debug.print("all[start..] has type {s}; its [0..2] = {any} (type {s})\n", .{ @typeName(@TypeOf(rest)), two, @typeName(@TypeOf(two)) });
    std.debug.print("type of all[2..4] with comptime bounds: {s}\n", .{@typeName(@TypeOf(all[2..4]))});

    // `.ptr` and `.len` are the two halves of a slice.
    // (`.ptr` is a many-item pointer `[*]i32`; compare it with another
    // many-item pointer such as `all.ptr + 3`.)
    std.debug.print("tail.len = {d}, tail.ptr == all.ptr + 3: {}\n", .{ tail.len, tail.ptr == all.ptr + 3 });
    // `all[10]` would be "index out of bounds" (a panic in Debug).
}

// =====================================================================
// ++ and @splat
// =====================================================================

const prefix = [_]u8{ 1, 2 };
const suffix = [_]u8{9};
const joined = prefix ++ suffix; // [3]u8, built at compile time
const greeting = "Hello, " ++ "Zig"; // string literals are arrays too

/// Builds [0, 1, 4, 9, ...] at compile time: the replacement for older
/// `**` tricks when the elements differ.
const squares = blk: {
    var out: [8]u32 = undefined;
    for (&out, 0..) |*x, i| x.* = @intCast(i * i);
    break :blk out;
};

fn comptimeArrays() void {
    std.debug.print("joined = {any}, greeting = {s}\n", .{ joined, greeting });
    const pattern: [6]u8 = @splat('-'); // was `"-" ** 6` in older Zig
    std.debug.print("pattern = {s}, squares = {any}\n", .{ &pattern, squares });
}

// =====================================================================
// Multi-dimensional arrays
// =====================================================================
//
// `[3][4]f32` is an array of 3 arrays of 4 floats, stored row by row.

fn multiDim() void {
    var grid: [3][4]u8 = @splat(@splat(0));
    for (&grid, 0..) |*row, r| {
        for (row, 0..) |*cell, c| cell.* = @intCast(r * 10 + c);
    }
    for (grid) |row| std.debug.print("{any}\n", .{row});
    std.debug.print("grid[2][3] = {d}, trace of a 3x3 = {d}\n", .{ grid[2][3], trace3(.{ .{ 1, 2, 3 }, .{ 4, 5, 6 }, .{ 7, 8, 9 } }) });
}

fn trace3(m: [3][3]i32) i32 {
    var t: i32 = 0;
    for (0..3) |i| t += m[i][i];
    return t;
}

// =====================================================================
// Sentinels
// =====================================================================
//
// `[N:0]u8` is an array of N bytes followed by a 0 that is not counted in
// `len`. A string literal has type `*const [N:0]u8`: a pointer to such an
// array. It coerces to:
//   []const u8         a plain slice (the usual Zig string)
//   [:0]const u8       a slice that also guarantees a 0 after the end
//   [*:0]const u8      a C-style pointer with unknown length but a known end
// `std.mem.span(p)` turns a `[*:0]` pointer back into a `[:0]` slice by
// scanning for the sentinel. Slicing with `s[0..n :0]` asserts a sentinel.

fn cLength(s: [*:0]const u8) usize {
    var n: usize = 0;
    while (s[n] != 0) n += 1;
    return n;
}

fn sentinels() void {
    const lit = "zig";
    std.debug.print("type of \"zig\": {s}\n", .{@typeName(@TypeOf(lit))});
    const as_slice: []const u8 = lit;
    const as_zslice: [:0]const u8 = lit;
    const as_cptr: [*:0]const u8 = lit;
    std.debug.print("slice len {d}, [:0] len {d} with byte {d} after the end, cLength = {d}\n", .{ as_slice.len, as_zslice.len, as_zslice[as_zslice.len], cLength(as_cptr) });
    const back: [:0]const u8 = std.mem.span(as_cptr);
    std.debug.print("std.mem.span gives \"{s}\" again\n", .{back});

    var buf = [_:0]u8{ 'a', 'b', 'c', 0, 'x' };
    const upto: [:0]u8 = buf[0..3 :0]; // checks that buf[3] == 0
    std.debug.print("buf.len = {d}, buf[0..3 :0] = {s}\n", .{ buf.len, upto });
}

// =====================================================================
// @memcpy and @memset
// =====================================================================
//
// `@memcpy(dest, source)` copies; the lengths must match and the regions
// must not overlap (both checked in safe modes). `@memset(dest, value)`
// fills. `@memmove` allows overlap.

fn memOps() void {
    var dst: [6]u8 = undefined;
    @memset(&dst, '.');
    @memcpy(dst[1..4], "abc");
    std.debug.print("dst = {s}\n", .{&dst});
    var arr = [_]u8{ 1, 2, 3, 4, 5 };
    @memmove(arr[1..], arr[0..4]); // shift right by one, overlapping
    std.debug.print("after @memmove: {any}\n", .{arr});
}

test "arrays are values" {
    const a = [_]i32{ 1, 2, 3 };
    var b = a;
    b[0] = 9;
    try std.testing.expectEqual(1, a[0]);
    try std.testing.expectEqual(6, sumSlice(&a));
}

test "slices view memory" {
    var data = [_]u8{ 1, 2, 3, 4 };
    const s: []u8 = data[1..3];
    s[0] = 20;
    try std.testing.expectEqualSlices(u8, &.{ 1, 20, 3, 4 }, &data);
}

test "comptime arrays" {
    try std.testing.expectEqualSlices(u8, &.{ 1, 2, 9 }, &joined);
    try std.testing.expectEqualStrings("Hello, Zig", greeting);
    try std.testing.expectEqual(49, squares[7]);
}

test "sentinels" {
    try std.testing.expectEqual(3, cLength("abc"));
    const z: [:0]const u8 = "hey";
    try std.testing.expectEqual(0, z[3]);
    try std.testing.expectEqual(15, trace3(.{ .{ 1, 2, 3 }, .{ 4, 5, 6 }, .{ 7, 8, 9 } }));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: reverse `xs` in place.
/// Hint: swap xs[i] and xs[xs.len - 1 - i] for i in 0..xs.len / 2;
/// `std.mem.swap(i32, &a, &b)` swaps two values.
pub fn reverse(xs: []i32) error{Todo}!void {
    _ = xs;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return the largest element of a non-empty slice.
/// Hint: start with xs[0] and loop over xs[1..].
pub fn maxElement(xs: []const i32) error{Todo}!i32 {
    _ = xs;
    return error.Todo;
}

/// Exercise 3.
/// TODO: copy `s` into `buf` followed by a 0 byte and return the result as
/// a `[:0]u8` of length s.len. Assume buf.len > s.len.
/// Hint: `@memcpy(buf[0..s.len], s)`, then `buf[s.len] = 0`, then
/// `return buf[0..s.len :0];`.
pub fn toCString(buf: []u8, s: []const u8) error{Todo}![:0]u8 {
    _ = buf;
    _ = s;
    return error.Todo;
}

/// Exercise 4.
/// TODO: return the sum of every row of a 3x3 matrix.
/// Hint: `var out: [3]i32 = @splat(0);` and nested for loops.
pub fn rowSums(m: [3][3]i32) error{Todo}![3]i32 {
    _ = m;
    return error.Todo;
}

test "exercise 1: reverse" {
    var xs = [_]i32{ 1, 2, 3, 4, 5 };
    reverse(&xs) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqualSlices(i32, &.{ 5, 4, 3, 2, 1 }, &xs);
    var empty = [_]i32{};
    try reverse(&empty);
}

test "exercise 2: maxElement" {
    const got = maxElement(&.{ 3, -1, 8, 2 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(8, got);
    try std.testing.expectEqual(-5, try maxElement(&.{-5}));
}

test "exercise 3: toCString" {
    var buf: [16]u8 = undefined;
    const got = toCString(&buf, "hello") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqualStrings("hello", got);
    try std.testing.expectEqual(0, got[got.len]);
}

test "exercise 4: rowSums" {
    const got = rowSums(.{ .{ 1, 2, 3 }, .{ 4, 5, 6 }, .{ 7, 8, 9 } }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual([3]i32{ 6, 15, 24 }, got);
}
