//! Lesson 05: Functions
//!
//! A Zig function is declared with `fn name(param: Type, ...) ReturnType`.
//! Things worth knowing early:
//!   * Parameters are immutable. To change a value, copy it into a `var`, or
//!     take a pointer (`*T`) to the caller's variable.
//!   * Parameters are "pass by value" semantically, but for structs and
//!     arrays the compiler may pass a reference behind the scenes, since the
//!     callee cannot modify them anyway. You do not need `const T&` tricks.
//!   * `pub` makes a declaration visible to other files that `@import` this
//!     one. Without it, a function is private to its file.
//!   * There is no overloading and no default arguments. The idiom for
//!     optional settings is a struct parameter with default field values,
//!     called with `.{ .field = value }`.
//!   * `anytype` parameters make a function generic: it is instantiated for
//!     each argument type at compile time (more in lesson 14).
//!   * `comptime` parameters must be known at compile time; `type`
//!     parameters are how generic code receives types.
//!   * Functions are values: `*const fn (i32) i32` is a function pointer.
//!   * `noreturn` is the return type of functions that never return
//!     (they exit, panic or loop forever).
//!   * `inline fn` forces inlining at every call site. It is not a hint;
//!     use it rarely, mostly to make arguments comptime-known.
//!   * Errors are returned as values (`!T`), lesson 12.

const std = @import("std");

pub fn main() void {
    std.debug.print("== Basics ==\n", .{});
    std.debug.print("square(7) = {d}, hypot(3, 4) = {d}\n", .{ square(7), hypot(3, 4) });

    std.debug.print("\n== Parameters are immutable; pointers modify ==\n", .{});
    var counter: u32 = 10;
    increment(&counter);
    increment(&counter);
    std.debug.print("counter after two increments = {d}\n", .{counter});
    const p = Point{ .x = 1, .y = 2 };
    std.debug.print("moved(p) = ({d}, {d}); p is still ({d}, {d})\n", .{ moved(p).x, moved(p).y, p.x, p.y });

    std.debug.print("\n== Options struct instead of default arguments ==\n", .{});
    std.debug.print("{s}\n", .{repeatChar(&buffer, 'x', .{})});
    std.debug.print("{s}\n", .{repeatChar(&buffer, '-', .{ .count = 10 })});

    std.debug.print("\n== Recursion ==\n", .{});
    std.debug.print("factorial(10) = {d}, fib(20) = {d}\n", .{ factorial(10), fib(20) });

    std.debug.print("\n== anytype and comptime parameters ==\n", .{});
    std.debug.print("double(21) = {d}, double(1.25) = {d}\n", .{ double(@as(i32, 21)), double(@as(f64, 1.25)) });
    std.debug.print("maxOf(u8, 3, 200) = {d}, maxOf(f32, -1, -2) = {d}\n", .{ maxOf(u8, 3, 200), maxOf(f32, -1, -2) });

    std.debug.print("\n== Function pointers ==\n", .{});
    const ops = [_]Op{
        .{ .name = "add", .f = add },
        .{ .name = "sub", .f = sub },
        .{ .name = "mul", .f = mul },
    };
    for (ops) |op| std.debug.print("{s}(6, 3) = {d}\n", .{ op.name, op.f(6, 3) });
    std.debug.print("applyTwice(square, 3) = {d}\n", .{applyTwice(square, 3)});

    std.debug.print("\n== Functions in a namespace and inline fn ==\n", .{});
    std.debug.print("Temperature.toFahrenheit(100) = {d}\n", .{Temperature.toFahrenheit(100)});
    std.debug.print("cube(3) = {d} (inline)\n", .{cube(3)});
}

// =====================================================================
// Basics
// =====================================================================

fn square(x: i32) i32 {
    return x * x;
}

fn hypot(a: f64, b: f64) f64 {
    return @sqrt(a * a + b * b);
}

// =====================================================================
// Immutability and pointers
// =====================================================================
//
// `n.* += 1` dereferences the pointer. `x = 5;` on a parameter would be
// "error: cannot assign to constant".

fn increment(n: *u32) void {
    n.* += 1;
}

const Point = struct { x: i32, y: i32 };

/// Returns a moved copy. The caller's point is unchanged.
fn moved(p: Point) Point {
    var q = p; // copy into a var to modify it
    q.x += 10;
    q.y += 10;
    return q;
}

// =====================================================================
// Options struct
// =====================================================================

var buffer: [64]u8 = undefined;

const RepeatOptions = struct {
    count: usize = 5,
    brackets: bool = true,
};

/// Fills `buf` with `count` copies of `c`, optionally in brackets.
fn repeatChar(buf: []u8, c: u8, options: RepeatOptions) []const u8 {
    var len: usize = 0;
    if (options.brackets) {
        buf[len] = '[';
        len += 1;
    }
    for (0..options.count) |_| {
        buf[len] = c;
        len += 1;
    }
    if (options.brackets) {
        buf[len] = ']';
        len += 1;
    }
    return buf[0..len];
}

// =====================================================================
// Recursion
// =====================================================================
//
// Recursion works as usual. Zig cannot yet prove a bound on stack usage
// for recursive calls, so deep recursion can overflow the stack; prefer
// loops for unbounded depth.

fn factorial(n: u64) u64 {
    return if (n <= 1) 1 else n * factorial(n - 1);
}

fn fib(n: u32) u64 {
    if (n < 2) return n;
    var a: u64 = 0;
    var b: u64 = 1;
    for (1..n) |_| {
        const next = a + b;
        a = b;
        b = next;
    }
    return b;
}

// =====================================================================
// anytype and comptime
// =====================================================================
//
// `double(x: anytype)` is compiled separately for each argument type. The
// body must work for that type, otherwise you get a compile error at the
// call site. `@TypeOf(x)` names the type inside the function.
//
// `maxOf(comptime T: type, ...)` takes the type explicitly, which documents
// intent and lets later parameters use it.

fn double(x: anytype) @TypeOf(x) {
    return x * 2;
}

fn maxOf(comptime T: type, a: T, b: T) T {
    return if (a > b) a else b;
}

// =====================================================================
// Function pointers
// =====================================================================
//
// A function *body type* is `fn (i32, i32) i32`; a pointer to one is
// `*const fn (i32, i32) i32`. Naming a function gives you its value, which
// coerces to the pointer type. Function pointers are runtime values;
// passing the function itself as a `comptime` parameter lets the compiler
// inline it instead.

const BinOp = *const fn (i32, i32) i32;

const Op = struct {
    name: []const u8,
    f: BinOp,
};

fn add(a: i32, b: i32) i32 {
    return a + b;
}
fn sub(a: i32, b: i32) i32 {
    return a - b;
}
fn mul(a: i32, b: i32) i32 {
    return a * b;
}

fn applyTwice(comptime f: fn (i32) i32, x: i32) i32 {
    return f(f(x));
}

// =====================================================================
// Namespaces, inline fn and noreturn
// =====================================================================
//
// A struct with no fields is just a namespace for functions and constants
// (every file is one too). Call as `Temperature.toFahrenheit(...)`.

const Temperature = struct {
    pub fn toFahrenheit(celsius: f64) f64 {
        return celsius * 9.0 / 5.0 + 32.0;
    }
};

inline fn cube(x: i64) i64 {
    return x * x * x;
}

/// A function returning `noreturn` never returns to its caller. Because
/// `noreturn` coerces to every type, `fail(...)` can be used where a value
/// is expected, e.g. `const v = opt orelse fail("missing");`.
/// It is not called in main: running this lesson must never fail.
fn fail(msg: []const u8) noreturn {
    std.debug.panic("fatal: {s}", .{msg});
}

/// Uses `fail` in an expression position; only for the type checker here.
fn mustBePositive(x: i32) i32 {
    return if (x > 0) x else fail("not positive");
}

test "basics" {
    try std.testing.expectEqual(49, square(7));
    try std.testing.expectEqual(5.0, hypot(3, 4));
}

test "pointer parameter" {
    var n: u32 = 1;
    increment(&n);
    try std.testing.expectEqual(2, n);
}

test "options struct" {
    var buf: [32]u8 = undefined;
    try std.testing.expectEqualStrings("[xxxxx]", repeatChar(&buf, 'x', .{}));
    try std.testing.expectEqualStrings("---", repeatChar(&buf, '-', .{ .count = 3, .brackets = false }));
}

test "recursion and generics" {
    try std.testing.expectEqual(3628800, factorial(10));
    try std.testing.expectEqual(6765, fib(20));
    try std.testing.expectEqual(42, double(@as(i32, 21)));
    try std.testing.expectEqual(200, maxOf(u8, 3, 200));
}

test "function pointers" {
    const f: BinOp = sub;
    try std.testing.expectEqual(3, f(6, 3));
    try std.testing.expectEqual(81, applyTwice(square, 3));
    try std.testing.expectEqual(5, mustBePositive(5));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return the greatest common divisor of a and b (gcd(12, 18) = 6),
/// using recursion: gcd(a, 0) = a, gcd(a, b) = gcd(b, a % b).
/// Hint: the recursive call returns an error union too; use `try`.
pub fn gcd(a: u64, b: u64) error{Todo}!u64 {
    _ = a;
    _ = b;
    return error.Todo;
}

/// Exercise 2.
/// TODO: apply `f` to every element of `xs` in place.
/// Hint: `for (xs) |*x| x.* = f(x.*);`
pub fn mapInPlace(xs: []i32, f: *const fn (i32) i32) error{Todo}!void {
    _ = xs;
    _ = f;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return the sum of all elements of `xs`, for any numeric element
/// type. `xs` is a slice like `[]const u8` or `[]const f64`.
/// Hint: the element type is `@TypeOf(xs[0])`, but that fails for empty
/// slices; use `std.meta.Elem(@TypeOf(xs))` and start from 0.
pub fn sumAll(xs: anytype) error{Todo}!std.meta.Elem(@TypeOf(xs)) {
    // (`xs` already counts as used: the return type mentions it.)
    return error.Todo;
}

test "exercise 1: gcd" {
    const got = gcd(12, 18) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(6, got);
    try std.testing.expectEqual(1, try gcd(17, 5));
    try std.testing.expectEqual(9, try gcd(9, 0));
}

fn negate(x: i32) i32 {
    return -x;
}

test "exercise 2: mapInPlace" {
    var xs = [_]i32{ 1, -2, 3 };
    mapInPlace(&xs, negate) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual([_]i32{ -1, 2, -3 }, xs);
}

test "exercise 3: sumAll" {
    const ints: []const u32 = &.{ 1, 2, 3, 4 };
    const got = sumAll(ints) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(10, got);
    const floats: []const f64 = &.{ 0.5, 0.25 };
    try std.testing.expectEqual(0.75, try sumAll(floats));
    const empty: []const i8 = &.{};
    try std.testing.expectEqual(0, try sumAll(empty));
}
