//! Lesson 07: Pointers: single, many-item and C pointers
//!
//! Zig has several pointer types where C has one, and each says what you
//! may do with it:
//!
//!   *T        points to exactly one T. `p.*` dereferences; `p.field`
//!             reaches struct fields directly. No arithmetic, no indexing.
//!   *const T  the same, but you may not write through it.
//!   [*]T      points to an unknown number of T (like a C array pointer).
//!             Indexing `p[i]` and arithmetic `p + n` are allowed; there is
//!             no length and no bounds check. Prefer slices.
//!   [*:0]T    many-item pointer with a known sentinel at the end.
//!   []T       a slice: pointer + length (lesson 06). The everyday choice.
//!   ?*T       an optional pointer: may be null. Plain `*T` can NEVER be
//!             null, so null checks live in the type system (lesson 11).
//!   [*c]T     a C pointer: allows null, arithmetic, and coerces to all of
//!             the above. Only meant for code translated from C headers.
//!
//! Pointers also carry an *alignment*: `*align(4) u8` points to a byte at
//! an address divisible by 4. `*T` means `*align(@alignOf(T)) T`.
//!
//! Low-level casts are explicit builtins:
//!   @intFromPtr(p)     address as usize
//!   @ptrFromInt(addr)  usize to pointer (embedded/MMIO code)
//!   @ptrCast(p)        reinterpret the pointee type
//!   @alignCast(p)      assert a higher alignment (checked in safe modes)
//!   @constCast(p)      drop const (writing to really-const data is illegal)
//!
//! Zig has no `->`: `p.x` works on a `*Struct`. And `&x` of a `const x`
//! gives a `*const T`.

const std = @import("std");

pub fn main() void {
    std.debug.print("== Single-item pointers ==\n", .{});
    singlePointers();

    std.debug.print("\n== Pointers to structs ==\n", .{});
    var player = Player{ .name = "Ada", .hp = 100 };
    damage(&player, 30);
    std.debug.print("{s} has {d} hp after damage(&player, 30)\n", .{ player.name, player.hp });

    std.debug.print("\n== Many-item pointers and arithmetic ==\n", .{});
    manyPointers();

    std.debug.print("\n== Slices from pointers ==\n", .{});
    slicesFromPointers();

    std.debug.print("\n== Optional pointers ==\n", .{});
    var target: i32 = 5;
    std.debug.print("valueOr(&target, 0) = {d}, valueOr(null, 0) = {d}\n", .{ valueOr(&target, 0), valueOr(null, 0) });

    std.debug.print("\n== Alignment and pointer casts ==\n", .{});
    alignment();

    std.debug.print("\n== C pointers ==\n", .{});
    cPointers();
}

// =====================================================================
// *T and *const T
// =====================================================================

fn singlePointers() void {
    var x: i32 = 10;
    const p: *i32 = &x;
    p.* += 5;
    std.debug.print("x = {d} after p.* += 5\n", .{x});

    const y: i32 = 7;
    const q = &y; // *const i32: y is const, so the pointee is too
    std.debug.print("type of &y = {s}, q.* = {d}\n", .{ @typeName(@TypeOf(q)), q.* });

    // A *i32 coerces to *const i32 (adding const is always fine), not back.
    const r: *const i32 = p;
    std.debug.print("r.* = {d}\n", .{r.*});

    // Pointers to array elements, and a pointer to a whole array:
    var arr = [_]u8{ 1, 2, 3 };
    const elem = &arr[1];
    elem.* = 20;
    const whole: *[3]u8 = &arr;
    std.debug.print("arr = {any}, whole.len = {d}, whole[2] = {d}\n", .{ arr, whole.len, whole[2] });
}

const Player = struct {
    name: []const u8,
    hp: i32,
};

/// Takes a pointer so it can modify the caller's Player; note `p.hp`,
/// no explicit dereference needed for fields.
fn damage(p: *Player, amount: i32) void {
    p.hp -= amount;
    if (p.hp < 0) p.hp = 0;
}

// =====================================================================
// [*]T
// =====================================================================
//
// A many-item pointer is what you get from `slice.ptr`. You can index it
// and add offsets, but nothing stops you from going past the end: that is
// illegal behavior Zig cannot check. Turn it into a slice as soon as you
// know the length.

fn manyPointers() void {
    var data = [_]u16{ 10, 20, 30, 40, 50 };
    const many: [*]u16 = &data; // *[5]u16 coerces to [*]u16
    std.debug.print("many[3] = {d}\n", .{many[3]});
    const shifted = many + 2; // pointer arithmetic counts elements, not bytes
    std.debug.print("(many + 2)[0] = {d}\n", .{shifted[0]});
    shifted[1] = 99;
    std.debug.print("data after shifted[1] = 99: {any}\n", .{data});
    const diff = @intFromPtr(shifted) - @intFromPtr(many);
    std.debug.print("byte distance between the pointers: {d} (2 * @sizeOf(u16))\n", .{diff});
}

// =====================================================================
// Slices from pointers
// =====================================================================
//
// `many[start..end]` slices a many-item pointer into a `[]T`: you supply
// the length. A single-item pointer can become a one-element slice via
// `ptr[0..1]` (a *T coerces to *[1]T for that purpose).

fn sumFirst(ptr: [*]const i32, n: usize) i32 {
    var total: i32 = 0;
    for (ptr[0..n]) |v| total += v;
    return total;
}

fn slicesFromPointers() void {
    const nums = [_]i32{ 1, 2, 3, 4, 5 };
    std.debug.print("sumFirst(&nums, 3) = {d}\n", .{sumFirst(&nums, 3)});
    var single: i32 = 42;
    const one: []i32 = (&single)[0..1];
    std.debug.print("one-element slice = {any}\n", .{one});
}

// =====================================================================
// Optional pointers
// =====================================================================
//
// `?*T` has the same size as `*T` (null is address 0), so this costs
// nothing. You must unwrap it before use, e.g. with `if (p) |ptr|`.

fn valueOr(p: ?*const i32, default: i32) i32 {
    if (p) |ptr| return ptr.*;
    return default;
}

// =====================================================================
// Alignment, @ptrCast and @alignCast
// =====================================================================
//
// `@alignOf(T)` is the natural alignment. Reinterpreting bytes as a wider
// type needs both casts: @ptrCast changes the pointee type and @alignCast
// asserts the address is suitably aligned (a panic in Debug if not).
// Declaring the buffer with `align(4)` makes that assertion true.

fn alignment() void {
    std.debug.print("@alignOf(u8) = {d}, @alignOf(u32) = {d}, @alignOf(f64) = {d}\n", .{ @alignOf(u8), @alignOf(u32), @alignOf(f64) });
    var bytes: [8]u8 align(4) = .{ 1, 0, 0, 0, 2, 0, 0, 0 };
    const byte_ptr: [*]u8 = &bytes;
    const words: [*]u32 = @ptrCast(@alignCast(byte_ptr));
    std.debug.print("bytes read as u32 (little-endian): {d}, {d}\n", .{ words[0], words[1] });
    std.debug.print("address of bytes = 0x{x}, divisible by 4: {}\n", .{ @intFromPtr(&bytes), @intFromPtr(&bytes) % 4 == 0 });
    std.debug.print("type of &bytes: {s}\n", .{@typeName(@TypeOf(&bytes))});
    // For converting values (not pointers) use @bitCast, or
    // std.mem.readInt(u32, bytes[0..4], .little) which needs no alignment.
    std.debug.print("std.mem.readInt = {d}\n", .{std.mem.readInt(u32, bytes[4..8], .little)});
}

// =====================================================================
// [*c]T
// =====================================================================
//
// You meet C pointers in code generated from C headers (lesson 20). They
// may be null, support arithmetic and coerce to every Zig pointer type.
// Convert them to proper types at the boundary: `?[*:0]const u8` for a C
// string, `?*T` for "maybe one T", and so on.

fn cPointers() void {
    var values = [_]c_int{ 7, 8, 9 };
    const cp: [*c]c_int = &values;
    std.debug.print("cp[1] = {d}, (cp + 2).* = {d}, cp == null: {}\n", .{ cp[1], (cp + 2).*, cp == null });
    const nothing: [*c]c_int = null;
    const maybe: ?*c_int = nothing; // coercing to an optional is safe
    std.debug.print("null C pointer as ?*c_int: {?}\n", .{maybe});
}

test "single pointers" {
    var x: i32 = 1;
    const p = &x;
    p.* = 2;
    try std.testing.expectEqual(2, x);
    try std.testing.expect(@TypeOf(&@as(i32, 5)) == *const i32);
}

test "struct pointer" {
    var pl = Player{ .name = "B", .hp = 10 };
    damage(&pl, 15);
    try std.testing.expectEqual(0, pl.hp);
}

test "many-item pointers" {
    const nums = [_]i32{ 1, 2, 3, 4 };
    try std.testing.expectEqual(6, sumFirst(&nums, 3));
    const m: [*]const i32 = &nums;
    try std.testing.expectEqual(4, (m + 3)[0]);
}

test "optional pointer and casts" {
    var v: i32 = 3;
    try std.testing.expectEqual(3, valueOr(&v, 0));
    try std.testing.expectEqual(-1, valueOr(null, -1));
    var bytes: [4]u8 align(4) = .{ 0x78, 0x56, 0x34, 0x12 };
    const w: *u32 = @ptrCast(&bytes);
    try std.testing.expectEqual(std.mem.readInt(u32, &bytes, .native), w.*);
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: swap the values `a` and `b` point to.
/// Hint: `const tmp = a.*; a.* = b.*; b.* = tmp;`
pub fn swap(a: *i32, b: *i32) error{Todo}!void {
    _ = a;
    _ = b;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return a pointer to the largest element of a non-empty slice, so
/// the caller can modify it in place.
/// Hint: keep `var best = &xs[0];` and compare `x.*` in `for (xs) |*x|`.
pub fn largestPtr(xs: []i32) error{Todo}!*i32 {
    _ = xs;
    return error.Todo;
}

/// Exercise 3.
/// TODO: count the bytes before the terminating 0 of a C string, using
/// pointer arithmetic on a `[*]const u8` (do not use std.mem).
/// Hint: `var p: [*]const u8 = s;` then `while (p[0] != 0) p += 1;` and
/// return `@intFromPtr(p) - @intFromPtr(s)`.
pub fn strlen(s: [*:0]const u8) error{Todo}!usize {
    _ = s;
    return error.Todo;
}

test "exercise 1: swap" {
    var a: i32 = 1;
    var b: i32 = 2;
    swap(&a, &b) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(2, a);
    try std.testing.expectEqual(1, b);
}

test "exercise 2: largestPtr" {
    var xs = [_]i32{ 4, 9, 2 };
    const p = largestPtr(&xs) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    p.* = 0;
    try std.testing.expectEqualSlices(i32, &.{ 4, 0, 2 }, &xs);
}

test "exercise 3: strlen" {
    const got = strlen("pointer") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(7, got);
    try std.testing.expectEqual(0, try strlen(""));
}
