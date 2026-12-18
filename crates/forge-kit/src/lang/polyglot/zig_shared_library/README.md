# $NAME

A shared library with a C ABI, written in Zig: a `.so` on Linux, a `.dll` on
Windows, callable from C, C++, Python (ctypes), Rust, Go and anything else
that loads a C library.  `src/root.zig` is the library, `include/$ID.h` its C
header, `tests/abi.c` a C test of the exported symbols.

## Build

In Final Forge: F9 (`zig build`).  On the command line:

    zig build                                 # zig-out/lib/lib$ID.so (Windows: zig-out/bin/$ID.dll + zig-out/lib/$ID.lib)
    zig build test                            # Zig tests and tests/abi.c, run against the library
    zig build -Doptimize=ReleaseSafe          # ReleaseFast / ReleaseSmall also work
    zig build -Dtarget=x86_64-windows-gnu     # cross-build the .dll from Linux
    bash build.sh                             # build, copy next to the examples, run the C example
    powershell -File build.ps1                # the same on Windows

Examples: `examples/c/main.c` (the build line is in its comment) and
`python3 examples/python/use.py`; both load the library from their own folder.

## Functions

| Function | What it does |
| --- | --- |
| `uint32_t $ID_version(void)` | the ABI version, 1 |
| `int64_t $ID_add(int64_t a, int64_t b)` | a + b, wrapping |
| `uint64_t $ID_fib(uint32_t n)` | n-th Fibonacci number, wrapping past 93 |
| `uint32_t $ID_checksum(const uint8_t* data, size_t len)` | FNV-1a, 32 bits |
| `size_t $ID_word_count(const char* utf8, size_t len)` | runs of non-whitespace bytes |
| `int $ID_stats(const double* values, size_t count, $ID_Stats* out)` | min, max, mean: 0 ok, 1 count is 0, 2 a null pointer |
| `$ID_Counter* $ID_counter_new(int64_t start)` | a counter handle (NULL if out of memory) |
| `int64_t $ID_counter_next($ID_Counter* c)` | its value, then +1 |
| `void $ID_counter_free($ID_Counter* c)` | releases it; NULL is a no-op |
| `char* $ID_greet(const char* name)` | "Hello, name!" as a new string |
| `void $ID_string_free(char* s)` | releases a string from `$ID_greet`; NULL is a no-op |

`$ID_Stats` is `{ double min, max, mean; }` (an `extern struct` in Zig).

## Ownership and threads

- What the library returns, the caller releases with the library's own
  function (`$ID_counter_free`, `$ID_string_free`), once, never with `free()`:
  the library may use another allocator than the caller's C runtime (on
  Windows it always does).  Zig allocates with `std.heap.c_allocator`.
- Pointers passed in are only read during the call and never kept.
- Functions without a handle are pure and thread-safe.  A counter is not
  synchronized: one thread at a time per handle.

## ABI notes

- Nothing crosses the boundary but integers, floats, pointers and `extern`
  structs.  No Zig error, slice, optional or allocator is exposed; failures are
  codes or null.  A Zig panic aborts the process: the functions check what a
  caller can get wrong (null pointers, empty input) and return a code instead.
- `export fn` gives the C calling convention and the exact symbol name
  (`$ID_add`), without Zig's name mangling.  Keep `include/$ID.h` in step with
  `src/root.zig`.
- **Windows**: `export fn` marks the function for the DLL's export table.
  `zig build` also writes the import library `$ID.lib`, which MSVC and `lld`
  link a C program against; MinGW's gcc can link `$ID.dll` directly.  The `.dll`
  must be next to the program (or on `PATH`) when it runs.
- **Linux**: the library's symbols are exported by default; `nm -D
  zig-out/lib/lib$ID.so | grep ' T '` lists them.  Link with `-l$ID -L<folder>`
  and give the program an rpath or set `LD_LIBRARY_PATH`.
