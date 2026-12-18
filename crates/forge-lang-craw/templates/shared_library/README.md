# Craw shared library with a C ABI

A `.dll` (Windows) or `.so` (Linux) written in Craw that anything with a C FFI can call: C and C++, Rust,
Python (`ctypes`), C# (P/Invoke), Go (cgo), and so on.

| File | What it is |
| --- | --- |
| `src/mathlib.craw` | The Craw functions: `add`, `fib`, `is_prime`, `dot`, `shout`, and a counter. |
| `src/rust/c_api.rs` | The C layer: the `extern "C"` functions that export them. |
| `include/mathlib.h` | The C header. |
| `examples/c/main.c`, `examples/python/use.py` | Programs that call the library. |
| `scripts/build.sh`, `scripts/build.ps1` | The build. |

## Build

- In Final Forge: **Build** (F9). It runs the script below; nothing is run afterwards because a library is not a program.
- Linux: `bash scripts/build.sh` (or `bash scripts/build.sh debug`)
- Windows: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build.ps1` (or add `-Profile debug`)

The library is `dist/libmathlib.so` on Linux, and `dist/mathlib.dll` plus its import library `dist/mathlib.dll.lib`
on Windows. The script also copies them into `examples/c/` and `examples/python/`. Needs `craw` (on the `PATH`, or
in `$CRAW`) and Rust (`rustc`).

## How it works (and what Craw cannot do yet)

`craw build` only makes programs: it has no library mode, and Craw has no `export` syntax. So the template builds
the library in two steps (`scripts/build.*`):

1. `craw build src/mathlib.craw` writes `src/.craw/mathlib.rs` (the generated Rust, with `src/rust/c_api.rs` as one
   of its modules) and compiles it as a program. That checks the whole project, and it builds and caches the Craw
   runtime (`craw_rt`, an rlib) in craw's cache folder (`~/.cache/craw`, `%LOCALAPPDATA%\Craw\cache`, or `$CRAW_CACHE`).
2. `rustc --crate-type cdylib` compiles the same generated file again, against that runtime. The `#[unsafe(no_mangle)]
   pub extern "C"` functions of `c_api.rs` become the library's exported symbols. The program's own `main` is unused.

Craw functions are values inside the generated program (they are not Rust items), so `c_api.rs` cannot name them.
The `rust:` block at the end of `mathlib.craw` lists them once, `c_api::export!(add, fib, ...)`, and that hands each
function to the registry under its own name. A C function then converts its arguments to Craw values, calls the
registered function and converts the result back. To export a new function:

1. write `def name(...)` in `src/mathlib.craw` and add `name` to the `c_api::export!(...)` list at its end (one name, one place);
2. add `pub unsafe extern "C" fn mathlib_name(...)` to `src/rust/c_api.rs` (copy `mathlib_add` or `mathlib_shout`);
3. declare it in `include/mathlib.h`.

Why `export!` is a Rust macro and not a Craw one: Craw's `macro` and `template` expand to a fixed number of
arguments (no `export a, b, c, d` list), cannot turn a name into a string, and do not substitute into a `rust:`
block (`stringify!(name)` inside one stays `"name"`). So the list is a `macro_rules!` in `c_api.rs`
that the `rust:` block calls.

To rename the library, rename `src/mathlib.craw` (the library takes the file's name), `entry` in `craw.toml`, the
`mathlib_` prefix, the header and the scripts.

## The exported functions

All return a status: `0` is ok, `1` failed (`mathlib_last_error()` says why). The result goes through the out pointer.

| Function | Meaning |
| --- | --- |
| `mathlib_abi_version() -> const char *` | `"1.0"`; static. |
| `mathlib_last_error() -> const char *` | Message of the last failed call on this thread; valid until the next call; do not free. |
| `mathlib_add(a, b, *out)` | `int64_t` sum. |
| `mathlib_fib(n, *out)` | `int64_t`, exact up to `fib(92)`. |
| `mathlib_is_prime(n, *out)` | `int32_t` 1 or 0. |
| `mathlib_dot(xs, ys, len, *out)` | `double` dot product of two `double` arrays of `len` elements (copied into Craw lists). |
| `mathlib_shout(text, **out)` | Upper-cases and appends `!`; `*out` is a new string. |
| `mathlib_string_free(s)` | Releases a string returned by the library. NULL is allowed. |
| `mathlib_counter_new(start, *handle)` | A counter behind an opaque `uint64_t` handle (never 0). |
| `mathlib_counter_add(handle, by, *out)` | Adds and writes the new value. |
| `mathlib_counter_free(handle)` | Releases the counter. |

## Types and ownership

- Integers are `int64_t`, floats are `double`, booleans are `int32_t` (1 or 0). Craw `Int`, `Float` and `Bool`
  map to them directly. In a Release build integer arithmetic wraps on overflow; a Debug build reports an error.
- Text is NUL-terminated UTF-8 (`const char *` in, `char *` out). Text that the library returns belongs to the
  library's allocator: release it with `mathlib_string_free`, never with `free`. Text you pass in is only read during the call.
- Arrays are a pointer and a length (`const double *`, `size_t`). The library copies them; it keeps no pointer.
- A handle is an opaque number. Release each handle once with its `_free` function. Using a freed or unknown
  handle is an error status, not a crash.
- Craw lists, dicts, data classes and closures do not cross the ABI. Keep them behind a handle (see the counter)
  or convert them to the types above.

## Limits

- **Threads.** Craw values are not thread safe, so every thread that calls the library gets its own Craw program
  (its top level runs once on that thread's first call), with its own state, handles and last error. Call
  a handle's functions on the thread that created it.
- **Errors.** A Craw runtime error (type error, index out of range, overflow in Debug, ...) becomes status `1`
  with the message; the default panic message is also printed to stderr. A crash in your own Rust code in
  `c_api.rs` is your responsibility.
- **Size.** The library carries the Craw runtime (a few MB, 5.6 MB in a Linux Release build).
  Calls convert every argument, so export coarse functions (an array in, an array out) rather than many tiny ones.
- **Build.** It depends on craw's cache layout (`rt-<profile>-*/libcraw_rt.rlib`) and on `craw build` writing
  `src/.craw/mathlib.rs`. A `craw build --lib` (or a `--crate-type cdylib`) with an `export` marker on functions
  would make the scripts unnecessary.
- 32-bit targets and cross-compiling are not set up; build on the platform you ship for.

## Calling it

**C.** From `examples/c` (after a build):

```
Linux:          gcc main.c -I../../include -L. -lmathlib -Wl,-rpath,'$ORIGIN' -o main && ./main
Windows MinGW:  gcc main.c -I../../include mathlib.dll -o main.exe && main.exe
Windows MSVC:   cl main.c /I..\..\include mathlib.dll.lib && main.exe
```

**Python.** `python examples/python/use.py` loads `libmathlib.so` or `mathlib.dll` with `ctypes`.

**Rust.** `unsafe extern "C" { fn mathlib_add(a: i64, b: i64, out: *mut i64) -> i32; }` and link with
`#[link(name = "mathlib")]` and `-L dist` (on Windows the import library is `mathlib.dll.lib`).

**C#.**

```csharp
[DllImport("mathlib", CallingConvention = CallingConvention.Cdecl)]
static extern int mathlib_add(long a, long b, out long result);
```
