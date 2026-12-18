//! A Python module written in Zig against CPython's C API: `import python_zig`.
//!
//! Python loads a shared library named `python_zig.so` (python_zig.pyd on Windows) and
//! calls its `PyInit_python_zig`, which returns the module object.  Everything
//! else is ordinary C ABI: functions that take and return `PyObject*`,
//! tables of methods, and the rules of the API:
//!
//! * References: a function that returns a new reference (most do) must
//!   be balanced by `Py_DecRef` once we are done with the object; a
//!   borrowed one (arguments, `PyIter_Next`'s result is new!) is not.
//! * Errors: a failing call returns NULL (or -1) with Python's error
//!   indicator set; we return NULL in turn, or set it ourselves with
//!   `PyErr_SetString(exported("PyExc_ValueError", ?*PyObject).*, ...)`.  Python raises it.
//! * The GIL: Python objects are touched only while it is held (it is
//!   when Python calls us); pure Zig work on our own memory may release it.
//!
//! Only the stable ABI (abi3, Python 3.11 and later) is used, declared by
//! hand below, so no Python headers are needed and one build works with
//! every Python from 3.11 on.  tests/test_module.py tests it with pytest
//! (`zig build test`).

const std = @import("std");
const builtin = @import("builtin");

// ---- the parts of the C API we use (Python's stable ABI) ----------------------

/// A Python object: opaque, except for the header our own objects start with.
const PyObject = opaque {};

/// `PyObject_HEAD`: the reference count and the type, at the start of
/// every object (the stable ABI's layout on a GIL build of Python).
const PyObjectHead = extern struct {
    ob_refcnt: isize,
    ob_type: ?*PyObject,
};

const PyCFunction = *const fn (?*PyObject, ?*PyObject) callconv(.c) ?*PyObject;

const PyMethodDef = extern struct {
    ml_name: ?[*:0]const u8,
    ml_meth: ?PyCFunction,
    ml_flags: c_int,
    ml_doc: ?[*:0]const u8,
};
const METH_NOARGS: c_int = 0x0004;
const METH_O: c_int = 0x0008;

const PyModuleDef = extern struct {
    // PyModuleDef_HEAD_INIT
    ob_base: PyObjectHead = .{ .ob_refcnt = 1, .ob_type = null },
    m_init: ?*const fn () callconv(.c) ?*PyObject = null,
    m_index: isize = 0,
    m_copy: ?*PyObject = null,
    // the module
    m_name: [*:0]const u8,
    m_doc: ?[*:0]const u8 = null,
    m_size: isize = -1,
    m_methods: ?[*]const PyMethodDef = null,
    m_slots: ?*anyopaque = null,
    m_traverse: ?*anyopaque = null,
    m_clear: ?*anyopaque = null,
    m_free: ?*anyopaque = null,
};

const PyGetSetDef = extern struct {
    name: ?[*:0]const u8,
    get: ?*const fn (?*PyObject, ?*anyopaque) callconv(.c) ?*PyObject,
    set: ?*const anyopaque = null,
    doc: ?[*:0]const u8 = null,
    closure: ?*anyopaque = null,
};

/// A class is made from a spec: its size and a list of slots (typeslots.h).
const PyType_Slot = extern struct { slot: c_int, pfunc: ?*const anyopaque };
const PyType_Spec = extern struct {
    name: [*:0]const u8,
    basicsize: c_int,
    itemsize: c_int = 0,
    flags: c_uint,
    slots: [*]const PyType_Slot,
};
const Py_tp_doc = 56;
const Py_tp_init = 60;
const Py_tp_methods = 64;
const Py_tp_new = 65;
const Py_tp_repr = 66;
const Py_tp_getset = 73;
const Py_TPFLAGS_DEFAULT: c_uint = 1 << 18;

/// `Py_buffer`: a view of an object's bytes (part of the stable ABI since 3.11).
const Py_buffer = extern struct {
    buf: ?[*]const u8,
    obj: ?*PyObject,
    len: isize,
    itemsize: isize,
    readonly: c_int,
    ndim: c_int,
    format: ?[*:0]u8,
    shape: ?*isize,
    strides: ?*isize,
    suboffsets: ?*isize,
    internal: ?*anyopaque,
};
const PyBUF_SIMPLE: c_int = 0;

extern fn PyModule_Create2(def: *PyModuleDef, apiver: c_int) ?*PyObject;
extern fn PyModule_AddObjectRef(module: ?*PyObject, name: [*:0]const u8, value: ?*PyObject) c_int;
extern fn PyType_FromSpec(spec: *PyType_Spec) ?*PyObject;
extern fn PyType_GenericNew(t: ?*PyObject, args: ?*PyObject, kwds: ?*PyObject) ?*PyObject;
extern fn Py_IncRef(o: ?*PyObject) void;
extern fn Py_DecRef(o: ?*PyObject) void;
extern fn PyErr_SetString(kind: ?*PyObject, message: [*:0]const u8) void;
extern fn PyErr_Occurred() ?*PyObject;
extern fn PyUnicode_AsUTF8AndSize(o: ?*PyObject, size: *isize) ?[*]const u8;
extern fn PyUnicode_FromFormat(format: [*:0]const u8, ...) ?*PyObject;
extern fn PyObject_GetBuffer(o: ?*PyObject, view: *Py_buffer, flags: c_int) c_int;
extern fn PyBuffer_Release(view: *Py_buffer) void;
extern fn PyObject_IsInstance(o: ?*PyObject, cls: ?*PyObject) c_int;
extern fn PyObject_GetIter(o: ?*PyObject) ?*PyObject;
extern fn PyIter_Next(it: ?*PyObject) ?*PyObject;
extern fn PyFloat_AsDouble(o: ?*PyObject) f64;
extern fn PyLong_FromLongLong(v: c_longlong) ?*PyObject;
extern fn PyLong_FromUnsignedLong(v: c_ulong) ?*PyObject;
extern fn Py_BuildValue(format: [*:0]const u8, ...) ?*PyObject;
extern fn PyArg_ParseTupleAndKeywords(args: ?*PyObject, kwargs: ?*PyObject, format: [*:0]const u8, keywords: [*]const ?[*:0]const u8, ...) c_int;
extern fn PyEval_SaveThread() ?*anyopaque;
extern fn PyEval_RestoreThread(state: ?*anyopaque) void;
// Objects the interpreter exports: classes are compared by address.  On Windows a
// DLL's data is reached through a slot of the import table (`__imp_<name>`) that the
// linker fills in; a plain `extern var` would read as null there.
fn exported(comptime name: []const u8, comptime T: type) *T {
    if (builtin.os.tag == .windows) return @extern(*const *T, .{ .name = "__imp_" ++ name }).*;
    return @extern(*T, .{ .name = name });
}

fn none() ?*PyObject {
    const n: *PyObject = @ptrCast(exported("_Py_NoneStruct", PyObjectHead));
    Py_IncRef(n);
    return n;
}

// ---- functions ------------------------------------------------------------------

/// word_count(text): how many words (runs of non-blanks) `text` has.
fn wordCount(_: ?*PyObject, arg: ?*PyObject) callconv(.c) ?*PyObject {
    // A view of the str's UTF-8, owned by the str (no copy, no free); a
    // non-str sets a TypeError and gives NULL.
    var len: isize = 0;
    const text = PyUnicode_AsUTF8AndSize(arg, &len) orelse return null;
    var words: c_longlong = 0;
    var in_word = false;
    for (text[0..@intCast(len)]) |c| {
        if (std.ascii.isWhitespace(c)) {
            in_word = false;
        } else if (!in_word) {
            in_word = true;
            words += 1;
        }
    }
    return PyLong_FromLongLong(words);
}

/// FNV-1a, 32 bits.
fn fnv1a(data: []const u8) u32 {
    var h: u32 = 2166136261;
    for (data) |b| h = (h ^ b) *% 16777619;
    return h;
}

/// checksum(data): FNV-1a of bytes (or anything with the buffer protocol,
/// read where it is) or of a str's UTF-8.
fn checksum(_: ?*PyObject, arg: ?*PyObject) callconv(.c) ?*PyObject {
    if (PyObject_IsInstance(arg, @ptrCast(exported("PyUnicode_Type", PyObjectHead))) == 1) {
        var len: isize = 0;
        const text = PyUnicode_AsUTF8AndSize(arg, &len) orelse return null;
        return PyLong_FromUnsignedLong(fnv1a(text[0..@intCast(len)]));
    }
    // Not bytes-like: Python's TypeError is already set.
    var view: Py_buffer = undefined;
    if (PyObject_GetBuffer(arg, &view, PyBUF_SIMPLE) != 0) return null;
    defer PyBuffer_Release(&view);
    // The view pins the memory, so other Python threads may run while we
    // hash it: release the GIL around work that touches no Python object.
    const data = if (view.buf) |p| p[0..@intCast(view.len)] else &[_]u8{};
    const state = PyEval_SaveThread();
    const h = fnv1a(data);
    PyEval_RestoreThread(state);
    return PyLong_FromUnsignedLong(h);
}

/// stats(values): {count, mean, min, max} of an iterable of numbers.
fn stats(_: ?*PyObject, arg: ?*PyObject) callconv(.c) ?*PyObject {
    const it = PyObject_GetIter(arg) orelse return null;
    defer Py_DecRef(it);
    var count: isize = 0;
    var sum: f64 = 0;
    var min: f64 = std.math.inf(f64);
    var max: f64 = -std.math.inf(f64);
    while (PyIter_Next(it)) |item| {
        // PyIter_Next gives a new reference: ours to drop.
        const v = PyFloat_AsDouble(item);
        Py_DecRef(item);
        // -1.0 is also a number: only the error indicator says it failed
        // (a TypeError for a non-number).
        if (v == -1.0 and PyErr_Occurred() != null) return null;
        count += 1;
        sum += v;
        min = @min(min, v);
        max = @max(max, v);
    }
    // NULL from PyIter_Next is the end, or an error the iterator raised.
    if (PyErr_Occurred() != null) return null;
    if (count == 0) {
        PyErr_SetString(exported("PyExc_ValueError", ?*PyObject).*, "stats of an empty list");
        return null;
    }
    const mean = sum / @as(f64, @floatFromInt(count));
    return Py_BuildValue("{s:n,s:d,s:d,s:d}", "count", count, "mean", mean, "min", min, "max", max);
}

// ---- a class --------------------------------------------------------------------

/// A Counter's memory: Python allocates it (tp_basicsize) and frees it
/// when the last reference goes; our fields follow the object header.
const Counter = extern struct {
    head: PyObjectHead,
    value: c_longlong,
    start: c_longlong,
    step: c_longlong,

    fn of(self: ?*PyObject) *Counter {
        return @ptrCast(@alignCast(self.?));
    }

    /// Counter(start=0, step=1): `__init__`; -1 with an error set fails it.
    fn init(self: ?*PyObject, args: ?*PyObject, kwargs: ?*PyObject) callconv(.c) c_int {
        const keywords = [_]?[*:0]const u8{ "start", "step", null };
        var start: c_longlong = 0;
        var step: c_longlong = 1;
        if (PyArg_ParseTupleAndKeywords(args, kwargs, "|LL:Counter", &keywords, &start, &step) == 0) return -1;
        if (step == 0) {
            PyErr_SetString(exported("PyExc_ValueError", ?*PyObject).*, "step must not be 0");
            return -1;
        }
        const c = of(self);
        c.* = .{ .head = c.head, .value = start, .start = start, .step = step };
        return 0;
    }

    /// increment(): adds the step; the new value.
    fn increment(self: ?*PyObject, _: ?*PyObject) callconv(.c) ?*PyObject {
        const c = of(self);
        c.value +%= c.step;
        return PyLong_FromLongLong(c.value);
    }

    /// reset(): back to the start value.
    fn reset(self: ?*PyObject, _: ?*PyObject) callconv(.c) ?*PyObject {
        of(self).value = of(self).start;
        return none();
    }

    /// The read-only property `value`.
    fn getValue(self: ?*PyObject, _: ?*anyopaque) callconv(.c) ?*PyObject {
        return PyLong_FromLongLong(of(self).value);
    }

    fn repr(self: ?*PyObject) callconv(.c) ?*PyObject {
        return PyUnicode_FromFormat("Counter(value=%lld, step=%lld)", of(self).value, of(self).step);
    }

    const methods = [_]PyMethodDef{
        .{ .ml_name = "increment", .ml_meth = increment, .ml_flags = METH_NOARGS, .ml_doc = "Adds the step; the new value." },
        .{ .ml_name = "reset", .ml_meth = reset, .ml_flags = METH_NOARGS, .ml_doc = "Back to the start value." },
        .{ .ml_name = null, .ml_meth = null, .ml_flags = 0, .ml_doc = null },
    };
    const getset = [_]PyGetSetDef{
        .{ .name = "value", .get = getValue, .doc = "The current value." },
        .{ .name = null, .get = null },
    };
    const slots = [_]PyType_Slot{
        .{ .slot = Py_tp_doc, .pfunc = "Counter(start=0, step=1): counts by step." },
        .{ .slot = Py_tp_new, .pfunc = @ptrCast(&PyType_GenericNew) },
        .{ .slot = Py_tp_init, .pfunc = @ptrCast(&init) },
        .{ .slot = Py_tp_repr, .pfunc = @ptrCast(&repr) },
        .{ .slot = Py_tp_methods, .pfunc = @ptrCast(&methods) },
        .{ .slot = Py_tp_getset, .pfunc = @ptrCast(&getset) },
        .{ .slot = 0, .pfunc = null },
    };
    var spec = PyType_Spec{ .name = "python_zig.Counter", .basicsize = @sizeOf(Counter), .flags = Py_TPFLAGS_DEFAULT, .slots = &slots };
};

// ---- the module -------------------------------------------------------------------

const functions = [_]PyMethodDef{
    .{ .ml_name = "word_count", .ml_meth = wordCount, .ml_flags = METH_O, .ml_doc = "How many words the text has." },
    .{ .ml_name = "checksum", .ml_meth = checksum, .ml_flags = METH_O, .ml_doc = "FNV-1a (32 bits) of bytes or a str." },
    .{ .ml_name = "stats", .ml_meth = stats, .ml_flags = METH_O, .ml_doc = "{count, mean, min, max} of some numbers." },
    .{ .ml_name = null, .ml_meth = null, .ml_flags = 0, .ml_doc = null },
};

var module_def = PyModuleDef{ .m_name = "python_zig", .m_doc = "A Python module written in Zig.", .m_methods = &functions };

/// What `import python_zig` calls: the module, with the Counter class added.
export fn PyInit_python_zig() ?*PyObject {
    // 3 is the stable ABI's version (PYTHON_ABI_VERSION).
    const module = PyModule_Create2(&module_def, 3) orelse return null;
    const counter = PyType_FromSpec(&Counter.spec) orelse {
        Py_DecRef(module);
        return null;
    };
    // AddObjectRef takes a reference of its own: drop ours either way.
    defer Py_DecRef(counter);
    if (PyModule_AddObjectRef(module, "Counter", counter) != 0) {
        Py_DecRef(module);
        return null;
    }
    return module;
}
