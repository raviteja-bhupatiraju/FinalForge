//! A form designed in Final Forge (hello.rfm), driven from Zig.
//! hello_form.zig is generated from the .rfm (ccl-bindgen form zig);
//! the handlers below are named as the .rfm names its methods.
//! tour.zig shows more: tree nodes, typed event arguments, painting.

const std = @import("std");
const ccl = @import("ccl");
const cls = ccl.classes;
const HelloForm = @import("hello_form.zig").HelloForm;

const Handlers = struct {
    clicks: u32 = 0,

    pub fn button1Click(self: *Handlers, form: HelloForm, ev: ccl.Event) !void {
        _ = ev;
        self.clicks += 1;
        var buf: [256]u8 = undefined;
        const name = try form.Edit1().text();
        const who = if (name.len > 0) name else "stranger";
        // Copy: the borrowed text lives only until the next call.
        var whobuf: [128]u8 = undefined;
        const who_copy = whobuf[0..@min(who.len, whobuf.len)];
        @memcpy(who_copy, who[0..who_copy.len]);
        const msg = std.fmt.bufPrint(&buf, "Hello, {s}! (#{d})", .{ who_copy, self.clicks }) catch "Hello!";
        try form.Label1().setCaption(msg);
        _ = try form.ListBox1().add(who_copy); // a method: Items.Add
    }

    pub fn edit1KeyDown(self: *Handlers, form: HelloForm, ev: ccl.Event) !void {
        _ = self;
        // Typed arguments: KeyArgs.
        if (try cls.KeyArgs.of(ev).key() == 13) try form.Button1().component().click(); // Enter greets
    }

    pub fn formCloseQuery(self: *Handlers, form: HelloForm, ev: ccl.Event) !void {
        _ = self;
        _ = form;
        try cls.CloseQueryArgs.of(ev).setCanClose(true);
    }
};

/// Bound in code (no .rfm entry): enables the button as the text changes.
const Watcher = struct {
    form: HelloForm,
    fn changed(self: *Watcher, ev: ccl.Event) !void {
        _ = ev;
        try self.form.Button1().setEnabled(true);
    }
};

pub fn main() !void {
    const selftest = std.c.getenv("CCL_SELFTEST") != null;
    var app = try ccl.App.init(.{ .widgetset = if (selftest) "nogui" else null });
    defer app.deinit();
    try HelloForm.registerClasses(&app); // Form, Edit, Button, Label, ListBox only

    var handlers = Handlers{};
    const form = try HelloForm.create(&app, &handlers);
    var watcher = Watcher{ .form = form };
    try form.Edit1().onChange(&watcher, Watcher.changed);

    if (selftest) {
        try form.Edit1().setText("Zig");
        try form.Button1().component().click();
        const got = try form.Label1().caption();
        if (!std.mem.eql(u8, got, "Hello, Zig! (#1)")) {
            std.debug.print("unexpected caption: {s}\n", .{got});
            return error.SelfTestFailed;
        }
        try form.Edit1().setText("");
        try form.Button1().component().click();
        // Methods by name, typed: the list box's items.
        const lb = form.ListBox1();
        if (try lb.count() != 2) return error.SelfTestFailed;
        if (!std.mem.eql(u8, try lb.items(), "Zig\nstranger")) return error.SelfTestFailed;
        if (try lb.indexOf("stranger") != 1) return error.SelfTestFailed;
        try lb.delete(0);
        if (!std.mem.eql(u8, try lb.item(0), "stranger")) return error.SelfTestFailed;
        if (lb.item(7)) |_| return error.SelfTestFailed else |e| std.debug.print("expected error: {s}: {s}\n", .{ @errorName(e), ccl.lastError() });
        try form.Label1().component().setStr("Font.Size", "14");
        if (try form.Label1().component().getInt("Font.Size") != 14) return error.SelfTestFailed;
        if (form.Label1().component().getStr("NoSuchProp")) |_| {
            return error.SelfTestFailed;
        } else |e| std.debug.print("expected error: {s}: {s}\n", .{ @errorName(e), ccl.lastError() });
        std.debug.print("selftest ok: {s} | classes: Form Edit Button Label ListBox\n", .{try form.Label1().caption()});
        return;
    }
    if (std.c.getenv("CCL_DEMO")) |demo| {
        try form.Edit1().setText(std.mem.span(demo));
        try form.Button1().component().click();
    }
    try form.show();
    try app.run();
}
