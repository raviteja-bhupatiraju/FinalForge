# $NAME

A shared library with a C ABI, written in Go: `lib$ID.so` on Linux, `$ID.dll` on
Windows. It exports plain C functions that C, C++, Rust, Python (ctypes), C# and
anything else with a C foreign-function interface can call. It is the Go member of a
family of templates that export the same functions, so the languages compare side by side.

## Build

In Final Forge: open the folder, run `go test` in the Test Explorer for the Go logic,
and run `build.sh` (or `build.ps1` on Windows) from a terminal for the library, the C
and Python examples and the ABI test.

On the command line:

    go test ./...                                      # the Go logic
    go build -buildmode=c-shared -o build/lib$ID.so .  # Linux: the library
    go build -buildmode=c-shared -o build\$ID.dll .    # Windows
    ./build.sh                                         # build, copy, check, run all examples

Needs Go (https://go.dev/dl) and a C compiler for cgo: gcc or clang on Linux, MinGW-w64
gcc on Windows (`CGO_ENABLED=1`). `build.ps1` also uses gcc to compile the C example.
The build also writes `build/lib$ID.h`, the header cgo generates; use `include/$ID.h`
instead (it has the documentation and a proper `$ID_Counter`).

## Layout

| File | What |
| --- | --- |
| `exports.go` | the C ABI: `import "C"` and the `//export` functions |
| `logic.go`, `logic_test.go` | the library's Go code, pure Go, tested by `go test` |
| `main.go` | the empty `main` that `-buildmode=c-shared` requires |
| `include/$ID.h` | the C header: signatures, ownership, error codes |
| `examples/c/main.c`, `examples/python/use.py` | callers of every function |
| `tests/abi_test.c` | links against the library and checks known values |
| `build.sh`, `build.ps1` | build, copy next to the examples, run everything |

## Functions

| Function | Does |
| --- | --- |
| `uint32_t $ID_version(void)` | the ABI version, 1 |
| `int64_t $ID_add(int64_t a, int64_t b)` | `a + b`, wrapping |
| `uint64_t $ID_fib(uint32_t n)` | the n-th Fibonacci number (mod 2^64) |
| `uint32_t $ID_checksum(const uint8_t* data, size_t len)` | Adler-32, as in zlib (`"abc"` is `0x024D0127`) |
| `size_t $ID_word_count(const char* utf8, size_t len)` | runs of non-ASCII-whitespace bytes |
| `int $ID_stats(const double* values, size_t count, $ID_Stats* out)` | min, max, mean; 0 ok, 1 empty, 2 null pointer |
| `$ID_Counter* $ID_counter_new(int64_t start)` | a new counter |
| `int64_t $ID_counter_next($ID_Counter*)` | its value, then advances (atomic) |
| `void $ID_counter_free($ID_Counter*)` | releases it; NULL is a no-op |
| `char* $ID_greet(const char* name)` | `"Hello, <name>!"`, a new UTF-8 string |
| `void $ID_string_free(char*)` | releases a string from `$ID_greet`; NULL is a no-op |

`$ID_Stats` is `struct { double min, max, mean; }`.

## Ownership

* Memory the library returns (`$ID_greet`, `$ID_counter_new`) is released only with the
  matching `*_free` function, never with `free()`: `C.CString` and `C.malloc` allocate from
  the C library the Go code was linked with, which may not be the caller's.
* Pointers you pass in are borrowed for the call. The library never keeps them.
* Free once, and not while another thread still uses the handle.

## Go's C ABI: what to know

* **cgo and `-buildmode=c-shared`.** `//export name` right above a function makes it a C
  symbol (the comment must have no space after `//`). The function may only use
  C-compatible types in its signature; here `C.size_t`, `C.double`, `*C.char` and Go's
  fixed-size integers (`int64`, `uint32`, which are `int64_t` and `uint32_t`).
  The file with `//export` may only declare, not define, C functions in its preamble.
* **Pointer-passing rules.** Go memory handed to C must not hold Go pointers, and C must
  not keep a Go pointer after the call returns. So nothing here returns a Go pointer:
  strings are `C.CString` (malloc) copies, and the counter is a Go value kept in Go memory
  and reached through a `runtime/cgo.Handle` stored in a small C allocation. The pointer
  the caller sees is that C allocation.
* **Runtime.** The Go runtime (scheduler, garbage collector) starts when the library is
  loaded, so there is no init function. It stays until the process ends: the library
  cannot be unloaded. Every call crosses the cgo boundary, which costs more than a plain C
  call, so pass arrays rather than call per element.
* **Threads and panics.** Calls may come from any thread. A panic that is not recovered
  terminates the process; the exported functions here do not panic. Do not call back into
  Go from a signal handler.
* **Callbacks** (C function pointers called from Go) need a small C helper in the
  preamble that calls the pointer; Go cannot call a C function pointer directly.
* **Windows.** cgo marks every `//export` function as exported from the `.dll`: no `.def`
  file or `__declspec(dllexport)` is needed. The build needs MinGW-w64 gcc (cgo does not
  use MSVC). MinGW links the `.dll` directly (`gcc main.c $ID.dll`); for MSVC make an import
  library with `gendef $ID.dll` and `dlltool -d $ID.def -l $ID.lib`. cgo uses the C
  calling convention, which is the only one on 64-bit Windows.
* **Linux.** All exported symbols have default visibility; check with
  `nm -D --defined-only build/lib$ID.so | grep ' $ID_'`. Other Go symbols are not exported.
  `-ldflags="-s -w"` makes the library smaller.

## Ideas

Add a function: write it in `logic.go` with a test, wrap it in `exports.go` with
`//export $ID_name`, add the declaration with a doc comment to `include/$ID.h` and
a check to `tests/abi_test.c`.
