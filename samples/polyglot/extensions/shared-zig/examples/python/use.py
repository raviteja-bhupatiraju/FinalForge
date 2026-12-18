"""Calls every function of the library through ctypes.

Run it with the library built and copied next to this file
(build.sh / build.ps1 do that): python3 examples/python/use.py
"""
import ctypes
import os

here = os.path.dirname(os.path.abspath(__file__))
# Windows: shared_zig.dll; Linux: libshared_zig.so.
lib = ctypes.CDLL(os.path.join(here, "shared_zig.dll" if os.name == "nt" else "libshared_zig.so"))


class Stats(ctypes.Structure):
    _fields_ = [("min", ctypes.c_double), ("max", ctypes.c_double), ("mean", ctypes.c_double)]


# The argument and result types: ctypes assumes int otherwise, which cuts a
# 64-bit value or a pointer.
lib.shared_zig_version.restype = ctypes.c_uint32
lib.shared_zig_version.argtypes = []
lib.shared_zig_add.restype = ctypes.c_int64
lib.shared_zig_add.argtypes = [ctypes.c_int64, ctypes.c_int64]
lib.shared_zig_fib.restype = ctypes.c_uint64
lib.shared_zig_fib.argtypes = [ctypes.c_uint32]
lib.shared_zig_checksum.restype = ctypes.c_uint32
lib.shared_zig_checksum.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
lib.shared_zig_word_count.restype = ctypes.c_size_t
lib.shared_zig_word_count.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
lib.shared_zig_stats.restype = ctypes.c_int
lib.shared_zig_stats.argtypes = [ctypes.POINTER(ctypes.c_double), ctypes.c_size_t, ctypes.POINTER(Stats)]
lib.shared_zig_counter_new.restype = ctypes.c_void_p
lib.shared_zig_counter_new.argtypes = [ctypes.c_int64]
lib.shared_zig_counter_next.restype = ctypes.c_int64
lib.shared_zig_counter_next.argtypes = [ctypes.c_void_p]
lib.shared_zig_counter_free.restype = None
lib.shared_zig_counter_free.argtypes = [ctypes.c_void_p]
# The string comes back as a raw pointer (c_void_p, not c_char_p, which
# would copy it and lose the pointer to free).
lib.shared_zig_greet.restype = ctypes.c_void_p
lib.shared_zig_greet.argtypes = [ctypes.c_char_p]
lib.shared_zig_string_free.restype = None
lib.shared_zig_string_free.argtypes = [ctypes.c_void_p]

print("version      =", lib.shared_zig_version())
print("add(2, 3)    =", lib.shared_zig_add(2, 3))
print("fib(10)      =", lib.shared_zig_fib(10))

print("checksum     =", hex(lib.shared_zig_checksum(b"abc", 3)))
text = b"a b  c"
print("word_count   =", lib.shared_zig_word_count(text, len(text)))

values = (ctypes.c_double * 3)(1, 2, 3)
stats = Stats()
rc = lib.shared_zig_stats(values, 3, ctypes.byref(stats))
print("stats        = rc", rc, "min", stats.min, "max", stats.max, "mean", stats.mean)
print("stats empty  = rc", lib.shared_zig_stats(values, 0, ctypes.byref(stats)))
print("stats null   = rc", lib.shared_zig_stats(None, 3, ctypes.byref(stats)))

counter = lib.shared_zig_counter_new(5)
print("counter      =", [lib.shared_zig_counter_next(counter) for _ in range(3)])
lib.shared_zig_counter_free(counter)
lib.shared_zig_counter_free(None)  # allowed

greeting = lib.shared_zig_greet("Final Forge".encode())
print("greet        =", ctypes.string_at(greeting).decode())
lib.shared_zig_string_free(greeting)
