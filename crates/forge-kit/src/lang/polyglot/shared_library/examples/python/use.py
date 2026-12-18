"""Calls every function of the library through ctypes.

Run it with the library built and copied next to this file
(build.sh / build.ps1 do that): python3 examples/python/use.py
"""
import ctypes
import os

here = os.path.dirname(os.path.abspath(__file__))
# Windows: $ID.dll; Linux: lib$ID.so.
lib = ctypes.CDLL(os.path.join(here, "$ID.dll" if os.name == "nt" else "lib$ID.so"))


class Stats(ctypes.Structure):
    _fields_ = [("min", ctypes.c_double), ("max", ctypes.c_double), ("mean", ctypes.c_double)]


# The argument and result types: ctypes assumes int otherwise, which cuts a
# 64-bit value or a pointer.
lib.$ID_version.restype = ctypes.c_uint32
lib.$ID_version.argtypes = []
lib.$ID_add.restype = ctypes.c_int64
lib.$ID_add.argtypes = [ctypes.c_int64, ctypes.c_int64]
lib.$ID_fib.restype = ctypes.c_uint64
lib.$ID_fib.argtypes = [ctypes.c_uint32]
lib.$ID_checksum.restype = ctypes.c_uint32
lib.$ID_checksum.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
lib.$ID_word_count.restype = ctypes.c_size_t
lib.$ID_word_count.argtypes = [ctypes.c_char_p, ctypes.c_size_t]
lib.$ID_stats.restype = ctypes.c_int
lib.$ID_stats.argtypes = [ctypes.POINTER(ctypes.c_double), ctypes.c_size_t, ctypes.POINTER(Stats)]
lib.$ID_counter_new.restype = ctypes.c_void_p
lib.$ID_counter_new.argtypes = [ctypes.c_int64]
lib.$ID_counter_next.restype = ctypes.c_int64
lib.$ID_counter_next.argtypes = [ctypes.c_void_p]
lib.$ID_counter_free.restype = None
lib.$ID_counter_free.argtypes = [ctypes.c_void_p]
# The string comes back as a raw pointer (c_void_p, not c_char_p, which
# would copy it and lose the pointer to free).
lib.$ID_greet.restype = ctypes.c_void_p
lib.$ID_greet.argtypes = [ctypes.c_char_p]
lib.$ID_string_free.restype = None
lib.$ID_string_free.argtypes = [ctypes.c_void_p]

print("version      =", lib.$ID_version())
print("add(2, 3)    =", lib.$ID_add(2, 3))
print("fib(10)      =", lib.$ID_fib(10))

print("checksum     =", hex(lib.$ID_checksum(b"abc", 3)))
text = b"a b  c"
print("word_count   =", lib.$ID_word_count(text, len(text)))

values = (ctypes.c_double * 3)(1, 2, 3)
stats = Stats()
rc = lib.$ID_stats(values, 3, ctypes.byref(stats))
print("stats        = rc", rc, "min", stats.min, "max", stats.max, "mean", stats.mean)
print("stats empty  = rc", lib.$ID_stats(values, 0, ctypes.byref(stats)))
print("stats null   = rc", lib.$ID_stats(None, 3, ctypes.byref(stats)))

counter = lib.$ID_counter_new(5)
print("counter      =", [lib.$ID_counter_next(counter) for _ in range(3)])
lib.$ID_counter_free(counter)
lib.$ID_counter_free(None)  # allowed

greeting = lib.$ID_greet("Final Forge".encode())
print("greet        =", ctypes.string_at(greeting).decode())
lib.$ID_string_free(greeting)
