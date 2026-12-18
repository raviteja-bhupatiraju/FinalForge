"""Calls every function of the $NAME library through ctypes.

    python3 examples/python/use.py [path/to/library]

The library is looked for next to this script, then in examples/c, then in the
current folder.
"""
import ctypes
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
LIBRARY = "$ID.dll" if os.name == "nt" else "lib$ID.so"


class Stats(ctypes.Structure):
    _fields_ = [("min", ctypes.c_double), ("max", ctypes.c_double), ("mean", ctypes.c_double)]


class Counter(ctypes.Structure):
    """Opaque: only ever used through a pointer."""


def find_library():
    if len(sys.argv) > 1:
        return sys.argv[1]
    for folder in (HERE, os.path.join(HERE, "..", "c"), os.getcwd()):
        path = os.path.join(folder, LIBRARY)
        if os.path.isfile(path):
            return path
    sys.exit(f"{LIBRARY} not found: run build.sh (build.ps1 on Windows) first")


def declare(lib):
    """Gives every function its argument and result types (ctypes assumes int otherwise)."""
    c = ctypes
    sig = {
        "$ID_init": ([], c.c_int),
        "$ID_shutdown": ([], None),
        "$ID_version": ([], c.c_uint32),
        "$ID_add": ([c.c_int64, c.c_int64], c.c_int64),
        "$ID_fib": ([c.c_uint32], c.c_uint64),
        "$ID_checksum": ([c.c_char_p, c.c_size_t], c.c_uint32),
        "$ID_word_count": ([c.c_char_p, c.c_size_t], c.c_size_t),
        "$ID_stats": ([c.POINTER(c.c_double), c.c_size_t, c.POINTER(Stats)], c.c_int),
        "$ID_counter_new": ([c.c_int64], c.POINTER(Counter)),
        "$ID_counter_next": ([c.POINTER(Counter)], c.c_int64),
        "$ID_counter_free": ([c.POINTER(Counter)], None),
        # c_void_p, not c_char_p: ctypes would copy a c_char_p result and lose the
        # pointer that $ID_string_free needs.
        "$ID_greet": ([c.c_char_p], c.c_void_p),
        "$ID_string_free": ([c.c_void_p], None),
    }
    for name, (args, result) in sig.items():
        fn = getattr(lib, name)
        fn.argtypes, fn.restype = args, result


def main():
    lib = ctypes.CDLL(find_library())
    declare(lib)
    if lib.$ID_init() != 0:
        sys.exit("$ID_init failed")

    print("version    =", lib.$ID_version())
    print("add(2, 3)  =", lib.$ID_add(2, 3))
    print("fib(10)    =", lib.$ID_fib(10))
    print("checksum   =", hex(lib.$ID_checksum(b"abc", 3)), "(Adler-32 of 'abc')")
    text = "a b  c".encode("utf-8")
    print("word_count =", lib.$ID_word_count(text, len(text)))

    values = (ctypes.c_double * 3)(1.0, 2.0, 3.0)
    stats = Stats()
    rc = lib.$ID_stats(values, 3, ctypes.byref(stats))
    print("stats      = rc", rc, "min", stats.min, "max", stats.max, "mean", stats.mean)
    print("stats({})  = rc", lib.$ID_stats(values, 0, ctypes.byref(stats)))

    counter = lib.$ID_counter_new(5)
    print("counter    =", [lib.$ID_counter_next(counter) for _ in range(3)])
    lib.$ID_counter_free(counter)

    ptr = lib.$ID_greet("Ada".encode("utf-8"))
    greeting = ctypes.string_at(ptr).decode("utf-8")
    lib.$ID_string_free(ptr)
    print("greet      =", greeting)

    assert lib.$ID_add(2, 3) == 5 and lib.$ID_fib(10) == 55
    assert lib.$ID_checksum(b"abc", 3) == 0x024D0127
    assert lib.$ID_word_count(text, len(text)) == 3
    assert (rc, stats.min, stats.max, stats.mean) == (0, 1.0, 3.0, 2.0)
    assert greeting == "Hello, Ada!"
    lib.$ID_shutdown()
    print("ok")


if __name__ == "__main__":
    main()
