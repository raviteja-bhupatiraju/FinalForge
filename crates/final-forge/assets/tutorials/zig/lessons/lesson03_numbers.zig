//! Lesson 03: Integers of any width, floats and overflow
//!
//! Zig integers are `iN` (signed, two's complement) or `uN` (unsigned) for
//! any N from 0 to 65535: u8 and i32 as usual, but also u1, u7, i33 or u512.
//! Odd widths are handy for bit fields, protocol values and ranges that
//! must not exceed a limit: a `u7` simply cannot hold 200.
//!
//! The big rule: **integer overflow is illegal behavior**. `a + b` that
//! does not fit the type is a bug, and Zig reacts according to the build
//! mode:
//!   * Debug and ReleaseSafe: a safety check panics with "integer overflow"
//!     and a stack trace. (This tour builds in Debug, so you would see it.)
//!   * ReleaseFast and ReleaseSmall: no check; the optimizer may assume it
//!     never happens, like signed overflow in C.
//! When you *want* other behavior, you say so with a different operator:
//!   +%  -%  *%  -%x   wrapping (modular) arithmetic
//!   +|  -|  *|  <<|   saturating arithmetic (clamps at min/max)
//!   @addWithOverflow / @subWithOverflow / @mulWithOverflow / @shlWithOverflow
//!                     return the wrapped result plus an overflow bit
//!   std.math.add / sub / mul   return error.Overflow
//!
//! The same safety idea covers conversions: Zig never narrows silently.
//! Widening (u8 -> u32) coerces implicitly; everything else uses a builtin
//! that states what you mean (@intCast checked, @truncate keeps low bits,
//! @bitCast reinterprets, @floatFromInt / @intFromFloat convert).
//!
//! This lesson never triggers a panic: the unsafe cases are described in
//! comments. Try them yourself in a scratch file to see the messages.

const std = @import("std");
const math = std.math;

pub fn main() void {
    std.debug.print("== Integer types of any width ==\n", .{});
    widths();

    std.debug.print("\n== Wrapping and saturating operators ==\n", .{});
    wrappingAndSaturating();

    std.debug.print("\n== Detecting overflow ==\n", .{});
    detectingOverflow();

    std.debug.print("\n== Casts ==\n", .{});
    casts();

    std.debug.print("\n== Division ==\n", .{});
    division();

    std.debug.print("\n== Floats ==\n", .{});
    floats();
}

// =====================================================================
// Widths, limits and usize
// =====================================================================
//
// `std.math.maxInt(T)` and `minInt(T)` give the limits. `usize` is the
// unsigned pointer-sized integer: lengths and indexes are usize, so you
// meet it constantly (`slice.len` is usize). `isize` is its signed twin.

fn widths() void {
    const a: u7 = 127; // largest u7
    const b: i33 = -4_294_967_296; // smallest i33 is -2^32
    const c: u1 = 1;
    std.debug.print("u7 max = {d}, i33 min = {d}, u1 = {d}\n", .{ a, b, c });
    std.debug.print("maxInt(u12) = {d}, minInt(i8) = {d}\n", .{ math.maxInt(u12), math.minInt(i8) });
    std.debug.print("@bitSizeOf(u7) = {d}, @sizeOf(u7) = {d} (stored in a byte)\n", .{ @bitSizeOf(u7), @sizeOf(u7) });
    std.debug.print("usize is {d} bits on this target\n", .{@bitSizeOf(usize)});
    // `const bad: u7 = 128;` is a compile error: the literal does not fit.
}

// =====================================================================
// +% and +|
// =====================================================================

fn wrappingAndSaturating() void {
    const x: u8 = 250;
    std.debug.print("250 +% 10 = {d} (wraps modulo 256)\n", .{x +% 10});
    std.debug.print("250 +| 10 = {d} (saturates at 255)\n", .{x +| 10});
    const zero: u8 = 0;
    std.debug.print("0 -% 1 = {d}, 0 -| 1 = {d}\n", .{ zero -% 1, zero -| 1 });
    const small: i8 = -128;
    std.debug.print("-%(-128 as i8) = {d}, 100 *| 2 as i8 = {d}\n", .{ -%small, @as(i8, 100) *| 2 });
    var counter: u4 = 14;
    counter +%= 3; // compound forms exist too: +%= +|= -%= ...
    std.debug.print("u4 14 +%= 3 -> {d}\n", .{counter});
    // `x + 10` here would be illegal behavior: in Debug, a panic
    // "integer overflow". With comptime-known operands it is a compile error.
}

// =====================================================================
// Overflow detection
// =====================================================================
//
// @addWithOverflow returns a tuple `{ wrapped_result, overflow_bit }`, where
// the bit is a `u1`. std.math.add returns an error union instead, which
// fits Zig's error handling (lesson 12).

fn detectingOverflow() void {
    const sum, const overflowed = @addWithOverflow(@as(u8, 200), @as(u8, 100));
    std.debug.print("@addWithOverflow(200, 100) as u8 = {{ {d}, {d} }}\n", .{ sum, overflowed });
    const prod = @mulWithOverflow(@as(i16, 300), @as(i16, 300));
    std.debug.print("@mulWithOverflow(300, 300) as i16 = {{ {d}, {d} }}\n", .{ prod[0], prod[1] });

    if (math.add(u8, 200, 100)) |v| {
        std.debug.print("math.add = {d}\n", .{v});
    } else |err| {
        std.debug.print("math.add(u8, 200, 100) -> error.{t}\n", .{err});
    }
    std.debug.print("checkedAdd(1, 2) = {?d}, checkedAdd(255, 1) = {?d}\n", .{ checkedAdd(1, 2), checkedAdd(255, 1) });
}

/// Adds two bytes, returning null instead of overflowing.
pub fn checkedAdd(a: u8, b: u8) ?u8 {
    const r, const o = @addWithOverflow(a, b);
    return if (o == 1) null else r;
}

// =====================================================================
// Casts
// =====================================================================
//
//   @as(T, x)          safe coercion only (widening, same signedness or fits)
//   @intCast(x)        to a smaller/other int type; checked in safe modes
//                      (out of range = illegal behavior, panics in Debug)
//   @truncate(x)       keep the low bits, never checked: 0x1234 -> 0x34
//   @bitCast(x)        same bits, other type: i8 -1 <-> u8 255, f32 <-> u32
//   @floatFromInt(x)   int to float
//   @intFromFloat(x)   float to int, truncating toward zero; out of range
//                      is illegal behavior
//   @floatCast(x)      f64 -> f32 and the like
//
// Most of these take their destination type from the *result location*:
// `const y: u8 = @intCast(x);`. Without one, wrap them in @as.

fn casts() void {
    const big: u32 = 300;
    const fits: u32 = 42;
    const narrowed: u8 = @intCast(fits); // fine: 42 fits in u8
    const low_bits: u8 = @truncate(big); // 300 = 0x12c -> 0x2c = 44
    const minus_one: i8 = -1;
    const as_unsigned: u8 = @bitCast(minus_one);
    const f: f64 = @floatFromInt(big);
    const back: i32 = @intFromFloat(-7.9); // truncates toward zero
    const bits: u32 = @bitCast(@as(f32, 1.0));
    std.debug.print("@intCast(42) = {d}, @truncate(300) = {d}\n", .{ narrowed, low_bits });
    std.debug.print("@bitCast(i8 -1) = {d}, @floatFromInt(300) = {d}\n", .{ as_unsigned, f });
    std.debug.print("@intFromFloat(-7.9) = {d}, bits of 1.0f = 0x{x}\n", .{ back, bits });
    std.debug.print("@as(u64, narrowed) = {d}\n", .{@as(u64, narrowed)});
    // `const bad: u8 = @intCast(big);` compiles (big is a runtime u32 in
    // general) but panics in Debug: "integer cast truncated bits".
}

// =====================================================================
// Division
// =====================================================================
//
// `/` and `%` on *signed* runtime integers are not allowed, because the
// rounding is ambiguous. Pick one:
//   @divTrunc(-7, 2) = -3     rounds toward zero (like C)
//   @divFloor(-7, 2) = -4     rounds toward minus infinity
//   @rem(-7, 2) = -1          remainder with the sign of the dividend (C %)
//   @mod(-7, 2) = 1           modulus, always >= 0 for a positive divisor
// Division by zero is illegal behavior (a panic in Debug).

fn division() void {
    const a: i32 = -7;
    const b: i32 = 2;
    std.debug.print("@divTrunc = {d}, @divFloor = {d}, @rem = {d}, @mod = {d}\n", .{
        @divTrunc(a, b), @divFloor(a, b), @rem(a, b), @mod(a, b),
    });
    const u: u32 = 7;
    std.debug.print("unsigned 7 / 2 = {d}, 7 % 2 = {d}\n", .{ u / 2, u % 2 });
}

// =====================================================================
// Floats
// =====================================================================
//
// f16, f32, f64, f80, f128 follow IEEE 754. Division by zero gives inf,
// 0.0/0.0 gives NaN (no panic). Use std.math for inf/nan/approxEqAbs and
// builtins @sqrt, @floor, @ceil, @round, @abs.

fn floats() void {
    const x: f64 = 2.0;
    std.debug.print("@sqrt(2) = {d:.6}, @floor(-1.5) = {d}, @round(2.5) = {d}\n", .{ @sqrt(x), @floor(@as(f64, -1.5)), @round(@as(f64, 2.5)) });
    const inf = math.inf(f64);
    std.debug.print("inf = {d}, isNan(nan) = {}, 0.1 + 0.2 = {d}\n", .{ inf, math.isNan(math.nan(f64)), 0.1 + @as(f64, 0.2) });
    std.debug.print("approxEqAbs(0.1+0.2, 0.3) = {}\n", .{math.approxEqAbs(f64, 0.1 + @as(f64, 0.2), 0.3, 1e-12)});
    std.debug.print("f32 epsilon = {e}\n", .{math.floatEps(f32)});
}

test "wrapping and saturating" {
    const x: u8 = 250;
    try std.testing.expectEqual(4, x +% 10);
    try std.testing.expectEqual(255, x +| 10);
    try std.testing.expectEqual(@as(u8, 255), @as(u8, 0) -% 1);
}

test "overflow detection" {
    try std.testing.expectEqual(null, checkedAdd(255, 1));
    try std.testing.expectEqual(3, checkedAdd(1, 2).?);
    try std.testing.expectError(error.Overflow, math.add(u8, 200, 100));
}

test "casts" {
    const big: u32 = 300;
    const t: u8 = @truncate(big);
    try std.testing.expectEqual(44, t);
    const m: u8 = @bitCast(@as(i8, -1));
    try std.testing.expectEqual(255, m);
    const i: i32 = @intFromFloat(-7.9);
    try std.testing.expectEqual(-7, i);
}

test "signed division builtins" {
    try std.testing.expectEqual(-3, @divTrunc(@as(i32, -7), 2));
    try std.testing.expectEqual(-4, @divFloor(@as(i32, -7), 2));
    try std.testing.expectEqual(1, @mod(@as(i32, -7), 2));
    try std.testing.expectEqual(-1, @rem(@as(i32, -7), 2));
}

test "odd widths" {
    try std.testing.expectEqual(127, math.maxInt(u7));
    try std.testing.expectEqual(-4294967296, math.minInt(i33));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: add `a` and `b` as u8; on overflow return 255 instead (saturate).
/// Hint: one operator does exactly this.
pub fn saturatingAdd(a: u8, b: u8) error{Todo}!u8 {
    _ = a;
    _ = b;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return the low 8 bits and the high 8 bits of `v` as a tuple
/// `{ low, high }`.
/// Hint: `@truncate(v)` gives the low byte; shift right by 8 for the high one.
pub fn splitWord(v: u16) error{Todo}!struct { u8, u8 } {
    _ = v;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return the average of the integers in `xs` as an f64
/// (0 for an empty slice).
/// Hint: sum into an i64, then `@as(f64, @floatFromInt(sum)) / @as(f64, @floatFromInt(xs.len))`.
pub fn average(xs: []const i32) error{Todo}!f64 {
    _ = xs;
    return error.Todo;
}

/// Exercise 4.
/// TODO: return `a * b` as u32, or `error.Overflow` if it does not fit.
/// Hint: `std.math.mul(u32, a, b)` or `@mulWithOverflow`.
pub fn mulChecked(a: u32, b: u32) error{ Todo, Overflow }!u32 {
    _ = a;
    _ = b;
    return error.Todo;
}

test "exercise 1: saturatingAdd" {
    const got = saturatingAdd(200, 100) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(255, got);
    try std.testing.expectEqual(30, try saturatingAdd(10, 20));
}

test "exercise 2: splitWord" {
    const got = splitWord(0xABCD) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(0xCD, got[0]);
    try std.testing.expectEqual(0xAB, got[1]);
}

test "exercise 3: average" {
    const got = average(&.{ 1, 2, 3, 4 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectApproxEqAbs(2.5, got, 1e-9);
    try std.testing.expectEqual(0, try average(&.{}));
}

test "exercise 4: mulChecked" {
    const got = mulChecked(1000, 1000) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        error.Overflow => return e,
    };
    try std.testing.expectEqual(1_000_000, got);
    try std.testing.expectError(error.Overflow, mulChecked(100_000, 100_000));
}
