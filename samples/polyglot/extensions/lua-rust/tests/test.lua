-- Tests of the lua_rust module: the module must be on package.cpath (LUA_CPATH).
--   LUA_CPATH="<folder of lua_rust.so>/?.so;;" lua5.5 tests/test.lua   (or lua5.4)

local m = require("lua_rust")

-- An error's message, from pcall (tostring: an error may be an object,
-- as mlua's are).
local function fails(f, ...)
  local ok, err = pcall(f, ...)
  assert(not ok, "expected an error")
  return tostring(err)
end

-- Functions.
assert(m.word_count("one two  three") == 3)
assert(m.word_count("") == 0)
assert(m.word_count("  tabs\tand\nnew lines ") == 4)
assert(m.checksum("") == 2166136261)
assert(m.checksum("a") == 0xe40c292c)
assert(m.checksum("foobar") == 0xbf9cf968)

-- A table in, a table out.
local s = m.stats({1, 2, 3, 6})
assert(s.count == 4 and s.mean == 3 and s.min == 1 and s.max == 6)
assert(m.stats({"2.5"}).max == 2.5)   -- strings that read as numbers count

-- Errors become Lua errors.
assert(fails(m.stats, {}):find("empty"))
assert(fails(m.stats, {1, "x"}):find("element 2 is not a number"))
assert(fails(m.stats, 5):find("table"))

-- An object: a userdata with methods.
local c = m.Counter(5)
assert(c:increment() == 6)
assert(c:increment() == 7)
assert(c:value() == 7)
c:reset()
assert(c:value() == 5)
assert(tostring(m.Counter()) == "Counter(value=0, step=1)")
local d = m.Counter(0, 10)
d:increment()
assert(tostring(d) == "Counter(value=10, step=10)")
assert(fails(m.Counter, 0, 0):find("step must not be 0"))

print("all tests passed (" .. _VERSION .. ")")
