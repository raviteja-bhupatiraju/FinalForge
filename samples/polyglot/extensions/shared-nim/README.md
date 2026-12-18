# shared-nim

A shared library with a C ABI, written in Nim: a `.so` on Linux, a `.dll` on
Windows, callable from C, C++, Python (ctypes), Rust, Go and anything else
that loads a C library.  `src/shared_nim.nim` is the library, `include/shared_nim.h` its C
header, `tests/` its tests.

## Build

In Final Forge: F9 (`nimble build`).  On the command line:

    nimble build -d:release                   # libshared_nim.so beside this file (Windows: shared_nim.dll)
    nimble test                               # the unit tests, tests/test_shared_nim.nim
    python3 tests/abi_test.py                 # the built library's symbols and results, through ctypes
    bash build.sh                             # build, copy next to the examples, run the C example
    powershell -File build.ps1                # the same on Windows (needs MinGW's gcc, which Nim uses there)

Examples: `examples/c/main.c` (the build line is in its comment) and
`python3 examples/python/use.py`; both load the library from their own folder.
`src/shared_nim.nims` holds the compiler flags: `--app:lib --noMain --mm:arc`.

## Functions

| Function | What it does |
| --- | --- |
| `uint32_t shared_nim_version(void)` | the ABI version, 1 |
| `int64_t shared_nim_add(int64_t a, int64_t b)` | a + b, wrapping |
| `uint64_t shared_nim_fib(uint32_t n)` | n-th Fibonacci number, wrapping past 93 |
| `uint32_t shared_nim_checksum(const uint8_t* data, size_t len)` | FNV-1a, 32 bits |
| `size_t shared_nim_word_count(const char* utf8, size_t len)` | runs of non-whitespace bytes |
| `int shared_nim_stats(const double* values, size_t count, shared_nim_Stats* out)` | min, max, mean: 0 ok, 1 count is 0, 2 a null pointer |
| `shared_nim_Counter* shared_nim_counter_new(int64_t start)` | a counter handle (NULL if out of memory) |
| `int64_t shared_nim_counter_next(shared_nim_Counter* c)` | its value, then +1 |
| `void shared_nim_counter_free(shared_nim_Counter* c)` | releases it; NULL is a no-op |
| `char* shared_nim_greet(const char* name)` | "Hello, name!" as a new string |
| `void shared_nim_string_free(char* s)` | releases a string from `shared_nim_greet`; NULL is a no-op |

`shared_nim_Stats` is `{ double min, max, mean; }` (a `{.bycopy.}` object in Nim).

## Ownership and threads

- What the library returns, the caller releases with the library's own
  function (`shared_nim_counter_free`, `shared_nim_string_free`), once, never with `free()`.
  Nim allocates it with `allocShared`, a thread-safe heap that is not
  garbage-collected, so nothing moves or is collected behind the caller's back.
- Pointers passed in are only read during the call and never kept.
- Functions without a handle are pure and thread-safe.  A counter is not
  synchronized: one thread at a time per handle.

## ABI notes

- **NimMain**: `--noMain` leaves out `main` but the library still has a
  `NimMain` that initializes the Nim runtime and the modules.  These functions
  need none of that (constants and `allocShared` only), so a C or Python caller
  can use them at once.  If you add global state with a runtime initializer
  (a `string` or `seq` global, a `threadvar`, a module that has one), call
  `void NimMain(void);` once, before the first call, from one thread.
- **No exceptions across the boundary**: `{.push raises: [].}` in the source
  makes the compiler reject a proc that can raise.  Return a code or nil instead.
- `{.exportc: "name", dynlib, cdecl.}` gives the exact C symbol and calling
  convention; `--mm:arc` keeps memory management deterministic (no tracing
  collector, so no thread to register).  Exported procs take C types only
  (`cstring`, `ptr`, `cint`, `csize_t`, a `{.bycopy.}` object), never `string`
  or `seq`.
- **Windows**: `dynlib` makes the function a DLL export.  The build writes the
  MinGW import library `libshared_nim.dll.a` next to `shared_nim.dll`; gcc can also link the
  `.dll` directly.  MSVC's `cl` needs a `.lib`: make one with
  `dlltool -d` or `lib /def` from the export list.  The `.dll` must be next to
  the program (or on `PATH`) when it runs.
- **Linux**: the exported procs are the library's visible symbols
  (`nm -D libshared_nim.so | grep ' T '`).  Link with `-lshared_nim -L<folder>` and give the
  program an rpath or set `LD_LIBRARY_PATH`.
