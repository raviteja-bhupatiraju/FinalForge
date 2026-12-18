# lua-zig

A Lua module (5.4 and 5.5) written in Zig through Lua's C API: `src/root.zig` is
the module, `tests/test.lua` its tests.

```lua
local m = require("lua_zig")
print(m.word_count("one two three"))      --> 3
print(m.checksum("foobar"))               --> 3214735720 (FNV-1a)
local s = m.stats({1, 2, 3, 6})           --> s.count, s.mean, s.min, s.max
local c = m.Counter(5)                    -- an object (a userdata)
print(c:increment(), c:value(), c)        --> 6  6  Counter(value=6, step=1)
print(pcall(m.stats, {}))                 --> false  stats of an empty table
```

## How it works

Lua loads a C module from a dynamic library: `require("lua_zig")` searches
`package.cpath` for `lua_zig.so` (`lua_zig.dll` on Windows) and calls its
`luaopen_lua_zig`.  Zig exports that function with `export fn`, and speaks
the C ABI directly, so nothing stands between the two:

- **the C API, declared by hand**: the few functions of `lua.h` and
  `lauxlib.h` the module uses are `extern fn` declarations at the top of
  `src/root.zig` (no headers, no translate-c).  They are not linked: the
  interpreter that loads the module has them (`linker_allow_shlib_undefined`);
- **the Lua stack**: each function takes the `lua_State`, reads its
  arguments from the stack, pushes its results and returns their number;
- **strings and buffers**: `luaL_checklstring` gives Lua's own bytes, a
  Zig slice without a copy;
- **objects**: a `Counter` lives in a userdata Lua allocates and collects,
  with a metatable (`__index` for the methods, `__tostring`) registered
  under a name `luaL_checkudata` checks;
- **errors**: `lua_error` and `luaL_check*` longjmp back to Lua's `pcall`.
  Zig frames in between are skipped, `defer` included, so a function
  raises only when it holds nothing to clean up (messages are formatted
  in a stack buffer and copied onto the Lua stack first);
- **versions**: the part of Lua's C API the module uses is the same in
  Lua 5.4 and 5.5, so one build serves both.  `luaopen_lua_zig` asks the
  interpreter its version (`lua_version`) and calls `luaL_checkversion_`,
  so another Lua (5.3, a 32-bit-integer build) refuses the module with a
  message instead of crashing.

## Build, test, use

    zig build                      # zig-out/lib/lua_zig.so
    zig build test                 # runs tests/test.lua with lua5.5 and lua5.4 (-Dlua=<interpreter>)
    zig build -Doptimize=ReleaseFast

    cd zig-out/lib && lua5.5 -e 'print(require("lua_zig").word_count("a b c"))'

**Windows**: a DLL resolves Lua's functions when it is linked: pass the
import library of the interpreter that will load it, `lua54.lib` or
`lua55.lib`: `zig build -Dlua-lib=C:/lua/lua55.lib` (a DLL for the MSVC ABI
also needs `-Dtarget=x86_64-windows-msvc`).  The DLL then works with that
Lua's DLL only.

The same module in Rust (mlua) and in Nim, and Python and Node.js
extensions in each language, are in Final Forge's
`samples/polyglot/extensions`.
