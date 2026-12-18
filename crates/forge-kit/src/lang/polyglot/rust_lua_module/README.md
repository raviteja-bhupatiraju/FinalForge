# $NAME

A Lua module (5.4, or 5.5) written in Rust with [mlua](https://github.com/mlua-rs/mlua):
`src/lib.rs` is the module, `tests/test.lua` its tests.

```lua
local m = require("$ID")
print(m.word_count("one two three"))      --> 3
print(m.checksum("foobar"))               --> 3214735720 (FNV-1a)
local s = m.stats({1, 2, 3, 6})           --> s.count, s.mean, s.min, s.max
local c = m.Counter(5)                    -- an object (a userdata)
print(c:increment(), c:value(), c)        --> 6  6  Counter(value=6, step=1)
print(pcall(m.stats, {}))                 --> false  stats of an empty table
```

## How it works

Lua loads a C module from a dynamic library: `require("$ID")` searches
`package.cpath` for `$ID.so` (`$ID.dll` on Windows) and calls its
`luaopen_$ID`, which returns the module's table.
`#[mlua::lua_module]` writes that function, and mlua does the rest:

- **the Lua stack**: arguments arrive as Rust values (`LuaString`,
  `LuaTable`, `Option<i64>`); what a function returns is pushed back;
- **strings and buffers**: a Lua string is a byte buffer, and
  `LuaString::as_bytes` borrows it without a copy;
- **objects**: `Counter` implements `LuaUserData`; Lua owns the value
  and mlua drops it (`__gc`) when Lua collects it;
- **errors**: an `Err` becomes a Lua error that `pcall` catches; a panic
  never unwinds into Lua's C code;
- **linking**: the `module` feature leaves Lua's functions to the
  interpreter that loads the library (none is linked in).

## Build, test, use

    cargo test              # builds the module and runs tests/test.lua (needs lua5.4)
    cargo test --no-default-features --features lua55    # the same for Lua 5.5
    cargo build --release

Cargo names the library `lib$ID.so`; Lua wants `$ID.so`:

    cp target/release/lib$ID.so $ID.so
    lua5.4 -e 'print(require("$ID").word_count("a b c"))'

`LUA=/path/to/lua` tells `cargo test` which interpreter to use (it must
be the Lua of the feature: `lua54`, the default, or `lua55`; mlua also has
`lua51`, `luajit`, ...).  mlua builds for one Lua, chosen by the feature:
`cargo build --no-default-features --features lua55` for Lua 5.5.

**macOS**: `.cargo/config.toml` passes `-undefined dynamic_lookup`, and
the module is copied as `$ID.so` too.  **Windows**: a DLL resolves Lua's
functions when it is linked, so the module links the `lua54.dll` of the
interpreter that will load it: set `LUA_LIB` to the folder of `lua54.lib`
and `LUA_LIB_NAME=lua54` (`lua55` for Lua 5.5) before `cargo build` (see mlua's documentation),
and copy `target/release/$ID.dll` beside your scripts.

The same module in Zig and in Nim, and Python and Node.js extensions in
each language, are in Final Forge's `samples/polyglot/extensions`.
