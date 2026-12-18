# python-zig

A Python module written in Zig against CPython's C API: `src/python_zig.zig`
is the module, `tests/test_module.py` its pytest tests.

    zig build           # makes zig-out/lib/python_zig.so (python_zig.pyd on Windows)
    zig build test      # builds it and runs pytest on it
    PYTHONPATH=zig-out/lib python3 -c "import python_zig; print(python_zig.word_count('fast native code'))"

It needs Zig (made with 0.17) and Python 3.11 or newer with pytest (`pip
install pytest`); no Python headers.  In Final Forge, F9 runs `zig build`.

## Using it

```python
import python_zig

python_zig.word_count("one two three")          # 3
python_zig.checksum(b"hello")                   # 1335831723 (FNV-1a, 32 bits)
python_zig.checksum("hello")                    # the same: a str is hashed as UTF-8
python_zig.stats([1, 2, 3, 6])                  # {'count': 4, 'mean': 3.0, 'min': 1.0, 'max': 6.0}
python_zig.stats([])                            # ValueError: stats of an empty list

c = python_zig.Counter(5, step=2)
c.increment()                            # 7
c.value                                  # 7 (a read-only property)
python_zig.Counter(step=0)                      # ValueError: step must not be 0
```

## How it works

A Python extension module is a shared library with one exported C
function, `PyInit_<name>`, which Python calls on `import <name>` and which
returns the module object.  Zig speaks the C ABI natively: `export fn
PyInit_python_zig()`, `extern fn` declarations of the CPython functions it
calls, and `extern struct`s laid out as C lays them out.

- **The stable ABI.** Only functions and structures of Python's *limited
  API* (abi3) are used, declared by hand at the top of the file, so no
  `Python.h` is needed and the module imports in every Python from 3.11 on
  without being rebuilt.  On Linux and macOS the library leaves those
  functions undefined: they are found in the interpreter that loads it.
- **References.** Every `PyObject*` a call returns as a *new* reference is
  ours to release with `Py_DecRef` (the iterator in `stats`, each item it
  yields, the class object after adding it to the module); arguments are
  *borrowed*, not released.
- **Errors.** A C API call that fails returns NULL (or -1) with Python's
  error indicator set; the function returns NULL in turn and Python raises
  the exception.  `PyErr_SetString(PyExc_ValueError, ...)` raises our own.
- **Buffers and the GIL.** `checksum` reads a bytes-like object through a
  `Py_buffer` view, without copying, and releases the GIL while it hashes
  (`PyEval_SaveThread`): other Python threads run meanwhile, which is safe
  because the view pins the memory and no Python object is touched.
- **A class.** `Counter` is a heap type made by `PyType_FromSpec` from a
  list of slots: `__init__` (arguments parsed by
  `PyArg_ParseTupleAndKeywords`), `__repr__`, methods and a getter.  Its
  instances are a `PyObject` header followed by Zig fields; Python
  allocates and frees them.

## On Windows

`zig build` makes `zig-out\lib\python_zig.pyd`.  It links `python3.lib`, the
stable ABI's import library, which is in the `libs` folder of the Python
installation; the build asks the Python that runs the tests (`python`, or
`-Dpython=<interpreter>`) where that is.  `-Dpython-libs` names the folder
yourself:

    zig build test
    zig build -Dpython-libs="C:\Python313\libs"

## Compare

- **Nim: Python Extension (nimpy)** (File > New Items > Templates) is the
  same module where nimpy writes the C API code.
- **Python Extension (PyO3)** is the same idea in Rust, built with
  maturin.
