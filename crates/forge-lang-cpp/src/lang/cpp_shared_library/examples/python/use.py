"""Calls every function of the library through ctypes.

Run build.sh / build.ps1 first (they copy the library into examples/), then: python3 examples/python/use.py
"""

import ctypes
import os

HERE = os.path.dirname(os.path.abspath(__file__))
NAME = "$ID.dll" if os.name == "nt" else "lib$ID.so"
lib = ctypes.CDLL(os.path.join(HERE, "..", NAME))


class Stats(ctypes.Structure):
    _fields_ = [("min", ctypes.c_double), ("max", ctypes.c_double), ("mean", ctypes.c_double)]


def declare(name, restype, *argtypes):
    f = getattr(lib, "$ID_" + name)
    f.restype, f.argtypes = restype, list(argtypes)
    return f


version = declare("version", ctypes.c_uint32)
add = declare("add", ctypes.c_int64, ctypes.c_int64, ctypes.c_int64)
fib = declare("fib", ctypes.c_uint64, ctypes.c_uint32)
checksum = declare("checksum", ctypes.c_uint32, ctypes.c_char_p, ctypes.c_size_t)
word_count = declare("word_count", ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t)
stats = declare("stats", ctypes.c_int, ctypes.POINTER(ctypes.c_double), ctypes.c_size_t, ctypes.POINTER(Stats))
counter_new = declare("counter_new", ctypes.c_void_p, ctypes.c_int64)
counter_next = declare("counter_next", ctypes.c_int64, ctypes.c_void_p)
counter_free = declare("counter_free", None, ctypes.c_void_p)
# The string comes back as a raw pointer (c_void_p), not c_char_p: ctypes would copy a c_char_p and lose
# the pointer the library needs back in string_free.
greet = declare("greet", ctypes.c_void_p, ctypes.c_char_p)
string_free = declare("string_free", None, ctypes.c_void_p)


def stats_of(numbers):
    array = (ctypes.c_double * len(numbers))(*numbers)
    out = Stats()
    return stats(array, len(numbers), ctypes.byref(out)), out


def main():
    print("version      =", version())
    print("add(2, 3)    =", add(2, 3))
    print("fib(10)      =", fib(10))
    print("checksum     = 0x%08x" % checksum(b"abc", 3))
    print("word_count   =", word_count(b"a b  c", 6))
    rc, st = stats_of([1.0, 2.0, 3.0])
    print("stats        = rc %d, min %g, max %g, mean %g" % (rc, st.min, st.max, st.mean))
    print("stats(empty) = rc", stats_of([])[0])
    counter = counter_new(5)
    print("counter      =", *(counter_next(counter) for _ in range(3)))
    counter_free(counter)
    pointer = greet("Python".encode())
    print("greet        =", ctypes.string_at(pointer).decode())
    string_free(pointer)
    assert add(2, 3) == 5 and fib(10) == 55 and word_count(b"a b  c", 6) == 3 and rc == 0
    print("ok")


if __name__ == "__main__":
    main()
