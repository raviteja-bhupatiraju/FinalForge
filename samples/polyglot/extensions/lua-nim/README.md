# lua-nim

A Lua module (5.4 and 5.5) written in Nim through Lua's C API: `src/lua_nim.nim` is
the module, `tests/test.lua` its tests.

```lua
local m = require("lua_nim")
print(m.word_count("one two three"))      --> 3
print(m.checksum("foobar"))               --> 3214735720 (FNV-1a)
local s = m.stats({1, 2, 3, 6})           --> s.count, s.mean, s.min, s.max
local c = m.Counter(5)                    -- an object (a userdata)
print(c:increment(), c:value(), c)        --> 6  6  Counter(value=6, step=1)
print(pcall(m.stats, {}))                 --> false  stats of an empty table
```

## How it works

Lua loads a C module from a dynamic library: `require("lua_nim")` searches
`package.cpath` for `lua_nim.so` (`lua_nim.dll` on Windows) and calls its
`luaopen_lua_nim`.  Nim compiles to C, so it exports that function with
`{.exportc, dynlib, cdecl.}` and calls Lua's C API directly:

- **the C API, declared by hand**: the functions of `lua.h` and
  `lauxlib.h` the module uses are `importc` procs at the top of
  `src/lua_nim.nim` (no headers).  They are not linked: the interpreter that
  loads the module has them;
- **a library**: `src/lua_nim.nims` compiles the module with `--app:lib`, and
  `namedBin` in `lua_nim.nimble` names the file as Lua wants it;
- **the Lua stack**: each proc takes the `lua_State`, reads its arguments
  from the stack, pushes its results and returns their number;
- **strings and buffers**: `luaL_checklstring` gives Lua's own bytes,
  read in place through a `ptr UncheckedArray[char]`, no copy;
- **objects**: a `Counter` lives in a userdata Lua allocates and collects,
  with a metatable (`__index` for the methods, `__tostring`) registered
  under a name `luaL_checkudata` checks.  It holds no Nim strings or refs
  (Lua's collector does not know Nim's);
- **errors**: `lua_error` and `luaL_check*` longjmp back to Lua's `pcall`,
  skipping Nim's destructors and stack trace frames.  So the module turns
  stack traces off, and a proc raises only when no Nim string is alive in
  it: an error message is pushed onto the Lua stack by a proc of its own;
- **versions**: the part of Lua's C API the module uses is the same in
  Lua 5.4 and 5.5, so one build serves both.  `luaopen_lua_nim` asks the
  interpreter its version (`lua_version`) and calls `luaL_checkversion_`,
  so another Lua (5.3, a 32-bit-integer build) refuses the module with a
  message instead of crashing.

## Build, test, use

    nimble build               # lua_nim.so (F9 in Final Forge)
    nimble test                # builds it (release) and runs tests/test.lua with lua5.5 and lua5.4
    lua5.5 -e 'print(require("lua_nim").word_count("a b c"))'

`nimble test` runs the tests with every Lua 5.5 and 5.4 it finds
(`lua5.5`/`lua55`, `lua5.4`/`lua54`), else with `lua`;
`LUA=/path/to/lua nimble test` chooses one.

**Windows**: a DLL resolves Lua's functions when it is linked: the
module links the import library of the interpreter that will load it,
`lua54.lib` or `lua55.lib` (`-d:luaLib=C:/lua/lua55.lib`; with Visual C++,
`--cc:vcc`), and then works with that Lua's DLL only.

The same module in Rust (mlua) and in Zig, and Python and Node.js
extensions in each language, are in Final Forge's
`samples/polyglot/extensions`.
