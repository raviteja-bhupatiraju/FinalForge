//! Lesson 08: Strings, std.mem and formatting
//!
//! Zig has no string type. A "string" is just bytes:
//!
//!   []const u8        a slice of constant bytes: the everyday string type
//!   []u8              a slice of bytes you may modify
//!   *const [N:0]u8    the type of a string literal: a pointer to an array of
//!                     N bytes followed by a 0 byte (handy for C)
//!   [:0]const u8      a slice that also guarantees a trailing 0
//!   [*:0]const u8     a C string: a many-item pointer, length unknown,
//!                     ends at the first 0
//!
//! The bytes are, by convention, UTF-8. Zig never checks that for you and
//! `.len` counts bytes, not characters. If you come from Python or Java,
//! where strings are objects with methods, think of C instead, but with the
//! length carried along in the slice. The string functions live in
//! `std.mem` (generic over the element type, so you write `u8` every time),
//! `std.ascii`, `std.unicode` and `std.fmt`.
//!
//! Because strings are slices, *equality is not `==`*: `a == b` on slices
//! does not compile; compare contents with `std.mem.eql(u8, a, b)`.

const std = @import("std");
const mem = std.mem;

pub fn main(init: std.process.Init) !void {
    std.debug.print("== String literals ==\n", .{});
    literals();

    std.debug.print("\n== Comparing and searching with std.mem ==\n", .{});
    searching();

    std.debug.print("\n== Splitting and tokenizing ==\n", .{});
    splitting();

    std.debug.print("\n== UTF-8 and std.unicode ==\n", .{});
    try unicodeExamples();

    std.debug.print("\n== Formatting into buffers and allocations ==\n", .{});
    try formatting(init.gpa);

    std.debug.print("\n== Format specifiers ==\n", .{});
    specifiers();

    std.debug.print("\n== A custom format method ==\n", .{});
    const c: Celsius = .{ .degrees = 21.5 };
    std.debug.print("temperature: {f}\n", .{c});
}

// =====================================================================
// String literals
// =====================================================================
//
// A literal "hello" has type `*const [5:0]u8`. It coerces to `[]const u8`
// (a slice), to `[:0]const u8` and to `[*:0]const u8`, so you can pass it
// almost anywhere. Literals live in the read-only data of the program, so
// returning one from a function is fine.
//
// Escapes: \n \r \t \\ \' \" \xNN (a byte) \u{NNNN} (a code point as UTF-8).
// A character literal like 'A' is a `comptime_int` (its code point).
//
// Multiline literals start every line with `\\`; there are no escapes in
// them and the final newline is not included.
const poem =
    \\Roses are red,
    \\  "quotes" need no escapes,
    \\and \n stays as two characters.
;

fn literals() void {
    const hello = "hello";
    std.debug.print("type of \"hello\": {s}\n", .{@typeName(@TypeOf(hello))});
    std.debug.print("len = {d}, byte after the end = {d}\n", .{ hello.len, hello[hello.len] });
    const as_slice: []const u8 = hello;
    std.debug.print("as a slice: {s} ({d} bytes)\n", .{ as_slice, as_slice.len });
    std.debug.print("'A' = {d}, '\\u{{e9}}' encodes as {d} bytes: {s}\n", .{ 'A', "\u{e9}".len, "\u{e9}" });
    std.debug.print("multiline literal:\n{s}\n", .{poem});
    // `++` concatenates arrays (and so literals) at compile time only.
    const joined = "con" ++ "cat" ++ "enated";
    std.debug.print("compile-time concatenation: {s}\n", .{joined});
}

// =====================================================================
// std.mem: comparing and searching
// =====================================================================
//
// Since Zig 0.16 the search functions are named `find*`
// (`find`, `findScalar`, `findLast`, `findAny`...). The old names
// (`indexOf`, `indexOfScalar`...) still exist as deprecated aliases.
// They return `?usize`: an index, or null when nothing is found (lesson 11).
fn searching() void {
    const text = "the quick brown fox";
    std.debug.print("eql: {}\n", .{mem.eql(u8, "abc", "abc")});
    std.debug.print("startsWith \"the\": {}, endsWith \"fox\": {}\n", .{ mem.startsWith(u8, text, "the"), mem.endsWith(u8, text, "fox") });
    std.debug.print("find \"brown\": {?d}\n", .{mem.find(u8, text, "brown")});
    std.debug.print("find \"cat\": {?d}\n", .{mem.find(u8, text, "cat")});
    std.debug.print("findScalar 'q': {?d}\n", .{mem.findScalar(u8, text, 'q')});
    std.debug.print("count of 'o': {d}\n", .{mem.countScalar(u8, text, 'o')});
    std.debug.print("trim: [{s}]\n", .{mem.trim(u8, "  padded \t", " \t")});
    // `cut` splits around the first occurrence of a separator.
    if (mem.cut(u8, "key=value", "=")) |parts| {
        const key, const value = parts;
        std.debug.print("cut: key={s} value={s}\n", .{ key, value });
    }
    std.debug.print("order(\"apple\", \"banana\"): {t}\n", .{mem.order(u8, "apple", "banana")});
}

// =====================================================================
// Splitting and tokenizing
// =====================================================================
//
// Both return iterators with `next() ?[]const u8`. The difference:
//   split*     keeps empty pieces ("a,,b" -> "a", "", "b")
//   tokenize*  skips empty pieces ("a,,b" -> "a", "b")
// The suffix says what the delimiter is: `Scalar` (one byte), `Any` (any
// of these bytes) or `Sequence` (this exact substring).
// The pieces are slices *into the original string*: nothing is copied.
fn splitting() void {
    var it = mem.splitScalar(u8, "a,,b", ',');
    std.debug.print("splitScalar:", .{});
    while (it.next()) |part| std.debug.print(" [{s}]", .{part});
    std.debug.print("\n", .{});

    var tok = mem.tokenizeAny(u8, "  one two\tthree  ", " \t");
    std.debug.print("tokenizeAny:", .{});
    while (tok.next()) |word| std.debug.print(" [{s}]", .{word});
    std.debug.print("\n", .{});

    var seq = mem.splitSequence(u8, "x--y--z", "--");
    std.debug.print("splitSequence:", .{});
    while (seq.next()) |part| std.debug.print(" [{s}]", .{part});
    std.debug.print("\n", .{});
}

// =====================================================================
// UTF-8
// =====================================================================
//
// `.len` is the number of bytes. To walk code points, validate the bytes
// with `std.unicode.Utf8View.init` (it fails on invalid UTF-8) and iterate.
// A code point has type `u21`, print it with `{u}`.
fn unicodeExamples() !void {
    const word = "naïve ☕";
    std.debug.print("\"{s}\": {d} bytes, {d} code points\n", .{ word, word.len, try std.unicode.utf8CountCodepoints(word) });
    const view = try std.unicode.Utf8View.init(word);
    var it = view.iterator();
    std.debug.print("code points:", .{});
    while (it.nextCodepoint()) |cp| std.debug.print(" {u}(U+{X:0>4})", .{ cp, cp });
    std.debug.print("\n", .{});
    std.debug.print("valid UTF-8? {} / {}\n", .{ std.unicode.utf8ValidateSlice(word), std.unicode.utf8ValidateSlice("\xff") });
    // std.ascii handles the ASCII subset: case, digits, whitespace.
    var buf: [16]u8 = undefined;
    std.debug.print("ascii upper: {s}\n", .{std.ascii.upperString(&buf, "shout")});
}

// =====================================================================
// Formatting into memory
// =====================================================================
//
// The same format strings as std.debug.print work everywhere:
//   std.fmt.bufPrint(buf, fmt, args)       into a buffer you own; returns
//                                          the written slice or
//                                          error.NoSpaceLeft
//   std.fmt.allocPrint(gpa, fmt, args)     into new memory; caller frees
//   std.Io.Writer.fixed(buf)               a Writer over a buffer, for
//                                          several writes in a row
fn formatting(gpa: std.mem.Allocator) !void {
    var buf: [64]u8 = undefined;
    const s = try std.fmt.bufPrint(&buf, "{s} has {d} legs", .{ "spider", 8 });
    std.debug.print("bufPrint: {s}\n", .{s});

    const small: []u8 = buf[0..4];
    if (std.fmt.bufPrint(small, "{d}", .{123456})) |_| {} else |err| {
        std.debug.print("bufPrint into 4 bytes: error.{t}\n", .{err});
    }

    const owned = try std.fmt.allocPrint(gpa, "{d} squared is {d}", .{ 12, 12 * 12 });
    defer gpa.free(owned); // the caller owns allocPrint's result
    std.debug.print("allocPrint: {s}\n", .{owned});

    var w: std.Io.Writer = .fixed(&buf);
    try w.print("{d}", .{1});
    try w.writeAll(", ");
    try w.print("{d}", .{2});
    std.debug.print("Writer.fixed: {s}\n", .{w.buffered()});

    // Parsing goes the other way:
    const n = try std.fmt.parseInt(i32, "-42", 10);
    const f = try std.fmt.parseFloat(f64, "2.5");
    std.debug.print("parseInt: {d}, parseFloat: {d}\n", .{ n, f });
}

// =====================================================================
// Format specifiers
// =====================================================================
//
// A placeholder is {[argument][specifier]:[fill][alignment][width].[precision]}
//   {d} {x} {X} {b} {o}   integer in decimal / hex / binary / octal
//   {c} one byte as a character     {u} a code point as UTF-8
//   {s} a string                    {any} any value, debug style
//   {e} scientific float            {t} enum tag or error name
//   {?d} an optional                {!d} an error union
//   {*} the address                 {f} call the type's format method
//   {q} a quoted, escaped string    {B} / {Bi} byte sizes (kB / KiB)
// Alignment is < ^ >, fill is any single byte. Arguments can be named with
// {[name]} when the argument tuple is a struct with that field.
fn specifiers() void {
    std.debug.print("[{d:>6}] [{d:<6}] [{d:^6}] [{d:0>6}]\n", .{ 42, 42, 42, 42 });
    std.debug.print("[{s:*^11}]\n", .{"mid"});
    std.debug.print("pi: {d:.2} | {e:.3}\n", .{ 3.14159, 31415.9 });
    std.debug.print("255 = 0x{x} = 0b{b} = 0o{o}\n", .{ 255, 255, 255 });
    const maybe: ?u8 = null;
    std.debug.print("optional: {?d}, enum tag: {t}\n", .{ maybe, std.math.Order.lt });
    std.debug.print("quoted: {q}\n", .{"tab\there"});
    std.debug.print("bytes: {B} / {Bi}\n", .{ 1500, 1536 });
    std.debug.print("named: {[who]s} is {[age]d}\n", .{ .who = "Ada", .age = 36 });
}

// =====================================================================
// A custom format method
// =====================================================================
//
// With `{f}`, the formatter calls the type's
// `format(self, w: *std.Io.Writer) std.Io.Writer.Error!void` method.
// (Before 0.15 `format` had a different, longer signature.)
const Celsius = struct {
    degrees: f64,

    pub fn format(self: Celsius, w: *std.Io.Writer) std.Io.Writer.Error!void {
        try w.print("{d:.1} °C", .{self.degrees});
    }
};

// ---------------------------------------------------------------------
// Tests of the examples
// ---------------------------------------------------------------------

test "literal types and coercions" {
    try std.testing.expectEqual(*const [5:0]u8, @TypeOf("hello"));
    const s: []const u8 = "hello";
    try std.testing.expectEqual(5, s.len);
    const z: [*:0]const u8 = "hi";
    try std.testing.expectEqual(2, mem.len(z));
}

test "std.mem searching" {
    try std.testing.expectEqual(@as(?usize, 4), mem.find(u8, "the quick", "quick"));
    try std.testing.expectEqual(@as(?usize, null), mem.find(u8, "abc", "x"));
    try std.testing.expectEqualStrings("x", mem.trim(u8, "  x ", " "));
}

test "split keeps empty pieces, tokenize skips them" {
    var it = mem.splitScalar(u8, "a,,b", ',');
    try std.testing.expectEqualStrings("a", it.next().?);
    try std.testing.expectEqualStrings("", it.next().?);
    try std.testing.expectEqualStrings("b", it.next().?);
    try std.testing.expectEqual(null, it.next());
    var tok = mem.tokenizeScalar(u8, "a,,b", ',');
    try std.testing.expectEqualStrings("a", tok.next().?);
    try std.testing.expectEqualStrings("b", tok.next().?);
    try std.testing.expectEqual(null, tok.next());
}

test "utf8 code points" {
    try std.testing.expectEqual(7, try std.unicode.utf8CountCodepoints("naïve ☕"));
}

test "formatting" {
    var buf: [32]u8 = undefined;
    try std.testing.expectEqualStrings("007", try std.fmt.bufPrint(&buf, "{d:0>3}", .{7}));
    try std.testing.expectError(error.NoSpaceLeft, std.fmt.bufPrint(buf[0..2], "{d}", .{1000}));
    const s = try std.fmt.allocPrint(std.testing.allocator, "{f}", .{Celsius{ .degrees = 3 }});
    defer std.testing.allocator.free(s);
    try std.testing.expectEqualStrings("3.0 °C", s);
    try std.testing.expectFmt("ff", "{x}", .{255});
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: count how many words `text` contains. Words are separated by one or
/// more spaces, tabs or newlines ("  a  b\nc " has 3 words).
/// Hint: std.mem.tokenizeAny(u8, text, " \t\n") and count the `next()` calls.
pub fn countWords(text: []const u8) error{Todo}!usize {
    _ = text;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return true when `s` reads the same forwards and backwards,
/// comparing bytes ("level" -> true, "abc" -> false, "" -> true).
/// Hint: walk i from both ends, or compare s[i] with s[s.len - 1 - i].
pub fn isPalindrome(s: []const u8) error{Todo}!bool {
    _ = s;
    return error.Todo;
}

/// Exercise 3.
/// TODO: format "name: score" with the score right-aligned in a field of
/// 5 characters, into `buf`, and return the written slice:
/// ("bob", 42) -> "bob:    42".
/// Hint: std.fmt.bufPrint with "{s}: {d:>5}". The return type has no room
/// for error.NoSpaceLeft; the tests always pass a big enough buffer, so
/// `catch unreachable` is acceptable here.
pub fn scoreLine(buf: []u8, name: []const u8, score: u32) error{Todo}![]u8 {
    _ = buf;
    _ = name;
    _ = score;
    return error.Todo;
}

test "exercise 1: countWords" {
    const got = countWords("  a  b\nc ") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(3, got);
    try std.testing.expectEqual(0, try countWords("   "));
    try std.testing.expectEqual(1, try countWords("zig"));
}

test "exercise 2: isPalindrome" {
    const got = isPalindrome("level") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expect(got);
    try std.testing.expect(!try isPalindrome("abc"));
    try std.testing.expect(try isPalindrome(""));
    try std.testing.expect(try isPalindrome("abba"));
}

test "exercise 3: scoreLine" {
    var buf: [64]u8 = undefined;
    const got = scoreLine(&buf, "bob", 42) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqualStrings("bob:    42", got);
    try std.testing.expectEqualStrings("alice: 12345", try scoreLine(&buf, "alice", 12345));
}
