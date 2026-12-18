## A Lua module written in Nim: `local m = require("lua_nim")`.
## tests/test.lua tests it (`nimble test`).
##
## Lua finds `lua_nim.so` on package.cpath and calls its `luaopen_lua_nim`, which
## returns the module's table.  Every function Lua calls is a C function
## `proc (L): cint`: it reads its arguments from the Lua stack (1 is the
## first), pushes its results and returns how many it pushed.
##
## Errors: `lua_error` and `luaL_check*` do not return, they longjmp back
## into Lua (to the `pcall` that catches it).  The Nim code in between is
## skipped, destructors included: a proc raises only when no Nim string or
## seq is alive in it (a message built for an error is pushed onto the
## Lua stack by a proc of its own, which frees it on return), and stack
## traces are off here, since a skipped proc would leave its frame behind.

# ---- Lua's C API (lua.h, lauxlib.h): the part this module uses ----------------
# Declared here, not linked: the interpreter that loads the module has
# these functions.  On Windows a DLL must link them: -d:luaLib=lua54.lib
# (or lua55.lib).  Lua 5.4 and 5.5 declare all of them alike, so one build
# serves both; luaopen checks which one loaded it.

when defined(windows):
  const luaLib {.strdefine.} = "lua54.lib"
  {.passL: luaLib.}

type
  LuaState {.incompleteStruct.} = object
  PState = ptr LuaState
  CFunction = proc (L: PState): cint {.cdecl.}
  Reg = object
    ## A name and a function, for luaL_setfuncs; a nil entry ends the list.
    name: cstring
    fn: CFunction
  Bytes = ptr UncheckedArray[char]

const
  LUA_TTABLE = 5
  NUMSIZES = sizeof(int64) * 16 + sizeof(float64)  ## LUAL_NUMSIZES

{.push importc, cdecl.}
proc lua_version(L: PState): float64
proc lua_settop(L: PState; idx: cint)
proc lua_tonumberx(L: PState; idx: cint; isnum: ptr cint): float64
proc lua_rawlen(L: PState; idx: cint): uint64
proc lua_rawgeti(L: PState; idx: cint; n: int64): cint
proc lua_pushinteger(L: PState; n: int64)
proc lua_pushnumber(L: PState; n: float64)
proc lua_pushlstring(L: PState; s: cstring; len: csize_t): cstring
proc lua_createtable(L: PState; narr, nrec: cint)
proc lua_setfield(L: PState; idx: cint; k: cstring)
proc lua_newuserdatauv(L: PState; size: csize_t; nuvalue: cint): pointer
proc lua_error(L: PState): cint
proc luaL_checklstring(L: PState; arg: cint; len: ptr csize_t): cstring
proc luaL_checktype(L: PState; arg: cint; t: cint)
proc luaL_optinteger(L: PState; arg: cint; def: int64): int64
proc luaL_checkudata(L: PState; arg: cint; tname: cstring): pointer
proc luaL_newmetatable(L: PState; tname: cstring): cint
proc luaL_setmetatable(L: PState; tname: cstring)
proc luaL_setfuncs(L: PState; reg: ptr Reg; nup: cint)
{.pop.}
proc luaL_checkversion(L: PState; ver: float64; sz: csize_t) {.importc: "luaL_checkversion_", cdecl.}

proc pushString(L: PState; s: string) =
  ## Pushes a copy of `s` (Lua copies it; `s` is freed as usual).
  discard lua_pushlstring(L, s.cstring, csize_t(s.len))

proc pushVersionError(L: PState; version: float64) =
  ## The message of a Lua this module does not know (pushed here, so the
  ## string is freed before `lua_error` jumps).
  pushString(L, "lua_nim needs Lua 5.4 or 5.5, not " & $(version / 100))

# The functions Lua calls: no stack trace frames (see above).
{.push stackTrace: off, lineTrace: off.}

# ---- the module's functions --------------------------------------------------------

proc wordCount(L: PState): cint {.cdecl.} =
  ## `word_count(text)`: how many words (separated by white space).  The
  ## string is read where Lua keeps it: nothing is copied.
  var len: csize_t
  let text = cast[Bytes](luaL_checklstring(L, 1, addr len))
  var n = 0'i64
  var inWord = false
  for i in 0 ..< int(len):
    let space = text[i] in {' ', '\t', '\r', '\n', '\v', '\f'}
    if not space and not inWord: inc n
    inWord = not space
  lua_pushinteger(L, n)
  1

proc checksum(L: PState): cint {.cdecl.} =
  ## `checksum(s)`: the FNV-1a hash (32 bits) of the string's bytes.
  var len: csize_t
  let data = cast[Bytes](luaL_checklstring(L, 1, addr len))
  var h = 0x811c9dc5'u32
  for i in 0 ..< int(len):
    h = (h xor uint32(data[i])) * 0x01000193'u32   # unsigned: wraps
  lua_pushinteger(L, int64(h))
  1

proc pushNotANumber(L: PState; i: int64) =
  pushString(L, "stats: element " & $i & " is not a number")

proc stats(L: PState): cint {.cdecl.} =
  ## `stats(t)`: a table of count, mean, min and max of the numbers of
  ## `t`; an error when it is empty or holds something that is not a number.
  luaL_checktype(L, 1, LUA_TTABLE)
  let n = int64(lua_rawlen(L, 1))
  if n == 0:
    discard lua_pushlstring(L, "stats of an empty table", 23)
    return lua_error(L)
  var sum = 0.0
  var lo = Inf
  var hi = NegInf
  for i in 1'i64 .. n:
    discard lua_rawgeti(L, 1, i)    # pushes t[i]
    var isnum: cint
    let x = lua_tonumberx(L, -1, addr isnum)
    lua_settop(L, -2)               # pops it
    if isnum == 0:
      pushNotANumber(L, i)
      return lua_error(L)
    sum += x
    lo = min(lo, x)
    hi = max(hi, x)
  lua_createtable(L, 0, 4)
  lua_pushinteger(L, n)
  lua_setfield(L, -2, "count")
  lua_pushnumber(L, sum / float64(n))
  lua_setfield(L, -2, "mean")
  lua_pushnumber(L, lo)
  lua_setfield(L, -2, "min")
  lua_pushnumber(L, hi)
  lua_setfield(L, -2, "max")
  1

# ---- Counter: an object ----------------------------------------------------------

type Counter = object
  ## A counter, kept in a full userdata: a block of memory Lua allocates
  ## and collects.  It holds no Nim strings or refs, so it needs no `__gc`;
  ## one that owned native memory would free it in `__gc`.
  value, start, step: int64

const counterMeta = "lua_nim.Counter"
  ## The metatable's name in the registry: `luaL_checkudata` checks that an
  ## argument is one of ours, not any userdata.

proc newCounter(L: PState): cint {.cdecl.} =
  ## `Counter(start, step)` (0 and 1 when left out); an error when step is 0.
  let start = luaL_optinteger(L, 1, 0)
  let step = luaL_optinteger(L, 2, 1)
  if step == 0:
    discard lua_pushlstring(L, "step must not be 0", 18)
    return lua_error(L)
  let c = cast[ptr Counter](lua_newuserdatauv(L, csize_t(sizeof(Counter)), 0))
  c[] = Counter(value: start, start: start, step: step)
  luaL_setmetatable(L, counterMeta)
  1

proc self(L: PState): ptr Counter =
  ## The counter a method is called on (`c:increment()` passes `c` first).
  cast[ptr Counter](luaL_checkudata(L, 1, counterMeta))

proc increment(L: PState): cint {.cdecl.} =
  ## `c:increment()`: adds the step; the new value.
  let c = self(L)
  c.value += c.step
  lua_pushinteger(L, c.value)
  1

proc reset(L: PState): cint {.cdecl.} =
  ## `c:reset()`: back to the start value.
  let c = self(L)
  c.value = c.start
  0

proc value(L: PState): cint {.cdecl.} =
  ## `c:value()`: the current value.
  lua_pushinteger(L, self(L).value)
  1

proc toString(L: PState): cint {.cdecl.} =
  ## `tostring(c)`.
  let c = self(L)
  pushString(L, "Counter(value=" & $c.value & ", step=" & $c.step & ")")
  1

{.pop.}

let
  functions = [Reg(name: "word_count", fn: wordCount), Reg(name: "checksum", fn: checksum),
               Reg(name: "stats", fn: stats), Reg(name: "Counter", fn: newCounter), Reg()]
  methods = [Reg(name: "increment", fn: increment), Reg(name: "reset", fn: reset),
             Reg(name: "value", fn: value), Reg()]
  meta = [Reg(name: "__tostring", fn: toString), Reg()]

proc luaopen(L: PState): cint {.exportc: "luaopen_lua_nim", dynlib, cdecl.} =
  ## What `require("lua_nim")` calls: makes Counter's metatable and returns the
  ## module's table.
  # Lua 5.4 or 5.5 (the C API this module uses is the same in both);
  # another Lua is refused with a clear error, not a crash.
  let version = lua_version(L)
  if version < 504 or version > 505:
    pushVersionError(L, version)
    discard lua_error(L)
  # The same numbers as this module's (64-bit integers, doubles), and one
  # Lua in the process.
  luaL_checkversion(L, version, csize_t(NUMSIZES))
  # The metatable: `__index` is the table of methods, `__tostring`.
  discard luaL_newmetatable(L, counterMeta)
  lua_createtable(L, 0, cint(methods.len - 1))
  luaL_setfuncs(L, unsafeAddr methods[0], 0)
  lua_setfield(L, -2, "__index")
  luaL_setfuncs(L, unsafeAddr meta[0], 0)
  lua_settop(L, -2)   # pops the metatable (the registry keeps it)
  # The module.
  lua_createtable(L, 0, cint(functions.len - 1))
  luaL_setfuncs(L, unsafeAddr functions[0], 0)
  1
