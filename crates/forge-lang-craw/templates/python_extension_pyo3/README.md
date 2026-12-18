# Craw Python extension (PyO3)

A native Python module, `craw_ext`, whose functions and class are written in Craw and exposed to Python with
[PyO3](https://pyo3.rs). It has the same small API as Final Forge's other Python extension templates:

```python
import craw_ext

craw_ext.word_count("a b  c")        # 3
craw_ext.checksum(b"abc")            # 440920331 (0x1a47e90b: FNV-1a, 32 bits, of any bytes-like object)
craw_ext.stats([1, 2, 3])            # {'count': 3, 'min': 1, 'max': 3, 'mean': 2.0}
craw_ext.stats([])                   # ValueError: stats of an empty list
craw_ext.stats([1, "two"])           # ValueError: expected a number, got str

c = craw_ext.Counter(5)              # Counter(start=0, step=1)
c.value, c.increment(), c.increment()   # (5, 6, 7)
```

| File | What it is |
| --- | --- |
| `src/craw_ext.craw` | The Craw functions and the Counter's state functions. |
| `src/rust/py_api.rs` | The PyO3 layer: `#[pymodule]`, `#[pyfunction]`s, the `Counter` class, value conversion. |
| `src/rust/registry.rs` | The registry: how the Craw functions reach Rust (`export!`, `invoke`). |
| `src/rust/bits.rs` | `bit_xor`, a Rust helper that Craw code imports (Craw has no bitwise operators). |
| `craw.toml` | The project, and the `pyo3` dependency. |
| `tests/test_module.py`, `tests/conftest.py` | pytest tests of the module. |
| `scripts/build.sh`, `scripts/build.ps1` | The build. |

## Build and test

- In Final Forge: **Build** (F9). It runs the script below; nothing is run afterwards because a module is not a program.
- Linux: `bash scripts/build.sh` (or `bash scripts/build.sh debug`)
- Windows: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build.ps1` (or add `-Profile debug`)

The module is `dist/craw_ext.so` (Linux) or `dist\craw_ext.pyd` (Windows). Test it with pytest, in a virtual environment if you like:

```
python -m venv .venv && .venv/bin/pip install pytest      (Windows: .venv\Scripts\pip)
.venv/bin/python -m pytest                                 (the tests put dist/ on the import path)
PYTHONPATH=dist python3 -c "import craw_ext; print(craw_ext.word_count('one two three'))"
```

The first build downloads pyo3 from crates.io and builds it (a minute or two); later builds reuse it.

**Requirements:** Python 3.9 or newer (the module uses the stable ABI, `abi3-py39`, so one build imports in every
newer Python of the same platform), Rust, the Craw tools (`craw` on the `PATH`, or in `$CRAW`), and `python3`
on the `PATH` at build time (PyO3 reads its settings from it). On Windows the build also needs `python3.lib`, which ships with
the python.org installer in `libs\`.

## How it works (and what Craw cannot do yet)

`craw build` only makes programs: it has no library mode, and Craw has no `export` syntax. A Craw `def` is a
closure inside the generated `craw_main`, not a Rust item, so `#[pyfunction]` cannot be put on it. So:

1. Craw functions are registered, by name, from a `rust:` block at the end of `src/craw_ext.craw`:
   `registry::export!(word_count, checksum, ...)`. `src/rust/registry.rs` keeps them.
2. A `#[pyfunction]` in `src/rust/py_api.rs` converts its Python arguments to Craw values, calls the registered
   function (`call("word_count", ...)`) and converts the result back. A function that returns `Err("message")`
   raises `ValueError`; a Craw runtime error (a type error, an index out of range) raises `RuntimeError`.
3. The build (`scripts/build.*`) runs `craw build`, which fetches and builds pyo3 from the `[dependencies]` of
   `craw.toml` (Craw links such crates into its programs) and writes the Rust of the project, then has `rustc` compile
   that Rust again with `--crate-type cdylib`, against the same runtime and crates. `craw_ext.so` is that library, renamed so that Python
   finds it. No Cargo wrapper and no maturin are needed because `rustc` can link the crates that Craw built.

Craw lacks, and the design works around: a library build mode and an export marker (hence the scripts and the
registry); bitwise operators (`checksum` imports `bit_xor` from `src/rust/bits.rs`); a whitespace `split()`
(`word_count` walks the characters); `min`, `max` and `sorted` (`stats` loops); a type test (`stats` gets its
numbers already checked by the layer).

Why `export!` is a Rust macro and not a Craw one: Craw's `macro` and `template` expand to a fixed number of
arguments (no `export a, b, c` list), cannot turn a name into a string, and do not substitute into a `rust:` block
(`stringify!(name)` inside one stays `"name"`). So the list is a `macro_rules!` in `registry.rs` that the `rust:` block calls.

## Add a Craw function to the module

1. Write `def name(...)` in `src/craw_ext.craw` and add `name` to the `registry::export!(...)` list at its end (one name, one place).
2. Add a `#[pyfunction]` to `src/rust/py_api.rs` that calls it (copy `word_count` or `stats`) and a `m.add_function(wrap_pyfunction!(...))` line in the `#[pymodule]`.
3. Add a test to `tests/test_module.py`, build, and run pytest.

To rename the module, rename `src/craw_ext.craw` (the library takes the file's name), `entry` and `name` in `craw.toml`,
the `#[pymodule] fn craw_ext`, `craw_ext` in the scripts and the tests.

## Types, threads and ownership

- Python `int`, `float`, `bool`, `str`, `None`, `list` and `tuple` convert to Craw `Int` (64-bit), `Float`, `Bool`, `String`,
  `None`, `List`, and results convert back (a Craw dict becomes a `dict`). `bytes`, `bytearray`, `memoryview` and other
  buffers are copied into a list of byte values (the stable ABI has no buffer API before Python 3.11, so the layer
  asks Python for `memoryview(data).tobytes()`). Data classes and closures do not cross; keep them behind a Python object, as `Counter` does.
- **Ownership.** A `Counter` owns its state: a Craw dict, held by the Python object and freed with it. Every call passes the dict
  to a Craw function; two counters never share state.
- **Threads.** Craw values are not `Send` (they use `Rc`), so `Counter` is `#[pyclass(unsendable)]`: Python raises
  an error when another thread touches a counter it did not create. Module functions run on any thread, and each thread runs
  its own copy of the Craw program (its top level runs once on that thread's first call). They hold the GIL while they run, so they do not
  run in parallel.
- **Errors.** The default panic message of a Craw runtime error is also printed to stderr.
- **Size.** The module carries the Craw runtime (about 6 MB in a Linux Release build). Every argument is converted on each call, so
  export coarse functions (a list in, a result out) rather than many tiny ones.
- **Build.** The scripts depend on craw's cache layout (`rt-<profile>-*/libcraw_rt.rlib`, `src/.craw/deps-<profile>/`) and on `craw build`
  writing `src/.craw/craw_ext.rs`. A `craw build --lib` with an `export` marker on functions would make them unnecessary.
- Cross-compiling is not set up; build on the platform you ship for. macOS is untested.
