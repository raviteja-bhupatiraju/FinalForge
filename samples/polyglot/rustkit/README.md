# rustkit: Rust crates for other languages

A Rust library with a C interface, for the Nim and Zig applications
beside it (`../nim-app`, `../zig-app`): what Rust's ecosystem has, offered
to programs in other languages.

- `rk_markdown_to_html`: Markdown to HTML (pulldown-cmark, with tables
  and strikethrough);
- `rk_regex_find`: every match of a regular expression (the regex crate),
  one callback per match;
- `RkIndex`: a word index, an object behind an opaque pointer
  (`rk_index_new`, `_add`, `_len`, `_top`, `_free`);
- `rk_last_error`, `rk_version`, `rk_string_free`.

`include/rustkit.h` is written by cbindgen from `src/lib.rs` at every
build (`build.rs`, `cbindgen.toml`): the header cannot disagree with the
code.  Zig translates it (`addTranslateC` in `../zig-app/build.zig`);
`../nim-app/src/rustkit.nim` follows it by hand.

    cargo build --release     # target/release: librustkit.so / .a, rustkit.dll (+ rustkit.dll.lib)
    cargo test

## The rules of the interface

- **Strings in** are NUL-terminated UTF-8, borrowed for the call.
- **Strings out** belong to the caller, who gives them back to
  `rk_string_free`: Rust allocated them, Rust frees them.
- **Objects** are opaque pointers: made by `rk_index_new`, freed by
  `rk_index_free`.  Nim wraps the pointer in an object with a destructor,
  Zig in a struct with `deinit` (and `defer`).
- **Callbacks** receive the caller's `user` pointer back, and strings that
  are valid only during the call.
- **Errors** are a return value (NULL, -1) plus a thread-local message
  from `rk_last_error`; Nim turns them into exceptions, Zig into error
  values.  A panic is caught at the boundary (`catch_unwind`) and becomes
  an error too: it never unwinds into C, Nim or Zig.

## Why a shared library

The crate builds a `cdylib` (and a `staticlib`).  The Nim and Zig
applications link the shared one, because they already link CCL's C ABI,
which is a Rust static library: two Rust static libraries in one program
each bring their own copy of Rust's standard library and clash at link
time.  A program with no other Rust in it can link `librustkit.a`
instead (plus the system libraries `cargo rustc -- --print
native-static-libs` lists).  On Windows, link `rustkit.dll.lib` and put
`rustkit.dll` beside the program.
