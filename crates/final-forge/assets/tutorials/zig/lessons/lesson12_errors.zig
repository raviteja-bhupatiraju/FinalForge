//! Lesson 12: Errors: error sets, error unions, try and catch
//!
//! Zig has no exceptions. A function that can fail returns an *error
//! union*: `E!T` is either an error from the error set `E` or a value of
//! type `T`. Errors are plain values (small integers with names), so they
//! cost nothing to create, cannot be silently ignored, and every place that
//! can fail is visible in the code because it says `try` or `catch`.
//!
//!   error{ A, B }        an error set: a type listing possible errors
//!   error.A              an error value
//!   E!T                  an error union: an error from E, or a T
//!   !T                   an error union whose error set is inferred
//!   anyerror             the global error set: every error in the program
//!   try x                the value of x, or *return* its error to the caller
//!   x catch v            the value of x, or v if it is an error
//!   x catch |e| ...      handle the error e (often with a switch)
//!   if (x) |v| .. else |e| ..   branch on success or error
//!   errdefer stmt        run stmt only if the function returns an error
//!                        (lesson 13)
//!
//! Compared with exceptions: control flow is explicit, there is no
//! unwinding, and the compiler knows the complete list of errors each
//! function can return, so a `switch` over them can be checked for
//! exhaustiveness. Compared with C error codes: you cannot forget to check
//! (an unused error union is a compile error) and the value and the error do
//! not share one integer.

const std = @import("std");

pub fn main() void {
    std.debug.print("== Error sets and error unions ==\n", .{});
    basics();

    std.debug.print("\n== try: propagate the error ==\n", .{});
    tryExamples();

    std.debug.print("\n== catch: handle the error ==\n", .{});
    catchExamples();

    std.debug.print("\n== Merging error sets and inferred sets ==\n", .{});
    merging();

    std.debug.print("\n== Error return traces ==\n", .{});
    traces();
}

// =====================================================================
// Error sets and error unions
// =====================================================================

const ParseError = error{
    Empty,
    InvalidDigit,
    Overflow,
};

/// Parses a decimal number that fits in a u8.
fn parseByte(text: []const u8) ParseError!u8 {
    if (text.len == 0) return error.Empty;
    var value: u8 = 0;
    for (text) |c| {
        if (c < '0' or c > '9') return error.InvalidDigit;
        // std.math.mul / add return error.Overflow instead of overflowing.
        value = std.math.mul(u8, value, 10) catch return error.Overflow;
        value = std.math.add(u8, value, c - '0') catch return error.Overflow;
    }
    return value; // a u8 coerces to ParseError!u8
}

fn basics() void {
    const inputs = [_][]const u8{ "42", "", "4x", "300" };
    for (inputs) |input| {
        // `if` on an error union: |v| on success, else |err| on failure.
        if (parseByte(input)) |v| {
            std.debug.print("parseByte(\"{s}\") = {d}\n", .{ input, v });
        } else |err| {
            // @errorName gives the name as a string; {t} prints it too.
            std.debug.print("parseByte(\"{s}\") failed: {s}\n", .{ input, @errorName(err) });
        }
    }
    // Errors are values with a type:
    const e: ParseError = error.Empty;
    std.debug.print("type of error.Empty here: {s}\n", .{@typeName(@TypeOf(e))});
}

// =====================================================================
// try
// =====================================================================
//
// `try parseByte(s)` means `parseByte(s) catch |err| return err`. The
// caller's error set must include the errors `try` may return. Here the
// return type `!u16` lets the compiler infer the set.

fn sumOfBytes(a: []const u8, b: []const u8) !u16 {
    const x = try parseByte(a);
    const y = try parseByte(b);
    return @as(u16, x) + y;
}

fn tryExamples() void {
    std.debug.print("sumOfBytes(\"200\", \"100\") = {!d}\n", .{sumOfBytes("200", "100")});
    std.debug.print("sumOfBytes(\"200\", \"x\")   = {!d}\n", .{sumOfBytes("200", "x")});
}

// =====================================================================
// catch
// =====================================================================

fn describe(text: []const u8) []const u8 {
    // An exhaustive switch over the error set: add a new error to ParseError
    // and this stops compiling until you handle it.
    _ = parseByte(text) catch |err| return switch (err) {
        error.Empty => "empty input",
        error.InvalidDigit => "not a number",
        error.Overflow => "too big for a byte",
    };
    return "a valid byte";
}

fn catchExamples() void {
    // A default value:
    const v = parseByte("oops") catch 0;
    std.debug.print("parseByte(\"oops\") catch 0 = {d}\n", .{v});
    // Inspect the error:
    for ([_][]const u8{ "7", "", "abc", "999" }) |s| {
        std.debug.print("describe(\"{s}\") = {s}\n", .{ s, describe(s) });
    }
    // A labeled block lets a catch produce a value after doing some work.
    const w = parseByte("1000") catch |err| blk: {
        std.debug.print("recovering from {t}\n", .{err});
        break :blk 255;
    };
    std.debug.print("w = {d}\n", .{w});
    // `catch unreachable` says "this cannot fail"; if it does, Debug builds
    // panic with a clear message. Use it only when failure is a bug.
    const sure = parseByte("12") catch unreachable;
    std.debug.print("sure = {d}\n", .{sure});
}

// =====================================================================
// Merging error sets, inferred error sets, anyerror
// =====================================================================
//
// `A || B` is the union of two error sets. Errors with the same name are
// the same error everywhere, so `error.Overflow` from std.math and from
// ParseError are equal. An inferred set (`!T`) collects everything the
// function body can return. `anyerror` holds any error, but you lose the
// exhaustive switch; prefer specific sets in library code.

const ConfigError = error{ MissingKey, BadValue };
const LoadError = ConfigError || ParseError;

fn loadSetting(key: []const u8, value: []const u8) LoadError!u8 {
    if (key.len == 0) return error.MissingKey;
    const n = try parseByte(value);
    if (n > 100) return error.BadValue;
    return n;
}

fn merging() void {
    std.debug.print("loadSetting(\"volume\", \"80\") = {!d}\n", .{loadSetting("volume", "80")});
    std.debug.print("loadSetting(\"\", \"80\")       = {!d}\n", .{loadSetting("", "80")});
    std.debug.print("loadSetting(\"volume\", \"x\")  = {!d}\n", .{loadSetting("volume", "x")});
    std.debug.print("loadSetting(\"volume\", \"200\") = {!d}\n", .{loadSetting("volume", "200")});
    // An error from a smaller set coerces to a bigger one, and to anyerror.
    const any: anyerror = error.BadValue;
    std.debug.print("as anyerror: {t}; same as LoadError.BadValue? {}\n", .{ any, any == LoadError.BadValue });
    // The members of an error set, via reflection:
    std.debug.print("LoadError has:", .{});
    inline for (@typeInfo(LoadError).error_set.error_names.?) |name| std.debug.print(" {s}", .{name});
    std.debug.print("\n", .{});
}

// =====================================================================
// Error return traces
// =====================================================================
//
// In Debug and ReleaseSafe builds Zig records, for each error, the places
// it was returned through (`try` sites). When `main` returns an error, the
// start-up code prints `error: Name` followed by this *error return trace*
// and exits with code 1. It is not a stack trace of where you are, but the
// path the error took, which is usually exactly what you need to debug it.
//
// Inside a program `@errorReturnTrace()` returns `?*std.builtin.StackTrace`
// (null when tracing is off, e.g. in ReleaseFast). We only report whether
// it is available here; `std.debug.dumpErrorReturnTrace(trace)` would print
// it the same way a failing main does.

fn level3() error{Deep}!void {
    return error.Deep;
}
fn level2() error{Deep}!void {
    try level3();
}
fn level1() error{Deep}!void {
    try level2();
}

fn traces() void {
    level1() catch |err| {
        std.debug.print("caught {t} that went through level3 -> level2 -> level1\n", .{err});
        if (@errorReturnTrace()) |trace| {
            std.debug.print("an error return trace is available ({d} entries recorded)\n", .{trace.index});
        } else {
            std.debug.print("error return traces are off in this build mode\n", .{});
        }
    };
}

// ---------------------------------------------------------------------
// Tests of the examples
// ---------------------------------------------------------------------

test "parseByte" {
    try std.testing.expectEqual(42, try parseByte("42"));
    try std.testing.expectError(error.Empty, parseByte(""));
    try std.testing.expectError(error.InvalidDigit, parseByte("4x"));
    try std.testing.expectError(error.Overflow, parseByte("256"));
    try std.testing.expectEqual(255, try parseByte("255"));
}

test "try propagates, catch handles" {
    try std.testing.expectEqual(300, try sumOfBytes("200", "100"));
    try std.testing.expectError(error.InvalidDigit, sumOfBytes("1", "?"));
    try std.testing.expectEqualStrings("too big for a byte", describe("999"));
}

test "merged error sets" {
    try std.testing.expectError(error.MissingKey, loadSetting("", "1"));
    try std.testing.expectError(error.BadValue, loadSetting("k", "101"));
    try std.testing.expectEqual(5, try loadSetting("k", "5"));
}

// =====================================================================
// Exercises
// =====================================================================

/// Errors used by exercise 1.
pub const MathError = error{DivisionByZero};

/// Exercise 1.
/// TODO: return a / b, or error.DivisionByZero when b is 0. (The error set
/// already contains Todo so the stub compiles; keep the signature.)
/// Hint: `if (b == 0) return error.DivisionByZero;` then @divTrunc(a, b).
pub fn safeDiv(a: i32, b: i32) (MathError || error{Todo})!i32 {
    _ = a;
    _ = b;
    return error.Todo;
}

/// Exercise 2.
/// TODO: parse every string in `texts` with `parseByte` and return the sum
/// as a u32. Propagate the first parse error with `try`.
/// Hint: `total += try parseByte(t);`
pub fn sumAll(texts: []const []const u8) (ParseError || error{Todo})!u32 {
    _ = texts;
    return error.Todo;
}

/// Exercise 3.
/// TODO: like parseByte, but never fails: return the parsed value, or 0 for
/// empty input, or 255 when the number is too big, or null when it contains
/// a non-digit.
/// Hint: `parseByte(text) catch |err| switch (err) { ... }` where each
/// prong returns.
pub fn lenientByte(text: []const u8) error{Todo}!?u8 {
    _ = text;
    return error.Todo;
}

test "exercise 1: safeDiv" {
    const got = safeDiv(7, 2) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqual(3, got);
    try std.testing.expectError(error.DivisionByZero, safeDiv(1, 0));
}

test "exercise 2: sumAll" {
    const got = sumAll(&.{ "1", "2", "255" }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqual(258, got);
    try std.testing.expectError(error.InvalidDigit, sumAll(&.{ "1", "z" }));
    try std.testing.expectEqual(0, try sumAll(&.{}));
}

test "exercise 3: lenientByte" {
    const got = lenientByte("12") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(@as(?u8, 12), got);
    try std.testing.expectEqual(@as(?u8, 0), try lenientByte(""));
    try std.testing.expectEqual(@as(?u8, 255), try lenientByte("1000"));
    try std.testing.expectEqual(@as(?u8, null), try lenientByte("1a"));
}
