## shared-nim: a shared library with a C ABI, written in Nim.
##
## `{.exportc: "name", dynlib, cdecl.}` gives a proc the C symbol `name`,
## exported from the library (`dynlib`), with the C calling convention.
## include/shared_nim.h is the C view of the same procs (keep the two in step).
##
## Build: `nimble build` (see src/shared_nim.nims for the flags).
##
## NimMain: `--noMain` leaves out `main` but still generates `NimMain`,
## which runs the Nim runtime's and the modules' initialization.  This
## library has no module-level state to initialize (constants only, no
## strings or sequences kept in globals, memory from allocShared), so its
## functions work without it.  If you add a global with a runtime
## initializer, a `threadvar` or `import` a module that has one, the C
## caller must call `void NimMain(void);` once, before the first call.
##
## No Nim exception may escape an exported proc: C cannot catch it.  The
## `raises: []` pragma below makes the compiler enforce that.  Memory handed
## to the caller comes from allocShared (a thread-safe heap) and goes back
## through the library's own free proc, never C's free().

{.push raises: [].}

type
  Stats* {.bycopy.} = object
    ## min, max and mean of `shared_nim_stats` (a C struct of three doubles).
    min*, max*, mean*: cdouble
  Counter = object
    next: int64
  CounterHandle* = ptr Counter

const
  fnvOffset = 2166136261'u32
  fnvPrime = 16777619'u32

proc libVersion*(): uint32 {.exportc: "shared_nim_version", dynlib, cdecl.} =
  1

proc libAdd*(a, b: int64): int64 {.exportc: "shared_nim_add", dynlib, cdecl.} =
  a +% b

proc libFib*(n: uint32): uint64 {.exportc: "shared_nim_fib", dynlib, cdecl.} =
  var (a, b) = (0'u64, 1'u64)
  for _ in 0'u32 ..< n:
    (a, b) = (b, a + b)  # unsigned: wraps
  a

proc libChecksum*(data: ptr UncheckedArray[uint8], len: csize_t): uint32 {.exportc: "shared_nim_checksum", dynlib, cdecl.} =
  ## FNV-1a, 32 bits.
  result = fnvOffset
  if data != nil:
    for i in 0 ..< int(len):
      result = (result xor data[i].uint32) * fnvPrime

proc libWordCount*(utf8: ptr UncheckedArray[uint8], len: csize_t): csize_t {.exportc: "shared_nim_word_count", dynlib, cdecl.} =
  ## Runs of bytes other than ASCII whitespace.
  var inWord = false
  if utf8 != nil:
    for i in 0 ..< int(len):
      let blank = utf8[i] in {9'u8 .. 13'u8, 32'u8}
      if not blank and not inWord:
        inc result
      inWord = not blank

proc libStats*(values: ptr UncheckedArray[cdouble], count: csize_t, `out`: ptr Stats): cint {.exportc: "shared_nim_stats", dynlib, cdecl.} =
  if `out` == nil: return 2
  if count == 0: return 1
  if values == nil: return 2
  var (lo, hi, sum) = (values[0], values[0], 0.0)
  for i in 0 ..< int(count):
    lo = min(lo, values[i])
    hi = max(hi, values[i])
    sum += values[i]
  `out`[] = Stats(min: lo, max: hi, mean: sum / cdouble(count))

proc libCounterNew*(start: int64): CounterHandle {.exportc: "shared_nim_counter_new", dynlib, cdecl.} =
  result = cast[CounterHandle](allocShared0(sizeof(Counter)))
  if result != nil:
    result.next = start

proc libCounterNext*(c: CounterHandle): int64 {.exportc: "shared_nim_counter_next", dynlib, cdecl.} =
  result = c.next
  c.next = c.next +% 1

proc libCounterFree*(c: CounterHandle) {.exportc: "shared_nim_counter_free", dynlib, cdecl.} =
  if c != nil:
    deallocShared(c)

proc libGreet*(name: cstring): cstring {.exportc: "shared_nim_greet", dynlib, cdecl.} =
  const hello = "Hello, "
  let who = if name == nil: "world" else: $name
  let text = cast[ptr UncheckedArray[char]](allocShared(hello.len + who.len + 2))
  if text == nil: return nil
  copyMem(addr text[0], hello.cstring, hello.len)
  if who.len > 0:
    copyMem(addr text[hello.len], who.cstring, who.len)
  text[hello.len + who.len] = '!'
  text[hello.len + who.len + 1] = '\0'
  cast[cstring](text)

proc libStringFree*(s: cstring) {.exportc: "shared_nim_string_free", dynlib, cdecl.} =
  if s != nil:
    deallocShared(s)

{.pop.}
