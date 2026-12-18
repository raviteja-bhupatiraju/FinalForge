# $NAME

A C++ library with a C ABI: `$ID.dll` (plus the import library `$ID.lib`) on Windows, `lib$ID.so` on Linux.
Any language that can call C can use it; `examples/` has a C program and a Python (ctypes) script.

## Build

- In Final Forge: F9 builds the CMake project; Tools > C++ (or `ctest --test-dir build`) runs the test.
- On the command line: `cmake -S . -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build`.
- `./build.sh` (Linux) or `./build.ps1` (Windows) builds, runs the test, checks the exports, copies the library
  into `examples/` and runs the C and Python examples.

## Functions

Prefix `$ID_`; the header is `include/$ID.h`.

| Function | Does |
| --- | --- |
| `uint32_t version(void)` | The interface version, 1. |
| `int64_t add(int64_t a, int64_t b)` | `a + b`, wrapping. |
| `uint64_t fib(uint32_t n)` | The n-th Fibonacci number; exact to 93. |
| `uint32_t checksum(const uint8_t* data, size_t len)` | Adler-32 (RFC 1950); `abc` is `0x024d0127`. |
| `size_t word_count(const char* utf8, size_t len)` | Runs of non-ASCII-whitespace bytes. |
| `int stats(const double* values, size_t count, $ID_Stats* out)` | min, max, mean; 0 ok, 1 empty, 2 null pointer. |
| `$ID_Counter* counter_new(int64_t start)` | A counter handle. |
| `int64_t counter_next($ID_Counter*)` | Returns the value, then adds 1 (thread-safe). |
| `void counter_free($ID_Counter*)` | Releases it; NULL is a no-op. |
| `char* greet(const char* name)` | `Hello, <name>!` as a new string. |
| `void string_free(char*)` | Releases a string from `greet`; NULL is a no-op. |

## Ownership

Memory is freed by the side that allocated it.  A string from `greet` goes back to `string_free`, a counter to
`counter_free`; never pass them to C's `free` (the library allocated them with `new`, and on Windows the program
and the DLL may use different C runtimes).  Everything else is borrowed for the call only.  All functions are
thread-safe.

## ABI notes

- The interface is plain C: `extern "C"` functions (no name mangling), fixed-width integers, a plain struct and an
  opaque handle; no C++ types appear in the header.  No exception crosses the boundary: the functions are
  `noexcept` and the ones that allocate catch `std::bad_alloc` (they return NULL).  Do not throw from callbacks you
  add, and do not build the library with a different exception model than its users.
- `include/$ID_export.h` defines `$UPPER_API`: `__declspec(dllexport)` while the library is built (CMake defines
  `$UPPER_BUILDING` for the target) and `__declspec(dllimport)` in programs that include the header; on GCC and
  Clang `__attribute__((visibility("default")))`, with the library compiled `-fvisibility=hidden` so only marked
  functions are exported.  Define `$UPPER_STATIC` to build or use it as a static library.
- Windows: link C programs against the import library `$ID.lib` and ship `$ID.dll` beside the program (or on the
  `PATH`).  With MinGW you can link the DLL directly.  Build the DLL and its users with compatible compilers if
  you pass anything but the plain C types.
- Linux: check what is exported with `nm -D --defined-only lib$ID.so`.  Programs find the library through
  `-Wl,-rpath,'$ORIGIN'`, `LD_LIBRARY_PATH` or the system folders.
