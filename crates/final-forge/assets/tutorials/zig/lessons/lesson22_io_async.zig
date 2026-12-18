//! Lesson 22: std.Io: files, writers and async
//!
//! Every program talks to the outside world: files, the terminal, the
//! clock, the network, other threads. In Zig 0.17 all of that goes through
//! one interface, `std.Io`. This lesson explains what it is, how you get
//! one, and how to use it for files, buffered readers and writers, time, and
//! asynchronous and concurrent tasks.
//!
//! A short history of async in Zig
//! -------------------------------
//! * Up to Zig 0.10 the *language* had `async`, `await`, `suspend`,
//!   `resume` and `nosuspend` keywords: functions were compiled into
//!   resumable state machines ("colorless" async).
//! * The self-hosted compiler that became the default in 0.11 never
//!   implemented them, and they were removed from the language.
//! * Zig 0.15 rewrote readers and writers: `std.Io.Writer` and
//!   `std.Io.Reader` are non-generic interfaces with the buffer *inside* the
//!   interface, so they are fast even through a vtable.
//! * Zig 0.16 introduced the `std.Io` interface and brought async back as a
//!   *library* feature: `io.async(...)` returns a `Future`, `future.await(io)`
//!   gets the result. Which machinery runs the task (a thread pool, green
//!   threads, an event loop like io_uring) is decided by the Io
//!   implementation, not by your code.
//!
//! What 0.17 has
//! -------------
//! `std.Io` is a small struct: `userdata` (a pointer to the implementation)
//! and `vtable` (a table of function pointers), like `std.mem.Allocator`.
//! The vtable covers files and directories, networking, processes, clocks
//! and sleeping, randomness, futexes (for Mutex/Condition/Event, lesson 21),
//! and task management: `async`, `concurrent`, `await`, `cancel`, groups and
//! select. Implementations in the standard library:
//!
//!   std.Io.Threaded   blocking syscalls + a thread pool for tasks; the
//!                     default everywhere, and what `main` receives
//!   std.Io.Evented    an event loop on fibers (io_uring on Linux, kqueue on
//!                     BSD, Grand Central Dispatch on macOS); `void` (not
//!                     available) on other systems such as Windows
//!   std.Io.failing    every operation fails; handy in tests
//!
//! How a program gets an Io:
//!   * `pub fn main(init: std.process.Init)` receives `init.io`
//!     (an `std.Io.Threaded` set up by the start code);
//!   * tests use `std.testing.io`;
//!   * libraries never create one: they take `io: std.Io` as a parameter,
//!     exactly like they take an `Allocator`. That makes them testable and
//!     lets the application choose blocking or evented I/O.

const std = @import("std");
const Io = std.Io;

pub fn main(init: std.process.Init) !void {
    const io = init.io;
    const gpa = init.gpa;

    std.debug.print("== The Io value ==\n", .{});
    std.debug.print("@sizeOf(std.Io) = {d} bytes (userdata + vtable pointers)\n", .{@sizeOf(Io)});

    std.debug.print("\n== Writers: stdout, fixed buffers, growing buffers ==\n", .{});
    try stdoutDemo(io);
    var buf: [64]u8 = undefined;
    std.debug.print("fixed writer produced: \"{s}\"\n", .{try formatIntoBuffer(&buf, 7)});
    const owned = try formatAllocating(gpa, 3);
    defer gpa.free(owned);
    std.debug.print("allocating writer produced: \"{s}\"\n", .{owned});

    std.debug.print("\n== Readers: lines from a buffer ==\n", .{});
    std.debug.print("longest line of the poem has {d} bytes\n", .{try longestLine("one\nthree\nfive5\nseven")});

    std.debug.print("\n== Files ==\n", .{});
    try fileDemo(io, gpa);

    std.debug.print("\n== Time ==\n", .{});
    const slept = try timedSleep(io, 20);
    std.debug.print("asked to sleep 20 ms, measured about {d} ms\n", .{slept});

    std.debug.print("\n== async and await ==\n", .{});
    std.debug.print("two async sums: {d}\n", .{asyncPair(io, 1000, 2000)});

    std.debug.print("\n== concurrent and cancel ==\n", .{});
    std.debug.print("{s}\n", .{cancelDemo(io)});

    std.debug.print("\n== A Group and a Queue: producer and consumer ==\n", .{});
    std.debug.print("consumer received a total of {d}\n", .{try producerConsumer(io)});
}

// =====================================================================
// Writers
// =====================================================================
//
// `*std.Io.Writer` is the one writer interface. Its methods: `print`,
// `writeAll`, `writeByte`, `splatByteAll`, `flush`, ... The *buffer lives in
// the interface*: writes go into the buffer and only reach the underlying
// sink (file, socket, memory) when the buffer is full or on `flush()`.
//
// Ways to get one:
//   File.Writer (`file.writerStreaming(io, &buf)` or `.initStreaming`):
//       its `.interface` field writes to a file. Use streaming mode for
//       stdout/stderr and pipes; positional mode (`file.writer(io, &buf)`)
//       for regular files, where it writes at explicit offsets.
//   std.Io.Writer.fixed(&buf): writes into a fixed array; error.WriteFailed
//       when it is full. `w.buffered()` returns what was written.
//   std.Io.Writer.Allocating: grows a heap buffer; `.written()` returns
//       the bytes, `deinit` frees them (or `toOwnedSlice` takes them).

fn stdoutDemo(io: Io) !void {
    var buffer: [128]u8 = undefined;
    var stdout = Io.File.stdout().writerStreaming(io, &buffer);
    const w = &stdout.interface;
    try w.print("stdout: {d} bottles, {s}\n", .{ 99, "flushed at the end" });
    try w.flush();
}

/// Formats into a caller-provided buffer; no allocation at all.
fn formatIntoBuffer(buf: []u8, n: u32) ![]const u8 {
    var w: Io.Writer = .fixed(buf);
    try w.print("{d} squared is {d}", .{ n, n * n });
    return w.buffered();
}

/// Formats into a growing heap buffer; the caller owns the result.
fn formatAllocating(gpa: std.mem.Allocator, count: u32) ![]u8 {
    var aw: Io.Writer.Allocating = .init(gpa);
    errdefer aw.deinit();
    for (0..count) |i| try aw.writer.print("[{d}]", .{i});
    return aw.toOwnedSlice();
}

// =====================================================================
// Readers
// =====================================================================
//
// `*std.Io.Reader` is the matching input interface, also with the buffer
// inside. Useful methods: `takeDelimiter(byte)` (the next line, or null at
// the end), `takeByte`, `take(n)`, `peek(n)`, `allocRemaining(gpa, limit)`.
// Slices returned by take/peek point into the reader's buffer and are only
// valid until the next read. `std.Io.Reader.fixed(bytes)` reads from memory.

fn longestLine(text: []const u8) !usize {
    var r: Io.Reader = .fixed(text);
    var longest: usize = 0;
    while (try r.takeDelimiter('\n')) |line| longest = @max(longest, line.len);
    return longest;
}

// =====================================================================
// Files and directories
// =====================================================================
//
// `std.Io.Dir.cwd()` is the current directory. Dir methods take the `io`:
//   dir.writeFile(io, .{ .sub_path = name, .data = bytes })
//   dir.readFileAlloc(io, name, gpa, .limited(max_bytes))
//   dir.createFile(io, name, .{}) / dir.openFile(io, name, .{}) -> File
//   dir.deleteFile(io, name), dir.createDir(...), dir.iterate() ...
// A File must be closed with `file.close(io)`: use `defer`.

const demo_file_name = "zig_tour_lesson22_demo.txt";

fn fileDemo(io: Io, gpa: std.mem.Allocator) !void {
    const dir = Io.Dir.cwd();
    // Make sure the demo file is gone again whatever happens below.
    defer dir.deleteFile(io, demo_file_name) catch {};

    // 1. Write a file through a buffered File.Writer.
    {
        var file = try dir.createFile(io, demo_file_name, .{});
        defer file.close(io);
        var buf: [256]u8 = undefined;
        var fw = file.writer(io, &buf);
        for (1..4) |i| try fw.interface.print("line {d}\n", .{i});
        try fw.interface.flush();
    }

    // 2. Read it all at once into an allocated buffer.
    const contents = try dir.readFileAlloc(io, demo_file_name, gpa, .limited(1 << 20));
    defer gpa.free(contents);
    std.debug.print("{s} holds {d} bytes\n", .{ demo_file_name, contents.len });

    // 3. Read it line by line through a File.Reader.
    var file = try dir.openFile(io, demo_file_name, .{});
    defer file.close(io);
    var rbuf: [64]u8 = undefined;
    var fr = file.reader(io, &rbuf);
    while (try fr.interface.takeDelimiter('\n')) |line| std.debug.print("  read: {s}\n", .{line});
}

// =====================================================================
// Time
// =====================================================================
//
// Clocks are an Io service too. `Io.Timestamp.now(io, clock)` reads a clock:
// `.real` is wall-clock time (can jump), `.awake` is monotonic. `io.sleep`
// waits for an `Io.Duration`. Sleeping is a *cancelation point*: it returns
// `error.Canceled` if the task was canceled (see below).

fn timedSleep(io: Io, ms: i64) !i64 {
    const start = Io.Timestamp.now(io, .awake);
    try io.sleep(.fromMilliseconds(ms), .awake);
    return start.durationTo(Io.Timestamp.now(io, .awake)).toMilliseconds();
}

// =====================================================================
// async / await
// =====================================================================
//
// `io.async(function, args)` starts `function(args...)` and returns a
// `Future(ReturnType)`. The function *may* run right away on the calling
// thread, or on another thread, or interleaved on an event loop: the only
// promise is that `future.await(io)` returns its result. This makes `async`
// work with every Io implementation, even a single-threaded blocking one.
// Every future must be awaited (or canceled), otherwise its resources leak.

fn sumTo(n: u64) u64 {
    var s: u64 = 0;
    for (1..n + 1) |i| s += i;
    return s;
}

fn asyncPair(io: Io, a: u64, b: u64) u64 {
    var fa = io.async(sumTo, .{a});
    var fb = io.async(sumTo, .{b});
    // Both may be running now. Await in any order.
    return fa.await(io) + fb.await(io);
}

// =====================================================================
// concurrent and cancel
// =====================================================================
//
// `io.concurrent` is the stronger version: the task *must* run concurrently
// with the caller (needed when the two depend on each other, e.g. a
// producer and a consumer). An implementation that cannot do that returns
// `error.ConcurrencyUnavailable`, so handle it.
//
// `future.cancel(io)` requests cancelation and then waits for the task. The
// task sees `error.Canceled` at its next cancelation point (a sleep, a read,
// a lock(io)...), and should return it. Cancelation is cooperative: code
// that never reaches a cancelation point simply runs to the end.

fn sleepThenAnswer(io: Io) Io.Cancelable!u32 {
    try io.sleep(.fromSeconds(30), .awake); // would take 30 s...
    return 42;
}

fn cancelDemo(io: Io) []const u8 {
    var future = io.concurrent(sleepThenAnswer, .{io}) catch |err| switch (err) {
        error.ConcurrencyUnavailable => return "concurrency unavailable on this Io",
    };
    // ...but we cancel it right away, so it returns error.Canceled quickly.
    const result = future.cancel(io);
    return if (result) |_| "the task finished before the cancel" else |_| "the task was canceled while sleeping";
}

// =====================================================================
// Group and Queue
// =====================================================================
//
// `std.Io.Group` runs several tasks and awaits them all at once (lesson 21
// uses it as a wait group). `std.Io.Queue(T)` is a bounded, thread-safe
// queue over a buffer you provide: `putOne` blocks while it is full,
// `getOne` blocks while it is empty, and `close` makes `getOne` return
// `error.Closed` once the remaining items are drained.

fn producer(io: Io, q: *Io.Queue(u32), n: u32) Io.Cancelable!void {
    defer q.close(io);
    for (1..n + 1) |i| q.putOne(io, @intCast(i)) catch |err| switch (err) {
        error.Closed => return,
        error.Canceled => return error.Canceled,
    };
}

fn consumer(io: Io, q: *Io.Queue(u32), total: *u32) Io.Cancelable!void {
    while (true) {
        const item = q.getOne(io) catch |err| switch (err) {
            error.Closed => return,
            error.Canceled => return error.Canceled,
        };
        total.* += item;
    }
}

fn producerConsumer(io: Io) !u32 {
    var storage: [4]u32 = undefined; // a small buffer forces real hand-offs
    var q: Io.Queue(u32) = .init(&storage);
    var total: u32 = 0;
    var group: Io.Group = .init;
    // The two tasks wait for each other, so they must run concurrently.
    try group.concurrent(io, producer, .{ io, &q, 100 });
    try group.concurrent(io, consumer, .{ io, &q, &total });
    try group.await(io);
    return total;
}

// =====================================================================
// Tests
// =====================================================================

test "fixed and allocating writers" {
    var buf: [64]u8 = undefined;
    try std.testing.expectEqualStrings("7 squared is 49", try formatIntoBuffer(&buf, 7));
    var tiny: [4]u8 = undefined;
    try std.testing.expectError(error.WriteFailed, formatIntoBuffer(&tiny, 7));
    const s = try formatAllocating(std.testing.allocator, 3);
    defer std.testing.allocator.free(s);
    try std.testing.expectEqualStrings("[0][1][2]", s);
}

test "reader lines" {
    try std.testing.expectEqual(@as(usize, 5), try longestLine("one\nthree\nfive5\nseven"));
    try std.testing.expectEqual(@as(usize, 0), try longestLine(""));
}

test "files in a temporary directory" {
    const io = std.testing.io;
    // tmpDir makes a fresh directory under .zig-cache/tmp; cleanup deletes it.
    var tmp = std.testing.tmpDir(.{});
    defer tmp.cleanup();
    try tmp.dir.writeFile(io, .{ .sub_path = "hello.txt", .data = "hi\nthere\n" });
    const data = try tmp.dir.readFileAlloc(io, "hello.txt", std.testing.allocator, .limited(1024));
    defer std.testing.allocator.free(data);
    try std.testing.expectEqualStrings("hi\nthere\n", data);
    try std.testing.expectError(error.FileNotFound, tmp.dir.openFile(io, "missing.txt", .{}));
}

test "time, async, concurrent, cancel, queue" {
    const io = std.testing.io;
    try std.testing.expect(try timedSleep(io, 5) >= 4);
    try std.testing.expectEqual(@as(u64, 500500 + 2001000), asyncPair(io, 1000, 2000));
    const msg = cancelDemo(io);
    try std.testing.expect(!std.mem.eql(u8, msg, "the task finished before the cancel"));
    try std.testing.expectEqual(@as(u32, 5050), try producerConsumer(io));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: count the lines of `text` that are not empty, reading it through
/// `std.Io.Reader.fixed(text)` and `takeDelimiter('\n')`.
/// Hint: `while (try r.takeDelimiter('\n')) |line| { if (line.len > 0) ... }`
pub fn countNonEmptyLines(text: []const u8) error{ Todo, ReadFailed, StreamTooLong }!usize {
    _ = text;
    return error.Todo;
}

/// Exercise 2.
/// TODO: write `items` to `w` as "[1, 2, 3]" (an empty slice gives "[]").
/// Hint: `try w.writeByte('[')`, then for each item print ", " before every
/// item except the first, `try w.print("{d}", .{x})`, then `']'`.
pub fn writeList(w: *Io.Writer, items: []const i32) error{ Todo, WriteFailed }!void {
    _ = w;
    _ = items;
    return error.Todo;
}

/// Exercise 3.
/// TODO: read the file `sub_path` in `dir` (at most 1 MiB) and return how
/// many whitespace-separated words it contains. Free what you allocate.
/// Hint: `dir.readFileAlloc(io, sub_path, gpa, .limited(1 << 20))`, then
/// `std.mem.tokenizeAny(u8, data, " \t\r\n")` and count `next()` calls.
pub fn fileWordCount(io: Io, dir: Io.Dir, sub_path: []const u8, gpa: std.mem.Allocator) (error{Todo} || Io.Dir.ReadFileAllocError)!usize {
    _ = io;
    _ = dir;
    _ = sub_path;
    _ = gpa;
    return error.Todo;
}

/// Exercise 4.
/// TODO: compute sumTo(a), sumTo(b) and sumTo(c) as three `io.async` tasks
/// and return the sum of the three results.
/// Hint: see `asyncPair`; await every future.
pub fn asyncTriple(io: Io, a: u64, b: u64, c: u64) error{Todo}!u64 {
    _ = io;
    _ = a;
    _ = b;
    _ = c;
    return error.Todo;
}

test "exercise 1: countNonEmptyLines" {
    const got = countNonEmptyLines("a\n\nbb\n\nccc") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqual(@as(usize, 3), got);
    try std.testing.expectEqual(@as(usize, 0), try countNonEmptyLines(""));
}

test "exercise 2: writeList" {
    var buf: [64]u8 = undefined;
    var w: Io.Writer = .fixed(&buf);
    writeList(&w, &.{ 1, -2, 3 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqualStrings("[1, -2, 3]", w.buffered());
    var w2: Io.Writer = .fixed(&buf);
    try writeList(&w2, &.{});
    try std.testing.expectEqualStrings("[]", w2.buffered());
}

test "exercise 3: fileWordCount" {
    const io = std.testing.io;
    var tmp = std.testing.tmpDir(.{});
    defer tmp.cleanup();
    try tmp.dir.writeFile(io, .{ .sub_path = "words.txt", .data = "the quick\tbrown\n\nfox  jumps\r\n" });
    const got = fileWordCount(io, tmp.dir, "words.txt", std.testing.allocator) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqual(@as(usize, 5), got);
}

test "exercise 4: asyncTriple" {
    const got = asyncTriple(std.testing.io, 1, 2, 3) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(@as(u64, 1 + 3 + 6), got);
}
