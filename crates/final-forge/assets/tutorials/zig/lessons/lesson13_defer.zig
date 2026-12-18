//! Lesson 13: defer and errdefer
//!
//! Zig has no destructors and no garbage collector. Cleanup is explicit,
//! and `defer` keeps it next to the code that acquired the resource:
//!
//!   defer stmt;          run `stmt` when the current *block* exits, however
//!                        it exits (end of block, return, break, error)
//!   errdefer stmt;       run `stmt` only if the *function* exits by
//!                        returning an error
//!
//! (Older Zig versions also had `errdefer |err| stmt` to capture the error.
//! Zig 0.17 removed that form; if you need the error, handle it with
//! `catch |err|` where it happens, or let the caller see it.)
//!
//! Several defers in one block run in reverse order (last in, first out),
//! like a stack: resources are released in the opposite order they were
//! acquired. Compared with other languages: Go's `defer` runs at *function*
//! exit, Zig's at *block* exit; C++/Rust destructors run implicitly, Zig's
//! defers are written out; `try/finally` in Java or Python corresponds to
//! `defer`, and there is no exception to catch.
//!
//! The typical pattern:
//!
//!   const buf = try allocator.alloc(u8, n);
//!   defer allocator.free(buf);      // freed when this scope ends
//!
//! and in a function that returns the resource to its caller:
//!
//!   const buf = try allocator.alloc(u8, n);
//!   errdefer allocator.free(buf);   // freed only if a later step fails
//!   try fill(buf);
//!   return buf;                     // success: the caller owns buf now
//!
//! Rules: a defer body cannot `return` or `try` (it cannot change how the
//! block exits), and the deferred expression is evaluated when it runs, not
//! when `defer` is reached.

const std = @import("std");

pub fn main(init: std.process.Init) void {
    std.debug.print("== defer runs at the end of the block ==\n", .{});
    blockScope();

    std.debug.print("\n== Several defers run in reverse order ==\n", .{});
    reverseOrder();

    std.debug.print("\n== defer in a loop runs every iteration ==\n", .{});
    inLoop();

    std.debug.print("\n== defer runs on early return ==\n", .{});
    _ = earlyReturn(true);
    _ = earlyReturn(false);

    std.debug.print("\n== errdefer runs only on error ==\n", .{});
    var log: Log = .{};
    _ = setUp(&log, false) catch {};
    std.debug.print("success path: {s}\n", .{log.text()});
    log = .{};
    _ = setUp(&log, true) catch |err| std.debug.print("setUp failed with {t}\n", .{err});
    std.debug.print("failure path: {s}\n", .{log.text()});

    std.debug.print("\n== defer and errdefer with an allocator ==\n", .{});
    allocatorExample(init.gpa);
}

// =====================================================================
// Block scope
// =====================================================================

fn blockScope() void {
    std.debug.print("enter outer block\n", .{});
    {
        defer std.debug.print("  inner defer (end of inner block)\n", .{});
        std.debug.print("  in inner block\n", .{});
    }
    std.debug.print("back in outer block\n", .{});
}

// =====================================================================
// Reverse order
// =====================================================================

fn reverseOrder() void {
    defer std.debug.print("defer 1 (registered first, runs last)\n", .{});
    defer std.debug.print("defer 2\n", .{});
    // A defer can be a whole block:
    defer {
        std.debug.print("defer 3 (registered last, runs first)\n", .{});
    }
    std.debug.print("body done\n", .{});
}

// =====================================================================
// Loops
// =====================================================================
//
// The body of a loop is a block, so a defer inside it runs at the end of
// every iteration (and on `break` / `continue`).
fn inLoop() void {
    for (0..3) |i| {
        defer std.debug.print("  end of iteration {d}\n", .{i});
        if (i == 1) continue; // the defer still runs
        std.debug.print("  working on {d}\n", .{i});
    }
}

// =====================================================================
// Early return
// =====================================================================

fn earlyReturn(quit_early: bool) u8 {
    defer std.debug.print("  cleanup for quit_early={}\n", .{quit_early});
    if (quit_early) {
        std.debug.print("  returning early\n", .{});
        return 1;
    }
    std.debug.print("  running to the end\n", .{});
    return 2;
}

// =====================================================================
// errdefer
// =====================================================================

/// A tiny fixed-size log so the example does not need an allocator.
const Log = struct {
    buf: [128]u8 = undefined,
    len: usize = 0,

    fn add(self: *Log, s: []const u8) void {
        @memcpy(self.buf[self.len..][0..s.len], s);
        self.len += s.len;
    }
    fn text(self: *const Log) []const u8 {
        return self.buf[0..self.len];
    }
};

/// Acquires two "resources"; if the second step fails, the first one is
/// released again by errdefer. On success both stay acquired (owned by the
/// caller), so nothing is released.
fn setUp(log: *Log, fail: bool) error{SetupFailed}!u32 {
    log.add("open A; ");
    errdefer log.add("close A; ");

    log.add("open B; ");
    // An errdefer may be a block, like defer.
    errdefer {
        log.add("close B; ");
    }

    if (fail) return error.SetupFailed;
    log.add("ready; ");
    return 42;
}

// =====================================================================
// With an allocator
// =====================================================================
//
// `init.gpa` (lesson 15) checks for leaks in Debug builds: forget the
// `defer free` below and the program reports the leak when it exits.

/// Returns a newly allocated copy of `text` in upper case. The caller owns
/// the result and must free it with the same allocator.
fn shout(gpa: std.mem.Allocator, text: []const u8) error{ OutOfMemory, Empty }![]u8 {
    const out = try gpa.alloc(u8, text.len);
    errdefer gpa.free(out); // only if we fail below
    if (text.len == 0) return error.Empty;
    for (text, out) |c, *o| o.* = std.ascii.toUpper(c);
    return out;
}

fn allocatorExample(gpa: std.mem.Allocator) void {
    const loud = shout(gpa, "defer keeps cleanup close") catch return;
    defer gpa.free(loud); // freed at the end of this function
    std.debug.print("{s}\n", .{loud});
    if (shout(gpa, "")) |s| {
        gpa.free(s);
    } else |err| {
        std.debug.print("shout(\"\") failed with {t}; errdefer freed its buffer\n", .{err});
    }
}

// ---------------------------------------------------------------------
// Tests of the examples
// ---------------------------------------------------------------------

test "defer order is last in, first out" {
    var order: [3]u8 = undefined;
    var n: usize = 0;
    {
        defer {
            order[n] = 'a';
            n += 1;
        }
        defer {
            order[n] = 'b';
            n += 1;
        }
        defer {
            order[n] = 'c';
            n += 1;
        }
    }
    try std.testing.expectEqualStrings("cba", &order);
}

test "errdefer runs only on error" {
    var ok: Log = .{};
    try std.testing.expectEqual(42, try setUp(&ok, false));
    try std.testing.expectEqualStrings("open A; open B; ready; ", ok.text());
    var bad: Log = .{};
    try std.testing.expectError(error.SetupFailed, setUp(&bad, true));
    try std.testing.expectEqualStrings("open A; open B; close B; close A; ", bad.text());
}

test "shout frees on error and does not leak" {
    // std.testing.allocator fails the test if anything leaks.
    const s = try shout(std.testing.allocator, "abc");
    defer std.testing.allocator.free(s);
    try std.testing.expectEqualStrings("ABC", s);
    try std.testing.expectError(error.Empty, shout(std.testing.allocator, ""));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: append the digits 1, 2, 3 to `log` using three `defer` statements
/// so that the final text is "321" (each defer adds one digit), then return.
/// Hint: write `defer log.add("1");` first. Defers run in reverse order.
pub fn countdownWithDefer(log: *Log) error{Todo}!void {
    _ = log;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return a newly allocated slice with the numbers 1..n (n items).
/// If n == 0 return error.ZeroLength *after* allocating, and make sure the
/// allocation is freed in that case (the test allocator detects leaks).
/// Hint: alloc first, then `errdefer gpa.free(items);`, then check n.
pub fn makeRange(gpa: std.mem.Allocator, n: usize) error{ Todo, OutOfMemory, ZeroLength }![]u32 {
    _ = gpa;
    _ = n;
    return error.Todo;
}

/// Exercise 3.
/// TODO: count how many times the block inside the loop is left, using a
/// `defer` that increments `exits` in each iteration of `for (0..n)`.
/// Return the final count (equal to n).
/// Hint: `var exits: usize = 0; for (0..n) |_| { defer exits += 1; }`
pub fn countExits(n: usize) error{Todo}!usize {
    _ = n;
    return error.Todo;
}

test "exercise 1: countdownWithDefer" {
    var log: Log = .{};
    countdownWithDefer(&log) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqualStrings("321", log.text());
}

test "exercise 2: makeRange" {
    const gpa = std.testing.allocator;
    const items = makeRange(gpa, 4) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    defer gpa.free(items);
    try std.testing.expectEqualSlices(u32, &.{ 1, 2, 3, 4 }, items);
    try std.testing.expectError(error.ZeroLength, makeRange(gpa, 0));
}

test "exercise 3: countExits" {
    const got = countExits(5) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(5, got);
    try std.testing.expectEqual(0, try countExits(0));
}
