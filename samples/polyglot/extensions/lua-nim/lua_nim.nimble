# Package

version       = "0.1.0"
author        = "Your Name"
description   = "A Lua module written in Nim"
license       = "MIT"
srcDir        = "src"

# `nimble build` makes the module: lua_nim.so (lua_nim.dll on Windows), the name
# Lua's `require("lua_nim")` looks for (src/lua_nim.nims makes it a library).
const ext = (when defined(windows): ".dll" else: ".so")
const moduleFile = "lua_nim" & ext
namedBin["lua_nim"] = moduleFile

# Dependencies

requires "nim >= 2.0.0"

# `nimble test`: builds the module (one build serves Lua 5.4 and 5.5) and
# runs tests/test.lua with each of them that is installed, else with `lua`
# (LUA=<interpreter> chooses one).
task test, "Builds the module and runs the Lua tests":
  exec "nim c -d:release -o:" & moduleFile & " src/lua_nim.nim"
  var luas: seq[string]
  if existsEnv("LUA"):
    luas.add getEnv("LUA")
  else:
    for names in [["lua5.5", "lua55"], ["lua5.4", "lua54"]]:
      for name in names:
        if findExe(name).len > 0:
          luas.add name
          break
    if luas.len == 0: luas.add "lua"
  putEnv("LUA_CPATH", thisDir() & "/?" & ext & ";;")
  for lua in luas:
    echo "== tests/test.lua with ", lua
    exec lua & " tests/test.lua"
