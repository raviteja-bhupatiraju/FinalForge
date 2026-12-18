//! $NAME: a shared library with a C ABI, written in Zig.
//!
//! `export fn` gives a function the C calling convention and a symbol of
//! exactly its name; `extern struct` gives a struct C's layout.  include/$ID.h
//! is the C view of the same functions (keep the two in step).
//!
//! No Zig error, panic or allocator failure crosses the boundary: results
//! are codes or null.  Memory handed to the caller comes from the C
//! allocator and goes back through the library's own free function.

const std = @import("std");

const gpa = std.heap.c_allocator;

/// min, max and mean of `$ID_stats`.
pub const $ID_Stats = extern struct { min: f64, max: f64, mean: f64 };

/// What `$ID_Counter*` points to: C sees it as an opaque type.
const $ID_Counter = struct { next: i64 };

export fn $ID_version() u32 {
    return 1;
}

export fn $ID_add(a: i64, b: i64) i64 {
    return a +% b;
}

export fn $ID_fib(n: u32) u64 {
    var a: u64 = 0;
    var b: u64 = 1;
    for (0..n) |_| {
        const next = a +% b;
        a = b;
        b = next;
    }
    return a;
}

/// FNV-1a, 32 bits.
export fn $ID_checksum(data: ?[*]const u8, len: usize) u32 {
    const bytes: []const u8 = if (data) |p| p[0..len] else &.{};
    var hash: u32 = 2166136261;
    for (bytes) |byte| hash = (hash ^ byte) *% 16777619;
    return hash;
}

export fn $ID_word_count(utf8: ?[*]const u8, len: usize) usize {
    const bytes: []const u8 = if (utf8) |p| p[0..len] else &.{};
    var words: usize = 0;
    var in_word = false;
    for (bytes) |byte| {
        const blank = std.ascii.isWhitespace(byte);
        if (!blank and !in_word) words += 1;
        in_word = !blank;
    }
    return words;
}

export fn $ID_stats(values: ?[*]const f64, count: usize, out: ?*$ID_Stats) c_int {
    const result = out orelse return 2;
    if (count == 0) return 1;
    const items = (values orelse return 2)[0..count];
    var lo = items[0];
    var hi = items[0];
    var sum: f64 = 0;
    for (items) |v| {
        lo = @min(lo, v);
        hi = @max(hi, v);
        sum += v;
    }
    result.* = .{ .min = lo, .max = hi, .mean = sum / @as(f64, @floatFromInt(count)) };
    return 0;
}

export fn $ID_counter_new(start: i64) ?*$ID_Counter {
    const counter = gpa.create($ID_Counter) catch return null;
    counter.* = .{ .next = start };
    return counter;
}

export fn $ID_counter_next(counter: *$ID_Counter) i64 {
    defer counter.next +%= 1;
    return counter.next;
}

export fn $ID_counter_free(counter: ?*$ID_Counter) void {
    if (counter) |c| gpa.destroy(c);
}

export fn $ID_greet(name: ?[*:0]const u8) ?[*:0]u8 {
    const who: []const u8 = if (name) |n| std.mem.span(n) else "world";
    const text = gpa.allocSentinel(u8, "Hello, ".len + who.len + "!".len, 0) catch return null;
    @memcpy(text[0.."Hello, ".len], "Hello, ");
    @memcpy(text["Hello, ".len..][0..who.len], who);
    text[text.len - 1] = '!';
    return text.ptr;
}

export fn $ID_string_free(s: ?[*:0]u8) void {
    if (s) |p| gpa.free(std.mem.span(p));
}

// ---- tests (zig build test); tests/abi.c checks the exported symbols from C ----

test "add, fib, version" {
    try std.testing.expectEqual(@as(u32, 1), $ID_version());
    try std.testing.expectEqual(@as(i64, 5), $ID_add(2, 3));
    try std.testing.expectEqual(@as(i64, std.math.minInt(i64)), $ID_add(std.math.maxInt(i64), 1));
    try std.testing.expectEqual(@as(u64, 55), $ID_fib(10));
    try std.testing.expectEqual(@as(u64, 12200160415121876738), $ID_fib(93));
}

test "checksum is FNV-1a" {
    try std.testing.expectEqual(@as(u32, 0x1a47e90b), $ID_checksum("abc", 3));
    try std.testing.expectEqual(@as(u32, 2166136261), $ID_checksum(null, 0));
}

test "word_count" {
    try std.testing.expectEqual(@as(usize, 3), $ID_word_count("a b  c", 6));
    try std.testing.expectEqual(@as(usize, 0), $ID_word_count("  \t\n", 4));
}

test "stats and its error codes" {
    const values = [_]f64{ 1, 2, 3 };
    var out: $ID_Stats = undefined;
    try std.testing.expectEqual(@as(c_int, 0), $ID_stats(&values, 3, &out));
    try std.testing.expectEqual($ID_Stats{ .min = 1, .max = 3, .mean = 2 }, out);
    try std.testing.expectEqual(@as(c_int, 1), $ID_stats(&values, 0, &out));
    try std.testing.expectEqual(@as(c_int, 2), $ID_stats(null, 3, &out));
    try std.testing.expectEqual(@as(c_int, 2), $ID_stats(&values, 3, null));
}

test "counter" {
    const counter = $ID_counter_new(5).?;
    defer $ID_counter_free(counter);
    try std.testing.expectEqual(@as(i64, 5), $ID_counter_next(counter));
    try std.testing.expectEqual(@as(i64, 6), $ID_counter_next(counter));
    try std.testing.expectEqual(@as(i64, 7), $ID_counter_next(counter));
    $ID_counter_free(null);
}

test "greet and string_free" {
    const text = $ID_greet("Zig").?;
    defer $ID_string_free(text);
    try std.testing.expectEqualStrings("Hello, Zig!", std.mem.span(text));
    const anyone = $ID_greet(null).?;
    defer $ID_string_free(anyone);
    try std.testing.expectEqualStrings("Hello, world!", std.mem.span(anyone));
    $ID_string_free(null);
}
