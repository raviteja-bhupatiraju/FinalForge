# $NAME

A shared library with a C ABI, written in Haskell: `lib$ID.so` on Linux, `$ID.dll` on
Windows. It exports plain C functions that C, C++, Rust, Python (ctypes), C# and anything
else with a C foreign-function interface can call. It is the Haskell member of a family of
templates that export the same functions, so the languages compare side by side.

## Build

In Final Forge: the Test Explorer runs the Haskell tests (`cabal test`); run `build.sh`
(`build.ps1` on Windows) from a terminal for the library, the C and Python examples and the
ABI test.

On the command line:

    cabal test                       # the Haskell logic (tests/Spec.hs)
    cabal build $NAME:flib:$ID     # the library, under dist-newstyle/
    ./build.sh                       # build, copy next to the examples, check, run all examples

Needs GHC and cabal (ghcup installs them) and gcc: the C stub, the C example and the ABI test
use it. On Windows GHC ships its own MinGW toolchain (`ghcup run --mingw-path`, or an MSYS2
shell), and `build.ps1` uses `gcc` from it or from MinGW-w64.

## Layout

| File | What |
| --- | --- |
| `$NAME.cabal` | the package: a `foreign-library $ID` (`type: native-shared`) and a test suite |
| `src/Exports.hs` | the C ABI: `foreign export ccall` for every function |
| `src/Logic.hs` | the library's Haskell code: plain functions, no foreign types |
| `cbits/runtime.c` | `$ID_init` / `$ID_shutdown`: `hs_init` and `hs_exit` |
| `include/$ID.h` | the C header: signatures, ownership, error codes, runtime rules |
| `examples/c/main.c`, `examples/python/use.py` | callers of every function |
| `tests/Spec.hs`, `tests/abi_test.c` | the Haskell tests; the C test of the exported symbols |
| `build.sh`, `build.ps1` | build, copy next to the examples, run everything |

## Functions

| Function | Does |
| --- | --- |
| `int $ID_init(void)` | starts the GHC runtime; call first, once |
| `void $ID_shutdown(void)` | stops it; call after the last call |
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

* The counter handle is a GHC `StablePtr`: an opaque token, not an address you may
  dereference. Release it with `$ID_counter_free`, once.
* `$ID_greet` returns a `malloc`ed string; release it with `$ID_string_free`. (On Windows
  the library and your program may use different C runtimes, so never `free()` it yourself.)
* Pointers you pass in are borrowed for the call. The library never keeps them, and it reads
  the byte and double arrays in place or copies them: it never writes to them.

## Haskell's C ABI: what to know

* **`foreign export ccall "name" f :: ...`** makes `f` a C function called `name`. Only
  FFI types are allowed in the signature: `Int64`, `Word32`, `CInt`, `CSize`, `Ptr a`,
  `StablePtr a`. A function without `IO` in its type is pure (`$ID_add`).
* **The runtime must be started.** A Haskell library has a runtime system (scheduler,
  garbage collector) that a C program does not start. `$ID_init` calls `hs_init`, and
  `$ID_shutdown` calls `hs_exit`. Call `$ID_init` first; calling an export before it
  crashes. After `hs_exit` the runtime cannot be restarted in the same process, so
  `$ID_init` then returns 1. Python's ctypes example calls `$ID_shutdown` at the end.
* **Threads.** The library is linked with `-threaded`: exports can be called from any OS thread
  (each call runs in a bound thread). Without `-threaded` all calls must come from the thread
  that called `hs_init`.
* **Exceptions** must not cross the boundary: an uncaught one terminates the process.
  Catch them in `Exports.hs` (`Control.Exception.try`) and return an error code instead.
* **Memory.** Haskell values never leave the library: C gets `malloc` memory (strings) or a
  `StablePtr` (a table slot that keeps the value alive until `freeStablePtr`). Pointers
  into C memory (`bytesAt`) are valid only during the call.
* **Strings** are converted with `GHC.Foreign` and `utf8`; `Foreign.C.String`'s functions
  use the locale encoding, which is not always UTF-8.
* **`foreign-library` in cabal.** `type: native-shared` builds `lib$ID.so` (`$ID.dll` on
  Windows). `lib-version-info: 1:0:0` adds a soname version on Linux. The component is
  named `$ID` (not the package name) so the file name and its soname match the C symbols.
* **Deploying on Linux.** The `.so` is linked against GHC's shared libraries (`libHSbase`,
  `libHSrts_thr`, ... and `libgmp`); its RUNPATH points into the GHC installation it was
  built with, so it runs on this machine as is. On another machine copy those `libHS*.so`
  files next to it (and set an `$ORIGIN` RUNPATH, or `LD_LIBRARY_PATH`), or install the same
  GHC. Cabal's `options: standalone` (runtime linked in) does not work on Linux with GHC's
  static libraries, which are not position independent: the link fails.
* **Windows.** Cabal exports the `foreign export` symbols from the `.dll` itself: no `.def`
  file. A `.dll` made by GHC can bring a DllMain that calls `hs_init`; this template keeps
  `$ID_init` explicit so Linux and Windows behave alike. MinGW links the `.dll`
  directly (`gcc main.c $ID.dll`); for MSVC make an import library with `gendef` and `dlltool`.
* **Linux.** The exported symbols have default visibility; check with
  `nm -D --defined-only build/lib$ID.so | grep ' $ID_'`. The library also exports the RTS
  and base symbols (`hs_init`, `stg_*`, ...).

## Ideas

Add a function: write it in `src/Logic.hs` with a check in `tests/Spec.hs`, wrap it in
`src/Exports.hs` with a `foreign export ccall "$ID_name"`, add the declaration with a doc
comment to `include/$ID.h` and a check to `tests/abi_test.c`.
