//! Lesson 01: Hello, Zig: main, printing and the build
//!
//! Welcome to the Zig Tour. It is written for **Zig 0.17.0**. Zig is still
//! before 1.0 and every release changes things (the standard library most of
//! all), so code you find online for 0.11 or 0.13 often does not compile any
//! more. Everything in this tour was compiled and run with 0.17.0.
//!
//! What is Zig? A small, explicit systems language: no hidden control flow
//! (no exceptions, no operator overloading, no hidden allocations), manual
//! memory management with allocators passed around as values, errors as
//! values, and `comptime`, which runs ordinary Zig code at compile time and
//! replaces macros and generics. It compiles C too, and cross-compiles out of
//! the box.
//!
//! How to use the tour in Final Forge
//! ----------------------------------
//! * F9 runs the lesson in the active editor: the IDE runs
//!   `zig build lesson01_hello` and then starts `zig-out/bin/lesson01_hello`.
//!   The output appears in the Output pane.
//! * Ctrl+Alt+PgDn / Ctrl+Alt+PgUp: next / previous lesson.
//!   Shift+Ctrl+Alt+L: the lesson list, with a mark on finished lessons.
//! * Each lesson ends with exercises. Ctrl+Alt+K (Help > Language Tours >
//!   Check Lesson) runs `zig build test-lesson01_hello --summary all`. The
//!   lesson is marked done when every test passes and none is skipped.
//! * The Test Explorer runs every test of every lesson (`zig build test`).
//!
//! From a terminal, in the tour folder:
//!   zig build lesson01_hello && zig-out/bin/lesson01_hello
//!   zig build run-lesson01_hello          (build + run in one step)
//!   zig build test-lesson01_hello --summary all
//!   zig test lessons/lesson01_hello.zig   (no build.zig needed)
//!   zig run lessons/lesson01_hello.zig    (no build.zig needed)
//!
//! The exercise convention
//! -----------------------
//! An unsolved exercise returns `error.Todo`. Its test converts that error
//! into `error.SkipZigTest`, so the test runner reports it as *skipped*
//! instead of failed: the project stays green until you start working. Once
//! you replace the stub with real code, the test checks your answer.
//!
//! Comments
//! --------
//! `//` is a normal comment. `///` is a doc comment for the declaration that
//! follows it, and `//!` (like this header) documents the enclosing file or
//! container. There are no block comments: every line can be tokenized on
//! its own.

// `@import` loads another file (or the standard library, "std") and gives
// you its top-level declarations as a struct-like namespace. Every Zig file
// is itself such a struct.
const std = @import("std");

// =====================================================================
// main
// =====================================================================
//
// The program starts at `pub fn main`. It may take no parameters, or
// `std.process.Init`, a bundle the start-up code prepares for you:
//
//   init.io           an `std.Io`: the interface to files, the terminal,
//                     time, threads and async (lesson 22)
//   init.gpa          a general purpose allocator (leak-checked in Debug)
//   init.arena        an arena allocator freed when the process exits
//   init.minimal.args the command line arguments
//   init.environ_map  the environment variables
//
// `main` may return `void`, `u8` (the exit code) or an error union like
// `!void`. If it returns an error, Zig prints the error name and a trace and
// exits with code 1. The `!` in `!void` means "void, or an error"; the error
// set is inferred by the compiler (lesson 12).
pub fn main(init: std.process.Init) !void {
    std.debug.print("== Printing with std.debug.print ==\n", .{});
    debugPrintExamples();

    std.debug.print("\n== Writing to stdout through std.Io ==\n", .{});
    try stdoutExamples(init.io);

    std.debug.print("\n== Command line arguments ==\n", .{});
    try argsExample(init);

    std.debug.print("\n== A function with a test ==\n", .{});
    std.debug.print("greeting(\"Zig\") = {s}\n", .{greeting("Zig")});
    std.debug.print("add(2, 3) = {d}\n", .{add(2, 3)});
}

// =====================================================================
// std.debug.print
// =====================================================================
//
// `std.debug.print(format, args)` writes to *stderr*, unbuffered, and ignores
// write errors. It is the quickest way to print, and what this tour uses for
// its walkthrough output. The format string must be known at compile time;
// the compiler checks it against the arguments, so a wrong placeholder is a
// compile error, not a runtime surprise.
//
// The arguments are a *tuple*: an anonymous struct literal `.{ a, b, c }`.
// Even with no arguments you pass an empty tuple `.{}`.
//
// Common placeholders (lesson 08 lists them all):
//   {d} decimal number    {s} string (slice of u8)    {c} one ASCII byte
//   {x} hexadecimal       {b} binary                  {any} any value
//   {t} name of an enum tag or error        {} default format of the value
fn debugPrintExamples() void {
    std.debug.print("Hello, {s}!\n", .{"world"});
    std.debug.print("{d} + {d} = {d}\n", .{ 40, 2, 40 + 2 });
    std.debug.print("hex {x}, binary {b}, char {c}\n", .{ 255, 5, 'Z' });
    std.debug.print("a float: {d:.3}\n", .{3.14159});
    std.debug.print("a bool: {}, an array: {any}\n", .{ true, [3]u8{ 1, 2, 3 } });
    // Braces are escaped by doubling them.
    std.debug.print("literal braces: {{ and }}\n", .{});
}

// =====================================================================
// stdout through std.Io
// =====================================================================
//
// Real program output belongs on stdout. Since Zig 0.16 every I/O operation
// goes through an `std.Io` value (passed around like an allocator), and
// since 0.15 writers are *buffered interfaces*: you give the writer a buffer,
// write into it, and must call `flush()` at the end or the last bytes are
// lost. The pieces:
//
//   std.Io.File.stdout()          the stdout file handle
//   std.Io.File.Writer            a file writer: file + io + your buffer
//   file_writer.interface         the generic `*std.Io.Writer` with print,
//                                 writeAll, flush, ... (lesson 22)
//
// Writing can fail (a closed pipe, a full disk), so these calls return
// errors and we use `try` to pass them up to main.
//
// A File.Writer is either *positional* (`.init`: each write says at which
// file offset it goes) or *streaming* (`.initStreaming`: bytes are appended
// at the current position, like a pipe). For stdout use streaming: when
// stdout and stderr are redirected into the same file, a positional writer
// would start writing at offset 0 and overwrite what stderr wrote before.
fn stdoutExamples(io: std.Io) !void {
    var buffer: [256]u8 = undefined;
    var file_writer: std.Io.File.Writer = .initStreaming(.stdout(), io, &buffer);
    const out: *std.Io.Writer = &file_writer.interface;

    try out.print("This line goes to stdout via a buffered writer.\n", .{});
    try out.writeAll("writeAll writes bytes without formatting.\n");
    try out.flush(); // Don't forget to flush!

    // For a one-off unformatted write there is a shortcut without a buffer:
    try std.Io.File.stdout().writeStreamingAll(io, "One unbuffered line on stdout.\n");
}

// =====================================================================
// Command line arguments
// =====================================================================
//
// `init.minimal.args.toSlice(allocator)` returns the arguments as a slice of
// strings. We allocate it from `init.arena`, which lives as long as the
// process, so there is nothing to free. Argument 0 is the program itself.
fn argsExample(init: std.process.Init) !void {
    const args = try init.minimal.args.toSlice(init.arena.allocator());
    std.debug.print("{d} argument(s); the program is {s}\n", .{ args.len, std.Io.Dir.path.basename(args[0]) });
    for (args[1..], 1..) |arg, i| {
        std.debug.print("  arg {d}: {s}\n", .{ i, arg });
    }
}

// =====================================================================
// Functions and tests
// =====================================================================
//
// A function declares its parameter types and its return type. `[]const u8`
// is a slice of constant bytes: Zig's everyday string type (lesson 08).

/// Returns a fixed greeting. (A doc comment: shown by tools and docs.)
fn greeting(name: []const u8) []const u8 {
    _ = name; // Unused parameters are errors in Zig; `_ = x;` discards one.
    return "Hello from Zig 0.17";
}

/// Adds two 32-bit signed integers.
fn add(a: i32, b: i32) i32 {
    return a + b;
}

// A `test` block is compiled only by `zig test` / `zig build test-...` and
// is ignored in the normal executable. Tests return errors to fail: the
// `std.testing.expect*` helpers return `error.TestUnexpectedResult` (and
// friends) when the check fails, and `try` passes that error up.

test "add adds" {
    try std.testing.expectEqual(5, add(2, 3));
    try std.testing.expectEqual(-1, add(2, -3));
}

test "greeting is a string" {
    try std.testing.expectEqualStrings("Hello from Zig 0.17", greeting("anyone"));
}

// =====================================================================
// Exercises
// =====================================================================
//
// Replace the body of each exercise, then press Ctrl+Alt+K (Check Lesson).

/// Exercise 1.
/// TODO: return the string "Hello, Zig!" (exactly, with the comma and the
/// exclamation mark).
/// Hint: a string literal coerces to `[]const u8`; just `return "...";`.
pub fn helloZig() error{Todo}![]const u8 {
    return error.Todo;
}

/// Exercise 2.
/// TODO: return the sum of `a`, `b` and `c`.
/// Hint: reuse `add` or write `a + b + c`.
pub fn addThree(a: i32, b: i32, c: i32) error{Todo}!i32 {
    _ = a;
    _ = b;
    _ = c;
    return error.Todo;
}

test "exercise 1: helloZig" {
    const got = helloZig() catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqualStrings("Hello, Zig!", got);
}

test "exercise 2: addThree" {
    const got = addThree(1, 2, 3) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(6, got);
    try std.testing.expectEqual(0, try addThree(-5, 2, 3));
}
