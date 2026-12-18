# $NAME

A Rust library with a C ABI: `$ID.dll` (plus the import library `$ID.dll.lib`) on Windows, `lib$ID.so` on Linux.
Any language that can call C can use it; `examples/` has a C program and a Python (ctypes) script.

## Build

- In Final Forge: F9 (Cargo builds the `cdylib` and the `rlib`); Tools > Rust runs `cargo test`.
- On the command line: `cargo build --release`, then the library is in `target/release/`.
- `./build.sh` (Linux) or `./build.ps1` (Windows) builds, checks the exports, copies the library into `examples/`
  and runs the C and Python examples.  `cargo test` runs `tests/abi.rs`.

## Functions

Prefix `$ID_`; the header is `include/$ID.h`.

| Function | Does |
| --- | --- |
| `uint32_t version(void)` | The interface version, 1. |
| `int64_t add(int64_t a, int64_t b)` | `a + b`, wrapping. |
| `uint64_t fib(uint32_t n)` | The n-th Fibonacci number; exact to 93. |
| `uint32_t checksum(const uint8_t* data, size_t len)` | Adler-32 (RFC 1950); `abc` is `0x024d0127`. |
| `size_t word_count(const char* utf8, size_t len)` | Runs of non-ASCII-whitespace bytes. |
| `int stats(const double* values, size_t count, $ID_Stats* out)` | min, max, mean; 0 ok, 1 empty, 2 null pointer, 3 internal error. |
| `$ID_Counter* counter_new(int64_t start)` | A counter handle. |
| `int64_t counter_next($ID_Counter*)` | Returns the value, then adds 1 (thread-safe). |
| `void counter_free($ID_Counter*)` | Releases it; NULL is a no-op. |
| `char* greet(const char* name)` | `Hello, <name>!` as a new string. |
| `void string_free(char*)` | Releases a string from `greet`; NULL is a no-op. |

## Ownership

Memory is freed by the side that allocated it.  A string from `greet` goes back to `string_free`, a counter to
`counter_free`; never pass them to C's `free`.  Rust allocated them, with Rust's allocator, which may not be the
C runtime's.  Everything else is borrowed for the call only.  All functions are thread-safe.

## ABI notes

- No panic crosses the boundary: every function runs under `catch_unwind` and returns an error value instead (0,
  NULL, or status 3).  This needs `panic = "unwind"`, the default; with `panic = "abort"` a panic ends the process.
- `#[unsafe(no_mangle)] pub extern "C"` fixes the symbol name and the C calling convention; `#[repr(C)]` fixes the
  layout of `$ID_Stats`.  Change a signature and `include/$ID.h` (written by hand, no cbindgen) in the same commit.
- Windows: a `cdylib` exports every `no_mangle` public function, with no `.def` file or `__declspec(dllexport)`.
  The build also writes the import library `$ID.dll.lib`: link C programs against it and ship the `.dll` beside the
  program.  The Rust standard library is linked in statically; no Rust DLL is needed.
- Linux: the same functions are the dynamic symbols (`nm -D --defined-only lib$ID.so`); Rust hides everything else.
  Programs find the library through `-Wl,-rpath,'$ORIGIN'`, `LD_LIBRARY_PATH` or the system folders.
