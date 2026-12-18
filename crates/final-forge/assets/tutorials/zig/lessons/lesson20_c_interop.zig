//! Lesson 20: C interop: extern, export and translate-c
//!
//! Zig is designed to live next to C. It can call C functions, be called by
//! C, share structs with C, and even compile C code itself: `zig cc` is a
//! complete clang-based C compiler with cross-compilation built in. This
//! lesson calls into a tiny C library that ships with the tour (`c/greet.h`
//! and `c/greet.c`) and into the C standard library (libc).
//!
//! The pieces
//! ----------
//! * `extern fn` declares a function that is defined somewhere else (in a C
//!   object file, in libc, in a DLL). The linker connects the two.
//! * `export fn` does the opposite: it makes a Zig function visible to C with
//!   the C calling convention and an unmangled name.
//! * `callconv(.c)` gives a Zig function (or function pointer type) the C
//!   calling convention without exporting it; needed for callbacks.
//! * `extern struct` has exactly C's memory layout (lesson 17).
//! * C pointers `[*c]T`, C integer types `c_int`, `c_long`, `c_char`...,
//!   and `anyopaque` for `void`.
//!
//! translate-c instead of @cImport
//! -------------------------------
//! Older Zig versions had `@cImport({ @cInclude("greet.h"); })`, which ran
//! the C preprocessor and translated a header in the middle of compiling Zig
//! code. **That builtin does not exist in Zig 0.17**: the compiler now says
//! "invalid builtin function: '@cImport'". Translating C headers moved into
//! the build system, where it can be cached and configured like any other
//! step. Our build.zig does this (see `addCInterop` there and lesson 24):
//!
//!     const translated = b.addTranslateC(.{
//!         .root_source_file = b.path("c/greet.h"), .target = target, .optimize = optimize,
//!     });
//!     module.addImport("greet_c", translated.createModule());
//!     module.addCSourceFile(.{ .file = b.path("c/greet.c"), .flags = &.{"-std=c99"} });
//!
//! The lesson then simply writes `@import("greet_c")`. The same translator is
//! available on the command line: `zig translate-c c/greet.h -lc` prints the
//! generated Zig, which is a great way to see how C maps to Zig. (Try it!)
//!
//! Because of that import, this lesson only builds through build.zig:
//! `zig build lesson20_c_interop` (F9) and `zig build test-lesson20_c_interop`
//! work, plain `zig test lessons/lesson20_c_interop.zig` does not.
//!
//! libc is optional in Zig. Only this lesson links it (`link_libc = true` in
//! build.zig); every other lesson is a pure Zig program with no C runtime.

const std = @import("std");

/// The translated header: every C declaration of greet.h as Zig.
const c = @import("greet_c");

pub fn main() void {
    std.debug.print("== Calling C functions from the translated header ==\n", .{});
    std.debug.print("greet_add(40, 2) = {d}\n", .{c.greet_add(40, 2)});
    std.debug.print("GREET_VERSION (a #define) = {d}\n", .{c.GREET_VERSION});

    std.debug.print("\n== C strings ==\n", .{});
    var buf: [64]u8 = undefined;
    const hello = formatGreeting(&buf, "Ziggy");
    std.debug.print("greet_format -> \"{s}\" ({d} bytes)\n", .{ hello, hello.len });
    std.debug.print("greet_length(\"sentinel\") = {d}\n", .{cLength("sentinel")});
    std.debug.print("libc strlen(\"hello\") = {d}\n", .{strlen("hello")});

    std.debug.print("\n== Structs with C layout ==\n", .{});
    std.debug.print("manhattan((1,2), (4,-2)) = {d}\n", .{manhattan(.{ .x = 1, .y = 2 }, .{ .x = 4, .y = -2 })});
    std.debug.print("@sizeOf(c.greet_point) = {d}\n", .{@sizeOf(c.greet_point)});

    std.debug.print("\n== Callbacks: C calls a Zig function pointer ==\n", .{});
    std.debug.print("greet_sum_mapped(4, square) = {d}  (0+1+4+9)\n", .{c.greet_sum_mapped(4, &square)});

    std.debug.print("\n== export: C calls Zig by name ==\n", .{});
    std.debug.print("greet_call_zig(14) = {d}  (C called zig_triple)\n", .{c.greet_call_zig(14)});

    std.debug.print("\n== libc qsort with a Zig comparator ==\n", .{});
    var numbers = [_]c_int{ 42, -7, 19, 0, 3 };
    sortWithQsort(&numbers);
    std.debug.print("sorted: {any}\n", .{numbers});

    std.debug.print("\n== C integer types ==\n", .{});
    std.debug.print("c_int: {d} bits, c_long: {d} bits, c_longlong: {d} bits on this target\n", .{
        @bitSizeOf(c_int), @bitSizeOf(c_long), @bitSizeOf(c_longlong),
    });
}

// =====================================================================
// Declaring libc functions by hand
// =====================================================================
//
// You do not need a header to call C: declare the function yourself with
// `extern "c"`. The string after `extern` names the library; "c" means libc.
// Use precise Zig types: `[*:0]const u8` says "a pointer to many bytes ending
// in a zero byte", which is exactly what C's `const char *` string means.
// A Zig string literal (`*const [N:0]u8`) coerces to it automatically.
extern "c" fn strlen(s: [*:0]const u8) usize;
extern "c" fn abs(x: c_int) c_int;

// qsort takes a comparison callback. Its parameter type uses `callconv(.c)`
// and `?*const anyopaque` for C's `const void *`.
extern "c" fn qsort(
    base: ?*anyopaque,
    count: usize,
    size: usize,
    compare: *const fn (?*const anyopaque, ?*const anyopaque) callconv(.c) c_int,
) void;

// Variadic C functions are declared with `...`, for example:
//     extern "c" fn printf(format: [*:0]const u8, ...) c_int;
// Each extra argument must have a C-compatible type with a known size, so
// integer literals need a cast: printf("%d\n", @as(c_int, 42)).
// (This lesson prints with std.debug.print instead: C's stdout is buffered
// separately from Zig's output, so mixing them can reorder lines.)

/// A comparator with the C calling convention, usable as a C callback.
fn compareInts(a: ?*const anyopaque, b: ?*const anyopaque) callconv(.c) c_int {
    // Cast the type-erased pointers back. `@ptrCast` changes the pointee
    // type; `@alignCast` asserts (checked in Debug) that the alignment fits.
    const x: *const c_int = @ptrCast(@alignCast(a.?));
    const y: *const c_int = @ptrCast(@alignCast(b.?));
    return @as(c_int, @intFromBool(x.* > y.*)) - @intFromBool(x.* < y.*);
}

fn sortWithQsort(items: []c_int) void {
    qsort(items.ptr, items.len, @sizeOf(c_int), &compareInts);
}

// =====================================================================
// C strings and [*c] pointers
// =====================================================================
//
// translate-c cannot know whether `char *` points to one char or many, or
// whether it can be NULL, so it produces C pointers: `[*c]u8`. A C pointer
// behaves like both `*T` and `[*]T`, may be null, and coerces from and to
// Zig pointers. Inside your own Zig code, convert to proper Zig types at the
// boundary and keep C pointers out of the rest of the program.
//
// C strings end with a zero byte. Zig's sentinel-terminated types model
// that: `[:0]u8` is a slice whose element after the end is 0, and
// `std.mem.span` turns a `[*:0]const u8` into a slice by finding the zero.

/// Uses C's snprintf (inside greet_format) to fill `buf` and returns the
/// written part as a normal Zig slice.
fn formatGreeting(buf: []u8, name: [:0]const u8) []const u8 {
    const n = c.greet_format(buf.ptr, buf.len, name.ptr);
    if (n < 0) return "";
    // snprintf returns the length it *wanted*; clamp to what fits.
    const len = @min(@as(usize, @intCast(n)), buf.len - 1);
    return buf[0..len];
}

/// Calls the C greet_length on a Zig string.
fn cLength(s: [:0]const u8) usize {
    return c.greet_length(s.ptr);
}

/// Converts a C string back to a slice without knowing its length.
fn spanOfCString(p: [*:0]const u8) []const u8 {
    return std.mem.span(p);
}

// =====================================================================
// extern structs
// =====================================================================
//
// translate-c turned `typedef struct { int x; int y; } greet_point;` into
// `pub const greet_point = extern struct { x: c_int, y: c_int }`, so the
// fields are laid out exactly as C expects and we can pass pointers to C.
// translate-c even attached the C functions whose first parameter is a
// greet_point pointer as methods: `a.manhattan(&b)` would work too.
fn manhattan(a: c.greet_point, b: c.greet_point) c_int {
    return c.greet_manhattan(&a, &b);
}

// =====================================================================
// Callbacks and export
// =====================================================================

/// Passed to C as a function pointer; it must use the C calling convention.
fn square(x: c_int) callconv(.c) c_int {
    return x * x;
}

/// `export` makes this symbol visible to the linker under the name
/// "zig_triple" with the C calling convention, so greet.c can call it.
/// greet.h declares it as `int zig_triple(int x);`.
export fn zig_triple(x: c_int) c_int {
    return 3 * x;
}

// =====================================================================
// Tests
// =====================================================================

test "calling C" {
    try std.testing.expectEqual(@as(c_int, 5), c.greet_add(2, 3));
    try std.testing.expectEqual(3, c.GREET_VERSION);
}

test "C strings" {
    var buf: [32]u8 = undefined;
    try std.testing.expectEqualStrings("Hello, Zig!", formatGreeting(&buf, "Zig"));
    // A buffer that is too small: snprintf truncates, we clamp.
    var tiny: [6]u8 = undefined;
    try std.testing.expectEqualStrings("Hello", formatGreeting(&tiny, "Zig"));
    try std.testing.expectEqual(@as(usize, 4), cLength("four"));
    try std.testing.expectEqual(@as(usize, 5), strlen("hello"));
    try std.testing.expectEqualStrings("abc", spanOfCString("abc"));
}

test "structs, callbacks, export" {
    try std.testing.expectEqual(@as(c_int, 7), manhattan(.{ .x = 1, .y = 2 }, .{ .x = 4, .y = -2 }));
    const p: c.greet_point = .{ .x = 0, .y = 0 };
    const q: c.greet_point = .{ .x = -3, .y = 3 };
    try std.testing.expectEqual(@as(c_int, 6), p.manhattan(&q));
    try std.testing.expectEqual(@as(c_int, 14), c.greet_sum_mapped(4, &square));
    try std.testing.expectEqual(@as(c_int, 42), c.greet_call_zig(14));
    try std.testing.expectEqual(@as(c_int, 9), abs(-9));
}

test "qsort" {
    var numbers = [_]c_int{ 5, 1, 4, -2 };
    sortWithQsort(&numbers);
    try std.testing.expectEqualSlices(c_int, &.{ -2, 1, 4, 5 }, &numbers);
}

// =====================================================================
// Exercises
// =====================================================================

/// Exercise 1.
/// TODO: return the sum of all values in `xs`, using the C function
/// `c.greet_add` for every addition (start from 0).
/// Hint: `total = c.greet_add(total, x);` in a for loop.
pub fn sumWithC(xs: []const c_int) error{Todo}!c_int {
    _ = xs;
    return error.Todo;
}

/// Exercise 2.
/// TODO: return 0 + 1 + 8 + ... + (n-1)^3 by passing a Zig callback that
/// cubes its argument to `c.greet_sum_mapped(n, ...)`.
/// Hint: define a `fn cube(x: c_int) callconv(.c) c_int` and pass `&cube`.
pub fn sumOfCubes(n: c_int) error{Todo}!c_int {
    _ = n;
    return error.Todo;
}

/// Exercise 3.
/// TODO: copy `name` into `buf` followed by a zero byte and return the
/// result as a C-compatible `[:0]u8` slice (length without the zero).
/// Return error.NoSpaceLeft when `buf` is too small (needs name.len + 1).
/// Hint: `@memcpy(buf[0..name.len], name)`, `buf[name.len] = 0`, then
/// `return buf[0..name.len :0];` (slicing with a sentinel).
pub fn toCString(buf: []u8, name: []const u8) error{ Todo, NoSpaceLeft }![:0]u8 {
    _ = buf;
    _ = name;
    return error.Todo;
}

test "exercise 1: sumWithC" {
    const got = sumWithC(&.{ 1, 2, 3, 4 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(@as(c_int, 10), got);
    try std.testing.expectEqual(@as(c_int, 0), try sumWithC(&.{}));
}

test "exercise 2: sumOfCubes" {
    const got = sumOfCubes(4) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(@as(c_int, 36), got);
    try std.testing.expectEqual(@as(c_int, 0), try sumOfCubes(0));
}

test "exercise 3: toCString" {
    var buf: [8]u8 = undefined;
    const got = toCString(&buf, "zig") catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
        else => return e,
    };
    try std.testing.expectEqualStrings("zig", got);
    try std.testing.expectEqual(@as(usize, 3), cLength(got));
    try std.testing.expectError(error.NoSpaceLeft, toCString(buf[0..3], "zig"));
}
