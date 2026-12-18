//! Lesson 25: Capstone: a word-frequency tool
//!
//! Time to put the pieces together. This lesson is a small but complete
//! program: it reads a text (a built-in sample, or a file named on the
//! command line), splits it into words, counts how often each word occurs,
//! sorts the result and prints a table with a little bar chart.
//!
//! It uses, from earlier lessons:
//!   * multiline string literals and std.mem tokenizing   (lessons 06, 08)
//!   * structs with methods, init/deinit pairs              (lesson 09)
//!   * optionals and errors, `try`, `catch`, `errdefer`     (lessons 11-13)
//!   * allocators: a general purpose one for the hash map
//!     and the result, an arena for the word strings        (lesson 15)
//!   * std.StringHashMapUnmanaged and sorting               (lesson 16)
//!   * std.Io writers and reading a file                    (lesson 22)
//!   * tests with std.testing.allocator                     (lesson 23)
//!
//! Try it:
//!   F9, or `zig build run-lesson25_capstone`            counts the sample
//!   `zig build run-lesson25_capstone -- README.md`      counts a file
//!
//! Design notes
//! ------------
//! Ownership is the main design question in any Zig program. Here:
//!   * `Counter` owns its hash map (allocated with `gpa`) and the bytes of
//!     every distinct word (copied into an arena, freed all at once in
//!     `deinit`). The input text can be freed as soon as `addText` returns.
//!   * `Counter.sorted` returns a new slice of `WordCount`s that the
//!     *caller* owns and must free with the same allocator. The `word`
//!     fields inside still point into the counter's arena, so the result
//!     must not outlive the counter. Zig has no borrow checker; document
//!     such rules in doc comments, as here.

const std = @import("std");
const Allocator = std.mem.Allocator;

/// The text counted when no file is given.
const sample_text =
    \\It was the best of times, it was the worst of times, it was the age of
    \\wisdom, it was the age of foolishness, it was the epoch of belief, it
    \\was the epoch of incredulity, it was the season of Light, it was the
    \\season of Darkness, it was the spring of hope, it was the winter of
    \\despair, we had everything before us, we had nothing before us.
;

/// Characters that separate words.
const separators = " \t\r\n.,;:!?\"()[]{}<>-_/\\*#=+|`~&^%$@";

/// The longest word we accept; longer "words" are usually binary junk.
pub const max_word_len = 64;

pub const CountError = error{WordTooLong} || Allocator.Error;

pub const WordCount = struct {
    word: []const u8,
    count: u32,

    /// Sort order: most frequent first, ties alphabetically.
    fn moreFrequent(_: void, a: WordCount, b: WordCount) bool {
        if (a.count != b.count) return a.count > b.count;
        return std.mem.lessThan(u8, a.word, b.word);
    }
};

/// Counts case-insensitive word frequencies.
pub const Counter = struct {
    gpa: Allocator,
    /// Holds the bytes of every distinct (lower-cased) word.
    arena: std.heap.ArenaAllocator,
    /// word -> number of occurrences. Keys point into `arena`.
    counts: std.StringHashMapUnmanaged(u32) = .empty,
    /// Number of words seen, counting repeats.
    total: usize = 0,

    pub fn init(gpa: Allocator) Counter {
        return .{ .gpa = gpa, .arena = .init(gpa) };
    }

    pub fn deinit(self: *Counter) void {
        self.counts.deinit(self.gpa);
        self.arena.deinit();
        self.* = undefined; // using a dead counter is now detectably wrong
    }

    /// Splits `text` into words and counts each one.
    pub fn addText(self: *Counter, text: []const u8) CountError!void {
        var it = std.mem.tokenizeAny(u8, text, separators);
        while (it.next()) |word| try self.addWord(word);
    }

    /// Counts one word (case-insensitively).
    pub fn addWord(self: *Counter, raw: []const u8) CountError!void {
        if (raw.len > max_word_len) return error.WordTooLong;
        var buf: [max_word_len]u8 = undefined;
        const lower = std.ascii.lowerString(&buf, raw);

        // getOrPut looks the key up once and gives us a slot either way.
        const gop = try self.counts.getOrPut(self.gpa, lower);
        if (gop.found_existing) {
            gop.value_ptr.* += 1;
        } else {
            // `lower` lives in this stack frame: store a copy that lives as
            // long as the counter. If dupe fails, undo the insertion so the
            // map never holds a key pointing at dead stack memory.
            errdefer _ = self.counts.remove(lower);
            gop.key_ptr.* = try self.arena.allocator().dupe(u8, lower);
            gop.value_ptr.* = 1;
        }
        self.total += 1;
    }

    pub fn distinct(self: *const Counter) usize {
        return self.counts.count();
    }

    /// Returns all words sorted by frequency. The caller owns the slice and
    /// frees it with `gpa`; the words inside belong to the counter.
    pub fn sorted(self: *const Counter, gpa: Allocator) Allocator.Error![]WordCount {
        const out = try gpa.alloc(WordCount, self.counts.count());
        var it = self.counts.iterator();
        var i: usize = 0;
        while (it.next()) |entry| : (i += 1) {
            out[i] = .{ .word = entry.key_ptr.*, .count = entry.value_ptr.* };
        }
        std.mem.sort(WordCount, out, {}, WordCount.moreFrequent);
        return out;
    }
};

/// Writes the top `limit` entries as a table with a bar for each count.
pub fn writeReport(w: *std.Io.Writer, counter: *const Counter, ranked: []const WordCount, limit: usize) std.Io.Writer.Error!void {
    try w.print("{d} words, {d} distinct\n", .{ counter.total, counter.distinct() });
    try w.writeAll("rank  word          count  bar\n");
    try w.writeAll("----  ------------  -----  ----------\n");
    const top = ranked[0..@min(limit, ranked.len)];
    const max_count = if (top.len > 0) top[0].count else 1;
    for (top, 1..) |entry, rank| {
        try w.print("{d:>4}  {s}", .{ rank, entry.word });
        // Pad the word column by hand: width options apply to numbers.
        try w.splatByteAll(' ', 12 -| entry.word.len);
        try w.print("  {d:>5}  ", .{entry.count});
        // Scale the bar so the most frequent word gets 10 characters.
        const bar = (entry.count * 10 + max_count - 1) / max_count;
        try w.splatByteAll('#', bar);
        try w.writeByte('\n');
    }
}

/// Average length of the distinct words, or null if there are none.
pub fn averageWordLength(counter: *const Counter) ?f64 {
    if (counter.distinct() == 0) return null;
    var total: usize = 0;
    var it = counter.counts.keyIterator();
    while (it.next()) |key| total += key.len;
    return @as(f64, @floatFromInt(total)) / @as(f64, @floatFromInt(counter.distinct()));
}

pub fn main(init: std.process.Init) !void {
    const gpa = init.gpa;
    const io = init.io;

    std.debug.print("== Choosing the input ==\n", .{});
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    // The file contents, if a file was given and could be read.
    var file_text: ?[]u8 = null;
    defer if (file_text) |t| gpa.free(t);
    if (args.len > 1) {
        if (std.Io.Dir.cwd().readFileAlloc(io, args[1], gpa, .limited(16 << 20))) |t| {
            file_text = t;
            std.debug.print("counting the words of {s} ({d} bytes)\n", .{ args[1], t.len });
        } else |err| {
            // Never fail the walkthrough: report and fall back to the sample.
            std.debug.print("could not read {s}: {t}; using the sample text\n", .{ args[1], err });
        }
    }
    if (args.len <= 1) {
        std.debug.print("no file given: counting the built-in sample (pass a path after --)\n", .{});
    }
    // `orelse` unwraps the optional or supplies the fallback.
    const text: []const u8 = file_text orelse sample_text;

    std.debug.print("\n== Counting ==\n", .{});
    var counter: Counter = .init(gpa);
    defer counter.deinit();
    counter.addText(text) catch |err| switch (err) {
        error.WordTooLong => std.debug.print("stopped at a word longer than {d} bytes\n", .{max_word_len}),
        error.OutOfMemory => return err,
    };
    std.debug.print("counted {d} words in {d} bytes of text\n", .{ counter.total, text.len });

    const ranked = try counter.sorted(gpa);
    defer gpa.free(ranked);

    std.debug.print("\n== Report ==\n", .{});
    var report: std.Io.Writer.Allocating = .init(gpa);
    defer report.deinit();
    try writeReport(&report.writer, &counter, ranked, 10);
    std.debug.print("{s}", .{report.written()});

    std.debug.print("\n== Statistics ==\n", .{});
    if (averageWordLength(&counter)) |avg| {
        std.debug.print("average distinct word length: {d:.2}\n", .{avg});
    } else {
        std.debug.print("no words at all\n", .{});
    }
}

// =====================================================================
// Tests
// =====================================================================

const testing = std.testing;

test "counting is case-insensitive and ignores punctuation" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    try c.addText("The cat, the hat. THE end!");
    try testing.expectEqual(@as(usize, 6), c.total);
    try testing.expectEqual(@as(usize, 4), c.distinct());
    try testing.expectEqual(@as(?u32, 3), c.counts.get("the"));
    try testing.expectEqual(@as(?u32, null), c.counts.get("The"));
}

test "sorted: by count, then alphabetically" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    try c.addText("b a c b a b");
    const ranked = try c.sorted(testing.allocator);
    defer testing.allocator.free(ranked);
    try testing.expectEqual(@as(usize, 3), ranked.len);
    try testing.expectEqualStrings("b", ranked[0].word);
    try testing.expectEqual(@as(u32, 3), ranked[0].count);
    try testing.expectEqualStrings("a", ranked[1].word);
    try testing.expectEqualStrings("c", ranked[2].word);
}

test "the sample text" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    try c.addText(sample_text);
    const ranked = try c.sorted(testing.allocator);
    defer testing.allocator.free(ranked);
    // "it", "was", "of" and "the" each appear 10 times; "it" sorts first.
    try testing.expectEqualStrings("it", ranked[0].word);
    try testing.expectEqual(@as(u32, 10), ranked[0].count);
}

test "words that are too long are an error" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    const long: [max_word_len + 1]u8 = @splat('x');
    try testing.expectError(error.WordTooLong, c.addText(&long));
}

test "report format" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    try c.addText("zig zig zag");
    const ranked = try c.sorted(testing.allocator);
    defer testing.allocator.free(ranked);
    var buf: [512]u8 = undefined;
    var w: std.Io.Writer = .fixed(&buf);
    try writeReport(&w, &c, ranked, 10);
    try testing.expectEqualStrings(
        \\3 words, 2 distinct
        \\rank  word          count  bar
        \\----  ------------  -----  ----------
        \\   1  zig               2  ##########
        \\   2  zag               1  #####
        \\
    , w.buffered());
}

test "counting survives allocation failures without leaking" {
    try testing.checkAllAllocationFailures(testing.allocator, countSample, .{});
}

fn countSample(gpa: Allocator) !void {
    var c: Counter = .init(gpa);
    defer c.deinit();
    try c.addText("one two two three three three");
    const ranked = try c.sorted(gpa);
    defer gpa.free(ranked);
    try testing.expectEqual(@as(u32, 3), ranked[0].count);
}

test "average word length" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    try testing.expectEqual(@as(?f64, null), averageWordLength(&c));
    try c.addText("ab abcd ab");
    try testing.expectApproxEqAbs(@as(f64, 3.0), averageWordLength(&c).?, 1e-12);
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return how often `word` was counted, ignoring case ("The" and
/// "the" are the same word); 0 if it never occurred. Return
/// error.WordTooLong for a word longer than max_word_len.
/// Hint: lower-case into a `[max_word_len]u8` buffer with
/// `std.ascii.lowerString`, then `counter.counts.get(...) orelse 0`.
pub fn countOf(counter: *const Counter, word: []const u8) error{ Todo, WordTooLong }!u32 {
    _ = counter;
    _ = word;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return a new slice (caller frees with `gpa`) of the words in
/// `ranked` that occur at least `min_count` times, in the same order.
/// Hint: an `std.ArrayList([]const u8)` = .empty; append with
/// `list.append(gpa, w)`, `errdefer list.deinit(gpa)`, and finish with
/// `list.toOwnedSlice(gpa)`.
pub fn frequentWords(gpa: Allocator, ranked: []const WordCount, min_count: u32) (error{Todo} || Allocator.Error)![]const []const u8 {
    _ = gpa;
    _ = ranked;
    _ = min_count;
    return error.Todo;
}

/// Exercise 3.
/// TODO: return distinct / total as a fraction between 0 and 1 (1.0 means
/// no word repeats). Return error.NoWords when nothing was counted.
/// Hint: `@as(f64, @floatFromInt(n))` converts a count to a float.
pub fn uniqueness(counter: *const Counter) error{ Todo, NoWords }!f64 {
    _ = counter;
    return error.Todo;
}

/// Exercise 4.
/// TODO: return the longest distinct word; on a tie, the alphabetically
/// first one. Return null when the counter is empty.
/// Hint: iterate `counter.counts.keyIterator()`; compare lengths, then
/// `std.mem.lessThan(u8, a, b)` for ties.
pub fn longestWord(counter: *const Counter) error{Todo}!?[]const u8 {
    _ = counter;
    return error.Todo;
}

test "exercise 1: countOf" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    try c.addText(sample_text);
    const got = countOf(&c, "Season") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try testing.expectEqual(@as(u32, 2), got);
    try testing.expectEqual(@as(u32, 0), try countOf(&c, "zig"));
    const long: [max_word_len + 1]u8 = @splat('x');
    try testing.expectError(error.WordTooLong, countOf(&c, &long));
}

test "exercise 2: frequentWords" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    try c.addText("a b a c a b d");
    const ranked = try c.sorted(testing.allocator);
    defer testing.allocator.free(ranked);
    const got = frequentWords(testing.allocator, ranked, 2) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    defer testing.allocator.free(got);
    try testing.expectEqual(@as(usize, 2), got.len);
    try testing.expectEqualStrings("a", got[0]);
    try testing.expectEqualStrings("b", got[1]);
    const none = try frequentWords(testing.allocator, ranked, 10);
    defer testing.allocator.free(none);
    try testing.expectEqual(@as(usize, 0), none.len);
}

test "exercise 3: uniqueness" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    // With no words, the only correct answer is error.NoWords.
    if (uniqueness(&c)) |_| {
        return error.TestExpectedError;
    } else |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        error.NoWords => {},
    }
    try c.addText("x y x y");
    try testing.expectApproxEqAbs(@as(f64, 0.5), try uniqueness(&c), 1e-12);
}

test "exercise 4: longestWord" {
    var c: Counter = .init(testing.allocator);
    defer c.deinit();
    const none = longestWord(&c) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try testing.expect(none == null);
    try c.addText("tiny bigger larger it");
    try testing.expectEqualStrings("bigger", (try longestWord(&c)).?);
}
