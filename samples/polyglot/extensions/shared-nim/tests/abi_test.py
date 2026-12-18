"""Checks the built library from outside, through ctypes: that every symbol
is exported and that the results are right.

    nimble build && python3 tests/abi_test.py
"""
import ctypes
import os
import unittest

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
lib = ctypes.CDLL(os.path.join(root, "shared_nim.dll" if os.name == "nt" else "libshared_nim.so"))


class Stats(ctypes.Structure):
    _fields_ = [("min", ctypes.c_double), ("max", ctypes.c_double), ("mean", ctypes.c_double)]


def fn(name, restype, *argtypes):
    f = getattr(lib, "shared_nim_" + name)  # AttributeError: the symbol is not exported
    f.restype, f.argtypes = restype, list(argtypes)
    return f


version = fn("version", ctypes.c_uint32)
add = fn("add", ctypes.c_int64, ctypes.c_int64, ctypes.c_int64)
fib = fn("fib", ctypes.c_uint64, ctypes.c_uint32)
checksum = fn("checksum", ctypes.c_uint32, ctypes.c_char_p, ctypes.c_size_t)
word_count = fn("word_count", ctypes.c_size_t, ctypes.c_char_p, ctypes.c_size_t)
stats = fn("stats", ctypes.c_int, ctypes.POINTER(ctypes.c_double), ctypes.c_size_t, ctypes.POINTER(Stats))
counter_new = fn("counter_new", ctypes.c_void_p, ctypes.c_int64)
counter_next = fn("counter_next", ctypes.c_int64, ctypes.c_void_p)
counter_free = fn("counter_free", None, ctypes.c_void_p)
greet = fn("greet", ctypes.c_void_p, ctypes.c_char_p)
string_free = fn("string_free", None, ctypes.c_void_p)


class Abi(unittest.TestCase):
    def test_numbers(self):
        self.assertEqual(version(), 1)
        self.assertEqual(add(2, 3), 5)
        self.assertEqual(fib(10), 55)

    def test_buffers(self):
        self.assertEqual(checksum(b"abc", 3), 0x1A47E90B)
        self.assertEqual(word_count(b"a b  c", 6), 3)

    def test_stats(self):
        values = (ctypes.c_double * 3)(1, 2, 3)
        out = Stats()
        self.assertEqual(stats(values, 3, ctypes.byref(out)), 0)
        self.assertEqual((out.min, out.max, out.mean), (1, 3, 2))
        self.assertEqual(stats(values, 0, ctypes.byref(out)), 1)
        self.assertEqual(stats(None, 3, ctypes.byref(out)), 2)
        self.assertEqual(stats(values, 3, None), 2)

    def test_counter(self):
        c = counter_new(5)
        self.assertEqual([counter_next(c) for _ in range(3)], [5, 6, 7])
        counter_free(c)
        counter_free(None)

    def test_strings(self):
        p = greet(b"Final Forge")
        self.assertEqual(ctypes.string_at(p), b"Hello, Final Forge!")
        string_free(p)
        string_free(None)


if __name__ == "__main__":
    unittest.main()
