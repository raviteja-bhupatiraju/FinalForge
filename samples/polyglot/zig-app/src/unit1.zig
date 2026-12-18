//! Event handlers of Form1 (unit1.rfm).
//!
//! A Zig program with a CCL form whose work is done by Rust crates:
//! rustkit (../../rustkit) puts pulldown-cmark (Markdown), regex and a word
//! index behind a C interface; rustkit.zig wraps it so that these handlers
//! see Zig slices, errors and `defer`.

const std = @import("std");
const ccl = @import("ccl");
const cls = ccl.classes;
const rustkit = @import("rustkit.zig");
pub const Form1 = @import("unit1_form.zig").Form1;

const sample_text =
    \\# Polyglot
    \\
    \\Zig builds the user interface, *Rust* does the heavy lifting:
    \\
    \\| Part | Language |
    \\|------|----------|
    \\| Form | Zig (CCL) |
    \\| Markdown, Regex | Rust |
    \\
    \\Regular expressions come from Rust's regex crate. ~~Slow~~ Fast.
;

/// The handlers of Form1's events, and the form's state (its fields).
pub const Handlers = struct {
    gpa: std.mem.Allocator = std.heap.c_allocator,

    /// The input memo's text, NUL-terminated for Rust (the caller frees
    /// it).  CCL's strings are borrowed until the next call: copied.
    fn input(self: *Handlers, form: Form1) ![:0]u8 {
        return self.gpa.dupeSentinel(u8, try form.InputMemo().lines(), 0);
    }

    fn show(self: *Handlers, form: Form1, lines: []const u8, status: []const u8) !void {
        _ = self;
        try form.OutputMemo().setLines(std.mem.trimEnd(u8, lines, "\n"));
        try form.StatusLabel().setCaption(status);
    }

    /// Handles `OnCreate`.
    pub fn formCreate(self: *Handlers, form: Form1) !void {
        try form.InputMemo().setLines(sample_text);
        const status = try std.fmt.allocPrint(self.gpa, "Using {s} (a Rust shared library).", .{rustkit.version()});
        defer self.gpa.free(status);
        try form.StatusLabel().setCaption(status);
    }

    /// Handles `OnClick`: Rust's regex finds the
    /// matches; it calls back into Zig for each one.
    pub fn findButtonClick(self: *Handlers, form: Form1, sender: cls.Button) !void {
        _ = sender;
        const text = try self.input(form);
        defer self.gpa.free(text);
        const pattern = try self.gpa.dupeSentinel(u8, try form.PatternEdit().text(), 0);
        defer self.gpa.free(pattern);
        const matches = rustkit.regexFind(self.gpa, pattern, text) catch |e| switch (e) {
            // A bad pattern: the regex crate's message, through rk_last_error.
            error.Rustkit => return self.show(form, rustkit.lastError(), "Not a regular expression."),
            else => return e,
        };
        defer self.gpa.free(matches);
        var out: std.Io.Writer.Allocating = .init(self.gpa);
        defer out.deinit();
        for (matches) |m| try out.writer.print("{d:>5}..{d:<5}{s}\n", .{ m.start, m.end, text[m.start..m.end] });
        const status = try std.fmt.allocPrint(self.gpa, "{d} matches of {s}", .{ matches.len, pattern });
        defer self.gpa.free(status);
        try self.show(form, out.written(), status);
    }

    /// Handles `OnKeyDown`: Enter finds.
    pub fn patternEditKeyDown(self: *Handlers, form: Form1, sender: cls.Edit, args: cls.KeyArgs) !void {
        _ = self;
        _ = sender;
        if (try args.key() == 13) try form.FindButton().component().click();
    }

    /// Handles `OnClick`: pulldown-cmark renders
    /// the Markdown; Zig gets a copy of Rust's string.
    pub fn renderButtonClick(self: *Handlers, form: Form1, sender: cls.Button) !void {
        _ = sender;
        const text = try self.input(form);
        defer self.gpa.free(text);
        const html = try rustkit.markdownToHtml(self.gpa, text);
        defer self.gpa.free(html);
        const status = try std.fmt.allocPrint(self.gpa, "HTML by pulldown-cmark: {d} bytes.", .{html.len});
        defer self.gpa.free(status);
        try self.show(form, html, status);
    }

    /// Handles `OnClick`: a Rust object (the
    /// index), freed by `defer` when the handler returns.
    pub fn wordsButtonClick(self: *Handlers, form: Form1, sender: cls.Button) !void {
        _ = sender;
        const text = try self.input(form);
        defer self.gpa.free(text);
        const index = rustkit.WordIndex.init();
        defer index.deinit();
        _ = try index.add(text);
        const words = try index.top(self.gpa, 10);
        defer rustkit.freeWords(self.gpa, words);
        var out: std.Io.Writer.Allocating = .init(self.gpa);
        defer out.deinit();
        for (words) |w| try out.writer.print("{d:>4}  {s}\n", .{ w.count, w.word });
        const status = try std.fmt.allocPrint(self.gpa, "{d} different words.", .{index.len()});
        defer self.gpa.free(status);
        try self.show(form, out.written(), status);
    }
};
