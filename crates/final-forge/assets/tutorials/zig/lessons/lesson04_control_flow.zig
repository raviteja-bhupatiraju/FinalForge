//! Lesson 04: Control flow: if, while, for, switch and labeled blocks
//!
//! Zig's control flow is small and expression-oriented:
//!   * `if`, `switch` and labeled blocks are expressions that yield values,
//!     so there is no ternary operator: `const m = if (a > b) a else b;`.
//!   * `while` is the general loop, with an optional *continue expression*
//!     `while (i < n) : (i += 1)` that runs after every iteration (also after
//!     `continue`), replacing C's three-part for.
//!   * `for` only iterates over things: slices, arrays and ranges `0..n`,
//!     optionally several at once (`for (a, b, 0..) |x, y, i|`).
//!   * `switch` must be exhaustive, has no fallthrough, and supports ranges,
//!     lists and captures. A labeled switch can `continue` to another prong,
//!     which makes state machines easy.
//!   * Any loop or block can be labeled and `break`/`continue` can target
//!     the label, so nested loops need no flags or gotos.
//!   * `inline for` / `inline while` unroll at compile time (lesson 14).
//!   * `unreachable` asserts that a point is never reached.
//!
//! Conditions must be `bool`: `if (count)` with an integer is a compile
//! error; write `if (count != 0)`. `if` and `while` can also unwrap
//! optionals and error unions with captures; lessons 11 and 12 cover that.

const std = @import("std");

pub fn main() void {
    std.debug.print("== if as an expression ==\n", .{});
    std.debug.print("maxOf(3, 9) = {d}, sign(-4) = {s}, sign(0) = {s}\n", .{ maxOf(3, 9), sign(-4), sign(0) });

    std.debug.print("\n== while with a continue expression ==\n", .{});
    std.debug.print("sumOdd(10) = {d}\n", .{sumOdd(10)});
    std.debug.print("collatzSteps(27) = {d}\n", .{collatzSteps(27)});

    std.debug.print("\n== for over slices and ranges ==\n", .{});
    forLoops();

    std.debug.print("\n== Labeled loops and blocks ==\n", .{});
    const pair = findPair(&.{ 3, 8, 1, 9, 4 }, 13);
    std.debug.print("findPair(sum 13) = indexes {d} and {d}\n", .{ pair[0], pair[1] });

    std.debug.print("\n== switch ==\n", .{});
    for ([_]u32{ 0, 7, 15, 42, 200 }) |n| {
        std.debug.print("describe({d}) = {s}\n", .{ n, describe(n) });
    }
    std.debug.print("dayKind(.sat) = {s}, dayKind(.tue) = {s}\n", .{ dayKind(.sat), dayKind(.tue) });

    std.debug.print("\n== Labeled switch: a tiny state machine ==\n", .{});
    std.debug.print("countWords(\"  hello  zig world \") = {d}\n", .{countWords("  hello  zig world ")});

    std.debug.print("\n== inline for ==\n", .{});
    inlineLoops();
}

// =====================================================================
// if / else
// =====================================================================

fn maxOf(a: i32, b: i32) i32 {
    return if (a > b) a else b;
}

fn sign(x: i32) []const u8 {
    if (x < 0) {
        return "negative";
    } else if (x == 0) {
        return "zero";
    } else {
        return "positive";
    }
}

// =====================================================================
// while
// =====================================================================
//
// `: (i += 1)` is the continue expression. It runs after the body and after
// every `continue`, so you cannot forget the increment when skipping. A
// `while` can also have an `else` branch that runs when the condition
// becomes false (not when you `break`).

fn sumOdd(limit: u32) u32 {
    var total: u32 = 0;
    var i: u32 = 0;
    while (i < limit) : (i += 1) {
        if (i % 2 == 0) continue; // still runs `i += 1`
        total += i;
    }
    return total;
}

fn collatzSteps(start: u64) u32 {
    var n = start;
    var steps: u32 = 0;
    while (n != 1) : (steps += 1) {
        n = if (n % 2 == 0) n / 2 else 3 * n + 1;
    }
    return steps;
}

// =====================================================================
// for
// =====================================================================
//
//   for (items) |item|            each element (a copy)
//   for (&array) |*item|          a pointer to each element, to modify it
//   for (items, 0..) |item, i|    element and index; `0..` is an open range
//   for (0..5) |i|                a range: 0,1,2,3,4 (end excluded)
//   for (a, b) |x, y|             lock-step over several; lengths must match
//                                 (checked: illegal behavior if they differ)
// `for` also has an `else` branch and works with break/continue.

fn forLoops() void {
    const primes = [_]u8{ 2, 3, 5, 7, 11 };
    var total: u32 = 0;
    for (primes) |p| total += p;
    std.debug.print("sum of primes = {d}\n", .{total});

    for (primes, 0..) |p, i| {
        if (i == 3) break;
        std.debug.print("primes[{d}] = {d}\n", .{ i, p });
    }

    var squares: [5]u32 = undefined;
    for (&squares, 1..) |*sq, n| sq.* = @intCast(n * n);
    std.debug.print("squares = {any}\n", .{squares});

    const names = [_][]const u8{ "ada", "bob", "cy" };
    const ages = [_]u8{ 36, 41, 29 };
    for (names, ages) |name, age| std.debug.print("{s} is {d}\n", .{ name, age });

    for (2..5) |i| std.debug.print("{d} ", .{i});
    std.debug.print("(a range 2..5)\n", .{});
}

// =====================================================================
// Labels
// =====================================================================
//
// `outer: for (...)` names the loop; `break :outer` leaves it,
// `continue :outer` jumps to its next iteration. A labeled block
// `blk: { ... break :blk value; }` is an expression yielding a value.

fn findPair(xs: []const i32, target: i32) [2]usize {
    const result: [2]usize = outer: for (xs, 0..) |a, i| {
        for (xs[i + 1 ..], i + 1..) |b, j| {
            if (a + b == target) break :outer .{ i, j };
        }
    } else .{ 0, 0 }; // the loop's `else` value when no break happened
    return result;
}

// =====================================================================
// switch
// =====================================================================
//
// Prongs: single values, lists `1, 2, 3`, inclusive ranges `10...19`, and
// `else`. The switch is an expression; all prongs must produce compatible
// types. On an enum, listing every tag makes `else` unnecessary, and
// adding a tag later turns every incomplete switch into a compile error:
// a feature, not a nuisance. `|v|` captures the matched value.

fn describe(n: u32) []const u8 {
    return switch (n) {
        0 => "zero",
        1...9 => "a digit",
        10, 11, 12, 13, 14, 15 => "between ten and fifteen",
        42 => "the answer",
        else => |v| if (v % 2 == 0) "some even number" else "some odd number",
    };
}

const Day = enum { mon, tue, wed, thu, fri, sat, sun };

fn dayKind(d: Day) []const u8 {
    return switch (d) {
        .sat, .sun => "weekend",
        .mon, .tue, .wed, .thu, .fri => "weekday",
    };
}

// =====================================================================
// Labeled switch
// =====================================================================
//
// `state: switch (x) { ... continue :state next; }` re-runs the switch
// with a new value: a jump straight to another prong. Ideal for lexers and
// state machines; the compiler can turn it into direct jumps.

fn countWords(text: []const u8) u32 {
    const State = enum { between, in_word };
    var words: u32 = 0;
    var i: usize = 0;
    state: switch (State.between) {
        .between => {
            if (i == text.len) break :state;
            const c = text[i];
            i += 1;
            if (c == ' ') continue :state .between;
            words += 1;
            continue :state .in_word;
        },
        .in_word => {
            if (i == text.len) break :state;
            const c = text[i];
            i += 1;
            continue :state if (c == ' ') .between else .in_word;
        },
    }
    return words;
}

// =====================================================================
// inline for / while and unreachable
// =====================================================================
//
// `inline for` unrolls the loop at compile time, so the loop variable is
// comptime-known in every copy. Needed when iterating over types or a
// tuple whose elements have different types.
//
// `unreachable` says "this cannot happen". In Debug/ReleaseSafe reaching it
// panics; in ReleaseFast the optimizer assumes it. Use it for real
// invariants, not for errors a user can cause.

fn inlineLoops() void {
    const types = .{ u8, i32, f64 };
    inline for (types) |T| {
        std.debug.print("{s} has {d} bytes\n", .{ @typeName(T), @sizeOf(T) });
    }
    const mixed = .{ @as(u8, 1), "two", 3.0 };
    comptime var i = 0;
    inline while (i < mixed.len) : (i += 1) {
        std.debug.print("mixed[{d}] has type {s}\n", .{ i, @typeName(@TypeOf(mixed[i])) });
    }
    std.debug.print("digitName(7) = {s}\n", .{digitName(7)});
}

fn digitName(d: u8) []const u8 {
    std.debug.assert(d < 10); // assert is `if (!ok) unreachable;`
    return switch (d) {
        0 => "zero",
        1 => "one",
        2 => "two",
        3 => "three",
        4 => "four",
        5 => "five",
        6 => "six",
        7 => "seven",
        8 => "eight",
        9 => "nine",
        else => unreachable,
    };
}

test "if and while" {
    try std.testing.expectEqual(9, maxOf(3, 9));
    try std.testing.expectEqualStrings("zero", sign(0));
    try std.testing.expectEqual(25, sumOdd(10));
    try std.testing.expectEqual(111, collatzSteps(27));
}

test "labeled for with else" {
    try std.testing.expectEqual([2]usize{ 1, 2 }, findPair(&.{ 3, 8, 5 }, 13));
    try std.testing.expectEqual([2]usize{ 0, 0 }, findPair(&.{ 1, 2 }, 100));
}

test "switch" {
    try std.testing.expectEqualStrings("a digit", describe(5));
    try std.testing.expectEqualStrings("the answer", describe(42));
    try std.testing.expectEqualStrings("some odd number", describe(101));
    try std.testing.expectEqualStrings("weekend", dayKind(.sun));
}

test "labeled switch state machine" {
    try std.testing.expectEqual(3, countWords("  hello  zig world "));
    try std.testing.expectEqual(0, countWords(""));
    try std.testing.expectEqual(1, countWords("x"));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: FizzBuzz for one number: return "FizzBuzz" if n is divisible by
/// 15, "Fizz" if by 3, "Buzz" if by 5, otherwise "other".
/// Hint: `if` / `else if` chains are expressions too.
pub fn fizzBuzz(n: u32) error{Todo}![]const u8 {
    _ = n;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return the index of the first negative number in `xs`, or
/// `xs.len` if there is none.
/// Hint: `for (xs, 0..) |x, i|` with `return i` inside; return xs.len after.
pub fn firstNegative(xs: []const i32) error{Todo}!usize {
    _ = xs;
    return error.Todo;
}

/// Exercise 3.
/// TODO: grade a score: 90...100 => 'A', 80...89 => 'B', 70...79 => 'C',
/// 0...69 => 'F', anything above 100 => '?'.
/// Hint: a `switch` with ranges.
pub fn grade(score: u32) error{Todo}!u8 {
    _ = score;
    return error.Todo;
}

/// Exercise 4.
/// TODO: count how many (row, col) pairs with row, col in 0..n satisfy
/// row < col, using two nested for loops over ranges.
/// Hint: `for (0..n) |row| { for (0..n) |col| { ... } }`.
pub fn countUpperPairs(n: usize) error{Todo}!usize {
    _ = n;
    return error.Todo;
}

test "exercise 1: fizzBuzz" {
    const got = fizzBuzz(15) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqualStrings("FizzBuzz", got);
    try std.testing.expectEqualStrings("Fizz", try fizzBuzz(9));
    try std.testing.expectEqualStrings("Buzz", try fizzBuzz(10));
    try std.testing.expectEqualStrings("other", try fizzBuzz(7));
}

test "exercise 2: firstNegative" {
    const got = firstNegative(&.{ 4, 0, -2, -5 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(2, got);
    try std.testing.expectEqual(3, try firstNegative(&.{ 1, 2, 3 }));
}

test "exercise 3: grade" {
    const got = grade(95) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual('A', got);
    try std.testing.expectEqual('B', try grade(80));
    try std.testing.expectEqual('C', try grade(79));
    try std.testing.expectEqual('F', try grade(0));
    try std.testing.expectEqual('?', try grade(101));
}

test "exercise 4: countUpperPairs" {
    const got = countUpperPairs(4) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(6, got);
    try std.testing.expectEqual(0, try countUpperPairs(1));
}
