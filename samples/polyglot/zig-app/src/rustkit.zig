//! rustkit (../../rustkit, a Rust library) for Zig.  build.zig translates
//! its C header (include/rustkit.h, which cbindgen writes from the Rust
//! code) into the module `c` below; this file is a Zig API over it that
//! keeps the library's rules, so the handlers never see a C pointer:
//!
//! * strings go in NUL-terminated (`[:0]const u8`, duplicated when needed);
//! * the HTML string Rust returns is copied into memory of the caller's
//!   allocator and given back to `rk_string_free` (Rust frees what Rust
//!   allocated);
//! * the index is an `RkIndex` pointer in a struct whose `deinit` calls
//!   `rk_index_free`: Zig's `defer` owns the Rust object;
//! * callbacks are `callconv(.c)` functions; the `user` pointer brings
//!   them the list they fill;
//! * an error (NULL or -1) becomes `error.Rustkit`, its message in
//!   `lastError()`.
//!
//! The library is linked as a shared library (build.zig): the program
//! already links CCL, a Rust static library, and two Rust static libraries
//! in one program clash.

const std = @import("std");
pub const c = @import("rustkit_h");

pub const Error = error{ Rustkit, OutOfMemory };

/// The message of the last error (Rust's, valid until the next call).
pub fn lastError() []const u8 {
    return std.mem.span(c.rk_last_error());
}

/// "rustkit 0.1.0" (a static string of the library's).
pub fn version() []const u8 {
    return std.mem.span(c.rk_version());
}

/// CommonMark (with tables and strikethrough) as HTML, by pulldown-cmark:
/// a copy the caller frees with `gpa`.
pub fn markdownToHtml(gpa: std.mem.Allocator, markdown: [:0]const u8) Error![]u8 {
    const p = c.rk_markdown_to_html(markdown.ptr);
    if (p == null) return error.Rustkit;
    // Rust's string goes back to Rust once copied.
    defer c.rk_string_free(p);
    return gpa.dupe(u8, std.mem.span(p));
}

/// A match: byte offsets in the text.
pub const Match = struct { start: usize, end: usize };

/// The matches of `pattern` (Rust's regex syntax) in `text`; a bad pattern
/// is `error.Rustkit`, with the regex crate's explanation in `lastError()`.
pub fn regexFind(gpa: std.mem.Allocator, pattern: [:0]const u8, text: [:0]const u8) Error![]Match {
    const Collect = struct {
        list: std.ArrayList(Match) = .empty,
        gpa: std.mem.Allocator,
        failed: bool = false,
        fn onMatch(user: ?*anyopaque, start: usize, end: usize) callconv(.c) void {
            const state: *@This() = @ptrCast(@alignCast(user.?));
            // No error can travel through Rust: remember it instead.
            state.list.append(state.gpa, .{ .start = start, .end = end }) catch {
                state.failed = true;
            };
        }
    };
    var collect: Collect = .{ .gpa = gpa };
    errdefer collect.list.deinit(gpa);
    if (c.rk_regex_find(pattern.ptr, text.ptr, Collect.onMatch, &collect) < 0) return error.Rustkit;
    if (collect.failed) return error.OutOfMemory;
    return collect.list.toOwnedSlice(gpa);
}

/// A word with its count.
pub const Word = struct { word: []u8, count: usize };

/// A word index (Rust's `RkIndex`); `deinit` frees it.
pub const WordIndex = struct {
    raw: *c.RkIndex,

    pub fn init() WordIndex {
        return .{ .raw = c.rk_index_new().? };
    }
    pub fn deinit(self: WordIndex) void {
        c.rk_index_free(self.raw);
    }
    /// Adds the words of `text`: how many.
    pub fn add(self: WordIndex, text: [:0]const u8) Error!usize {
        const n = c.rk_index_add(self.raw, text.ptr);
        if (n < 0) return error.Rustkit;
        return @intCast(n);
    }
    /// How many different words.
    pub fn len(self: WordIndex) usize {
        return c.rk_index_len(self.raw);
    }
    /// The `n` most frequent words (copies the caller frees with
    /// `freeWords`).
    pub fn top(self: WordIndex, gpa: std.mem.Allocator, n: usize) Error![]Word {
        const Collect = struct {
            list: std.ArrayList(Word) = .empty,
            gpa: std.mem.Allocator,
            failed: bool = false,
            fn onWord(user: ?*anyopaque, word: [*c]const u8, count: usize) callconv(.c) void {
                const state: *@This() = @ptrCast(@alignCast(user.?));
                // `word` is Rust's, valid during the call: copied.
                const w = state.gpa.dupe(u8, std.mem.span(word)) catch {
                    state.failed = true;
                    return;
                };
                state.list.append(state.gpa, .{ .word = w, .count = count }) catch {
                    state.gpa.free(w);
                    state.failed = true;
                };
            }
        };
        var collect: Collect = .{ .gpa = gpa };
        errdefer {
            for (collect.list.items) |w| gpa.free(w.word);
            collect.list.deinit(gpa);
        }
        if (c.rk_index_top(self.raw, n, Collect.onWord, &collect) < 0) return error.Rustkit;
        if (collect.failed) return error.OutOfMemory;
        return collect.list.toOwnedSlice(gpa);
    }
};

pub fn freeWords(gpa: std.mem.Allocator, words: []Word) void {
    for (words) |w| gpa.free(w.word);
    gpa.free(words);
}
