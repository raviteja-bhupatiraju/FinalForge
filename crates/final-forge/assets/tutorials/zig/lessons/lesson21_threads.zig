//! Lesson 21: Threads, mutexes and atomics
//!
//! Zig gives you real operating-system threads (`std.Thread`) and the usual
//! tools to share data between them safely: mutexes, condition variables,
//! events and atomic integers. There is no garbage collector and no borrow
//! checker: the language will not stop you from writing a data race, so the
//! discipline is yours. This lesson shows the building blocks as they exist
//! in Zig 0.17.
//!
//! Where things live in 0.17
//! -------------------------
//! Zig 0.16 moved blocking synchronization into the `std.Io` interface
//! (lesson 22), because *how* to block (an OS thread? a green thread? an
//! event loop?) depends on the Io implementation. So:
//!
//!   std.Thread            spawn, join, detach, getCpuCount, sleep via Io
//!   std.Io.Mutex          a mutex; `lock(io)` / `unlock(io)` take an Io
//!   std.Io.Condition      condition variable (wait/signal/broadcast)
//!   std.Io.Event          a one-shot "it happened" flag you can wait on
//!   std.Io.Group          run tasks and wait for all of them: the
//!                         replacement for the old std.Thread.WaitGroup
//!   std.Io.Semaphore, std.Io.RwLock, std.Io.Queue
//!   std.atomic.Value(T)   lock-free atomic integers, bools, pointers, enums
//!   std.atomic.Mutex      a tiny try-lock (no blocking, no Io needed)
//!
//! There is no `std.Thread.Mutex`, `std.Thread.WaitGroup` or
//! `std.Thread.Pool` in 0.17; code from older tutorials needs porting.
//! The `io` that main gets from `std.process.Init` (and `std.testing.io` in
//! tests) is an `std.Io.Threaded`, which is safe to share between threads.
//!
//! Data races
//! ----------
//! A data race is two threads touching the same memory at the same time
//! with at least one of them writing, without synchronization. `counter += 1`
//! is really load, add, store: two threads can both load 5 and both store 6,
//! losing an increment. Worse, the compiler and CPU may reorder plain memory
//! accesses. A data race is undefined behavior; protect shared data with a
//! mutex or make it atomic.

const std = @import("std");

pub fn main(init: std.process.Init) !void {
    const io = init.io;

    std.debug.print("== Spawning and joining ==\n", .{});
    const cpus = std.Thread.getCpuCount() catch 1;
    std.debug.print("this machine reports {d} logical CPUs\n", .{cpus});
    std.debug.print("sum of squares 1..1000 on 4 threads = {d}\n", .{try sumSquaresThreaded(1000, 4)});

    std.debug.print("\n== Atomics ==\n", .{});
    std.debug.print("8 threads x 10000 atomic increments = {d}\n", .{try atomicCount(8, 10_000)});

    std.debug.print("\n== A mutex protecting a struct ==\n", .{});
    const stats = try mutexStats(io);
    std.debug.print("count = {d}, total = {d}, max = {d}\n", .{ stats.count, stats.total, stats.max });

    std.debug.print("\n== Waiting for an Event ==\n", .{});
    std.debug.print("the worker computed {d} before setting the event\n", .{try eventHandshake(io)});

    std.debug.print("\n== std.Io.Group as a wait group ==\n", .{});
    std.debug.print("group of 5 tasks filled: {any}\n", .{try groupFill(io)});

    std.debug.print("\n== threadlocal ==\n", .{});
    std.debug.print("each thread saw its own copy: {any}\n", .{try threadLocalDemo()});
}

// =====================================================================
// std.Thread.spawn and join
// =====================================================================
//
// `std.Thread.spawn(config, function, args)` starts `function(args...)` on a
// new OS thread and returns a handle. `args` is a tuple matching the
// function's parameters. `config` sets the stack size (16 MiB by default)
// and is usually just `.{}`. Spawning can fail (too many threads, no
// memory), hence the `try`.
//
// Every spawned thread must be either `join`ed (wait for it to finish) or
// `detach`ed. Threads cannot return values directly: give each one a pointer
// to its own result slot, as below. Separate slots mean no sharing and so no
// race, even without locks.

fn sumSquaresRange(from: u64, to: u64, out: *u64) void {
    var s: u64 = 0;
    var i = from;
    while (i < to) : (i += 1) s += i * i;
    out.* = s;
}

/// Sums i*i for i in 1..=n, splitting the range over `n_threads` threads.
fn sumSquaresThreaded(n: u64, comptime n_threads: usize) !u64 {
    var results: [n_threads]u64 = @splat(0);
    var threads: [n_threads]std.Thread = undefined;
    const chunk = (n + n_threads - 1) / n_threads;
    for (&threads, &results, 0..) |*t, *slot, i| {
        const from = 1 + i * chunk;
        const to = @min(n + 1, from + chunk);
        t.* = try std.Thread.spawn(.{}, sumSquaresRange, .{ from, @max(from, to), slot });
    }
    for (threads) |t| t.join();
    var total: u64 = 0;
    for (results) |r| total += r;
    return total;
}

// =====================================================================
// std.atomic.Value
// =====================================================================
//
// `std.atomic.Value(T)` wraps a value that is only accessed with atomic
// operations: `load`, `store`, `swap`, `fetchAdd`, `fetchSub`, `cmpxchgStrong`
// and friends. Each takes a memory ordering:
//
//   .monotonic   the operation itself is atomic; no ordering of other memory
//   .acquire     later reads/writes cannot move before this load
//   .release     earlier reads/writes cannot move after this store
//   .acq_rel     both, for read-modify-write operations
//   .seq_cst     one global order of all seq_cst operations (the strongest)
//
// For a plain counter `.monotonic` is enough: we only need no lost updates.
// When an atomic flag publishes other data ("the buffer is ready"), store it
// with `.release` and load it with `.acquire`.

fn incrementMany(counter: *std.atomic.Value(u64), times: usize) void {
    for (0..times) |_| _ = counter.fetchAdd(1, .monotonic);
}

fn atomicCount(comptime n_threads: usize, per_thread: usize) !u64 {
    var counter: std.atomic.Value(u64) = .init(0);
    var threads: [n_threads]std.Thread = undefined;
    for (&threads) |*t| t.* = try std.Thread.spawn(.{}, incrementMany, .{ &counter, per_thread });
    for (threads) |t| t.join();
    return counter.load(.acquire);
}

// =====================================================================
// std.Io.Mutex
// =====================================================================
//
// When several fields must change together, atomics are not enough: use a
// mutex. `std.Io.Mutex` starts as `.init`; `lock(io)` blocks until the lock
// is ours and can return `error.Canceled` (a cancelation point, lesson 22);
// `lockUncancelable(io)` never fails. Always pair it with `defer unlock(io)`
// so every path out of the critical section releases the lock.

const Stats = struct {
    mutex: std.Io.Mutex = .init,
    count: u64 = 0,
    total: u64 = 0,
    max: u64 = 0,

    fn record(self: *Stats, io: std.Io, value: u64) void {
        self.mutex.lockUncancelable(io);
        defer self.mutex.unlock(io);
        // Critical section: these three updates are seen together.
        self.count += 1;
        self.total += value;
        self.max = @max(self.max, value);
    }
};

fn recordRange(stats: *Stats, io: std.Io, from: u64, to: u64) void {
    var v = from;
    while (v < to) : (v += 1) stats.record(io, v);
}

fn mutexStats(io: std.Io) !Stats {
    var stats: Stats = .{};
    var threads: [4]std.Thread = undefined;
    for (&threads, 0..) |*t, i| {
        const from: u64 = i * 100;
        t.* = try std.Thread.spawn(.{}, recordRange, .{ &stats, io, from, from + 100 });
    }
    for (threads) |t| t.join();
    return stats;
}

// =====================================================================
// std.Io.Event
// =====================================================================
//
// An Event is a boolean that starts `.unset`. `wait(io)` blocks until some
// other thread calls `set(io)`. Memory written before `set` is visible to
// the waiter after `wait` returns, so the event also publishes the result.

const Handshake = struct {
    ready: std.Io.Event = .unset,
    value: u64 = 0,
};

fn produce(h: *Handshake, io: std.Io) void {
    h.value = 6 * 7; // plain write, published by `set`
    h.ready.set(io);
}

fn eventHandshake(io: std.Io) !u64 {
    var h: Handshake = .{};
    const t = try std.Thread.spawn(.{}, produce, .{ &h, io });
    h.ready.waitUncancelable(io);
    t.join();
    return h.value;
}

// =====================================================================
// std.Io.Group: start tasks, wait for all
// =====================================================================
//
// A Group runs functions through the Io implementation (with Io.Threaded:
// on a pool of threads) and `await` waits until all of them are done. The
// task function must return `void` or `error{Canceled}!void`. It replaces
// the WaitGroup + thread pool combination of older Zig versions.

fn fillSlot(slot: *u32, value: u32) void {
    slot.* = value * value;
}

fn groupFill(io: std.Io) ![5]u32 {
    var out: [5]u32 = @splat(0);
    var group: std.Io.Group = .init;
    for (&out, 0..) |*slot, i| group.async(io, fillSlot, .{ slot, @as(u32, @intCast(i)) });
    try group.await(io);
    return out;
}

// =====================================================================
// threadlocal variables
// =====================================================================
//
// A global declared `threadlocal var` has one copy per thread. Each thread
// starts with the initial value. Useful for per-thread caches or counters.

threadlocal var calls_on_this_thread: u32 = 0;

fn bump(times: u32, out: *u32) void {
    for (0..times) |_| calls_on_this_thread += 1;
    out.* = calls_on_this_thread;
}

fn threadLocalDemo() ![3]u32 {
    var seen: [3]u32 = undefined;
    var threads: [3]std.Thread = undefined;
    for (&threads, &seen, 0..) |*t, *s, i| t.* = try std.Thread.spawn(.{}, bump, .{ @as(u32, @intCast(i + 1)), s });
    for (threads) |t| t.join();
    return seen; // { 1, 2, 3 }: no thread saw another thread's increments
}

// =====================================================================
// Tests
// =====================================================================

test "threads with separate result slots" {
    try std.testing.expectEqual(@as(u64, 333_833_500), try sumSquaresThreaded(1000, 4));
    try std.testing.expectEqual(@as(u64, 14), try sumSquaresThreaded(3, 8)); // more threads than work
}

test "atomic counter loses no updates" {
    try std.testing.expectEqual(@as(u64, 40_000), try atomicCount(4, 10_000));
}

test "mutex keeps fields consistent" {
    const stats = try mutexStats(std.testing.io);
    try std.testing.expectEqual(@as(u64, 400), stats.count);
    try std.testing.expectEqual(@as(u64, 399 * 400 / 2), stats.total);
    try std.testing.expectEqual(@as(u64, 399), stats.max);
}

test "event, group, threadlocal" {
    try std.testing.expectEqual(@as(u64, 42), try eventHandshake(std.testing.io));
    try std.testing.expectEqual([5]u32{ 0, 1, 4, 9, 16 }, try groupFill(std.testing.io));
    try std.testing.expectEqual([3]u32{ 1, 2, 3 }, try threadLocalDemo());
}

test "std.atomic.Mutex is a try-lock" {
    var m: std.atomic.Mutex = .unlocked;
    try std.testing.expect(m.tryLock());
    try std.testing.expect(!m.tryLock()); // already held
    m.unlock();
}

// =====================================================================
// Exercises
// =====================================================================

pub const ParallelError = error{Todo} || std.Thread.SpawnError;

/// Exercise 1.
/// TODO: return the sum of all `xs`, computed by `n_threads` threads that
/// each sum one contiguous chunk into their own slot (n_threads is 1..16).
/// Hint: copy the pattern of `sumSquaresThreaded`; use arrays of size 16
/// and only the first `n_threads` entries. Chunks may be empty.
pub fn parallelSum(xs: []const u64, n_threads: usize) ParallelError!u64 {
    _ = xs;
    _ = n_threads;
    return error.Todo;
}

/// Exercise 2.
/// TODO: spawn `n_threads` threads (at most 16); each atomically adds
/// 1, 2, ..., `upto` to a shared `std.atomic.Value(u64)`. Return the final
/// value (n_threads * upto * (upto + 1) / 2).
/// Hint: a helper `fn addUpTo(v: *std.atomic.Value(u64), upto: u64) void`
/// calling `v.fetchAdd(i, .monotonic)`.
pub fn atomicTriangle(n_threads: usize, upto: u64) ParallelError!u64 {
    _ = n_threads;
    _ = upto;
    return error.Todo;
}

/// Exercise 3.
/// A bank account shared by threads.
pub const Account = struct {
    mutex: std.Io.Mutex = .init,
    balance: i64 = 0,

    /// TODO: under the mutex, subtract `amount` from the balance if the
    /// balance is large enough and return true; otherwise change nothing
    /// and return false.
    /// Hint: `self.mutex.lockUncancelable(io); defer self.mutex.unlock(io);`
    /// The check and the subtraction must happen inside the same lock.
    pub fn withdraw(self: *Account, io: std.Io, amount: i64) error{Todo}!bool {
        _ = self;
        _ = io;
        _ = amount;
        return error.Todo;
    }
};

test "exercise 1: parallelSum" {
    const xs = [_]u64{ 1, 2, 3, 4, 5, 6, 7, 8, 9, 10 };
    const got = parallelSum(&xs, 3) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqual(@as(u64, 55), got);
    try std.testing.expectEqual(@as(u64, 55), try parallelSum(&xs, 1));
    try std.testing.expectEqual(@as(u64, 55), try parallelSum(&xs, 16));
    try std.testing.expectEqual(@as(u64, 0), try parallelSum(&.{}, 4));
}

test "exercise 2: atomicTriangle" {
    const got = atomicTriangle(4, 100) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqual(@as(u64, 4 * 5050), got);
    try std.testing.expectEqual(@as(u64, 1), try atomicTriangle(1, 1));
}

fn withdrawLoop(acct: *Account, io: std.Io, ok: *u32) void {
    for (0..100) |_| {
        if (acct.withdraw(io, 1) catch false) ok.* += 1;
    }
}

test "exercise 3: Account.withdraw" {
    const io = std.testing.io;
    var acct: Account = .{ .balance = 10 };
    const first = acct.withdraw(io, 3) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expect(first);
    try std.testing.expectEqual(@as(i64, 7), acct.balance);
    try std.testing.expect(!try acct.withdraw(io, 8));
    try std.testing.expectEqual(@as(i64, 7), acct.balance);

    // 4 threads race to withdraw 1 at a time from 250: exactly 250 succeed.
    acct.balance = 250;
    var ok: [4]u32 = @splat(0);
    var threads: [4]std.Thread = undefined;
    for (&threads, &ok) |*t, *o| t.* = try std.Thread.spawn(.{}, withdrawLoop, .{ &acct, io, o });
    for (threads) |t| t.join();
    try std.testing.expectEqual(@as(u32, 250), ok[0] + ok[1] + ok[2] + ok[3]);
    try std.testing.expectEqual(@as(i64, 0), acct.balance);
}
