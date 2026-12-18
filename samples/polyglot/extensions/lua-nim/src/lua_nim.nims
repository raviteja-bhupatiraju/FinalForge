# How src/lua_nim.nim is compiled: a dynamic library (Lua loads it with
# `require`), its stack traces off (Lua errors longjmp over its procs).
switch("app", "lib")
switch("stackTrace", "off")
switch("lineTrace", "off")
