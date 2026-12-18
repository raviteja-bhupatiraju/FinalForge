//! node-zig: a native Node.js module written in Zig, through Node-API.
//!
//!   const addon = require('./index.js');
//!   addon.wordCount('one two three')       // 3
//!   addon.checksum(Buffer.from('abc'))     // FNV-1a of the bytes
//!   addon.stats([1, 2, 3])                 // { count, mean, min, max }
//!   new addon.Counter(10, 5).increment()   // 15
//!
//! Each export is a `callconv(.c)` function Node calls with the
//! environment and the call's arguments.  The rules of the border:
//!
//! * values are handles (`napi.Value`) read and made with napi_* calls;
//!   strings are copied out as UTF-8, buffers are read in place;
//! * a Zig error never crosses into JavaScript: `throws` turns it into a
//!   pending JavaScript exception (napi_throw_*), and the function
//!   returns null, which JavaScript then sees as the exception;
//! * memory: what a call allocates it frees before returning, except a
//!   Counter's state, which the JavaScript object owns (`napi_wrap`)
//!   and the garbage collector frees through `counterFinalize`.

const std = @import("std");
const napi = @import("napi.zig");
const logic = @import("logic.zig");

/// The allocator of the native data (malloc: the addon links libc).
const gpa = std.heap.c_allocator;

// ---- the border: errors, arguments, results --------------------------------

/// The errors a call may end with; each becomes a JavaScript exception.
const Failure = error{ TypeMismatch, Empty, BadStep, OutOfMemory, NapiFailed };

/// Throws the JavaScript exception of `err` (TypeError, RangeError or
/// Error, with `message`) and returns null, the value of a throwing call.
fn throws(env: napi.Env, err: Failure, message: [*:0]const u8) napi.Value {
    _ = switch (err) {
        error.TypeMismatch => napi.napi_throw_type_error(env, null, message),
        error.BadStep => napi.napi_throw_range_error(env, null, message),
        error.OutOfMemory => napi.napi_throw_error(env, null, "out of memory"),
        // A napi call failed: it has usually thrown already; this is a
        // fallback (a second throw while one is pending is ignored).
        else => napi.napi_throw_error(env, null, message),
    };
    return null;
}

/// Turns a napi status into a Zig error.
fn check(status: napi.Status) Failure!void {
    if (status != napi.ok) return error.NapiFailed;
}

/// The first `N` arguments of a call (missing ones are `undefined`) and
/// `this`.
fn args(env: napi.Env, info: napi.CallbackInfo, comptime N: usize) Failure!struct { argv: [N]napi.Value, this: napi.Value } {
    var argv: [N]napi.Value = @splat(null);
    var argc: usize = N;
    var this: napi.Value = null;
    try check(napi.napi_get_cb_info(env, info, &argc, &argv, &this, null));
    return .{ .argv = argv, .this = this };
}

fn typeOf(env: napi.Env, value: napi.Value) Failure!napi.ValueType {
    var t: napi.ValueType = .undefined;
    try check(napi.napi_typeof(env, value, &t));
    return t;
}

/// A JavaScript string as UTF-8, copied into memory the caller frees.
/// Node-API copies strings (they live in the JS heap and may move), so
/// first it asks the length, then copies.
fn stringArg(env: napi.Env, value: napi.Value) Failure![]u8 {
    if (try typeOf(env, value) != .string) return error.TypeMismatch;
    var len: usize = 0;
    try check(napi.napi_get_value_string_utf8(env, value, null, 0, &len));
    const buf = try gpa.alloc(u8, len + 1); // + the 0 Node-API writes
    errdefer gpa.free(buf);
    try check(napi.napi_get_value_string_utf8(env, value, buf.ptr, buf.len, &len));
    return buf[0..len];
}

/// The bytes of a Buffer or Uint8Array, in place (no copy): valid while
/// the call runs, which is all `checksum` needs.
fn bytesArg(env: napi.Env, value: napi.Value) Failure!?[]const u8 {
    var yes = false;
    // A Buffer is a Uint8Array: one test covers both.
    try check(napi.napi_is_typedarray(env, value, &yes));
    if (!yes) return null;
    var kind: c_int = 0;
    var len: usize = 0;
    var data: ?[*]u8 = null;
    try check(napi.napi_get_typedarray_info(env, value, &kind, &len, &data, null, null));
    // 1 and 2 are Uint8Array and Uint8ClampedArray (one byte per element).
    if (kind != 1 and kind != 2) return error.TypeMismatch;
    return if (data) |d| d[0..len] else &.{};
}

fn number(env: napi.Env, x: f64) Failure!napi.Value {
    var v: napi.Value = null;
    try check(napi.napi_create_double(env, x, &v));
    return v;
}

fn undefinedValue(env: napi.Env) napi.Value {
    var v: napi.Value = null;
    _ = napi.napi_get_undefined(env, &v);
    return v;
}

// ---- the exported functions -------------------------------------------------

/// wordCount(text: string): number
fn wordCount(env: napi.Env, info: napi.CallbackInfo) callconv(.c) napi.Value {
    const a = args(env, info, 1) catch |e| return throws(env, e, "wordCount: bad call");
    const text = stringArg(env, a.argv[0]) catch |e| return throws(env, e, "wordCount expects a string");
    defer gpa.free(text.ptr[0 .. text.len + 1]);
    var v: napi.Value = null;
    _ = napi.napi_create_uint32(env, logic.countWords(text), &v);
    return v;
}

/// checksum(data: Buffer | Uint8Array | string): number (FNV-1a 32)
fn checksum(env: napi.Env, info: napi.CallbackInfo) callconv(.c) napi.Value {
    const a = args(env, info, 1) catch |e| return throws(env, e, "checksum: bad call");
    const message = "checksum expects a Buffer, a Uint8Array or a string";
    const hash = if (bytesArg(env, a.argv[0]) catch |e| return throws(env, e, message)) |bytes|
        logic.fnv1a(bytes)
    else blk: {
        // A string: hashed as its UTF-8 bytes.
        const text = stringArg(env, a.argv[0]) catch |e| return throws(env, e, message);
        defer gpa.free(text.ptr[0 .. text.len + 1]);
        break :blk logic.fnv1a(text);
    };
    var v: napi.Value = null;
    _ = napi.napi_create_uint32(env, hash, &v);
    return v;
}

/// stats(values: number[]): { count, mean, min, max }
fn stats(env: napi.Env, info: napi.CallbackInfo) callconv(.c) napi.Value {
    return statsOf(env, info) catch |e| switch (e) {
        error.Empty => {
            _ = napi.napi_throw_error(env, null, "stats of an empty array");
            return null;
        },
        else => throws(env, e, "stats expects an array of numbers"),
    };
}

fn statsOf(env: napi.Env, info: napi.CallbackInfo) Failure!napi.Value {
    const a = try args(env, info, 1);
    var is_array = false;
    try check(napi.napi_is_array(env, a.argv[0], &is_array));
    if (!is_array) return error.TypeMismatch;
    var len: u32 = 0;
    try check(napi.napi_get_array_length(env, a.argv[0], &len));
    if (len == 0) return error.Empty;
    var sum: f64 = 0;
    var min = std.math.inf(f64);
    var max = -std.math.inf(f64);
    for (0..len) |i| {
        var item: napi.Value = null;
        try check(napi.napi_get_element(env, a.argv[0], @intCast(i), &item));
        if (try typeOf(env, item) != .number) return error.TypeMismatch;
        var x: f64 = 0;
        try check(napi.napi_get_value_double(env, item, &x));
        sum += x;
        min = @min(min, x);
        max = @max(max, x);
    }
    // A plain object: { count, mean, min, max }.
    var obj: napi.Value = null;
    try check(napi.napi_create_object(env, &obj));
    var count: napi.Value = null;
    try check(napi.napi_create_uint32(env, len, &count));
    try check(napi.napi_set_named_property(env, obj, "count", count));
    try check(napi.napi_set_named_property(env, obj, "mean", try number(env, sum / @as(f64, @floatFromInt(len)))));
    try check(napi.napi_set_named_property(env, obj, "min", try number(env, min)));
    try check(napi.napi_set_named_property(env, obj, "max", try number(env, max)));
    return obj;
}

// ---- a class: Counter --------------------------------------------------------

/// A Counter's native state: allocated by the constructor, owned by the
/// JavaScript object (napi_wrap), freed by `counterFinalize`.
const Counter = struct {
    value: i64,
    start: i64,
    step: i64,
};

/// An optional integer argument: `default` when it is undefined.
fn intArg(env: napi.Env, value: napi.Value, default: i64) Failure!i64 {
    switch (try typeOf(env, value)) {
        .undefined => return default,
        .number => {
            var x: i64 = 0;
            try check(napi.napi_get_value_int64(env, value, &x));
            return x;
        },
        else => return error.TypeMismatch,
    }
}

/// new Counter(start = 0, step = 1)
fn counterNew(env: napi.Env, info: napi.CallbackInfo) callconv(.c) napi.Value {
    var target: napi.Value = null;
    if (napi.napi_get_new_target(env, info, &target) != napi.ok or target == null)
        return throws(env, error.TypeMismatch, "Counter must be called with new");
    const a = args(env, info, 2) catch |e| return throws(env, e, "Counter: bad call");
    const start = intArg(env, a.argv[0], 0) catch |e| return throws(env, e, "Counter(start, step) takes numbers");
    const step = intArg(env, a.argv[1], 1) catch |e| return throws(env, e, "Counter(start, step) takes numbers");
    if (step == 0) return throws(env, error.BadStep, "step must not be 0");
    const c = gpa.create(Counter) catch return throws(env, error.OutOfMemory, "");
    c.* = .{ .value = start, .start = start, .step = step };
    // From here the object owns `c`: the finalizer frees it.
    if (napi.napi_wrap(env, a.this, c, counterFinalize, null, null) != napi.ok) {
        gpa.destroy(c);
        return throws(env, error.NapiFailed, "Counter: napi_wrap failed");
    }
    return a.this;
}

/// The garbage collector frees a Counter: its native state goes too.
fn counterFinalize(env: napi.Env, data: ?*anyopaque, hint: ?*anyopaque) callconv(.c) void {
    _ = env;
    _ = hint;
    if (data) |d| gpa.destroy(@as(*Counter, @ptrCast(@alignCast(d))));
}

/// The Counter behind `this` of a method call.
fn counterOf(env: napi.Env, info: napi.CallbackInfo) Failure!*Counter {
    const a = try args(env, info, 0);
    var data: ?*anyopaque = null;
    try check(napi.napi_unwrap(env, a.this, &data));
    return @ptrCast(@alignCast(data orelse return error.TypeMismatch));
}

/// counter.increment(): number (the new value)
fn counterIncrement(env: napi.Env, info: napi.CallbackInfo) callconv(.c) napi.Value {
    const c = counterOf(env, info) catch |e| return throws(env, e, "increment: not a Counter");
    c.value +%= c.step;
    var v: napi.Value = null;
    _ = napi.napi_create_int64(env, c.value, &v);
    return v;
}

/// counter.reset(): back to the start value
fn counterReset(env: napi.Env, info: napi.CallbackInfo) callconv(.c) napi.Value {
    const c = counterOf(env, info) catch |e| return throws(env, e, "reset: not a Counter");
    c.value = c.start;
    return undefinedValue(env);
}

/// counter.value (a getter)
fn counterValue(env: napi.Env, info: napi.CallbackInfo) callconv(.c) napi.Value {
    const c = counterOf(env, info) catch |e| return throws(env, e, "value: not a Counter");
    var v: napi.Value = null;
    _ = napi.napi_create_int64(env, c.value, &v);
    return v;
}

// ---- registration -------------------------------------------------------------

fn exportFunction(env: napi.Env, exports: napi.Value, name: [:0]const u8, cb: napi.Callback) Failure!void {
    var f: napi.Value = null;
    try check(napi.napi_create_function(env, name.ptr, name.len, cb, null, &f));
    try check(napi.napi_set_named_property(env, exports, name.ptr, f));
}

fn register(env: napi.Env, exports: napi.Value) Failure!void {
    try exportFunction(env, exports, "wordCount", wordCount);
    try exportFunction(env, exports, "checksum", checksum);
    try exportFunction(env, exports, "stats", stats);
    const props = [_]napi.PropertyDescriptor{
        .{ .utf8name = "increment", .method = counterIncrement },
        .{ .utf8name = "reset", .method = counterReset },
        .{ .utf8name = "value", .getter = counterValue },
    };
    var class: napi.Value = null;
    try check(napi.napi_define_class(env, "Counter", 7, counterNew, null, props.len, &props, &class));
    try check(napi.napi_set_named_property(env, exports, "Counter", class));
}

/// What `require()` calls when it loads the `.node` file: the module's
/// exports are filled in here.
export fn napi_register_module_v1(env: napi.Env, exports: napi.Value) napi.Value {
    register(env, exports) catch return throws(env, error.NapiFailed, "node-zig: registration failed");
    return exports;
}

/// The Node-API version the addon needs (8: Node 12.22 and later).
export fn node_api_module_get_api_version_v1() i32 {
    return 8;
}
