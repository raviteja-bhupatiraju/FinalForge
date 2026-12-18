# python-nim

A Python module written in Nim with [nimpy](https://github.com/yglukhov/nimpy):
`src/python_nim.nim` is the module, `tests/test_module.py` its pytest tests.

    nimble build        # makes python_nim.so here (python_nim.pyd on Windows)
    nimble test         # builds it (release) and runs pytest
    python3 -c "import python_nim; print(python_nim.word_count('fast native code'))"

It needs Nim 2 (nimble installs nimpy the first time) and Python 3 with
pytest (`pip install pytest`).  In Final Forge, F9 runs `nimble build`.

## Using it

```python
import python_nim

python_nim.word_count("one two three")          # 3
python_nim.checksum(b"hello")                   # 1335831723 (FNV-1a, 32 bits)
python_nim.checksum("hello")                    # the same: a str is hashed as UTF-8
python_nim.stats([1, 2, 3, 6])                  # {'count': 4, 'mean': 3.0, 'min': 1.0, 'max': 6.0}
python_nim.stats([])                            # ValueError: stats of an empty list

c = python_nim.Counter(5, step=2)
c.increment()                            # 7
c.value()                                # 7
c                                        # Counter(value=7, step=2)
```

## How it works

A Python extension module is a shared library with one exported C
function, `PyInit_<name>`, which Python calls on `import <name>` and
which returns the module object.  `src/config.nims` compiles the Nim
module as a library (`--app:lib`); the `.nimble` file names the result as
Python looks for it (`namedBin`), and nimpy does the rest:

- **Functions.** `{.exportpy.}` on a proc registers it in the module.
  nimpy converts arguments and results: `str` and `string` (UTF-8,
  copied), `list` and `seq`, `dict` and Nim objects or tables, `int`,
  `float`, `bool`.  An argument that does not convert is a `TypeError`.
- **Buffers without copying.** `checksum` takes the argument as a raw
  `PyObject` and asks for a buffer view (`getBuffer`): it reads the
  bytes of a `bytes`, `bytearray` or `memoryview` where they are, and
  releases the view when done (`defer`).
- **Errors.** A Nim exception that escapes an exported proc reaches Python
  as `nimpy.<NimName>`.  To raise a real `ValueError` or `TypeError`,
  `pyError` sets CPython's error indicator and returns NULL, which is how
  every C function of Python reports a failure (`stats([])`).
- **Classes.** A `ref object of PyNimObjectExperimental` is a Python class:
  Python owns the object and nimpy keeps the Nim side alive while Python
  holds a reference.  `initCounter` is `__init__`, `` `$` `` is
  `__repr__`, other procs taking `self: Counter` are methods.  nimpy has
  no properties (so `value` is a method) and reports an exception raised
  in `__init__` as a `TypeError`.
- **Any Python 3.** nimpy finds the Python API in the interpreter that
  loads the module at run time instead of linking a `libpython`, so the
  same build imports in every Python 3 of the machine's architecture.

## On Windows

`nimble build` makes `python_nim.pyd`.  Use a C compiler of the same
architecture as the Python (64-bit), and `python -m pytest tests` (or
`nimble test`) to test.

## Compare

- **Zig: Python Extension (C API)** (File > New Items > Templates) is the
  same module written against CPython's C API by hand, with a property
  and a `ValueError` from `__init__`.
- **Python Extension (PyO3)** is the same idea in Rust, built with
  maturin.
