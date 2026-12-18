//! Lesson 09: Structs, methods and anonymous structs
//!
//! A struct groups named fields. Zig structs are also *namespaces*: they can
//! hold constants, functions and nested types next to their fields. There
//! are no classes, no constructors, no inheritance and no destructors:
//!
//!   * a "method" is just a function declared inside the struct whose first
//!     parameter is the struct (or a pointer to it); `p.len()` is sugar for
//!     `Point.len(p)`;
//!   * a "constructor" is, by convention, a function named `init` that
//!     returns the struct;
//!   * cleanup is, by convention, a `deinit` method you call yourself
//!     (usually with `defer`, lesson 13).
//!
//! The compiler is free to reorder the fields of a plain `struct` for a
//! better memory layout. When the layout matters (C interop, file formats)
//! use `extern struct` or `packed struct` (lesson 17).
//!
//! Every Zig source file is itself a struct: the top-level declarations of
//! this file are the members of a struct named `lesson09_structs`.

const std = @import("std");

pub fn main() void {
    std.debug.print("== Fields, defaults and methods ==\n", .{});
    methods();

    std.debug.print("\n== Decl literals: .init(...) and .origin ==\n", .{});
    declLiterals();

    std.debug.print("\n== Namespaces and @This ==\n", .{});
    namespaces();

    std.debug.print("\n== Anonymous structs and tuples ==\n", .{});
    anonymous();

    std.debug.print("\n== Copies, pointers and equality ==\n", .{});
    copies();
}

// =====================================================================
// Fields, defaults and methods
// =====================================================================

const Point = struct {
    // Fields: `name: Type`, optionally with a default value.
    x: f64 = 0,
    y: f64 = 0,

    // Declarations inside a struct: constants...
    pub const origin: Point = .{};

    // ...and functions. `init` is the conventional constructor name.
    pub fn init(x: f64, y: f64) Point {
        // `.{ ... }` is a struct literal whose type comes from the return
        // type ("result location"); no need to write `Point{ ... }`.
        return .{ .x = x, .y = y };
    }

    // Takes `self` by value: a read-only copy (the compiler may pass a
    // reference behind the scenes, but you cannot modify it).
    pub fn length(self: Point) f64 {
        return @sqrt(self.x * self.x + self.y * self.y);
    }

    // Takes a pointer to modify the struct in place.
    pub fn scale(self: *Point, factor: f64) void {
        self.x *= factor; // field access auto-dereferences the pointer
        self.y *= factor;
    }

    pub fn add(a: Point, b: Point) Point {
        return .{ .x = a.x + b.x, .y = a.y + b.y };
    }
};

fn methods() void {
    var p = Point{ .x = 3, .y = 4 };
    std.debug.print("p = {any}, length = {d}\n", .{ p, p.length() });
    p.scale(2); // Zig takes &p automatically because `scale` wants *Point
    std.debug.print("after scale(2): {any}\n", .{p});
    // The method call is sugar for calling the function in the namespace:
    std.debug.print("Point.length(p) = {d}\n", .{Point.length(p)});
    const defaults: Point = .{ .y = 1 }; // x takes its default value 0
    std.debug.print("with defaults: {any}\n", .{defaults});
    // Every field without a default must be given: `Point{ .x = 1 }` is
    // fine here only because y has a default.
}

// =====================================================================
// Decl literals
// =====================================================================
//
// When the expected type is known, `.name` looks up `name` among the
// *declarations* of that type. So `.origin` means `Point.origin` and
// `.init(1, 2)` means `Point.init(1, 2)`. This is called a decl literal; it
// keeps code short when the type is written on the left:
//
//   var list: std.ArrayList(u8) = .empty;
//   var w: std.Io.Writer = .fixed(&buf);
fn declLiterals() void {
    const a: Point = .origin;
    const b: Point = .init(1, 2);
    const c = Point.add(a, b);
    std.debug.print("a = {any}\nb = {any}\nc = {any}\n", .{ a, b, c });
}

// =====================================================================
// Namespaces and @This
// =====================================================================
//
// A struct with no fields is a pure namespace (Zig's answer to "static
// classes" or modules). `@This()` returns the innermost enclosing type,
// useful in anonymous or generic structs that have no name to refer to.

const Temperature = struct {
    pub const freezing_c = 0.0;
    pub fn cToF(c: f64) f64 {
        return c * 9.0 / 5.0 + 32.0;
    }
};

const Counter = struct {
    const Self = @This(); // a common idiom
    count: u32 = 0,

    pub fn bump(self: *Self) void {
        self.count += 1;
    }
};

fn namespaces() void {
    std.debug.print("{d} C = {d} F\n", .{ Temperature.freezing_c, Temperature.cToF(Temperature.freezing_c) });
    var counter: Counter = .{};
    counter.bump();
    counter.bump();
    std.debug.print("counter.count = {d}\n", .{counter.count});
    // Types are values at compile time; @typeName shows the full name.
    std.debug.print("type name: {s}\n", .{@typeName(Counter)});
    std.debug.print("@FieldType(Point, \"x\") = {s}\n", .{@typeName(@FieldType(Point, "x"))});
}

// =====================================================================
// Anonymous structs and tuples
// =====================================================================
//
// `.{ .a = 1, .b = "x" }` without a known result type creates a value of a
// new anonymous struct type. `.{ 1, "x" }` (no field names) is a *tuple*:
// a struct whose fields are named 0, 1, 2... Tuples are what std.debug.print
// takes as its argument list. Tuples can be indexed with a comptime-known
// index, iterated with `inline for`, and destructured.

fn minMax(values: []const i32) struct { i32, i32 } {
    var lo = values[0];
    var hi = values[0];
    for (values[1..]) |v| {
        lo = @min(lo, v);
        hi = @max(hi, v);
    }
    return .{ lo, hi };
}

fn anonymous() void {
    const anon = .{ .name = "Zig", .year = 2016 };
    std.debug.print("anon.name = {s}, anon.year = {d}\n", .{ anon.name, anon.year });

    const tuple = .{ 42, "text", true };
    std.debug.print("tuple[0] = {d}, tuple[1] = {s}, len = {d}\n", .{ tuple[0], tuple[1], tuple.len });
    inline for (tuple, 0..) |field, i| {
        std.debug.print("  field {d} has type {s}\n", .{ i, @typeName(@TypeOf(field)) });
    }

    // Destructuring a returned tuple into two constants:
    const lo, const hi = minMax(&.{ 4, -2, 9, 0 });
    std.debug.print("minMax: lo = {d}, hi = {d}\n", .{ lo, hi });
}

// =====================================================================
// Copies, pointers and equality
// =====================================================================
//
// Assigning a struct copies it. To share one, take a pointer. Structs have
// no `==`; compare fields yourself or use std.meta.eql, which compares
// field by field.
fn copies() void {
    var a: Point = .init(1, 1);
    var b = a; // a copy
    b.x = 100;
    const pa = &a; // a pointer: changes go to `a`
    pa.y = 50;
    std.debug.print("a = {any}\nb = {any}\n", .{ a, b });
    std.debug.print("std.meta.eql(a, a) = {}, std.meta.eql(a, b) = {}\n", .{ std.meta.eql(a, a), std.meta.eql(a, b) });
    std.debug.print("@sizeOf(Point) = {d} bytes\n", .{@sizeOf(Point)});
}

// ---------------------------------------------------------------------
// Tests of the examples
// ---------------------------------------------------------------------

test "methods and defaults" {
    var p: Point = .init(3, 4);
    try std.testing.expectEqual(5.0, p.length());
    p.scale(2);
    try std.testing.expectEqual(Point{ .x = 6, .y = 8 }, p);
    const d: Point = .{ .y = 1 };
    try std.testing.expectEqual(0.0, d.x);
}

test "decl literals" {
    const o: Point = .origin;
    try std.testing.expectEqual(Point.origin, o);
    try std.testing.expectEqual(Point{ .x = 4, .y = 6 }, Point.add(.init(1, 2), .init(3, 4)));
}

test "tuples destructure" {
    const lo, const hi = minMax(&.{ 3, 1, 2 });
    try std.testing.expectEqual(1, lo);
    try std.testing.expectEqual(3, hi);
}

test "counter uses @This" {
    var c: Counter = .{};
    c.bump();
    try std.testing.expectEqual(1, c.count);
}

// =====================================================================
// Exercises
// =====================================================================

/// A rectangle given by its width and height, used by the exercises.
pub const Rect = struct {
    w: u32,
    h: u32,

    /// Exercise 1.
    /// TODO: return the area (w * h).
    /// Hint: a method is a normal function; use self.w and self.h.
    pub fn area(self: Rect) error{Todo}!u32 {
        _ = self;
        return error.Todo;
    }

    /// Exercise 2.
    /// TODO: make the rectangle twice as wide and twice as tall, in place.
    /// Return `{}` (void) when done.
    /// Hint: the parameter is a pointer (*Rect), so assign to self.w.
    pub fn double(self: *Rect) error{Todo}!void {
        _ = self;
        return error.Todo;
    }

    /// Exercise 3.
    /// TODO: return a square Rect whose sides are both `side`, so that
    /// `const r: Rect = try .square(5);` works (a decl literal).
    /// Hint: return .{ .w = side, .h = side };
    pub fn square(side: u32) error{Todo}!Rect {
        _ = side;
        return error.Todo;
    }
};

/// Exercise 4.
/// TODO: return a tuple holding the sum and the product of `a` and `b`, in
/// that order: sumProduct(3, 4) gives .{ 7, 12 }.
/// Hint: the return type is already a tuple type; `return .{ x, y };`.
pub fn sumProduct(a: i64, b: i64) error{Todo}!struct { i64, i64 } {
    _ = a;
    _ = b;
    return error.Todo;
}

test "exercise 1: Rect.area" {
    const r: Rect = .{ .w = 3, .h = 5 };
    const got = r.area() catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(15, got);
}

test "exercise 2: Rect.double" {
    var r: Rect = .{ .w = 3, .h = 5 };
    r.double() catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(Rect{ .w = 6, .h = 10 }, r);
}

test "exercise 3: Rect.square" {
    const r: Rect = Rect.square(5) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(Rect{ .w = 5, .h = 5 }, r);
    const s: Rect = try .square(2);
    try std.testing.expectEqual(2, s.h);
}

test "exercise 4: sumProduct" {
    const s, const p = sumProduct(3, 4) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(7, s);
    try std.testing.expectEqual(12, p);
}
