//! Lesson 16: Containers: ArrayList, HashMap and sorting
//!
//! The standard library's containers are generic types made with comptime
//! (lesson 14): `std.ArrayList(u8)` is a function call returning a struct
//! type. They all allocate through an allocator you supply (lesson 15).
//!
//! "Managed" versus "unmanaged"
//! ----------------------------
//! A *managed* container stores its allocator inside itself
//! (`map.put(k, v)`); an *unmanaged* one does not, and every method that may
//! allocate takes the allocator as an argument (`list.append(gpa, x)`).
//! Unmanaged containers are smaller, make allocation visible at each call,
//! and can be default-initialized with `.empty`, so the standard library is
//! moving towards them. In Zig 0.17:
//!
//!   std.ArrayList(T)                 unmanaged (since 0.15): `.empty`,
//!                                    `append(gpa, x)`, `deinit(gpa)`
//!   std.AutoHashMap(K, V)            managed: `.init(gpa)`, `put(k, v)`,
//!   std.StringHashMap(V)             `deinit()`
//!   std.AutoHashMapUnmanaged(K, V)   unmanaged versions: `.empty`,
//!   std.StringHashMapUnmanaged(V)    `put(gpa, k, v)`, `deinit(gpa)`
//!   std.AutoArrayHashMapUnmanaged    a hash map that keeps insertion order
//!   std.StringArrayHashMapUnmanaged  and stores keys/values in arrays
//!   std.Deque(T), std.PriorityQueue, std.MultiArrayList, std.EnumMap,
//!   std.StaticStringMap, std.BitSet types ... and more.
//!
//! "Auto" hash maps hash keys by their bytes (integers, enums, structs of
//! those). Use the "String" variants for `[]const u8` keys: they hash the
//! string *contents*. A string map does not copy its keys: the bytes must
//! outlive the map (or you `dupe` them and free them yourself).
//!
//! Sorting is a function, not a method: `std.mem.sort(T, items, context,
//! lessThan)`. `context` is passed to every comparison (use `{}` when you
//! need none); `std.sort.asc(T)` and `std.sort.desc(T)` are ready-made
//! comparison functions for numbers.

const std = @import("std");
const Allocator = std.mem.Allocator;

pub fn main(init: std.process.Init) !void {
    const gpa = init.gpa;

    std.debug.print("== ArrayList ==\n", .{});
    var list: std.ArrayList(i32) = .empty;
    defer list.deinit(gpa);
    try list.append(gpa, 30);
    try list.appendSlice(gpa, &.{ 10, 20, 50 });
    try list.insert(gpa, 0, 99);
    std.debug.print("items = {any}, len = {d}, capacity >= len: {}\n", .{ list.items, list.items.len, list.capacity >= list.items.len });
    const removed = list.orderedRemove(0);
    const last = list.pop();
    std.debug.print("orderedRemove(0) = {d}, pop() = {?d}, now {any}\n", .{ removed, last, list.items });

    // An ArrayList(u8) doubles as a string builder.
    var text: std.ArrayList(u8) = .empty;
    defer text.deinit(gpa);
    for (1..4) |i| try text.print(gpa, "[{d}]", .{i});
    std.debug.print("string builder: {s}\n", .{text.items});

    std.debug.print("\n== AutoHashMap ==\n", .{});
    var ages: std.AutoHashMap(u32, []const u8) = .init(gpa);
    defer ages.deinit();
    try ages.put(7, "seven");
    try ages.put(3, "three");
    try ages.put(7, "SEVEN"); // replaces the value
    std.debug.print("count = {d}, get(7) = {?s}, get(5) = {?s}, contains(3) = {}\n", .{ ages.count(), ages.get(7), ages.get(5), ages.contains(3) });

    std.debug.print("\n== StringHashMap and getOrPut ==\n", .{});
    var counts: std.StringHashMap(u32) = .init(gpa);
    defer counts.deinit();
    var words = std.mem.tokenizeScalar(u8, "the cat and the hat and the bat", ' ');
    while (words.next()) |w| {
        const entry = try counts.getOrPut(w);
        if (!entry.found_existing) entry.value_ptr.* = 0;
        entry.value_ptr.* += 1;
    }
    // Hash map iteration order is unspecified, so sort the keys first.
    var keys: std.ArrayList([]const u8) = .empty;
    defer keys.deinit(gpa);
    var it = counts.keyIterator();
    while (it.next()) |k| try keys.append(gpa, k.*);
    std.mem.sort([]const u8, keys.items, {}, stringLess);
    for (keys.items) |k| std.debug.print("  {s}: {d}\n", .{ k, counts.get(k).? });

    std.debug.print("\n== Unmanaged and ordered maps ==\n", .{});
    var ordered: std.StringArrayHashMapUnmanaged(f64) = .empty;
    defer ordered.deinit(gpa);
    try ordered.put(gpa, "zeta", 1.5);
    try ordered.put(gpa, "alpha", 2.5);
    try ordered.put(gpa, "mid", 3.5);
    std.debug.print("insertion order kept:", .{});
    for (ordered.keys()) |k| std.debug.print(" {s}", .{k});
    std.debug.print("\n", .{});
    std.debug.print("values: {any}\n", .{ordered.values()});

    std.debug.print("\n== Sorting ==\n", .{});
    var nums = [_]i32{ 5, -2, 9, 0, 3 };
    std.mem.sort(i32, &nums, {}, std.sort.asc(i32));
    std.debug.print("asc:  {any}\n", .{nums});
    std.mem.sort(i32, &nums, {}, std.sort.desc(i32));
    std.debug.print("desc: {any}\n", .{nums});
    var people = [_]Person{ .{ .name = "Ann", .age = 31 }, .{ .name = "Bob", .age = 25 }, .{ .name = "Cy", .age = 40 } };
    std.mem.sort(Person, &people, {}, Person.youngerFirst);
    std.debug.print("by age: {s} {s} {s}\n", .{ people[0].name, people[1].name, people[2].name });
    // A context can carry data into the comparison: sort by distance to 10.
    var near = [_]i32{ 1, 12, 7, 30, 10 };
    std.mem.sort(i32, &near, @as(i32, 10), closerTo);
    std.debug.print("closest to 10 first: {any}\n", .{near});

    std.debug.print("\n== Binary search ==\n", .{});
    const sorted = [_]i32{ 1, 4, 9, 16, 25, 36 };
    std.debug.print("index of 16: {?d}, index of 5: {?d}\n", .{ std.sort.binarySearch(i32, &sorted, @as(i32, 16), orderI32), std.sort.binarySearch(i32, &sorted, @as(i32, 5), orderI32) });

    std.debug.print("\n== Deque and PriorityQueue ==\n", .{});
    var dq: std.Deque(u8) = .empty;
    defer dq.deinit(gpa);
    try dq.pushBack(gpa, 'b');
    try dq.pushFront(gpa, 'a');
    try dq.pushBack(gpa, 'c');
    std.debug.print("deque popFront {?c}, popBack {?c}\n", .{ dq.popFront(), dq.popBack() });
    var pq: std.PriorityQueue(u32, void, orderU32) = .empty;
    defer pq.deinit(gpa);
    for ([_]u32{ 8, 3, 5, 1 }) |v| try pq.push(gpa, v);
    std.debug.print("priority queue pops smallest first:", .{});
    while (pq.pop()) |v| std.debug.print(" {d}", .{v});
    std.debug.print("\n", .{});
}

const Person = struct {
    name: []const u8,
    age: u8,

    fn youngerFirst(_: void, a: Person, b: Person) bool {
        return a.age < b.age;
    }
};

fn stringLess(_: void, a: []const u8, b: []const u8) bool {
    return std.mem.lessThan(u8, a, b);
}

fn closerTo(target: i32, a: i32, b: i32) bool {
    return @abs(a - target) < @abs(b - target);
}

fn orderI32(key: i32, item: i32) std.math.Order {
    return std.math.order(key, item);
}

fn orderU32(_: void, a: u32, b: u32) std.math.Order {
    return std.math.order(a, b);
}

// =====================================================================
// Tests
// =====================================================================

test "array list" {
    const a = std.testing.allocator;
    var list: std.ArrayList(u8) = .empty;
    defer list.deinit(a);
    try list.appendSlice(a, "abc");
    try list.append(a, 'd');
    try std.testing.expectEqualStrings("abcd", list.items);
    try std.testing.expectEqual('d', list.pop().?);
    // toOwnedSlice hands the memory to the caller and empties the list.
    const owned = try list.toOwnedSlice(a);
    defer a.free(owned);
    try std.testing.expectEqualStrings("abc", owned);
    try std.testing.expectEqual(0, list.items.len);
}

test "hash maps" {
    const a = std.testing.allocator;
    var m: std.AutoHashMapUnmanaged(u8, u8) = .empty;
    defer m.deinit(a);
    try m.put(a, 1, 10);
    try m.put(a, 2, 20);
    try std.testing.expectEqual(20, m.get(2).?);
    try std.testing.expect(m.remove(1));
    try std.testing.expectEqual(null, m.get(1));
    try std.testing.expectEqual(1, m.count());
}

test "sorting and searching" {
    var xs = [_]i32{ 3, 1, 2 };
    std.mem.sort(i32, &xs, {}, std.sort.asc(i32));
    try std.testing.expectEqualSlices(i32, &.{ 1, 2, 3 }, &xs);
    try std.testing.expectEqual(2, std.sort.binarySearch(i32, &xs, @as(i32, 3), orderI32).?);
    try std.testing.expect(std.sort.isSorted(i32, &xs, {}, std.sort.asc(i32)));
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return a new list (owned slice, caller frees) with only the even
/// numbers of `xs`, in their original order.
/// Hint: an `std.ArrayList(i64)` = .empty, `append(allocator, x)`, then
/// `toOwnedSlice(allocator)`. Use `errdefer list.deinit(allocator)`.
pub fn evens(allocator: Allocator, xs: []const i64) (error{Todo} || Allocator.Error)![]i64 {
    _ = allocator;
    _ = xs;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return the number of *distinct* values in `xs`.
/// Hint: put every value into an `std.AutoHashMapUnmanaged(i64, void)` and
/// return its count(); remember to deinit the map.
pub fn countDistinct(allocator: Allocator, xs: []const i64) (error{Todo} || Allocator.Error)!usize {
    _ = allocator;
    _ = xs;
    return error.Todo;
}

/// Exercise 3.
/// TODO: sort `words` in place by length, shortest first; words of the same
/// length keep their original order (std.mem.sort is stable).
/// Hint: write a `fn (void, []const u8, []const u8) bool` comparison.
pub fn sortByLength(words: [][]const u8) error{Todo}!void {
    _ = words;
    return error.Todo;
}

test "exercise 1: evens" {
    const got = evens(std.testing.allocator, &.{ 1, 2, 3, 4, -6, 7 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    defer std.testing.allocator.free(got);
    try std.testing.expectEqualSlices(i64, &.{ 2, 4, -6 }, got);
}

test "exercise 2: countDistinct" {
    const got = countDistinct(std.testing.allocator, &.{ 1, 2, 2, 3, 1, 1 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqual(3, got);
}

test "exercise 3: sortByLength" {
    var words = [_][]const u8{ "pear", "fig", "banana", "kiwi", "a" };
    sortByLength(&words) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    const want = [_][]const u8{ "a", "fig", "pear", "kiwi", "banana" };
    for (want, words) |w, g| try std.testing.expectEqualStrings(w, g);
}
