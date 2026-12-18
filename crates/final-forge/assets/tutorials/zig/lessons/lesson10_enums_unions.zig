//! Lesson 10: Enums, unions and tagged unions
//!
//! An `enum` is a set of named values. Each value (a *tag*) is backed by an
//! integer; you may choose the integer type and the values. Enums can have
//! methods and declarations, just like structs.
//!
//! A `union` stores *one* of several fields in the same memory. A bare
//! union does not remember which field is active (reading the wrong one is
//! safety-checked illegal behavior in Debug builds). Almost always you want a
//! *tagged union*, `union(enum)`: it carries an enum tag saying which field
//! is active, and `switch` can unpack it. That is Zig's version of Rust's
//! enums with data, Swift's enums with associated values, or a "sum type" /
//! "variant" in other languages.
//!
//! `switch` on an enum or a tagged union must be exhaustive: forget a case
//! and the program does not compile. That is the main reason to prefer them
//! over integer constants.

const std = @import("std");

pub fn main() void {
    std.debug.print("== Enums ==\n", .{});
    enums();

    std.debug.print("\n== Explicit tag types and values ==\n", .{});
    explicitTags();

    std.debug.print("\n== Non-exhaustive enums ==\n", .{});
    nonExhaustive();

    std.debug.print("\n== Tagged unions ==\n", .{});
    taggedUnions();

    std.debug.print("\n== Modifying the payload through a pointer capture ==\n", .{});
    pointerCapture();

    std.debug.print("\n== A bare union ==\n", .{});
    bareUnion();
}

// =====================================================================
// Enums
// =====================================================================

const Direction = enum {
    north,
    east,
    south,
    west,

    // Methods work like struct methods.
    pub fn turnRight(self: Direction) Direction {
        return switch (self) {
            .north => .east,
            .east => .south,
            .south => .west,
            .west => .north,
        };
    }

    pub fn isVertical(self: Direction) bool {
        return self == .north or self == .south;
    }
};

fn enums() void {
    // `.north` is an *enum literal*: its type comes from the context.
    var d: Direction = .north;
    std.debug.print("d = {t}, vertical? {}\n", .{ d, d.isVertical() });
    d = d.turnRight();
    std.debug.print("after turnRight: {t}\n", .{d});
    // @tagName gives the name as a string; {t} in format strings does the same.
    std.debug.print("@tagName(.west) = {s}\n", .{@tagName(Direction.west)});
    // @intFromEnum gives the integer behind the tag (0, 1, 2... by default).
    std.debug.print("@intFromEnum(.south) = {d}\n", .{@backingInt(Direction.south)});
    // Iterating over all tags at compile time:
    std.debug.print("all directions:", .{});
    inline for (@typeInfo(Direction).@"enum".field_names) |name| std.debug.print(" {s}", .{name});
    std.debug.print("\n", .{});
    // std.meta.stringToEnum parses a name back into a tag (or null).
    std.debug.print("stringToEnum(\"east\") = {?t}\n", .{std.meta.stringToEnum(Direction, "east")});
}

// =====================================================================
// Explicit tag types and values
// =====================================================================
//
// `enum(u8)` fixes the integer type; `= value` fixes a tag's value (later
// tags continue counting from there). @enumFromInt converts an integer back
// to an enum; in Debug builds an integer with no matching tag is caught as
// illegal behavior, so validate untrusted numbers first (std.enums or a
// switch, or std.enums.fromInt, which returns null for unknown numbers).
//
// Zig 0.17 also has @backingInt / @fromBackingInt, which convert enums,
// packed structs and packed unions to and from their backing integer; for
// an enum they do the same as @intFromEnum / @enumFromInt.
const HttpStatus = enum(u16) {
    ok = 200,
    created, // 201
    not_found = 404,
    teapot = 418,
};

fn explicitTags() void {
    std.debug.print("{t} = {d}, {t} = {d}\n", .{ HttpStatus.created, @backingInt(HttpStatus.created), HttpStatus.teapot, @backingInt(HttpStatus.teapot) });
    const s: HttpStatus = @fromBackingInt(@intCast(404));
    std.debug.print("@enumFromInt(404) = {t}\n", .{s});
    std.debug.print("@backingInt(.ok) = {d}\n", .{@backingInt(HttpStatus.ok)});
    std.debug.print("std.enums.fromInt(HttpStatus, 500) = {?t}\n", .{std.enums.fromInt(HttpStatus, 500)});
    std.debug.print("@sizeOf(HttpStatus) = {d} bytes\n", .{@sizeOf(HttpStatus)});
}

// =====================================================================
// Non-exhaustive enums
// =====================================================================
//
// A final `_` field makes an enum non-exhaustive: every integer of the tag
// type is a valid value, named or not. Useful for values from the outside
// world (file formats, protocols) that may grow new codes. A switch on such
// an enum needs an `_ =>` prong (or `else`) for the unnamed values.
const Opcode = enum(u8) {
    nop = 0,
    push = 1,
    pop = 2,
    _,
};

fn describe(op: Opcode) []const u8 {
    return switch (op) {
        .nop => "no operation",
        .push => "push",
        .pop => "pop",
        _ => "unknown opcode",
    };
}

fn nonExhaustive() void {
    for ([_]u8{ 1, 2, 77 }) |byte| {
        const op: Opcode = @fromBackingInt(@intCast(byte)); // fine for every u8
        std.debug.print("byte {d}: {s}\n", .{ byte, describe(op) });
    }
}

// =====================================================================
// Tagged unions
// =====================================================================

const Shape = union(enum) {
    circle: f64, // radius
    rectangle: struct { w: f64, h: f64 },
    triangle: struct { base: f64, height: f64 },
    point, // a field of type void: a tag without data

    pub fn area(self: Shape) f64 {
        // `|r|` captures the payload of the active field.
        return switch (self) {
            .circle => |r| std.math.pi * r * r,
            .rectangle => |rect| rect.w * rect.h,
            .triangle => |t| 0.5 * t.base * t.height,
            .point => 0,
        };
    }
};

fn taggedUnions() void {
    const shapes = [_]Shape{
        .{ .circle = 1.0 },
        .{ .rectangle = .{ .w = 2, .h = 3 } },
        .{ .triangle = .{ .base = 4, .height = 5 } },
        .point,
    };
    for (shapes) |s| {
        // std.meta.activeTag (or comparing with an enum literal) gives the tag.
        std.debug.print("{t:<9} area = {d:.2}\n", .{ std.meta.activeTag(s), s.area() });
    }
    // Comparing a tagged union with an enum literal compares the tag.
    std.debug.print("shapes[3] == .point? {}\n", .{shapes[3] == .point});
    // The tag type of a union(enum) is available as std.meta.Tag(Shape).
    const tag: std.meta.Tag(Shape) = .circle;
    std.debug.print("a tag value on its own: {t}\n", .{tag});
}

// =====================================================================
// Pointer captures
// =====================================================================
//
// Switching on a pointer to the union and capturing with `|*p|` gives a
// pointer to the payload, so you can change it in place.
const Value = union(enum) {
    int: i64,
    text: []const u8,
};

fn doubleInts(values: []Value) void {
    for (values) |*v| {
        switch (v.*) {
            .int => |*n| n.* *= 2,
            .text => {},
        }
    }
}

fn pointerCapture() void {
    var values = [_]Value{ .{ .int = 21 }, .{ .text = "hi" }, .{ .int = -4 } };
    doubleInts(&values);
    for (values) |v| switch (v) {
        .int => |n| std.debug.print("int {d}\n", .{n}),
        .text => |t| std.debug.print("text {s}\n", .{t}),
    };
}

// =====================================================================
// Bare unions
// =====================================================================
//
// Without a tag only you know which field is active. Assigning a whole new
// value `u = .{ .f = 1.5 }` switches the active field. Bare unions are
// mostly for C interop (`extern union`) and for reinterpreting bits in a
// `packed union`; prefer union(enum) in normal code.
const IntOrFloat = union {
    i: i32,
    f: f32,
};

fn bareUnion() void {
    var u: IntOrFloat = .{ .i = 7 };
    std.debug.print("u.i = {d}\n", .{u.i});
    u = .{ .f = 1.5 };
    std.debug.print("u.f = {d} (reading u.i now would be caught in Debug)\n", .{u.f});
}

// ---------------------------------------------------------------------
// Tests of the examples
// ---------------------------------------------------------------------

test "enum methods and conversions" {
    try std.testing.expectEqual(Direction.east, Direction.north.turnRight());
    try std.testing.expectEqualStrings("south", @tagName(Direction.south));
    try std.testing.expectEqual(201, @backingInt(HttpStatus.created));
    try std.testing.expectEqual(HttpStatus.teapot, @as(HttpStatus, @fromBackingInt(@intCast(418))));
}

test "non-exhaustive enums accept any value" {
    try std.testing.expectEqualStrings("unknown opcode", describe(@fromBackingInt(@intCast(200))));
    try std.testing.expectEqualStrings("pop", describe(.pop));
}

test "tagged union area and pointer capture" {
    try std.testing.expectEqual(6.0, (Shape{ .rectangle = .{ .w = 2, .h = 3 } }).area());
    var vals = [_]Value{.{ .int = 5 }};
    doubleInts(&vals);
    try std.testing.expectEqual(10, vals[0].int);
}

// =====================================================================
// Exercises
// =====================================================================

/// A traffic light used by exercise 1.
pub const Light = enum { red, yellow, green };

/// Exercise 1.
/// TODO: return the next light in the cycle red -> green -> yellow -> red.
/// Hint: `return switch (light) { .red => .green, ... };`
pub fn nextLight(light: Light) error{Todo}!Light {
    _ = light;
    return error.Todo;
}

/// Exercise 2.
/// TODO: convert a byte into an HttpStatus, returning null when the number
/// is not one of the named statuses (200, 201, 404, 418).
/// Hint: std.enums.fromInt(HttpStatus, code) does exactly this; or switch
/// on `code` and use @enumFromInt only for the known values.
pub fn statusFromCode(code: u16) error{Todo}!?HttpStatus {
    _ = code;
    return error.Todo;
}

/// A tiny expression token used by exercise 3.
pub const Token = union(enum) {
    number: i64,
    plus,
    minus,
};

/// Exercise 3.
/// TODO: evaluate a list of tokens such as 5 + 3 - 2 (numbers alternate with
/// operators; the list starts with a number) and return the result.
/// Hint: keep `total` and the pending operator; switch on each token with a
/// |n| capture for numbers.
pub fn evaluate(tokens: []const Token) error{Todo}!i64 {
    _ = tokens;
    return error.Todo;
}

test "exercise 1: nextLight" {
    const got = nextLight(.red) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(Light.green, got);
    try std.testing.expectEqual(Light.yellow, try nextLight(.green));
    try std.testing.expectEqual(Light.red, try nextLight(.yellow));
}

test "exercise 2: statusFromCode" {
    const got = statusFromCode(404) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(@as(?HttpStatus, .not_found), got);
    try std.testing.expectEqual(@as(?HttpStatus, null), try statusFromCode(500));
    try std.testing.expectEqual(@as(?HttpStatus, .created), try statusFromCode(201));
}

test "exercise 3: evaluate" {
    const tokens = [_]Token{ .{ .number = 5 }, .plus, .{ .number = 3 }, .minus, .{ .number = 2 } };
    const got = evaluate(&tokens) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(6, got);
    try std.testing.expectEqual(-7, try evaluate(&.{.{ .number = -7 }}));
}
