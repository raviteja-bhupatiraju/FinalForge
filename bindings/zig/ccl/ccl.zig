//! CCL for Zig: the C ABI (libccl.a, linked statically) declared by
//! hand, and a thin idiomatic layer: errors are a Zig error set, handlers
//! are comptime functions with a context pointer (no allocation, no
//! closures), strings in are slices, strings out are borrowed slices
//! valid until the next call on the app.

const std = @import("std");

/// A type per class, generated from CCL's reflection (ccl-bindgen).
pub const classes = @import("ccl_classes.zig");

pub const RawApp = opaque {};
pub const RawArgs = opaque {};
pub const RawSender = opaque {};
pub const RawProgress = opaque {};
pub const Id = u64;
pub const none: Id = std.math.maxInt(u64);

pub const EventFn = *const fn (?*RawApp, Id, ?*RawArgs, ?*anyopaque) callconv(.c) void;
pub const FreeFn = *const fn (?*anyopaque) callconv(.c) void;
pub const JobFn = *const fn (?*RawApp, ?*anyopaque) callconv(.c) void;
pub const ProgressFn = *const fn (?*RawApp, i64, ?[*:0]const u8, ?*anyopaque) callconv(.c) void;
pub const WorkFn = *const fn (?*anyopaque) callconv(.c) void;

pub const c = struct {
    pub extern fn ccl_app_new(flags: u32, widgetset: ?[*:0]const u8) ?*RawApp;
    pub extern fn ccl_abi_version() u32;
    pub extern fn ccl_version() [*:0]const u8;
    pub extern fn ccl_app_free(app: *RawApp) i32;
    pub extern fn ccl_last_error() [*:0]const u8;
    pub extern fn ccl_load_warnings(app: *RawApp) [*:0]const u8;
    pub extern fn ccl_register_all(app: *RawApp) i32;
    pub extern fn ccl_material_dark(app: *RawApp, dark: i32) i32;
    pub extern fn ccl_register_class(app: *RawApp, name: [*:0]const u8) i32;
    pub extern fn ccl_register_method(app: *RawApp, method: [*:0]const u8, cb: EventFn, user: ?*anyopaque, free: ?FreeFn) i32;
    pub extern fn ccl_load_form(app: *RawApp, rfm: [*:0]const u8, out_form: *Id) i32;
    pub extern fn ccl_find(app: *RawApp, owner: Id, name: [*:0]const u8) Id;
    pub extern fn ccl_main_form(app: *RawApp) Id;
    pub extern fn ccl_form_of(app: *RawApp, id: Id) Id;
    pub extern fn ccl_component_name(app: *RawApp, id: Id) ?[*:0]const u8;
    pub extern fn ccl_component_class(app: *RawApp, id: Id) ?[*:0]const u8;
    pub extern fn ccl_get_str(app: *RawApp, id: Id, path: [*:0]const u8, out: *?[*:0]const u8) i32;
    pub extern fn ccl_get_int(app: *RawApp, id: Id, path: [*:0]const u8, out: *i64) i32;
    pub extern fn ccl_get_bool(app: *RawApp, id: Id, path: [*:0]const u8, out: *bool) i32;
    pub extern fn ccl_set_str(app: *RawApp, id: Id, path: [*:0]const u8, value: [*:0]const u8) i32;
    pub extern fn ccl_set_int(app: *RawApp, id: Id, path: [*:0]const u8, value: i64) i32;
    pub extern fn ccl_set_bool(app: *RawApp, id: Id, path: [*:0]const u8, value: bool) i32;
    pub extern fn ccl_prop_kind(app: *RawApp, id: Id, path: [*:0]const u8) i32;
    pub extern fn ccl_bind_event(app: *RawApp, id: Id, event: [*:0]const u8, cb: EventFn, user: ?*anyopaque, free: ?FreeFn) i32;
    pub extern fn ccl_args_kind(args: ?*RawArgs) i32;
    pub extern fn ccl_args_get_int(args: ?*RawArgs, field: [*:0]const u8, out: *i64) i32;
    pub extern fn ccl_args_set_int(args: ?*RawArgs, field: [*:0]const u8, value: i64) i32;
    pub extern fn ccl_args_set_bool(args: ?*RawArgs, field: [*:0]const u8, value: bool) i32;
    pub extern fn ccl_args_get_str(args: ?*RawArgs, field: [*:0]const u8, out: *?[*:0]const u8) i32;
    pub extern fn ccl_args_set_str(args: ?*RawArgs, field: [*:0]const u8, value: [*:0]const u8) i32;
    pub extern fn ccl_args_type(args: ?*RawArgs) ?[*:0]const u8;
    pub extern fn ccl_args_get(args: ?*RawArgs, field: [*:0]const u8, out: *CclValue) i32;
    pub extern fn ccl_args_set(args: ?*RawArgs, field: [*:0]const u8, value: *const CclValue) i32;
    pub extern fn ccl_call(app: *RawApp, id: Id, method: [*:0]const u8, argv: ?[*]const CclValue, argc: i32, out: *CclValue) i32;
    pub extern fn ccl_method_list(app: *RawApp, id: Id, out: *?[*:0]const u8) i32;
    pub extern fn ccl_canvas_call(args: ?*RawArgs, method: [*:0]const u8, argv: ?[*]const CclValue, argc: i32, out: *CclValue) i32;
    pub extern fn ccl_control_pixel(app: *RawApp, id: Id, x: i32, y: i32, out: *u32) i32;
    pub extern fn ccl_show_form(app: *RawApp, form: Id) i32;
    pub extern fn ccl_hide_form(app: *RawApp, form: Id) i32;
    pub extern fn ccl_show_modal(app: *RawApp, form: Id) i32;
    pub extern fn ccl_run(app: *RawApp) i32;
    pub extern fn ccl_terminate(app: *RawApp) i32;
    pub extern fn ccl_process_messages(app: *RawApp) i32;
    pub extern fn ccl_sync(app: *RawApp) i32;
    pub extern fn ccl_pump(app: *RawApp, n: u32) i32;
    pub extern fn ccl_click(app: *RawApp, id: Id) i32;
    pub extern fn ccl_message_dlg(app: *RawApp, caption: [*:0]const u8, msg: [*:0]const u8, dlg_type: i32, buttons: u32) i32;
    pub extern fn ccl_show_message(app: *RawApp, msg: [*:0]const u8) i32;
    pub extern fn ccl_load_form_chain(app: *RawApp, texts: [*]const [*:0]const u8, count: i32, out_form: *Id) i32;
    pub extern fn ccl_register_frame(app: *RawApp, class: [*:0]const u8, rfm: [*:0]const u8) i32;
    pub extern fn ccl_frame_of(app: *RawApp, id: Id) Id;
    pub extern fn ccl_sender_new(app: *RawApp) ?*RawSender;
    pub extern fn ccl_sender_queue(s: *const RawSender, job: JobFn, user: ?*anyopaque) i32;
    pub extern fn ccl_sender_free(s: *RawSender) void;
    pub extern fn ccl_progress_new(app: *RawApp, cb: ProgressFn, user: ?*anyopaque, free: ?FreeFn) ?*RawProgress;
    pub extern fn ccl_progress_report(p: *const RawProgress, value: i64, text: ?[*:0]const u8) i32;
    pub extern fn ccl_progress_free(p: *RawProgress) void;
    pub extern fn ccl_run_background(app: *RawApp, work: WorkFn, done: ?JobFn, user: ?*anyopaque) i32;
    pub extern fn ccl_set_taskbar_progress(app: *RawApp, form: Id, state: i32, completed: u64, total: u64) i32;
};

/// A method argument or result, an event argument field (`ccl.h`).
pub const CclValue = extern struct {
    kind: i32 = 0,
    b: i32 = 0,
    i: i64 = 0,
    f: f64 = 0,
    s: ?[*:0]const u8 = null,
    r: [4]i32 = .{ 0, 0, 0, 0 },
};

pub const Rect = struct { left: i32 = 0, top: i32 = 0, right: i32 = 0, bottom: i32 = 0 };
pub const Point = struct { x: i32 = 0, y: i32 = 0 };

/// A value for `Component.call` / `Canvas.call` (strings are copied for
/// the call).  `color` is 0xRRGGBB; `list` is lines joined by '\n'.
pub const Value = union(enum) {
    nil,
    boolean: bool,
    int: i64,
    float: f64,
    str: []const u8,
    color: u32,
    ref: Id,
    list: []const u8,
    rect: Rect,
    point: Point,
};

/// A method's result (strings borrowed until the next call on the app).
pub const Result = struct {
    v: CclValue,
    pub fn asBool(self: Result) bool {
        return self.v.b != 0 or (self.v.kind == 2 and self.v.i != 0);
    }
    pub fn asInt(self: Result) i64 {
        return if (self.v.kind == 3) @intFromFloat(self.v.f) else self.v.i;
    }
    pub fn asFloat(self: Result) f64 {
        return if (self.v.kind == 3) self.v.f else @floatFromInt(self.v.i);
    }
    pub fn asStr(self: Result) []const u8 {
        return if (self.v.s) |s| std.mem.span(s) else "";
    }
    /// A list's lines joined by '\n' (iterate with `std.mem.splitScalar`).
    pub fn asList(self: Result) []const u8 {
        return self.asStr();
    }
    pub fn asColor(self: Result) u32 {
        return @intCast(self.v.i & 0xFFFFFF);
    }
    pub fn asRect(self: Result) Rect {
        return .{ .left = self.v.r[0], .top = self.v.r[1], .right = self.v.r[2], .bottom = self.v.r[3] };
    }
    pub fn asPoint(self: Result) Point {
        return .{ .x = self.v.r[0], .y = self.v.r[1] };
    }
    pub fn asComponent(self: Result, raw: *RawApp) Component {
        return .{ .raw = raw, .id = @bitCast(self.v.i) };
    }
};

/// `args` as C values; string copies go in `keep` (freed by `freeValues`).
fn toValues(args: []const Value, out: []CclValue, keep: [][:0]u8) Error!usize {
    var n: usize = 0;
    for (args, 0..) |a, k| {
        out[k] = switch (a) {
            .nil => .{},
            .boolean => |b| .{ .kind = 1, .b = @intFromBool(b) },
            .int => |i| .{ .kind = 2, .i = i },
            .float => |f| .{ .kind = 3, .f = f },
            .str, .list => |s| blk: {
                keep[n] = try dupZ(s);
                n += 1;
                break :blk .{ .kind = if (a == .str) 4 else 7, .s = keep[n - 1].ptr };
            },
            .color => |c_| .{ .kind = 5, .i = c_ },
            .ref => |id| .{ .kind = 6, .i = @bitCast(id) },
            .rect => |r| .{ .kind = 8, .r = .{ r.left, r.top, r.right, r.bottom } },
            .point => |p| .{ .kind = 9, .r = .{ p.x, p.y, 0, 0 } },
        };
    }
    return n;
}

fn freeValues(keep: [][:0]u8) void {
    for (keep) |k| std.heap.c_allocator.free(k);
}

pub const Error = error{ BadArgument, NoComponent, NoProperty, TypeMismatch, Invalid, Load, WrongThread, Panic, Unsupported, NoClass, BadState, OutOfMemory };

pub fn check(code: i32) Error!void {
    if (code >= 0) return;
    return switch (code) {
        -1 => error.BadArgument,
        -2 => error.NoComponent,
        -3 => error.NoProperty,
        -4 => error.TypeMismatch,
        -5 => error.Invalid,
        -6 => error.Load,
        -7 => error.WrongThread,
        -8 => error.Panic,
        -9 => error.Unsupported,
        -10 => error.NoClass,
        else => error.BadState,
    };
}

/// The message of the last error (borrowed).
pub fn lastError() []const u8 {
    return std.mem.span(c.ccl_last_error());
}

/// Reports an error a handler returned (handlers cannot propagate into CCL).
pub fn report(e: anyerror) void {
    std.debug.print("ccl: handler failed: {s}: {s}\n", .{ @errorName(e), lastError() });
}

/// Handles a handler's result: `void`, or an error union that is reported.
pub fn handleResult(r: anytype) void {
    switch (@typeInfo(@TypeOf(r))) {
        .error_union => r catch |e| report(e),
        else => {},
    }
}

/// A NUL-terminated copy of `s` for the C side (freed by the caller).
fn dupZ(s: []const u8) Error![:0]u8 {
    const buf = std.heap.c_allocator.alloc(u8, s.len + 1) catch return error.OutOfMemory;
    @memcpy(buf[0..s.len], s);
    buf[s.len] = 0;
    return buf[0..s.len :0];
}

pub const Component = struct {
    raw: *RawApp,
    id: Id,

    pub fn find(self: Component, comp_name: [:0]const u8) Component {
        return .{ .raw = self.raw, .id = c.ccl_find(self.raw, self.id, comp_name.ptr) };
    }
    /// The form this component belongs to (a form is its own).
    pub fn form(self: Component) Component {
        return .{ .raw = self.raw, .id = c.ccl_form_of(self.raw, self.id) };
    }
    pub fn name(self: Component) Error![]const u8 {
        const p = c.ccl_component_name(self.raw, self.id) orelse return error.NoComponent;
        return std.mem.span(p);
    }
    pub fn className(self: Component) Error![]const u8 {
        const p = c.ccl_component_class(self.raw, self.id) orelse return error.NoComponent;
        return std.mem.span(p);
    }
    /// Any property by path, as text (borrowed until the next call).
    pub fn getStr(self: Component, path: [:0]const u8) Error![]const u8 {
        var out: ?[*:0]const u8 = null;
        try check(c.ccl_get_str(self.raw, self.id, path.ptr, &out));
        return std.mem.span(out.?);
    }
    pub fn setStr(self: Component, path: [:0]const u8, v: []const u8) Error!void {
        const z = try dupZ(v);
        defer std.heap.c_allocator.free(z);
        try check(c.ccl_set_str(self.raw, self.id, path.ptr, z.ptr));
    }
    pub fn getInt(self: Component, path: [:0]const u8) Error!i64 {
        var out: i64 = 0;
        try check(c.ccl_get_int(self.raw, self.id, path.ptr, &out));
        return out;
    }
    pub fn setInt(self: Component, path: [:0]const u8, v: i64) Error!void {
        try check(c.ccl_set_int(self.raw, self.id, path.ptr, v));
    }
    pub fn getBool(self: Component, path: [:0]const u8) Error!bool {
        var out = false;
        try check(c.ccl_get_bool(self.raw, self.id, path.ptr, &out));
        return out;
    }
    pub fn setBool(self: Component, path: [:0]const u8, v: bool) Error!void {
        try check(c.ccl_set_bool(self.raw, self.id, path.ptr, v));
    }
    pub fn getFloat(self: Component, path: [:0]const u8) Error!f64 {
        return std.fmt.parseFloat(f64, try self.getStr(path)) catch error.TypeMismatch;
    }
    pub fn setFloat(self: Component, path: [:0]const u8, v: f64) Error!void {
        var buf: [64]u8 = undefined;
        const s = std.fmt.bufPrint(&buf, "{d}", .{v}) catch unreachable;
        try self.setStr(path, s);
    }
    /// Clicks a control as the user would.
    pub fn click(self: Component) Error!void {
        try check(c.ccl_click(self.raw, self.id));
    }
    /// Calls method `method` (`"Add"`, `"AddNode"`) with `args`; the
    /// generated class wrappers (`list.add("x")`) are typed.
    pub fn call(self: Component, method: [:0]const u8, args: []const Value) Error!Result {
        var vals: [16]CclValue = undefined;
        var keep: [16][:0]u8 = undefined;
        if (args.len > vals.len) return error.BadArgument;
        const n = try toValues(args, vals[0..args.len], keep[0..]);
        defer freeValues(keep[0..n]);
        var out: CclValue = .{};
        try check(c.ccl_call(self.raw, self.id, method.ptr, &vals, @intCast(args.len), &out));
        return .{ .v = out };
    }
    /// `Name(param: Kind): Kind` lines, one per method.
    pub fn methodList(self: Component) Error![]const u8 {
        var out: ?[*:0]const u8 = null;
        try check(c.ccl_method_list(self.raw, self.id, &out));
        return std.mem.span(out.?);
    }
    /// Pixel (x, y) of this control painted offscreen, 0xRRGGBB (tests).
    pub fn pixel(self: Component, x: i32, y: i32) Error!u32 {
        var out: u32 = 0;
        try check(c.ccl_control_pixel(self.raw, self.id, x, y, &out));
        return out;
    }
    pub fn isNone(self: Component) bool {
        return self.id == none;
    }

    /// Binds `handler(ctx, event)` to `event` (`"OnClick"`).  `ctx` is a
    /// pointer that must outlive the binding; `handler` may return `void`
    /// or an error union (errors are reported).
    pub fn bind(self: Component, event: [:0]const u8, ctx: anytype, comptime handler: anytype) Error!void {
        const r = c.ccl_bind_event(self.raw, self.id, event.ptr, Trampoline(@TypeOf(ctx), handler).call, @ptrCast(@constCast(ctx)), null);
        try check(r);
    }
};

fn Trampoline(comptime Ctx: type, comptime handler: anytype) type {
    return struct {
        fn call(app: ?*RawApp, sender: Id, args: ?*RawArgs, user: ?*anyopaque) callconv(.c) void {
            const ctx: Ctx = @ptrCast(@alignCast(user));
            handleResult(handler(ctx, Event{ .sender = .{ .raw = app.?, .id = sender }, .args = args }));
        }
    };
}

pub const ArgsKind = enum(i32) { none, mouse, mouse_move, mouse_wheel, key, key_press, close_query, close, string, _ };

/// The running event: its sender and arguments (valid in the handler).
pub const Event = struct {
    sender: Component,
    args: ?*RawArgs,

    pub fn form(self: Event) Component {
        return self.sender.form();
    }
    pub fn kind(self: Event) ArgsKind {
        return @enumFromInt(c.ccl_args_kind(self.args));
    }
    pub fn getInt(self: Event, field: [:0]const u8) Error!i64 {
        var out: i64 = 0;
        try check(c.ccl_args_get_int(self.args, field.ptr, &out));
        return out;
    }
    pub fn setInt(self: Event, field: [:0]const u8, v: i64) Error!void {
        try check(c.ccl_args_set_int(self.args, field.ptr, v));
    }
    pub fn x(self: Event) Error!i64 {
        return self.getInt("x");
    }
    pub fn y(self: Event) Error!i64 {
        return self.getInt("y");
    }
    pub fn key(self: Event) Error!i64 {
        return self.getInt("key");
    }
    pub fn setCanClose(self: Event, v: bool) Error!void {
        try check(c.ccl_args_set_bool(self.args, "can_close", v));
    }
    pub fn text(self: Event, field: [:0]const u8) Error![]const u8 {
        var out: ?[*:0]const u8 = null;
        try check(c.ccl_args_get_str(self.args, field.ptr, &out));
        return std.mem.span(out.?);
    }
    /// The arguments' type (`TreeNodeArgs`, `PaintArgs`, `()`).
    pub fn argsType(self: Event) []const u8 {
        return if (c.ccl_args_type(self.args)) |s| std.mem.span(s) else "";
    }
    /// Any field, as a value of its kind (the generated `XxxArgs` types
    /// have typed accessors).
    pub fn get(self: Event, field: [:0]const u8) Error!Result {
        var out: CclValue = .{};
        try check(c.ccl_args_get(self.args, field.ptr, &out));
        return .{ .v = out };
    }
    pub fn set(self: Event, field: [:0]const u8, v: Value) Error!void {
        var vals: [1]CclValue = undefined;
        var keep: [1][:0]u8 = undefined;
        const n = try toValues(&.{v}, vals[0..], keep[0..]);
        defer freeValues(keep[0..n]);
        try check(c.ccl_args_set(self.args, field.ptr, &vals[0]));
    }
    /// The canvas of a paint-time event (`OnPaint`, `OnDrawItem`...).
    pub fn canvas(self: Event) Canvas {
        return .{ .args = self.args };
    }
};

/// The canvas of a paint-time event: a pen, a brush and a font.  The
/// generated `classes.CanvasMethods` has typed wrappers.
pub const Canvas = struct {
    args: ?*RawArgs,

    pub fn call(self: Canvas, method: [:0]const u8, args: []const Value) Error!Result {
        var vals: [16]CclValue = undefined;
        var keep: [16][:0]u8 = undefined;
        if (args.len > vals.len) return error.BadArgument;
        const n = try toValues(args, vals[0..args.len], keep[0..]);
        defer freeValues(keep[0..n]);
        var out: CclValue = .{};
        try check(c.ccl_canvas_call(self.args, method.ptr, &vals, @intCast(args.len), &out));
        return .{ .v = out };
    }
};

pub const ModalResult = enum(i32) { none, ok, cancel, abort, retry, ignore, yes, no, all, no_to_all, yes_to_all, close, _ };

pub const App = struct {
    raw: *RawApp,

    pub const Options = struct {
        /// null: the platform's (Win32; GTK elsewhere); or "gtk", "text", "nogui".
        widgetset: ?[*:0]const u8 = null,
    };

    /// A lean app: register what the forms use (`Form.registerClasses`),
    /// so only that is linked.  `registerAll` links every class.
    pub fn init(opts: Options) Error!App {
        // The library next to the program must be the one this binding was written for.
        if (c.ccl_abi_version() != 1) return error.Unsupported;
        const raw = c.ccl_app_new(0, opts.widgetset) orelse return error.Panic;
        return .{ .raw = raw };
    }
    pub fn deinit(self: *App) void {
        _ = c.ccl_app_free(self.raw);
    }
    pub fn registerAll(self: *App) Error!void {
        try check(c.ccl_register_all(self.raw));
    }
    /// A method the `.rfm` names, bound when the form loads.
    pub fn registerMethod(self: *App, method: [:0]const u8, ctx: anytype, comptime handler: anytype) Error!void {
        try check(c.ccl_register_method(self.raw, method.ptr, Trampoline(@TypeOf(ctx), handler).call, @ptrCast(@constCast(ctx)), null));
    }
    pub fn loadForm(self: *App, rfm: [:0]const u8) Error!Component {
        var id: Id = none;
        try check(c.ccl_load_form(self.raw, rfm.ptr, &id));
        const w = std.mem.span(c.ccl_load_warnings(self.raw));
        if (w.len > 0) std.debug.print("ccl: {s}\n", .{w});
        return .{ .raw = self.raw, .id = id };
    }
    /// Loads an inherited form: its first ancestor's `.rfm` text first,
    /// the form's own (`inherited Form2: Form1`) last.
    pub fn loadFormChain(self: *App, rfms: []const [*:0]const u8) Error!Component {
        var id: Id = none;
        try check(c.ccl_load_form_chain(self.raw, rfms.ptr, @intCast(rfms.len), &id));
        const w = std.mem.span(c.ccl_load_warnings(self.raw));
        if (w.len > 0) std.debug.print("ccl: {s}\n", .{w});
        return .{ .raw = self.raw, .id = id };
    }
    /// Registers a frame (a user component designed in Final Forge) as
    /// class `class`, so forms can hold it; before the forms load.
    pub fn registerFrame(self: *App, class: [:0]const u8, rfm: [:0]const u8) Error!void {
        try check(c.ccl_register_frame(self.raw, class.ptr, rfm.ptr));
    }
    pub fn showForm(self: *App, form: Component) Error!void {
        _ = self;
        try check(c.ccl_show_form(form.raw, form.id));
    }
    pub fn showModal(self: *App, form: Component) Error!ModalResult {
        const r = c.ccl_show_modal(self.raw, form.id);
        try check(r);
        return @enumFromInt(r);
    }
    pub fn run(self: *App) Error!void {
        try check(c.ccl_run(self.raw));
    }
    /// The Material look, dark or light (a runtime built for Skia; the Skia widgetset starts light).
    pub fn setMaterialDark(self: *App, dark: bool) Error!void {
        try check(c.ccl_material_dark(self.raw, @intFromBool(dark)));
    }
    pub fn terminate(self: *App) Error!void {
        try check(c.ccl_terminate(self.raw));
    }
    pub fn processMessages(self: *App) Error!void {
        try check(c.ccl_process_messages(self.raw));
    }
    pub fn showMessage(self: *App, msg: [:0]const u8) Error!void {
        try check(c.ccl_show_message(self.raw, msg.ptr));
    }
};

/// From a handler: ends the message loop.
pub fn terminate(comp: Component) Error!void {
    try check(c.ccl_terminate(comp.raw));
}

// ---- other threads: jobs, progress, background work ------------------------

/// A handle other threads use to run jobs on the UI thread.
pub const Sender = struct {
    raw: *RawSender,

    /// `owner`: the app, or a component (in a handler).
    pub fn init(owner: anytype) Error!Sender {
        return .{ .raw = c.ccl_sender_new(owner.raw) orelse return error.BadState };
    }
    pub fn deinit(self: Sender) void {
        c.ccl_sender_free(self.raw);
    }
    /// Any thread: runs `job(ctx)` on the UI thread soon.  `ctx` must live
    /// until then.
    pub fn queue(self: Sender, ctx: anytype, comptime job: anytype) Error!void {
        const Ctx = @TypeOf(ctx);
        const T = struct {
            fn call(_: ?*RawApp, user: ?*anyopaque) callconv(.c) void {
                handleResult(job(@as(Ctx, @ptrCast(@alignCast(user)))));
            }
        };
        try check(c.ccl_sender_queue(self.raw, T.call, @ptrCast(@constCast(ctx))));
    }
};

/// A progress reporter (`IProgress<T>`): worker threads `report`, and
/// `handler(ctx, value, text)` runs on the UI thread with the latest report
/// (at most once per message cycle, so reporting often is cheap).
pub const Progress = struct {
    raw: *RawProgress,

    pub fn init(owner: anytype, ctx: anytype, comptime handler: anytype) Error!Progress {
        const Ctx = @TypeOf(ctx);
        const T = struct {
            fn call(_: ?*RawApp, value: i64, text: ?[*:0]const u8, user: ?*anyopaque) callconv(.c) void {
                const t: []const u8 = if (text) |p| std.mem.span(p) else "";
                handleResult(handler(@as(Ctx, @ptrCast(@alignCast(user))), value, t));
            }
        };
        return .{ .raw = c.ccl_progress_new(owner.raw, T.call, @ptrCast(@constCast(ctx)), null) orelse return error.BadState };
    }
    /// Any thread.
    pub fn report(self: Progress, value: i64, text: [:0]const u8) void {
        _ = c.ccl_progress_report(self.raw, value, text.ptr);
    }
    pub fn deinit(self: Progress) void {
        c.ccl_progress_free(self.raw);
    }
};

/// Runs `work(ctx)` on a thread of its own, then `done(ctx)` on the UI
/// thread (`await Task.Run(..)`): the handler returns at once and the form
/// stays responsive.  `ctx` (a pointer) must live until `done` ran; `work`
/// must not touch components (report through a `Progress`).
pub fn runInBackground(owner: anytype, ctx: anytype, comptime work: anytype, comptime done: anytype) Error!void {
    const Ctx = @TypeOf(ctx);
    const T = struct {
        fn run(user: ?*anyopaque) callconv(.c) void {
            handleResult(work(@as(Ctx, @ptrCast(@alignCast(user)))));
        }
        fn finish(_: ?*RawApp, user: ?*anyopaque) callconv(.c) void {
            handleResult(done(@as(Ctx, @ptrCast(@alignCast(user)))));
        }
    };
    try check(c.ccl_run_background(owner.raw, T.run, T.finish, @ptrCast(@constCast(ctx))));
}

pub const TaskbarState = enum(i32) { none, indeterminate, normal, failed, paused };

/// Progress on the form's task bar button (Windows; elsewhere nothing).
pub fn setTaskbarProgress(form: Component, state: TaskbarState, completed: u64, total: u64) Error!void {
    try check(c.ccl_set_taskbar_progress(form.raw, form.id, @intFromEnum(state), completed, total));
}
