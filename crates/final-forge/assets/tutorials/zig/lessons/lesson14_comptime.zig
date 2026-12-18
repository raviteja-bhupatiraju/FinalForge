//! Lesson 14: comptime: types as values, generics and reflection
//!
//! `comptime` is Zig's big idea. Instead of a separate macro language, a
//! template language and a reflection API, Zig lets you run *ordinary Zig
//! code* while compiling. The compiler contains an interpreter: any
//! expression whose inputs are known at compile time can be evaluated there.
//!
//! Three consequences shape the whole language:
//!
//! * Types are values. `i32`, `[]const u8` or a struct are values of type
//!   `type`. You can store them in constants, pass them to functions and
//!   return them. A value of type `type` only exists at compile time.
//! * Generics are just functions that take a `comptime T: type` parameter.
//!   A generic container is a function that *returns a struct type*:
//!   `fn List(comptime T: type) type { return struct { ... }; }`.
//!   There is no special template syntax: `std.ArrayList(u8)` is a call.
//! * Reflection is `@typeInfo(T)`, which returns a plain tagged union
//!   (`std.lang.Type`, also reachable as `std.builtin.Type`) describing the
//!   type. Combined with `inline for` you can walk struct fields and
//!   generate code for each one, all before the program runs.
//!
//! Compared to C++ templates, Zig generic code is type-checked when it is
//! *instantiated*, and errors read like normal errors. Compared to Rust,
//! there are no trait bounds: a generic function simply fails to compile
//! (with a message you can write yourself using `@compileError`) when the
//! type does not have what it needs.
//!
//! The cost: comptime code is interpreted, so it is slower than runtime
//! code, and there is a limit on loop iterations (1000 backward branches by
//! default) that `@setEvalBranchQuota` raises.

const std = @import("std");

pub fn main() void {
    std.debug.print("== comptime values and blocks ==\n", .{});
    std.debug.print("fib(20) computed while compiling: {d}\n", .{fib20});
    std.debug.print("first squares table: {any}\n", .{squares[0..6]});
    std.debug.print("sum of 1..2000 at comptime: {d}\n", .{big_sum});

    std.debug.print("\n== Types are values ==\n", .{});
    const T = pickInt(true);
    std.debug.print("pickInt(true) = {s}, pickInt(false) = {s}\n", .{ @typeName(T), @typeName(pickInt(false)) });
    std.debug.print("@Int(.unsigned, 12) = {s}\n", .{@typeName(@Int(.unsigned, 12))});

    std.debug.print("\n== Generic functions ==\n", .{});
    std.debug.print("maxOf(i32, 3, 9) = {d}, maxOf(f64, 2.5, -1) = {d}\n", .{ maxOf(i32, 3, 9), maxOf(f64, 2.5, -1) });
    std.debug.print("sumAll(&[_]u8{{1,2,3}}) = {d}\n", .{sumAll(&[_]u8{ 1, 2, 3 })});
    std.debug.print("describe(42) = {s}, describe(\"hi\") = {s}, describe(1.5) = {s}\n", .{ describe(42), describe("hi"), describe(1.5) });

    std.debug.print("\n== Generic containers: fn (comptime T: type) type ==\n", .{});
    var stack: Stack(u16, 4) = .empty;
    stack.push(10) catch {};
    stack.push(20) catch {};
    std.debug.print("Stack(u16, 4) holds {d} items, pop -> {?d}, pop -> {?d}, pop -> {?d}\n", .{ stack.len, stack.pop(), stack.pop(), stack.pop() });
    std.debug.print("type name: {s}\n", .{@typeName(Stack(u16, 4))});

    std.debug.print("\n== Reflection with @typeInfo ==\n", .{});
    printFields(Config);
    const cfg: Config = .{ .name = "server", .port = 8080, .verbose = true };
    std.debug.print("countFieldsOfType(Config, bool) = {d}\n", .{countFieldsOfType(Config, bool)});
    std.debug.print("@field(cfg, \"port\") = {d}\n", .{@field(cfg, "port")});
    std.debug.print("@hasField(Config, \"port\") = {}, @hasDecl(Config, \"default_port\") = {}\n", .{ @hasField(Config, "port"), @hasDecl(Config, "default_port") });
    std.debug.print("fn add has {d} parameters\n", .{@typeInfo(@TypeOf(add)).@"fn".param_types.len});

    std.debug.print("\n== Building types: @Struct, @Enum, @Tuple ==\n", .{});
    const p: Point3 = .{ .x = 1, .y = 2, .z = 3 };
    std.debug.print("Point3 = {any}\n", .{p});
    std.debug.print("Fruit tags: {t} {t}\n", .{ Fruit.apple, Fruit.pear });
    const tup: @Tuple(&.{ u8, bool }) = .{ 7, true };
    std.debug.print("tuple: {any}\n", .{tup});
}

// =====================================================================
// comptime values and blocks
// =====================================================================
//
// Top-level `const` initializers are always evaluated at compile time. A
// `comptime { ... }` block or a `comptime expr` forces compile-time
// evaluation anywhere. Inside, `comptime var` is a variable that lives only
// in the compiler; it can even hold types.

fn fib(n: u32) u64 {
    var a: u64 = 0;
    var b: u64 = 1;
    for (0..n) |_| {
        const next = a + b;
        a = b;
        b = next;
    }
    return a;
}

/// The call runs in the compiler; the executable only contains 6765.
/// (A naive recursive fib would hit the branch quota: every comptime call
/// and loop iteration counts towards it.)
const fib20 = fib(20);

/// A lookup table generated at compile time by a labeled block.
const squares = blk: {
    var table: [16]u32 = undefined;
    for (&table, 0..) |*slot, i| slot.* = @intCast(i * i);
    break :blk table;
};

/// Loops longer than 1000 backward branches need a bigger quota.
const big_sum = blk: {
    @setEvalBranchQuota(5000);
    var total: u64 = 0;
    var i: u64 = 1;
    while (i <= 2000) : (i += 1) total += i;
    break :blk total;
};

// =====================================================================
// Types are values
// =====================================================================

/// A function that returns a *type*. It can only be called at comptime,
/// because its result type is `type`.
fn pickInt(comptime signed: bool) type {
    return if (signed) i64 else u64;
}

// =====================================================================
// Generic functions
// =====================================================================
//
// `comptime T: type` makes a parameter compile-time known; the compiler
// creates one copy of the function per distinct T ("monomorphization").

fn maxOf(comptime T: type, a: T, b: T) T {
    return if (a > b) a else b;
}

/// `anytype` infers the parameter type from the argument. `@TypeOf(x)`
/// recovers it. Anything that a `for` loop accepts and whose items add to
/// a u64 works: arrays, slices, pointers to arrays.
fn sumAll(items: anytype) u64 {
    var total: u64 = 0;
    for (items) |item| total += item;
    return total;
}

/// Branching on a type at compile time. Only the taken branch is compiled
/// for each instantiation, so the other branches may use features the type
/// does not have.
fn describe(value: anytype) []const u8 {
    return switch (@typeInfo(@TypeOf(value))) {
        .int, .comptime_int => "an integer",
        .float, .comptime_float => "a float",
        .pointer => "a pointer (maybe a string)",
        else => "something else",
    };
}

// =====================================================================
// Generic containers
// =====================================================================
//
// A struct type returned from a function is a generic container. `@This()`
// names the struct being defined, from inside it.

fn Stack(comptime T: type, comptime capacity: usize) type {
    if (capacity == 0) @compileError("Stack capacity must be at least 1");
    return struct {
        const Self = @This();
        items: [capacity]T = undefined,
        len: usize = 0,

        pub const empty: Self = .{};

        pub fn push(self: *Self, value: T) error{Full}!void {
            if (self.len == capacity) return error.Full;
            self.items[self.len] = value;
            self.len += 1;
        }

        pub fn pop(self: *Self) ?T {
            if (self.len == 0) return null;
            self.len -= 1;
            return self.items[self.len];
        }
    };
}

// =====================================================================
// Reflection
// =====================================================================
//
// In Zig 0.17 `@typeInfo(T).@"struct"` describes fields as parallel
// arrays: `field_names`, `field_types` and `field_attrs` (default values,
// alignment, comptime-ness), plus `decl_names` for the declarations.
// `inline for` unrolls a loop at compile time, which is required here
// because each field has a different type.

const Config = struct {
    name: []const u8,
    port: u16 = default_port,
    verbose: bool = false,
    pub const default_port = 80;
};

fn printFields(comptime T: type) void {
    const info = @typeInfo(T).@"struct";
    std.debug.print("{s} has {d} fields:\n", .{ @typeName(T), info.field_names.len });
    inline for (info.field_names, info.field_types, info.field_attrs) |name, FieldT, attrs| {
        const has_default = attrs.default_value_ptr != null;
        std.debug.print("  {s}: {s} (default: {})\n", .{ name, @typeName(FieldT), has_default });
    }
}

fn countFieldsOfType(comptime T: type, comptime Wanted: type) usize {
    comptime var n: usize = 0;
    inline for (@typeInfo(T).@"struct".field_types) |FieldT| {
        if (FieldT == Wanted) n += 1;
    }
    return n;
}

fn add(a: i32, b: i32) i32 {
    return a + b;
}

// =====================================================================
// Building types
// =====================================================================
//
// Older Zig had one builtin, `@Type(info)`, to turn a `std.builtin.Type`
// value back into a type. Zig 0.17 replaced it with focused builtins:
// `@Int`, `@Struct`, `@Union`, `@Enum`, `@Tuple`, `@Pointer`, `@Fn` and
// `@EnumLiteral`. They take the pieces as arguments.

const Point3 = @Struct(
    .auto, // layout: .auto, .@"extern" or .@"packed"
    null, // backing integer (packed only)
    &.{ "x", "y", "z" },
    &.{ i32, i32, i32 },
    &@splat(.{}), // default attributes for every field
);

const Fruit = @Enum(u8, .exhaustive, &.{ "apple", "pear" }, &.{ 0, 1 });

// =====================================================================
// Tests
// =====================================================================

test "comptime values" {
    try std.testing.expectEqual(6765, fib20);
    try std.testing.expectEqual(49, squares[7]);
    try std.testing.expectEqual(2001000, big_sum);
}

test "generic functions" {
    try std.testing.expectEqual(9, maxOf(i32, 3, 9));
    try std.testing.expectEqual(6, sumAll(&[_]u8{ 1, 2, 3 }));
    try std.testing.expectEqualStrings("a float", describe(@as(f32, 1)));
    try std.testing.expect(pickInt(true) == i64);
}

test "generic stack" {
    var s: Stack(u8, 2) = .empty;
    try s.push(1);
    try s.push(2);
    try std.testing.expectError(error.Full, s.push(3));
    try std.testing.expectEqual(2, s.pop().?);
}

test "reflection" {
    try std.testing.expectEqual(1, countFieldsOfType(Config, bool));
    try std.testing.expect(@hasDecl(Config, "default_port"));
    const p: Point3 = .{ .x = 1, .y = 2, .z = 3 };
    try std.testing.expectEqual(2, @field(p, "y"));
    try std.testing.expectEqual(1, @backingInt(Fruit.pear));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return the number of fields of the struct type `T`.
/// Hint: `@typeInfo(T).@"struct".field_names.len`.
pub fn fieldCount(comptime T: type) error{Todo}!usize {
    _ = T;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return the sum of all fields of `value`, a struct whose fields are
/// all integers. Convert each field to i64 before adding.
/// Hint: `inline for` over `field_names` and `@field(value, name)`.
pub fn sumFields(value: anytype) error{Todo}!i64 {
    _ = value;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return a type `Pair(T)`: a struct with fields `first: T` and
/// `second: T` and a method `pub fn swap(self: @This()) @This()` that returns
/// the pair with the fields exchanged. The stub returns `void` so it compiles.
/// Hint: `return struct { first: T, second: T, pub fn swap(...) ... };`
pub fn Pair(comptime T: type) type {
    _ = T;
    return void;
}

test "exercise 1: fieldCount" {
    const got = fieldCount(Config) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(3, got);
    try std.testing.expectEqual(0, try fieldCount(struct {}));
}

test "exercise 2: sumFields" {
    const got = sumFields(.{ .a = @as(u8, 200), .b = @as(i32, -50), .c = @as(u64, 1000) }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(1150, got);
}

test "exercise 3: Pair" {
    const P = Pair(i32);
    if (P == void) return error.SkipZigTest;
    const p: P = .{ .first = 1, .second = 2 };
    const q = p.swap();
    try std.testing.expectEqual(2, q.first);
    try std.testing.expectEqual(1, q.second);
}
