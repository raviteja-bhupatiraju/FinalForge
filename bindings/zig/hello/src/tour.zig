//! CCL's methods and event arguments from Zig: tree nodes, list items,
//! grid cells, memo lines, typed event arguments (`TreeNodeArgs`,
//! `TreeChangingArgs`, `CloseQueryArgs`) and a paint handler drawing on a
//! PaintBox through the canvas.  tour_form.zig is generated from tour.rfm.
//!
//!   zig build -Doptimize=ReleaseSmall -Dccl-lib=...   (zig-out/bin/tour)
//!   CCL_SELFTEST=1 ./zig-out/bin/tour

const std = @import("std");
const ccl = @import("ccl");
const cls = ccl.classes;
const TourForm = @import("tour_form.zig").TourForm;

const Handlers = struct {
    allow_close: bool = true,

    pub fn treeView1Changing(self: *Handlers, form: TourForm, ev: ccl.Event) !void {
        _ = self;
        _ = form;
        // `allow` is a var parameter: refuse to select the locked node.
        const a = cls.TreeChangingArgs.of(ev);
        const node = try a.node();
        const tv = cls.TreeView.from(ev.sender);
        if (node >= 0 and std.mem.eql(u8, try tv.nodeText(node), "Locked")) try a.setAllow(false);
    }

    pub fn treeView1Change(self: *Handlers, form: TourForm, ev: ccl.Event) !void {
        _ = self;
        const node = try cls.TreeNodeArgs.of(ev).node();
        if (node < 0) return;
        const tv = cls.TreeView.from(ev.sender);
        var buf: [128]u8 = undefined;
        const msg = std.fmt.bufPrint(&buf, "Selected {s}", .{try tv.nodeText(node)}) catch "Selected";
        try form.Label1().setCaption(msg);
        var buf2: [128]u8 = undefined;
        const line = std.fmt.bufPrint(&buf2, "changed to {s}", .{try tv.nodeText(node)}) catch "changed";
        try form.Memo1().append(line);
    }

    pub fn paintBox1Paint(self: *Handlers, form: TourForm, ev: ccl.Event) !void {
        _ = self;
        _ = form;
        // Paint time: draw through the canvas (pen, brush, font).
        const c = cls.Canvas.of(ev);
        const r = try cls.PaintArgs.of(ev).rect();
        try c.setBrush(0x3366CC);
        try c.fillRect(r);
        try c.setPen(0xFFCC00, 2);
        try c.line(0, r.bottom - 1, r.right - 1, r.bottom - 1);
        try c.setBrushStyle("bsClear");
        try c.setFont("", 11, 0xFFFFFF);
        const text = "Zig paints";
        try c.textOut(@divTrunc(r.right - try c.textWidth(text), 2), 8, text);
        try c.setBrush(0xFFFFFF);
        try c.ellipse(.{ .left = 8, .top = 40, .right = 32, .bottom = 64 });
    }

    pub fn formCloseQuery(self: *Handlers, form: TourForm, ev: ccl.Event) !void {
        _ = form;
        try cls.CloseQueryArgs.of(ev).setCanClose(self.allow_close);
    }
};

const Nodes = struct { root: i64, cat: i64, locked: i64 };

fn fill(form: TourForm) !Nodes {
    const tv = form.TreeView1();
    const root = try tv.addNode(-1, "Animals");
    const cat = try tv.addNode(root, "Cat");
    _ = try tv.addNode(root, "Dog");
    const locked = try tv.addNode(root, "Locked");
    _ = try tv.addNode(-1, "Plants");
    try tv.expand(root, true);
    for ([_][]const u8{ "alpha", "beta", "gamma" }) |n| _ = try form.ListBox1().add(n);
    const g = form.StringGrid1();
    var col: i64 = 0;
    while (col < try g.colCount()) : (col += 1) {
        var buf: [16]u8 = undefined;
        try g.setCell(col, 0, std.fmt.bufPrint(&buf, "Col {d}", .{col}) catch "Col");
    }
    try g.setCell(1, 1, "x");
    try form.Memo1().setLines("Methods from Zig:\nnodes, items, cells, lines");
    return .{ .root = root, .cat = cat, .locked = locked };
}

pub fn main() !void {
    const selftest = std.c.getenv("CCL_SELFTEST") != null;
    var app = try ccl.App.init(.{ .widgetset = if (selftest) "nogui" else null });
    defer app.deinit();
    try TourForm.registerClasses(&app);
    var handlers = Handlers{};
    const form = try TourForm.create(&app, &handlers);
    const n = try fill(form);

    if (!selftest) {
        try form.show();
        try app.run();
        return;
    }
    const tv = form.TreeView1();
    if (try tv.nodeCount() != 5) return error.SelfTestFailed;
    if (try tv.nodeChildCount(-1) != 2 or try tv.nodeChildCount(n.root) != 3) return error.SelfTestFailed;
    if (try tv.nodeParent(n.cat) != n.root or try tv.nodeLevel(n.cat) != 1) return error.SelfTestFailed;
    try tv.select(n.cat);
    if (try tv.selected() != n.cat) return error.SelfTestFailed;
    if (!std.mem.eql(u8, try form.Label1().caption(), "Selected Cat")) return error.SelfTestFailed;
    try tv.select(n.locked); // refused by OnChanging
    if (try tv.selected() != n.cat) return error.SelfTestFailed;
    try tv.setNodeText(n.cat, "Lion");
    if (try tv.findNode("Lion") != n.cat) return error.SelfTestFailed;
    if (!std.mem.eql(u8, try form.ListBox1().items(), "alpha\nbeta\ngamma")) return error.SelfTestFailed;
    if (!std.mem.eql(u8, try form.StringGrid1().cell(1, 1), "x")) return error.SelfTestFailed;
    if (!std.mem.eql(u8, try form.StringGrid1().cell(2, 0), "Col 2")) return error.SelfTestFailed;
    if (try form.Memo1().lineCount() != 3) return error.SelfTestFailed;
    if (std.mem.indexOf(u8, try form.ListBox1().component().methodList(), "Add(text: Str): Int") == null) return error.SelfTestFailed;
    // The paint handler drew: the brush color away from the text and line.
    try form.show();
    const px = try form.PaintBox1().component().pixel(150, 40);
    if (px != 0x3366CC) {
        std.debug.print("pixel {x}\n", .{px});
        return error.SelfTestFailed;
    }
    if (try form.PaintBox1().component().pixel(20, 52) != 0xFFFFFF) return error.SelfTestFailed;
    // A form method, and a var parameter of OnCloseQuery.
    handlers.allow_close = false;
    if (try form.form().close()) return error.SelfTestFailed;
    handlers.allow_close = true;
    std.debug.print("tour selftest ok: tree, list, grid, memo, typed args, paint (pixel {x:0>6})\n", .{px});
}
