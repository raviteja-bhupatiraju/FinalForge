//! Lesson 15: Allocators and memory ownership
//!
//! Zig has no garbage collector and no hidden heap allocations. Any
//! function that needs heap memory takes an *allocator* parameter of type
//! `std.mem.Allocator`, and the caller decides where the memory comes from.
//! This is the opposite of C (`malloc` is global) and of most managed
//! languages (allocation is invisible). Benefits:
//!
//! * You can see from a signature whether a function allocates.
//! * The same code can use a leak-checking allocator in tests, an arena in a
//!   request handler, a fixed stack buffer in an embedded system.
//! * Out-of-memory is an ordinary error (`error.OutOfMemory`) you can handle.
//!
//! `std.mem.Allocator` is an *interface*: a pointer to some state plus a
//! pointer to a table of functions (a "vtable"). Concrete allocators have an
//! `allocator()` method that returns this interface. Its main methods:
//!
//!   alloc(T, n) / free(slice)         many items (a slice)
//!   create(T)  / destroy(ptr)         one item (a single pointer)
//!   dupe(T, slice)                    copy a slice into new memory
//!   realloc(slice, new_len)           grow or shrink, may move
//!   print(fmt, args)                  allocate a formatted string
//!                                     (std.fmt.allocPrint does the same)
//!
//! The allocators in the standard library (Zig 0.17):
//!
//!   std.heap.page_allocator     asks the OS for whole pages; simple, slow for
//!                               small objects, never needs deinit
//!   std.heap.SafeAllocator      the general purpose *debug* allocator: detects
//!                               leaks, double frees and use-after-free. (Older
//!                               releases called this GeneralPurposeAllocator,
//!                               then DebugAllocator; that name is still there
//!                               as a deprecated alias.)
//!   std.heap.smp_allocator      a fast general purpose allocator for release
//!                               builds, thread-safe
//!   std.heap.c_allocator        malloc/free; needs libc
//!   std.heap.ArenaAllocator     allocate many things, free them all at once
//!   std.heap.FixedBufferAllocator  allocate from a buffer you provide
//!   std.testing.allocator       in tests: a SafeAllocator that fails the
//!                               test if anything leaks
//!
//! And from `main(init: std.process.Init)` you get two ready-made ones:
//! `init.gpa` (a SafeAllocator in Debug builds, a fast one in release
//! builds) and `init.arena` (freed automatically when the process exits).
//!
//! Ownership conventions: whoever receives memory from a function that
//! "returns allocated memory" owns it and must free it with the *same*
//! allocator. Document this in the doc comment ("Caller owns the returned
//! memory"). Pair every allocation with a `defer free` right after it.

const std = @import("std");
const Allocator = std.mem.Allocator;

pub fn main(init: std.process.Init) !void {
    const gpa = init.gpa;

    std.debug.print("== alloc and free ==\n", .{});
    const numbers = try gpa.alloc(u32, 5);
    defer gpa.free(numbers);
    for (numbers, 0..) |*n, i| n.* = @intCast(i * 10);
    std.debug.print("allocated {d} u32s: {any}\n", .{ numbers.len, numbers });

    std.debug.print("\n== create and destroy ==\n", .{});
    const node = try gpa.create(Node);
    defer gpa.destroy(node);
    node.* = .{ .value = 42, .next = null };
    std.debug.print("node.value = {d}, next = {?}\n", .{ node.value, node.next });

    std.debug.print("\n== dupe, realloc and print ==\n", .{});
    const copy = try gpa.dupe(u8, "hello");
    defer gpa.free(copy);
    copy[0] = 'H';
    std.debug.print("dupe'd and edited: {s}\n", .{copy});
    var grown = try gpa.alloc(u8, 2);
    grown = try gpa.realloc(grown, 6);
    defer gpa.free(grown);
    std.debug.print("realloc'd from 2 to {d} bytes\n", .{grown.len});
    const msg = try std.fmt.allocPrint(gpa, "{s} has {d} letters", .{ copy, copy.len });
    defer gpa.free(msg);
    std.debug.print("allocPrint: {s}\n", .{msg});

    std.debug.print("\n== Functions that return owned memory ==\n", .{});
    const rep = try repeat(gpa, "ab", 3);
    defer gpa.free(rep);
    std.debug.print("repeat(\"ab\", 3) = {s} (caller frees)\n", .{rep});

    std.debug.print("\n== The process arena ==\n", .{});
    const arena = init.arena.allocator();
    const forever = try arena.dupe(u8, "no free needed");
    std.debug.print("{s}: init.arena is released when main returns\n", .{forever});

    std.debug.print("\n== ArenaAllocator ==\n", .{});
    std.debug.print("arena list sum = {d}\n", .{try arenaDemo(gpa)});

    std.debug.print("\n== FixedBufferAllocator ==\n", .{});
    fixedBufferDemo();

    std.debug.print("\n== SafeAllocator finds leaks ==\n", .{});
    std.debug.print("leaks found: {d} (one allocation was never freed on purpose)\n", .{leakDemo()});
}

const Node = struct {
    value: i32,
    next: ?*Node,
};

/// Returns `text` repeated `times` times. Caller owns the returned memory
/// and frees it with the same allocator.
fn repeat(allocator: Allocator, text: []const u8, times: usize) Allocator.Error![]u8 {
    const out = try allocator.alloc(u8, text.len * times);
    for (0..times) |i| @memcpy(out[i * text.len ..][0..text.len], text);
    return out;
}

// =====================================================================
// ArenaAllocator
// =====================================================================
//
// An arena wraps a "child" allocator. Every allocation is carved out of big
// chunks; `free` of individual items is (almost) a no-op, and `deinit`
// releases everything at once. Perfect for short-lived bursts of work:
// parsing a file, handling one request, building a temporary data
// structure. Here we build a linked list and never free a single node.
fn arenaDemo(child: Allocator) !i64 {
    var arena: std.heap.ArenaAllocator = .init(child);
    defer arena.deinit(); // frees every node in one go
    const a = arena.allocator();

    var head: ?*Node = null;
    for (1..6) |i| {
        const n = try a.create(Node);
        n.* = .{ .value = @intCast(i), .next = head };
        head = n;
    }
    var sum: i64 = 0;
    var it = head;
    while (it) |n| : (it = n.next) sum += n.value;
    return sum;
}

// =====================================================================
// FixedBufferAllocator
// =====================================================================
//
// No heap at all: allocations come from a buffer (here on the stack). When
// the buffer is full, you get error.OutOfMemory. Useful in embedded code,
// in hot loops, and to put a hard limit on memory use.
fn fixedBufferDemo() void {
    var buffer: [64]u8 = undefined;
    var fba: std.heap.FixedBufferAllocator = .init(&buffer);
    const a = fba.allocator();

    const first = a.alloc(u8, 40) catch unreachable;
    std.debug.print("got {d} bytes from a 64 byte buffer\n", .{first.len});
    if (a.alloc(u8, 40)) |_| {
        std.debug.print("unexpected success\n", .{});
    } else |err| {
        std.debug.print("second 40 bytes: {t}\n", .{err});
    }
    fba.reset(); // everything is available again
    const again = a.alloc(u8, 60) catch unreachable;
    std.debug.print("after reset: {d} bytes\n", .{again.len});
}

// =====================================================================
// SafeAllocator
// =====================================================================
//
// `deinit` returns the number of leaked allocations and logs each one with
// the stack trace of where it was allocated. `deinitLog(false)` counts
// without logging, which keeps this demo's output clean.
fn leakDemo() usize {
    var safe: std.heap.SafeAllocator = .init(std.heap.page_allocator, .{});
    const a = safe.allocator();
    const kept = a.alloc(u8, 10) catch return 0;
    const leaked = a.alloc(u8, 20) catch return 0;
    _ = leaked; // oops: never freed
    a.free(kept);
    return safe.deinitLog(false);
}

// =====================================================================
// Tests
// =====================================================================
//
// `std.testing.allocator` fails the test when memory leaks, so tests are
// where ownership bugs get caught.

test "repeat returns owned memory" {
    const r = try repeat(std.testing.allocator, "xy", 2);
    defer std.testing.allocator.free(r);
    try std.testing.expectEqualStrings("xyxy", r);
}

test "arena demo" {
    try std.testing.expectEqual(15, try arenaDemo(std.testing.allocator));
}

test "leak detection counts one leak" {
    try std.testing.expectEqual(1, leakDemo());
}

test "out of memory is an error" {
    // failing_allocator fails every allocation.
    try std.testing.expectError(error.OutOfMemory, repeat(std.testing.failing_allocator, "a", 1));
}

test "repeat survives every possible allocation failure" {
    // Runs the function once per allocation, making each one fail in turn,
    // to check that no failure path leaks.
    try std.testing.checkAllAllocationFailures(std.testing.allocator, repeatCheck, .{});
}

fn repeatCheck(a: Allocator) !void {
    const r = try repeat(a, "ab", 2);
    defer a.free(r);
    const s = try repeat(a, r, 2);
    defer a.free(s);
    try std.testing.expectEqualStrings("abababab", s);
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return a newly allocated copy of `text` in upper case (ASCII only).
/// The caller owns the result.
/// Hint: `allocator.dupe(u8, text)`, then `std.ascii.toUpper` on each byte.
pub fn upperDup(allocator: Allocator, text: []const u8) (error{Todo} || Allocator.Error)![]u8 {
    _ = allocator;
    _ = text;
    return error.Todo;
}

/// Exercise 2.
/// TODO: allocate a slice of `n` u64 holding 1, 2, 3, ..., n and return it.
/// If anything fails after the allocation, nothing may leak.
/// Hint: `try allocator.alloc(u64, n)` and a `for (out, 1..)` loop.
pub fn range(allocator: Allocator, n: usize) (error{Todo} || Allocator.Error)![]u64 {
    _ = allocator;
    _ = n;
    return error.Todo;
}

/// Exercise 3.
/// TODO: join the words with ", " between them, e.g. {"a","b"} -> "a, b".
/// Use an ArenaAllocator over `allocator` for any temporary memory, but the
/// returned string must be allocated with `allocator` itself (the arena is
/// gone when the function returns).
/// Hint: `std.mem.join(allocator, ", ", words)` does it in one call; or build
/// it yourself with std.fmt.allocPrint.
pub fn joinWords(allocator: Allocator, words: []const []const u8) (error{Todo} || Allocator.Error)![]u8 {
    _ = allocator;
    _ = words;
    return error.Todo;
}

test "exercise 1: upperDup" {
    const got = upperDup(std.testing.allocator, "zig 0.17") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    defer std.testing.allocator.free(got);
    try std.testing.expectEqualStrings("ZIG 0.17", got);
}

test "exercise 2: range" {
    const got = range(std.testing.allocator, 4) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    defer std.testing.allocator.free(got);
    try std.testing.expectEqualSlices(u64, &.{ 1, 2, 3, 4 }, got);
}

test "exercise 3: joinWords" {
    const got = joinWords(std.testing.allocator, &.{ "red", "green", "blue" }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    defer std.testing.allocator.free(got);
    try std.testing.expectEqualStrings("red, green, blue", got);
}
