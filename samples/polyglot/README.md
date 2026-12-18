# Polyglot samples

Use each language where it shines, in one program.  These samples combine
the fast native languages Final Forge knows (Rust, Zig and Nim) with each
other, and write native modules for the popular interpreted ones
(Python, Node.js, Lua) in each of them.  They all meet at the **C ABI**:
plain functions, plain data, and clear rules about who owns what.

| Folder | What | Languages |
|---|---|---|
| [showcase](showcase) | A CCL form in Rust; its pixels filtered by a Zig library, its text analyzed by a Nim library, both linked statically by build.rs | Rust calls Zig and Nim |
| [rustkit](rustkit) | Rust crates (pulldown-cmark, regex) behind a C interface whose header cbindgen writes | Rust for anyone |
| [nim-app](nim-app) | A CCL form in Nim that uses rustkit | Nim calls Rust |
| [zig-app](zig-app) | A CCL form in Zig that uses rustkit (its header translated by Zig) | Zig calls Rust |
| [extensions/python-nim](extensions/python-nim) | A Python module in Nim (nimpy) | Python calls Nim |
| [extensions/python-zig](extensions/python-zig) | A Python module in Zig (CPython's stable C API) | Python calls Zig |
| [extensions/node-nim](extensions/node-nim) | A Node.js addon in Nim (Node-API) | JavaScript calls Nim |
| [extensions/node-zig](extensions/node-zig) | A Node.js addon in Zig (Node-API) | JavaScript calls Zig |
| [extensions/lua-rust](extensions/lua-rust) | A Lua module in Rust (mlua) | Lua calls Rust |
| [extensions/lua-zig](extensions/lua-zig) | A Lua module in Zig (Lua's C API) | Lua calls Zig |
| [extensions/lua-nim](extensions/lua-nim) | A Lua module in Nim (Lua's C API) | Lua calls Nim |

Python and Node.js modules in Rust are Final Forge templates already
(**Python Extension (PyO3)**, **Node.js Native Addon (napi-rs)**).  The
extensions share one API, so the techniques compare side by side:
`word_count(text)`, `checksum(bytes)` (FNV-1a over a buffer read in
place), `stats(numbers)` (a dictionary / object / table, and an error for
an empty list), and a `Counter` class.  Each has tests in its host
language.

In Final Forge, **File > New Items... > Samples > Sample: Polyglot (Rust +
Zig + Nim)** copies the showcase, and the **Templates** page makes each
extension under your own name (*Nim: Python Extension (nimpy)*, *Zig:
Node.js Addon (N-API)*, *Lua Module (mlua)*...).  The guide is
*Polyglot programming* in Final Forge's documentation.

## Test everything

    ./test-all.sh                                   # what the tools here allow
    CCL_RUNTIME=<runtime folder> ./test-all.sh      # and the Nim and Zig applications

Tested on Linux with stable Rust, Zig 0.17.0, Nim 2.2.12, Python 3.14,
Node.js 26 and Lua 5.4 and 5.5.  The showcase and rustkit are also tested on
Windows (the showcase with its Rust fallbacks there).

## The rules, whatever the languages

1. **Speak C at the boundary.**  Functions with C types; structs laid out
   as C lays them out (`#[repr(C)]`, `extern struct`, `{.bycopy.}`).
2. **Whoever allocates, frees.**  A string or object that crosses comes
   with its free function (`ts_free`, `rk_string_free`, `rk_index_free`),
   or is copied at once.
3. **Borrowed is borrowed.**  Pointers lent for a call are not kept;
   strings handed to a callback are copied if they are needed later.
4. **Errors cross as values.**  Status codes, NULL plus a last-error
   message, or the host's own error mechanism (a Python exception set, a
   JavaScript exception thrown, `lua_error`); never a panic, a Nim
   exception or a Zig error union unwinding through another language.
5. **One Rust static library per program.**  Two would each bring Rust's
   standard library and clash; link the second as a shared library, as
   nim-app and zig-app do with rustkit.
