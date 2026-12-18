# $NAME

A shared library with a C ABI, written in OCaml: `lib$ID.so` on Linux, `$ID.dll` on
Windows. It exports plain C functions that C, C++, Rust, Python (ctypes), C# and anything
else with a C foreign-function interface can call. It is the OCaml member of a family of
templates that export the same functions, so the languages compare side by side.

## Build

In Final Forge: F9 or `dune build` builds it, and the Test Explorer runs the OCaml tests
(`dune test`); run `build.sh` (`build.ps1` on Windows) from a terminal for the library, the C
and Python examples and the ABI test.

On the command line:

    dune test                       # the OCaml logic (tests/test_logic.ml)
    dune build src/exports.so       # the library: _build/default/src/exports.so
    ./build.sh                      # build, copy next to the examples, check, run all examples

Needs OCaml 4.14 or later with dune 3.0 or later (Tools > Set Up Languages installs them) and
gcc: dune compiles the C stubs with the C compiler OCaml was built with. On Windows use an
OCaml with the MinGW-w64 (or MSVC) toolchain; `build.ps1` also uses `gcc` for the C example.

## Layout

| File | What |
| --- | --- |
| `src/logic.ml` | the library's OCaml code: plain functions, no C |
| `src/exports.ml` | registers them with `Callback.register`; keeps the counter table |
| `src/stubs.c` | the C functions of the ABI; each calls its registered OCaml function |
| `src/dune` | a `library` for the logic and an `executable` with `(modes shared_object)` |
| `include/$ID.h` | the C header: signatures, ownership, error codes, runtime rules |
| `examples/c/main.c`, `examples/python/use.py` | callers of every function |
| `tests/test_logic.ml`, `tests/abi_test.c` | the OCaml tests; the C test of the exported symbols |
| `build.sh`, `build.ps1` | build, copy next to the examples, run everything |

## Functions

| Function | Does |
| --- | --- |
| `int $ID_init(void)` | starts the OCaml runtime; call first, once |
| `void $ID_shutdown(void)` | stops it; call after the last call |
| `uint32_t $ID_version(void)` | the ABI version, 1 |
| `int64_t $ID_add(int64_t a, int64_t b)` | `a + b`, wrapping |
| `uint64_t $ID_fib(uint32_t n)` | the n-th Fibonacci number (mod 2^64) |
| `uint32_t $ID_checksum(const uint8_t* data, size_t len)` | Adler-32, as in zlib (`"abc"` is `0x024D0127`) |
| `size_t $ID_word_count(const char* utf8, size_t len)` | runs of non-ASCII-whitespace bytes |
| `int $ID_stats(const double* values, size_t count, $ID_Stats* out)` | min, max, mean; 0 ok, 1 empty, 2 null pointer |
| `$ID_Counter* $ID_counter_new(int64_t start)` | a new counter |
| `int64_t $ID_counter_next($ID_Counter*)` | its value, then advances |
| `void $ID_counter_free($ID_Counter*)` | releases it; NULL is a no-op |
| `char* $ID_greet(const char* name)` | `"Hello, <name>!"`, a new UTF-8 string |
| `void $ID_string_free(char*)` | releases a string from `$ID_greet`; NULL is a no-op |

`$ID_Stats` is `struct { double min, max, mean; }`.

## Ownership

* `$ID_greet` returns a `malloc`ed copy (never an OCaml string, which the garbage collector
  moves); release it with `$ID_string_free`, not `free()`, so it also works across C runtimes.
* A counter handle is a small `malloc`ed cell holding the key of a counter in an OCaml table;
  release it with `$ID_counter_free`, once. The OCaml counter lives until then.
* Pointers you pass in are borrowed for the call. Arrays are wrapped as Bigarrays without
  copying and without ownership; the OCaml code must not keep them (it does not).

## OCaml's C ABI: what to know, and the limits

OCaml has no `foreign export`. A C-callable library is made of three parts, which this template
wires together: C stubs that are the exported functions, OCaml functions registered by name
with `Callback.register`, and the OCaml runtime started with `caml_startup`. The stubs find the
functions with `caml_named_value` and call them with `caml_callback_exn`. dune's
`(modes shared_object)` links all of it, runtime included, into one `.so` / `.dll`; plain
`-shared` plug-ins for `Dynlink` are a different thing and are not callable from C.
(Other documented routes: `(modes object)` or `-output-complete-obj` to get an object file and
link it into a library yourself, or `(foreign_archives)` to give OCaml code a C library to
call: the reverse direction.)

* **Start the runtime.** `$ID_init` calls `caml_startup`, which runs the module initializers
  (the `Callback.register` calls). Nothing works before it. `$ID_shutdown` calls
  `caml_shutdown` and flushes `at_exit`; the runtime cannot be restarted afterwards.
* **One thread.** The functions run on the thread that started the runtime. OCaml 5
  can run several domains, but a foreign thread must register itself with
  `caml_c_thread_register` (systhreads) before it may call OCaml, and this library does
  not do that. If you need several threads, serialize the calls with a mutex in the caller
  and call from the starting thread, or add the registration to the stubs.
* **Garbage collector rules.** Keep OCaml values in C only in `CAMLlocal` variables across
  allocations; never keep an OCaml pointer after the call; never hand OCaml memory to C code
  that keeps it. `stubs.c` follows this. Boxed `int64` values (`caml_copy_int64`) carry the
  64-bit integers, because OCaml's own `int` has 63 bits.
* **Exceptions** must not escape: a callback that raises ends the process in `stubs.c`
  (`checked`). Catch them in `exports.ml` and return an error code instead.
* **Cost.** Every call allocates a little and goes through a name lookup; for hot paths pass
  arrays (as `$ID_checksum` does) rather than call per element.
* **Size.** The `.so` holds the OCaml runtime and the standard library parts used: about 3 MB
  unstripped (`strip` makes it smaller).
* **Linux visibility.** The stubs are compiled with `-fvisibility=hidden` and exported with
  `__attribute__((visibility("default")))`, but the OCaml runtime's own `caml_*` symbols are
  still exported (`nm -D --defined-only build/lib$ID.so | wc -l` shows them). A linker version
  script (`-ccopt -Wl,--version-script=exports.map` in `link_flags`) hides them. Two OCaml
  libraries loaded in one process would clash on those symbols: use one.
* **Windows.** The functions are marked `__declspec(dllexport)`, so no `.def` file is needed.
  Needs an OCaml for Windows built with MinGW-w64 or MSVC; this template was checked on Linux
  only. MinGW links the `.dll` directly (`gcc main.c $ID.dll`); for MSVC make an import library
  with `gendef` and `dlltool`.

## Ideas

Add a function: write it in `src/logic.ml` with a check in `tests/test_logic.ml`, register it in
`src/exports.ml`, add the stub to `src/stubs.c`, the declaration with a doc comment to
`include/$ID.h` and a check to `tests/abi_test.c`.
