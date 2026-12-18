"""Calls the Craw shared library from Python with ctypes (no packages to install).

Run it after scripts/build.sh or scripts/build.ps1 has copied the library next to this file:
    python use.py
"""
import ctypes
import os
import sys

here = os.path.dirname(os.path.abspath(__file__))
name = "mathlib.dll" if sys.platform == "win32" else "libmathlib.so"
lib = ctypes.CDLL(os.path.join(here, name))

i64, u64, i32, f64, text = ctypes.c_int64, ctypes.c_uint64, ctypes.c_int32, ctypes.c_double, ctypes.c_void_p

# Declare the signatures once (see include/mathlib.h). The status is the return value.
lib.mathlib_abi_version.restype = ctypes.c_char_p
lib.mathlib_last_error.restype = ctypes.c_char_p
lib.mathlib_add.argtypes = [i64, i64, ctypes.POINTER(i64)]
lib.mathlib_fib.argtypes = [i64, ctypes.POINTER(i64)]
lib.mathlib_is_prime.argtypes = [i64, ctypes.POINTER(i32)]
lib.mathlib_dot.argtypes = [ctypes.POINTER(f64), ctypes.POINTER(f64), ctypes.c_size_t, ctypes.POINTER(f64)]
lib.mathlib_shout.argtypes = [ctypes.c_char_p, ctypes.POINTER(text)]
lib.mathlib_string_free.argtypes = [text]
lib.mathlib_string_free.restype = None
lib.mathlib_counter_new.argtypes = [i64, ctypes.POINTER(u64)]
lib.mathlib_counter_add.argtypes = [u64, i64, ctypes.POINTER(i64)]
lib.mathlib_counter_free.argtypes = [u64]


def call(function, *args, result):
    """Calls function(*args, &out) and returns out; raises RuntimeError with the library's message on failure."""
    out = result()
    if function(*args, ctypes.byref(out)) != 0:
        raise RuntimeError(lib.mathlib_last_error().decode())
    return out.value


print("mathlib ABI", lib.mathlib_abi_version().decode())
print("add(2, 40)   =", call(lib.mathlib_add, 2, 40, result=i64))
print("fib(50)      =", call(lib.mathlib_fib, 50, result=i64))
print("is_prime(97) =", bool(call(lib.mathlib_is_prime, 97, result=i32)))

xs, ys = (f64 * 3)(1.0, 2.0, 3.0), (f64 * 3)(4.0, 5.0, 6.0)
print("dot          =", call(lib.mathlib_dot, xs, ys, 3, result=f64))

pointer = call(lib.mathlib_shout, b"hello from Python", result=text)
print("shout        =", ctypes.string_at(pointer).decode())
lib.mathlib_string_free(pointer)  # the library allocated it, so the library frees it

counter = call(lib.mathlib_counter_new, 10, result=u64)
call(lib.mathlib_counter_add, counter, 5, result=i64)
print("counter      =", call(lib.mathlib_counter_add, counter, 7, result=i64))
lib.mathlib_counter_free(counter)

try:
    call(lib.mathlib_counter_add, counter, 1, result=i64)  # the handle is gone
except RuntimeError as error:
    print("expected error:", error)
