//! Created by Final Forge: the program and its forms.
//!
//! CCL_TEST_WIDGETSET=nogui runs it headless and checks it (zig build selftest).

const std = @import("std");
const ccl = @import("ccl");
// rust-studio: modules
const unit1 = @import("unit1.zig");
// rust-studio: end of modules

pub fn main() !void {
    const ws = std.c.getenv("CCL_TEST_WIDGETSET");
    var app = try ccl.App.init(.{ .widgetset = ws });
    defer app.deinit();
    // rust-studio: units
    try unit1.Form1.registerClasses(&app);
    var unit1_handlers: unit1.Handlers = .{};
    // rust-studio: forms (created at start-up; the first form is the main form)
    const f = try unit1.Form1.create(&app, &unit1_handlers);
    // rust-studio: end
    if (ws != null) return selftest(f);
    try app.run();
}

/// Each button once, through the Rust library.
fn selftest(f: unit1.Form1) !void {
    try expect(std.mem.startsWith(u8, try f.StatusLabel().caption(), "Using rustkit "));
    try f.FindButton().component().click();
    try expect(try f.OutputMemo().lineCount() == 14);
    try expect(std.mem.endsWith(u8, try f.OutputMemo().line(0), "Polyglot"));
    try f.PatternEdit().setText("(unclosed");
    try f.FindButton().component().click();
    try expect(std.mem.eql(u8, try f.StatusLabel().caption(), "Not a regular expression."));
    try expect(std.mem.indexOf(u8, try f.OutputMemo().lines(), "unclosed group") != null);
    try f.RenderButton().component().click();
    try expect(std.mem.eql(u8, try f.OutputMemo().line(0), "<h1>Polyglot</h1>"));
    try expect(std.mem.indexOf(u8, try f.OutputMemo().lines(), "<del>Slow</del>") != null);
    try f.WordsButton().component().click();
    try expect(std.mem.endsWith(u8, try f.OutputMemo().line(0), "  rust"));
    std.debug.print("selftest ok: {s}\n", .{try f.StatusLabel().caption()});
}

fn expect(ok: bool) !void {
    if (!ok) return error.SelfTestFailed;
}
