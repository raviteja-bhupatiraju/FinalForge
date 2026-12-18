//! shared-zig: a shared library with a C ABI, written in Zig.
//!
//! `export fn` gives a function the C calling convention and a symbol of
//! exactly its name; `extern struct` gives a struct C's layout.  include/shared_zig.h
//! is the C view of the same functions (keep the two in step).
//!
//! No Zig error, panic or allocator failure crosses the boundary: results
//! are codes or null.  Memory handed to the caller comes from the C
//! allocator and goes back through the library's own free function.

const std = @import("std");

const gpa = std.heap.c_allocator;

/// min, max and mean of `shared_zig_stats`.
pub const shared_zig_Stats = extern struct { min: f64, max: f64, mean: f64 };

/// What `shared_zig_Counter*` points to: C sees it as an opaque type.
const shared_zig_Counter = struct { next: i64 };

export fn shared_zig_version() u32 {
    return 1;
}

export fn shared_zig_add(a: i64, b: i64) i64 {
    return a +% b;
}

export fn shared_zig_fib(n: u32) u64 {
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
export fn shared_zig_checksum(data: ?[*]const u8, len: usize) u32 {
    const bytes: []const u8 = if (data) |p| p[0..len] else &.{};
    var hash: u32 = 2166136261;
    for (bytes) |byte| hash = (hash ^ byte) *% 16777619;
    return hash;
}

export fn shared_zig_word_count(utf8: ?[*]const u8, len: usize) usize {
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

export fn shared_zig_stats(values: ?[*]const f64, count: usize, out: ?*shared_zig_Stats) c_int {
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

export fn shared_zig_counter_new(start: i64) ?*shared_zig_Counter {
    const counter = gpa.create(shared_zig_Counter) catch return null;
    counter.* = .{ .next = start };
    return counter;
}

export fn shared_zig_counter_next(counter: *shared_zig_Counter) i64 {
    defer counter.next +%= 1;
    return counter.next;
}

export fn shared_zig_counter_free(counter: ?*shared_zig_Counter) void {
    if (counter) |c| gpa.destroy(c);
}

export fn shared_zig_greet(name: ?[*:0]const u8) ?[*:0]u8 {
    const who: []const u8 = if (name) |n| std.mem.span(n) else "world";
    const text = gpa.allocSentinel(u8, "Hello, ".len + who.len + "!".len, 0) catch return null;
    @memcpy(text[0.."Hello, ".len], "Hello, ");
    @memcpy(text["Hello, ".len..][0..who.len], who);
    text[text.len - 1] = '!';
    return text.ptr;
}

export fn shared_zig_string_free(s: ?[*:0]u8) void {
    if (s) |p| gpa.free(std.mem.span(p));
}

// ---- tests (zig build test); tests/abi.c checks the exported symbols from C ----

test "add, fib, version" {
    try std.testing.expectEqual(@as(u32, 1), shared_zig_version());
    try std.testing.expectEqual(@as(i64, 5), shared_zig_add(2, 3));
    try std.testing.expectEqual(@as(i64, std.math.minInt(i64)), shared_zig_add(std.math.maxInt(i64), 1));
    try std.testing.expectEqual(@as(u64, 55), shared_zig_fib(10));
    try std.testing.expectEqual(@as(u64, 12200160415121876738), shared_zig_fib(93));
}

test "checksum is FNV-1a" {
    try std.testing.expectEqual(@as(u32, 0x1a47e90b), shared_zig_checksum("abc", 3));
    try std.testing.expectEqual(@as(u32, 2166136261), shared_zig_checksum(null, 0));
}

test "word_count" {
    try std.testing.expectEqual(@as(usize, 3), shared_zig_word_count("a b  c", 6));
    try std.testing.expectEqual(@as(usize, 0), shared_zig_word_count("  \t\n", 4));
}

test "stats and its error codes" {
    const values = [_]f64{ 1, 2, 3 };
    var out: shared_zig_Stats = undefined;
    try std.testing.expectEqual(@as(c_int, 0), shared_zig_stats(&values, 3, &out));
    try std.testing.expectEqual(shared_zig_Stats{ .min = 1, .max = 3, .mean = 2 }, out);
    try std.testing.expectEqual(@as(c_int, 1), shared_zig_stats(&values, 0, &out));
    try std.testing.expectEqual(@as(c_int, 2), shared_zig_stats(null, 3, &out));
    try std.testing.expectEqual(@as(c_int, 2), shared_zig_stats(&values, 3, null));
}

test "counter" {
    const counter = shared_zig_counter_new(5).?;
    defer shared_zig_counter_free(counter);
    try std.testing.expectEqual(@as(i64, 5), shared_zig_counter_next(counter));
    try std.testing.expectEqual(@as(i64, 6), shared_zig_counter_next(counter));
    try std.testing.expectEqual(@as(i64, 7), shared_zig_counter_next(counter));
    shared_zig_counter_free(null);
}

test "greet and string_free" {
    const text = shared_zig_greet("Zig").?;
    defer shared_zig_string_free(text);
    try std.testing.expectEqualStrings("Hello, Zig!", std.mem.span(text));
    const anyone = shared_zig_greet(null).?;
    defer shared_zig_string_free(anyone);
    try std.testing.expectEqualStrings("Hello, world!", std.mem.span(anyone));
    shared_zig_string_free(null);
}
