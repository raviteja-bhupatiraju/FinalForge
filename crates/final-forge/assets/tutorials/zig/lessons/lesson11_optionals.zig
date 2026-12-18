//! Lesson 11: Optionals
//!
//! Zig has no null pointers and no "null" for ordinary values. Instead, a
//! value that may be absent has an *optional type*: `?T` is either a `T` or
//! `null`. The compiler makes you deal with the null case before you can use
//! the value, so the classic null-pointer crash ("billion-dollar mistake")
//! becomes a compile error. Compare Rust's `Option<T>`, Swift's `T?` and
//! Kotlin's `T?`.
//!
//! Ways to get the value out of a `?T`:
//!
//!   x orelse default      the value, or `default` when x is null
//!                         (default may also be `return`, `break`,
//!                         `continue` or `unreachable`)
//!   x.?                   the value; null is a bug (same as
//!                         `x orelse unreachable`, checked in Debug)
//!   if (x) |v| { ... }    run the block with v = the value, if not null
//!   while (x) |v| { ... } loop while an expression yields non-null
//!   x == null / != null   just test
//!
//! An optional *pointer* `?*T` costs nothing extra: null is stored as
//! address 0, which a normal `*T` can never be. Other optionals carry a
//! hidden "is it there" flag next to the value.

const std = @import("std");

pub fn main() void {
    std.debug.print("== Optional values ==\n", .{});
    basics();

    std.debug.print("\n== orelse and .? ==\n", .{});
    unwrapping();

    std.debug.print("\n== if and while captures ==\n", .{});
    captures();

    std.debug.print("\n== Optional pointers ==\n", .{});
    optionalPointers();

    std.debug.print("\n== Changing the payload with |*v| ==\n", .{});
    payloadPointers();
}

// =====================================================================
// Optional values
// =====================================================================

/// Returns the index of the first even number, or null if there is none.
fn firstEven(values: []const i32) ?usize {
    for (values, 0..) |v, i| {
        if (@rem(v, 2) == 0) return i; // a usize coerces to ?usize
    }
    return null;
}

fn basics() void {
    var maybe: ?i32 = null;
    std.debug.print("maybe = {?d}, is null? {}\n", .{ maybe, maybe == null });
    maybe = 42;
    std.debug.print("maybe = {?d}, is null? {}\n", .{ maybe, maybe == null });
    // You cannot use `maybe` as an i32 directly: `maybe + 1` does not compile.
    std.debug.print("firstEven({{1, 3, 4}}) = {?d}\n", .{firstEven(&.{ 1, 3, 4 })});
    std.debug.print("firstEven({{1, 3}})    = {?d}\n", .{firstEven(&.{ 1, 3 })});
    std.debug.print("@sizeOf(i32) = {d}, @sizeOf(?i32) = {d}\n", .{ @sizeOf(i32), @sizeOf(?i32) });
    std.debug.print("@sizeOf(*i32) = {d}, @sizeOf(?*i32) = {d}\n", .{ @sizeOf(*i32), @sizeOf(?*i32) });
}

// =====================================================================
// orelse and .?
// =====================================================================

fn parsePort(text: []const u8) ?u16 {
    return std.fmt.parseInt(u16, text, 10) catch null; // error -> null
}

fn unwrapping() void {
    const port = parsePort("eighty") orelse 8080;
    std.debug.print("parsePort(\"eighty\") orelse 8080 = {d}\n", .{port});
    // `.?` asserts non-null. Use it only when null would be a bug.
    const known = parsePort("443").?;
    std.debug.print("parsePort(\"443\").? = {d}\n", .{known});
    // `orelse` with control flow: skip the bad entries.
    var total: u32 = 0;
    for ([_][]const u8{ "1", "x", "20" }) |s| {
        const n = parsePort(s) orelse continue;
        total += n;
    }
    std.debug.print("sum of the valid numbers in {{1, x, 20}} = {d}\n", .{total});
}

// =====================================================================
// if and while captures
// =====================================================================
//
// `if (opt) |value|` unwraps for the block; `else` handles null. The same
// works with `while`, which makes iterators pleasant: `next()` returns
// null when it is done.

const Countdown = struct {
    n: u32,
    fn next(self: *Countdown) ?u32 {
        if (self.n == 0) return null;
        self.n -= 1;
        return self.n + 1;
    }
};

fn captures() void {
    const maybe_name: ?[]const u8 = "Ziggy";
    if (maybe_name) |name| {
        std.debug.print("hello, {s}\n", .{name});
    } else {
        std.debug.print("hello, stranger\n", .{});
    }
    // `if` is an expression too:
    const nothing: ?[]const u8 = null;
    const shown = if (nothing) |n| n else "(none)";
    std.debug.print("shown = {s}\n", .{shown});

    var cd: Countdown = .{ .n = 3 };
    std.debug.print("countdown:", .{});
    while (cd.next()) |value| std.debug.print(" {d}", .{value});
    std.debug.print(" liftoff\n", .{});
}

// =====================================================================
// Optional pointers
// =====================================================================
//
// Linked structures use `?*Node` for "maybe a next node". The compiler
// forces a null check before you follow the pointer.
const Node = struct {
    value: i32,
    next: ?*const Node = null,
};

fn sumList(head: ?*const Node) i32 {
    var total: i32 = 0;
    var current = head;
    while (current) |node| : (current = node.next) {
        total += node.value;
    }
    return total;
}

fn optionalPointers() void {
    const c: Node = .{ .value = 3 };
    const b: Node = .{ .value = 2, .next = &c };
    const a: Node = .{ .value = 1, .next = &b };
    std.debug.print("sum of the list 1 -> 2 -> 3 = {d}\n", .{sumList(&a)});
    std.debug.print("sum of an empty list = {d}\n", .{sumList(null)});
    if (a.next) |second| std.debug.print("second value = {d}\n", .{second.value});
}

// =====================================================================
// Payload pointers
// =====================================================================
//
// `if (opt) |*v|` captures a *pointer* to the value inside the optional,
// so you can change it in place. (`opt` must be a `var`.)
fn payloadPointers() void {
    var best: ?u32 = 10;
    if (best) |*b| b.* += 5;
    std.debug.print("best after += 5: {?d}\n", .{best});
    best = null;
    if (best) |*b| b.* += 5 else std.debug.print("best is null, nothing to change\n", .{});
}

// ---------------------------------------------------------------------
// Tests of the examples
// ---------------------------------------------------------------------

test "firstEven" {
    try std.testing.expectEqual(@as(?usize, 2), firstEven(&.{ 1, 3, 4 }));
    try std.testing.expectEqual(@as(?usize, null), firstEven(&.{ 1, 3 }));
}

test "orelse and parsePort" {
    try std.testing.expectEqual(8080, parsePort("x") orelse 8080);
    try std.testing.expectEqual(443, parsePort("443").?);
}

test "optional pointers in a list" {
    const b: Node = .{ .value = 5 };
    const a: Node = .{ .value = 7, .next = &b };
    try std.testing.expectEqual(12, sumList(&a));
    try std.testing.expectEqual(0, sumList(null));
}

test "countdown iterator" {
    var cd: Countdown = .{ .n = 2 };
    try std.testing.expectEqual(@as(?u32, 2), cd.next());
    try std.testing.expectEqual(@as(?u32, 1), cd.next());
    try std.testing.expectEqual(@as(?u32, null), cd.next());
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return the largest value in `values`, or null for an empty slice.
/// Hint: start with `var best: ?i32 = null;` and update it in a loop, or
/// return null early when values.len == 0.
pub fn maxOrNull(values: []const i32) error{Todo}!?i32 {
    _ = values;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return `a + b` when both are non-null, otherwise null.
/// Hint: `const x = a orelse return null;` (orelse can return).
pub fn addOptionals(a: ?i32, b: ?i32) error{Todo}!?i32 {
    _ = a;
    _ = b;
    return error.Todo;
}

/// Exercise 3.
/// TODO: count the nodes of a list built from `Node` (see above), starting
/// at `head` (which may be null).
/// Hint: `while (current) |node| : (current = node.next)` like sumList.
pub fn listLength(head: ?*const Node) error{Todo}!usize {
    _ = head;
    return error.Todo;
}

test "exercise 1: maxOrNull" {
    const got = maxOrNull(&.{ 3, 9, -1 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(@as(?i32, 9), got);
    try std.testing.expectEqual(@as(?i32, null), try maxOrNull(&.{}));
    try std.testing.expectEqual(@as(?i32, -5), try maxOrNull(&.{ -5, -7 }));
}

test "exercise 2: addOptionals" {
    const got = addOptionals(2, 3) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(@as(?i32, 5), got);
    try std.testing.expectEqual(@as(?i32, null), try addOptionals(null, 3));
    try std.testing.expectEqual(@as(?i32, null), try addOptionals(1, null));
}

test "exercise 3: listLength" {
    const c: Node = .{ .value = 0 };
    const b: Node = .{ .value = 0, .next = &c };
    const a: Node = .{ .value = 0, .next = &b };
    const got = listLength(&a) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(3, got);
    try std.testing.expectEqual(0, try listLength(null));
}
