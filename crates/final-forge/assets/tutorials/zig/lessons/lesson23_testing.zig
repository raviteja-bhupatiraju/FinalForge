//! Lesson 23: Testing
//!
//! Testing is built into the language. A `test` block sits next to the code
//! it checks, `zig test file.zig` compiles every test it can find into a
//! test executable and runs it, and `std.testing` provides the assertions
//! and a leak-detecting allocator. There is no test framework to install.
//!
//! Running tests
//! -------------
//!   zig test lessons/lesson23_testing.zig        one file, no build.zig
//!   zig test lessons/lesson23_testing.zig --test-filter sum
//!                                                only tests whose name contains "sum"
//!   zig build test-lesson23_testing --summary all    via this tour's build.zig
//!   zig build test --summary all                 every lesson (the Test Explorer)
//!   zig build test -Dtest-filter=sum             this tour's filter option
//!
//! `--summary all` prints the build step tree with "N pass, M skip" per test
//! binary. Final Forge's Check Lesson (Ctrl+Alt+K) passes when the lesson's
//! tests pass and none is skipped.
//!
//! How a test fails
//! ----------------
//! A test is like a function returning `anyerror!void`. Returning any error
//! fails it, and the runner prints the error name and its error return
//! trace (lesson 12). The `std.testing.expect*` functions simply return an
//! error (`error.TestExpectedEqual`, `error.TestUnexpectedResult`, ...) after
//! printing what differed, which is why every call starts with `try`.
//! A panic (index out of bounds, `unreachable`, overflow in Debug) also
//! fails the test run, and so does a memory leak or an error-level log
//! message (`std.log.err`) during a test.
//!
//! Skipping
//! --------
//! Returning `error.SkipZigTest` marks a test as skipped instead of failed.
//! This tour uses that for exercises: an unsolved stub returns error.Todo and
//! its test turns that into SkipZigTest.

const std = @import("std");
const builtin = @import("builtin");
const testing = std.testing;

pub fn main() void {
    std.debug.print("== Code under test ==\n", .{});
    std.debug.print("sum(&.{{1, 2, 3}}) = {d}\n", .{sum(&.{ 1, 2, 3 })});
    std.debug.print("average(&.{{1, 2}}) = {d}\n", .{average(&.{ 1, 2 }) catch 0});
    const kv = parseKeyValue("port=8080").?;
    std.debug.print("parseKeyValue(\"port=8080\") = key {s}, value {s}\n", .{ kv.key, kv.value });

    std.debug.print("\n== builtin.is_test ==\n", .{});
    std.debug.print("builtin.is_test = {} (true only inside a test binary)\n", .{builtin.is_test});

    std.debug.print("\n== How to run this lesson's tests ==\n", .{});
    std.debug.print("press Ctrl+Alt+K, or run: zig build test-lesson23_testing --summary all\n", .{});
}

// =====================================================================
// Code under test
// =====================================================================

/// Adds up a slice of integers.
pub fn sum(xs: []const i64) i64 {
    var total: i64 = 0;
    for (xs) |x| total += x;
    return total;
}

pub const AverageError = error{Empty};

/// Arithmetic mean; an empty slice has no average.
pub fn average(xs: []const f64) AverageError!f64 {
    if (xs.len == 0) return error.Empty;
    var total: f64 = 0;
    for (xs) |x| total += x;
    return total / @as(f64, @floatFromInt(xs.len));
}

pub const KeyValue = struct { key: []const u8, value: []const u8 };

/// Splits "key=value". Returns null when there is no '='.
pub fn parseKeyValue(line: []const u8) ?KeyValue {
    const kv = std.mem.cutScalar(u8, line, '=') orelse return null;
    return .{ .key = kv[0], .value = kv[1] };
}

/// Returns a newly allocated copy of `s` repeated `n` times.
/// The caller owns the result and must free it with the same allocator.
pub fn repeat(gpa: std.mem.Allocator, s: []const u8, n: usize) ![]u8 {
    const out = try gpa.alloc(u8, s.len * n);
    for (0..n) |i| @memcpy(out[i * s.len ..][0..s.len], s);
    return out;
}

/// A container with its own tests (see refAllDecls below).
pub const Stack = struct {
    items: [8]i32 = undefined,
    len: usize = 0,

    pub fn push(self: *Stack, x: i32) error{Full}!void {
        if (self.len == self.items.len) return error.Full;
        self.items[self.len] = x;
        self.len += 1;
    }

    pub fn pop(self: *Stack) ?i32 {
        if (self.len == 0) return null;
        self.len -= 1;
        return self.items[self.len];
    }

    test "Stack push and pop" {
        var s: Stack = .{};
        try s.push(1);
        try s.push(2);
        try testing.expectEqual(@as(?i32, 2), s.pop());
        try testing.expectEqual(@as(?i32, 1), s.pop());
        try testing.expectEqual(@as(?i32, null), s.pop());
    }
};

// =====================================================================
// Test names and doctests
// =====================================================================
//
// A test name is a string, or an identifier: `test sum { ... }` is a
// *doctest*. It must name a declaration in scope, and documentation
// generators show it as the usage example of that declaration.

test sum {
    try testing.expectEqual(@as(i64, 6), sum(&.{ 1, 2, 3 }));
}

// =====================================================================
// The std.testing assertions
// =====================================================================

test "expect and expectEqual" {
    // expect(bool): the most basic check.
    try testing.expect(sum(&.{}) == 0);
    // expectEqual(expected, actual): the actual value is coerced to the
    // type of the expected one, so give literals a type when needed.
    try testing.expectEqual(@as(i64, -1), sum(&.{ 1, -2 }));
    try testing.expectEqual(@as(?KeyValue, null), parseKeyValue("no equals sign"));
}

test "strings and slices" {
    const kv = parseKeyValue("name=zig").?;
    // Slices are compared by content with these (expectEqual would compare
    // pointer and length).
    try testing.expectEqualStrings("name", kv.key);
    try testing.expectEqualStrings("zig", kv.value);
    try testing.expectEqualSlices(i32, &.{ 1, 2, 3 }, &[_]i32{ 1, 2, 3 });
    try testing.expectStringStartsWith("hello world", "hello");
    // expectEqualDeep follows pointers and slices inside structs.
    try testing.expectEqualDeep(KeyValue{ .key = "name", .value = "zig" }, kv);
}

test "errors and floats" {
    try testing.expectError(error.Empty, average(&.{}));
    // Never compare floats with ==; allow a tolerance.
    try testing.expectApproxEqAbs(@as(f64, 0.3), 0.1 + 0.2, 1e-12);
    try testing.expectApproxEqRel(@as(f64, 2.0), try average(&.{ 1, 3 }), 1e-9);
}

test "expectFmt checks formatted output" {
    try testing.expectFmt("x = 42, hex = 2a", "x = {d}, hex = {x}", .{ 42, 42 });
}

test "checks at compile time" {
    // `comptime` runs the check while compiling: a failure is a compile error.
    comptime std.debug.assert(@sizeOf(u32) == 4);
    try comptime testing.expectEqual(6, sum(&.{ 1, 2, 3 }));
}

// =====================================================================
// Memory: std.testing.allocator and allocation failures
// =====================================================================
//
// `std.testing.allocator` records every allocation. If a test returns
// without freeing everything, the test is reported as leaking (with the
// stack trace of the allocation) and the run fails. Use it in every test
// that allocates.
//
// `std.testing.checkAllAllocationFailures(allocator, testFn, .{args})` runs
// `testFn` once to count its allocations, then again once per allocation,
// making the N-th allocation fail with error.OutOfMemory. It verifies that
// your code returns the error *and* frees what it allocated before (that
// is what `errdefer` is for, lesson 13).

test "no leaks with std.testing.allocator" {
    const gpa = testing.allocator;
    const s = try repeat(gpa, "ab", 3);
    defer gpa.free(s); // remove this line and the test fails with a leak
    try testing.expectEqualStrings("ababab", s);
}

fn repeatTwice(gpa: std.mem.Allocator) !void {
    const a = try repeat(gpa, "x", 2);
    defer gpa.free(a);
    const b = try repeat(gpa, "y", 3);
    defer gpa.free(b);
    try testing.expectEqual(@as(usize, 5), a.len + b.len);
}

test "every allocation failure is handled" {
    try testing.checkAllAllocationFailures(testing.allocator, repeatTwice, .{});
}

// =====================================================================
// Finding tests: refAllDecls
// =====================================================================
//
// Zig compiles lazily: only declarations that are used get analyzed, and
// only tests in analyzed containers are run. Tests in this file's top
// level always run; the test inside `Stack` runs because `Stack` is used by
// a test. To make sure every nested container (and every imported file) is
// analyzed, a root file often contains:
//
//     test { std.testing.refAllDecls(@This()); }
//
// An unnamed `test { }` block always runs, even with a test filter.

test {
    testing.refAllDecls(@This());
}

test "Stack is used here too" {
    var s: Stack = .{};
    for (0..8) |i| try s.push(@intCast(i));
    try testing.expectError(error.Full, s.push(99));
}

test "builtin.is_test is true in tests" {
    try testing.expect(builtin.is_test);
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return true when `s` reads the same forwards and backwards
/// (byte by byte; "" and "a" are palindromes).
/// Hint: compare s[i] with s[s.len - 1 - i] for i < s.len / 2.
pub fn isPalindrome(s: []const u8) error{Todo}!bool {
    _ = s;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return a new string with `words` joined by `sep` (caller frees).
/// It must not leak when an allocation fails: the test uses
/// checkAllAllocationFailures.
/// Hint: `std.mem.join(gpa, sep, words)` does it, or build it yourself with
/// an ArrayList(u8) and `errdefer list.deinit(gpa)`.
pub fn joinWords(gpa: std.mem.Allocator, words: []const []const u8, sep: []const u8) (error{Todo} || std.mem.Allocator.Error)![]u8 {
    _ = gpa;
    _ = words;
    _ = sep;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return the population variance of `xs`: the average of
/// (x - mean)^2. Return error.Empty for an empty slice.
/// Hint: `const m = try average(xs);` then sum the squared differences and
/// divide by `@as(f64, @floatFromInt(xs.len))`.
pub fn variance(xs: []const f64) (error{Todo} || AverageError)!f64 {
    _ = xs;
    return error.Todo;
}

test "exercise 1: isPalindrome" {
    const got = isPalindrome("racecar") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try testing.expect(got);
    try testing.expect(try isPalindrome(""));
    try testing.expect(try isPalindrome("abba"));
    try testing.expect(!try isPalindrome("abca"));
}

fn joinWordsCheck(gpa: std.mem.Allocator) !void {
    const s = try joinWords(gpa, &.{ "a", "bc", "d" }, ", ");
    defer gpa.free(s);
    try testing.expectEqualStrings("a, bc, d", s);
}

test "exercise 2: joinWords" {
    const first = joinWords(testing.allocator, &.{ "x", "y" }, "-") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    defer testing.allocator.free(first);
    try testing.expectEqualStrings("x-y", first);
    try testing.checkAllAllocationFailures(testing.allocator, joinWordsCheck, .{});
}

test "exercise 3: variance" {
    const got = variance(&.{ 2, 4, 4, 4, 5, 5, 7, 9 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try testing.expectApproxEqAbs(@as(f64, 4.0), got, 1e-9);
    try testing.expectApproxEqAbs(@as(f64, 0.0), try variance(&.{3}), 1e-12);
    try testing.expectError(error.Empty, variance(&.{}));
}
