# Polyglot showcase: Rust + Zig + Nim

One program, three native languages.  The form is Rust (CCL, designed in
Final Forge: `src/main_form.rfm`); its two pages hand their work to
libraries in two other languages, linked into the same executable:

- **Pixels (Zig)**, `zig/filters.zig`: gray, invert and box-blur the
  picture in place; the blur calls back into Rust after each row and
  column, which moves the progress bar; the CRC-32 under the picture comes
  from Zig's standard library.
- **Text (Nim)**, `nim/textstats.nim`: words, lines and sentences counted
  into a C struct; the ten most frequent words, each one called back into
  Rust; Markdown rendered to HTML.  An unclosed code block is a Nim
  exception, which reaches the form as an error message.

`src/native.rs` is the boundary: the C functions declared on the Rust
side, and a safe Rust API over them that the form uses.

## Build and run

    cargo run --release           # with Zig and Nim if they are installed
    cargo test                    # the libraries against Rust, and the form
    cargo run --no-default-features   # Rust only

`build.rs` compiles the two libraries into static libraries in Cargo's
`OUT_DIR` and links them:

    zig build-lib -static -O ReleaseFast -fPIC -mcpu=baseline -target <arch>-<os>-<abi> zig/filters.zig
    nim c --app:staticlib --noMain --nimMainPrefix:textstats -d:release -d:useMalloc nim/textstats.nim

Each library is behind a Cargo feature (`zig`, `nim`; both on by
default).  When a compiler is not found (set `ZIG` or `NIM` to point at
one), the build says so in a warning and goes on: `src/native.rs` then
uses its Rust fallback for that part, and the status bar says which
language did the work.  The tests compare the Zig and Nim results with
the Rust fallbacks, so the three implementations are kept honest.

Tested with Zig 0.17 and Nim 2.2 on Linux.  On Windows, build.rs asks
Zig for the MSVC ABI (`x86_64-windows-msvc`) and Nim for the Visual C++
compiler (`--cc:vcc`), the ABI Rust's `*-pc-windows-msvc` targets link.

## The techniques

| What | How | Who owns it |
|---|---|---|
| Linking | static libraries from `zig build-lib` and `nim c --app:staticlib`, built by build.rs | - |
| Functions | `export fn` (Zig), `{.exportc, cdecl.}` (Nim), `unsafe extern "C"` (Rust) | - |
| Pixels | `*mut u32` + length, changed in place | Rust, lent for the call |
| Text in | pointer + length (a `&str` has no NUL) | Rust, lent for the call |
| Statistics | a `#[repr(C)]` struct / `{.bycopy.}` object, filled in place | Rust |
| HTML out | NUL-terminated, allocated by Nim | the caller, who gives it to `ts_free` |
| Callbacks | an `extern "C" fn` plus a `void*` that carries a Rust closure | Rust |
| Errors | Zig: an `enum(c_int)` status; Nim: -1 or NULL, then `ts_last_error()` | - |
| Runtimes | Nim's starts once (`textstatsNimMain`); Zig has none | - |

A few rules make this safe:

- **Memory is freed by the allocator that made it.**  Rust never frees the
  HTML string with its own allocator: it copies it and calls `ts_free`.
- **Nothing unwinds across the boundary.**  Nim catches its exceptions in
  every exported proc and returns an error value; Zig returns status codes
  (its error unions stay inside Zig); a Rust panic in a callback aborts
  instead of unwinding into Zig.
- **Borrowed means borrowed.**  A pointer handed over for a call is not
  kept after it; the word a callback receives is copied by the callback.
- **One runtime start.**  `--nimMainPrefix` names Nim's start function
  after the library, so two Nim libraries in one program do not clash.

The other direction, Nim and Zig programs calling a Rust library, is in
`../nim-app`, `../zig-app` and `../rustkit`; modules for Python, Node.js
and Lua in each language are in `../extensions`.
