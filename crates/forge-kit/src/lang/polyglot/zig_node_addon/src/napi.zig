//! The part of Node-API (N-API) the addon uses, declared by hand: no
//! headers and no node-gyp.  These functions are not in any library the
//! addon links: they are exported by the node executable itself, and
//! the dynamic loader finds them there when `require()` loads the
//! `.node` file (on Windows the addon links node.lib, an import library
//! for node.exe instead; see the README).
//!
//! Node-API is a stable C ABI: an addon built once loads in every later
//! Node version.  Every function returns a status (`ok` is 0); values are
//! opaque `napi_value` handles, valid until the callback returns (Node
//! opens a handle scope around each call into the addon).

/// The environment of one call: the JavaScript realm the addon runs in.
pub const Env = ?*opaque {};
/// A JavaScript value (a handle; the value belongs to the garbage collector).
pub const Value = ?*opaque {};
/// What a callback was called with (`getCbInfo` reads it).
pub const CallbackInfo = ?*opaque {};
/// A reference that keeps a value alive across calls (not used here).
pub const Ref = ?*opaque {};
pub const Status = c_int;
pub const ok: Status = 0;

/// A function JavaScript calls.
pub const Callback = *const fn (Env, CallbackInfo) callconv(.c) Value;
/// Called when the garbage collector frees an object that wraps native
/// data: where that data is released.
pub const Finalize = *const fn (Env, ?*anyopaque, ?*anyopaque) callconv(.c) void;

/// `typeof`, as `napi_typeof` answers it.
pub const ValueType = enum(c_int) { undefined, null, boolean, number, string, symbol, object, function, external, bigint };

/// A method, getter or value of a class (`napi_define_class`).
pub const PropertyDescriptor = extern struct {
    utf8name: ?[*:0]const u8 = null,
    name: Value = null,
    method: ?Callback = null,
    getter: ?Callback = null,
    setter: ?Callback = null,
    value: Value = null,
    attributes: c_int = 0,
    data: ?*anyopaque = null,
};

pub extern fn napi_create_function(env: Env, name: ?[*]const u8, len: usize, cb: Callback, data: ?*anyopaque, result: *Value) Status;
pub extern fn napi_set_named_property(env: Env, object: Value, name: [*:0]const u8, value: Value) Status;
pub extern fn napi_get_cb_info(env: Env, info: CallbackInfo, argc: *usize, argv: ?[*]Value, this: ?*Value, data: ?*?*anyopaque) Status;
pub extern fn napi_get_new_target(env: Env, info: CallbackInfo, result: *Value) Status;
pub extern fn napi_typeof(env: Env, value: Value, result: *ValueType) Status;
pub extern fn napi_get_undefined(env: Env, result: *Value) Status;
pub extern fn napi_get_value_string_utf8(env: Env, value: Value, buf: ?[*]u8, bufsize: usize, result: ?*usize) Status;
pub extern fn napi_get_value_double(env: Env, value: Value, result: *f64) Status;
pub extern fn napi_get_value_int64(env: Env, value: Value, result: *i64) Status;
pub extern fn napi_create_double(env: Env, value: f64, result: *Value) Status;
pub extern fn napi_create_uint32(env: Env, value: u32, result: *Value) Status;
pub extern fn napi_create_int64(env: Env, value: i64, result: *Value) Status;
pub extern fn napi_create_object(env: Env, result: *Value) Status;
pub extern fn napi_is_array(env: Env, value: Value, result: *bool) Status;
pub extern fn napi_get_array_length(env: Env, value: Value, result: *u32) Status;
pub extern fn napi_get_element(env: Env, object: Value, index: u32, result: *Value) Status;
pub extern fn napi_is_typedarray(env: Env, value: Value, result: *bool) Status;
pub extern fn napi_get_typedarray_info(env: Env, value: Value, kind: *c_int, length: *usize, data: *?[*]u8, arraybuffer: ?*Value, byte_offset: ?*usize) Status;
pub extern fn napi_throw_error(env: Env, code: ?[*:0]const u8, msg: [*:0]const u8) Status;
pub extern fn napi_throw_type_error(env: Env, code: ?[*:0]const u8, msg: [*:0]const u8) Status;
pub extern fn napi_throw_range_error(env: Env, code: ?[*:0]const u8, msg: [*:0]const u8) Status;
pub extern fn napi_define_class(env: Env, name: [*]const u8, len: usize, constructor: Callback, data: ?*anyopaque, count: usize, properties: [*]const PropertyDescriptor, result: *Value) Status;
pub extern fn napi_wrap(env: Env, object: Value, native: ?*anyopaque, finalize: ?Finalize, hint: ?*anyopaque, result: ?*Ref) Status;
pub extern fn napi_unwrap(env: Env, object: Value, result: *?*anyopaque) Status;
