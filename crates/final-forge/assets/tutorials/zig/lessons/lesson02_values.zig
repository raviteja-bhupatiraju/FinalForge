//! Lesson 02: Values: const, var, undefined and literals
//!
//! This lesson covers the basic building blocks: how to name a value, which
//! primitive types exist, what number literals really are, and the rules
//! Zig enforces that most other languages leave to linters.
//!
//! The short version:
//!   * `const x = 5;`  an immutable binding. Prefer it; use `var` only when
//!     you actually reassign.
//!   * `var y: i32 = 5;`  a mutable variable. A `var` that is never mutated
//!     is a compile error ("local variable is never mutated").
//!   * Every local must be initialized. If you really have nothing to put
//!     there yet, write `undefined` explicitly.
//!   * Unused locals and parameters are compile errors. Discard them with
//!     `_ = x;`.
//!   * Number literals have the special types `comptime_int` and
//!     `comptime_float`: arbitrary precision, known at compile time. They
//!     become a concrete type (i32, u8, f64, ...) when they meet one.
//!
//! Coming from C, the main surprises are that there is no implicit
//! narrowing, no uninitialized variables by accident, and no "unused
//! variable" warnings you can ignore: they are errors.

const std = @import("std");

pub fn main() void {
    std.debug.print("== const and var ==\n", .{});
    constAndVar();

    std.debug.print("\n== Primitive types ==\n", .{});
    primitiveTypes();

    std.debug.print("\n== comptime_int and comptime_float ==\n", .{});
    comptimeLiterals();

    std.debug.print("\n== undefined ==\n", .{});
    std.debug.print("firstSquares() = {any}\n", .{firstSquares()});

    std.debug.print("\n== Destructuring ==\n", .{});
    destructuring();

    std.debug.print("\n== Blocks are expressions, shadowing is not allowed ==\n", .{});
    std.debug.print("clampedDouble(30) = {d}, clampedDouble(80) = {d}\n", .{ clampedDouble(30), clampedDouble(80) });
}

// =====================================================================
// const and var
// =====================================================================
//
// `const` means the *binding* cannot change: you cannot assign to it
// again. For a pointer, const-ness of the bytes pointed to is a separate
// matter (lesson 07). Types can be written after a colon, or left out and
// inferred from the value.
//
// Top-level (file-scope) declarations are order-independent: you can use
// `answer` in a function written above it. Locals are ordinary, in order.

const answer = 42; // inferred: comptime_int (stays a compile-time constant)
const pi: f64 = 3.14159; // explicit type

fn constAndVar() void {
    const name = "Ziggy"; // a string literal (lesson 08)
    var count: u32 = 0; // `var` needs an explicit type unless the value has one
    count += 1;
    count *= 10;
    std.debug.print("name = {s}, count = {d}, answer = {d}, pi = {d}\n", .{ name, count, answer, pi });

    // If you never mutate a `var`, the compiler says:
    //   error: local variable is never mutated
    // and suggests `const`. Likewise an unused local is:
    //   error: unused local constant
    // These are deliberate: they keep code honest when it is edited.
    const unused_on_purpose = 7;
    _ = unused_on_purpose; // `_ = x;` tells the compiler "I know".
}

// =====================================================================
// Primitive types
// =====================================================================
//
//   i8 i16 i32 i64 i128, u8 ... u128   fixed-width integers
//   iN / uN for ANY N up to 65535       u1, u7, i33 ... (lesson 03)
//   isize usize                         pointer-sized integers
//   c_int c_long ...                    C ABI integer types (lesson 20)
//   f16 f32 f64 f80 f128                floats
//   bool                                true / false
//   void                                zero-size "nothing" type
//   noreturn                            type of expressions that never finish
//   type                                the type of types (lesson 14)
//   anyerror                            the global error set (lesson 12)
//
// `@TypeOf(expr)` gives the type of an expression; `@typeName(T)` its name;
// `@sizeOf(T)` its size in bytes.

fn primitiveTypes() void {
    const a: u8 = 200;
    const b: i64 = -5;
    const c: bool = true;
    const d: f32 = 1.5;
    std.debug.print("{s} {s} {s} {s}\n", .{ @typeName(@TypeOf(a)), @typeName(@TypeOf(b)), @typeName(@TypeOf(c)), @typeName(@TypeOf(d)) });
    std.debug.print("@sizeOf: u8={d} i64={d} bool={d} f32={d} usize={d} void={d}\n", .{
        @sizeOf(u8), @sizeOf(i64), @sizeOf(bool), @sizeOf(f32), @sizeOf(usize), @sizeOf(void),
    });
    // Literals come in many spellings; `_` separates digits.
    const million = 1_000_000;
    const hex = 0xff;
    const oct = 0o755;
    const bin = 0b1010;
    const char = 'A'; // a character literal is a comptime_int (its code point)
    std.debug.print("{d} {d} {d} {d} {d}\n", .{ million, hex, oct, bin, char });
}

// =====================================================================
// comptime_int and comptime_float
// =====================================================================
//
// `const big = 1 << 100;` is fine: it is a comptime_int with no fixed size.
// Only when it must fit somewhere does Zig check the range, at compile
// time. `@as(T, value)` is the explicit, always-safe conversion ("type
// coercion"): it only compiles when every value of the source fits T.
// Narrowing that can lose data needs `@intCast` / `@truncate` (lesson 03).

const big = 1 << 100; // comptime_int: no overflow, no type yet
const small = big >> 98; // 4, still comptime_int

fn comptimeLiterals() void {
    const x = @as(u8, small); // fits in u8: fine
    const y: u16 = x; // u8 -> u16 widening coerces implicitly
    const third = 1.0 / 3.0; // comptime_float, computed with full precision
    const as_f32: f32 = third;
    std.debug.print("small = {d}, x = {d} ({s}), y = {d} ({s})\n", .{ small, x, @typeName(@TypeOf(x)), y, @typeName(@TypeOf(y)) });
    std.debug.print("1/3 as f32 = {d}, type of 1.0/3.0 is {s}\n", .{ as_f32, @typeName(@TypeOf(third)) });
    // `const z: u8 = 256;` would be: error: type 'u8' cannot represent integer value '256'
}

// =====================================================================
// undefined
// =====================================================================
//
// `undefined` means "no meaningful value yet; reading it is a bug". It is
// how you declare a buffer you fill afterwards. In Debug builds the memory
// is set to 0xaa bytes to make mistakes visible, but that is a debugging
// aid, not a guarantee. Never read undefined memory.

fn firstSquares() [5]u32 {
    var out: [5]u32 = undefined;
    for (&out, 0..) |*slot, i| slot.* = @intCast(i * i);
    return out;
}

// =====================================================================
// Destructuring
// =====================================================================
//
// Tuples, arrays and vectors can be split into several bindings at once.
// Each target can be a new const/var or an existing variable; `_` drops one.

fn divmod(a: u32, b: u32) struct { u32, u32 } {
    return .{ a / b, a % b };
}

fn destructuring() void {
    const q, const r = divmod(17, 5);
    std.debug.print("17 / 5 = {d} remainder {d}\n", .{ q, r });
    var x: i32 = 1;
    var y: i32 = 2;
    // Pitfall: `x, y = .{ y, x };` does NOT swap in Zig 0.17. The tuple is
    // built directly in its result location, so `x` is overwritten before
    // `x` is read for the second element and both end up 2. Copy first:
    const old: struct { i32, i32 } = .{ x, y };
    x, y = .{ old[1], old[0] };
    std.debug.print("after swap x = {d}, y = {d}\n", .{ x, y });
    _, const last = [2]u8{ 9, 8 };
    std.debug.print("last = {d}\n", .{last});
}

// =====================================================================
// Blocks as expressions; no shadowing
// =====================================================================
//
// A labeled block `blk: { ... break :blk value; }` is an expression. Zig
// does NOT allow shadowing: a local cannot have the same name as another
// local in an enclosing scope (or a top-level declaration). Pick new names.

fn clampedDouble(n: u32) u32 {
    const doubled = blk: {
        const d = n * 2;
        if (d > 100) break :blk 100;
        break :blk d;
    };
    return doubled;
}

test "constants and literals" {
    try std.testing.expectEqual(4, small);
    try std.testing.expectEqual(42, answer);
    try std.testing.expectEqual(255, 0xff);
    try std.testing.expectEqual(65, 'A');
}

test "undefined buffer filled before use" {
    try std.testing.expectEqual([5]u32{ 0, 1, 4, 9, 16 }, firstSquares());
}

test "destructuring a tuple" {
    const q, const r = divmod(17, 5);
    try std.testing.expectEqual(3, q);
    try std.testing.expectEqual(2, r);
}

test "labeled block expression" {
    try std.testing.expectEqual(60, clampedDouble(30));
    try std.testing.expectEqual(100, clampedDouble(80));
}

test "@as and @TypeOf" {
    const v = @as(i16, -3);
    try std.testing.expect(@TypeOf(v) == i16);
    try std.testing.expect(@TypeOf(1.5) == comptime_float);
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return the number of seconds in `days` days (86400 per day) as a u64.
/// Hint: `days` is u32; widen it first: `@as(u64, days) * 86400`.
pub fn secondsIn(days: u32) error{Todo}!u64 {
    _ = days;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return the pair swapped: (a, b) becomes (b, a).
/// Hint: return a tuple literal `.{ b, a }`.
pub fn swapPair(a: i32, b: i32) error{Todo}!struct { i32, i32 } {
    _ = a;
    _ = b;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return an array of 4 bytes where element i is `start + i`.
/// Hint: declare `var out: [4]u8 = undefined;` and fill it in a for loop
/// over `&out, 0..`; convert the index with `@intCast(i)`.
pub fn countUp(start: u8) error{Todo}![4]u8 {
    _ = start;
    return error.Todo;
}

test "exercise 1: secondsIn" {
    const got = secondsIn(2) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(172800, got);
    try std.testing.expectEqual(@as(u64, 4_000_000_000) * 86400, try secondsIn(4_000_000_000));
}

test "exercise 2: swapPair" {
    const got = swapPair(1, 2) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(2, got[0]);
    try std.testing.expectEqual(1, got[1]);
}

test "exercise 3: countUp" {
    const got = countUp(10) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual([4]u8{ 10, 11, 12, 13 }, got);
}
