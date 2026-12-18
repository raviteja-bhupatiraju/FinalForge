## Lesson 21: Pragmas and the C FFI
## ================================
##
## *Pragmas* are annotations in `{. .}` that give the compiler extra
## information or instructions. You have already met several: `booldefine`,
## `discardable`, `raises`, `borrow`, `base`, `inject`. This lesson tours the
## most useful remaining ones and then the biggest pragma family: talking to
## C.
##
## Nim compiles to C, so calling C is natural and cheap. There is no
## binding generator or wrapper layer: you declare a C function with
## `{.importc.}` and call it. Mapping types:
##
## =================  ==============================
## C                  Nim
## =================  ==============================
## `int`              `cint`
## `unsigned int`     `cuint`
## `long`, `size_t`   `clong`, `csize_t`
## `double`/`float`   `cdouble` (= float) / `cfloat`
## `char*`            `cstring`
## `T*`               `ptr T`  (`addr x` takes it)
## `T[]` (unsized)    `ptr UncheckedArray[T]`
## function pointer   `proc (...) {.cdecl.}`
## `struct S`         `object {.importc: "S".}`
## =================  ==============================
##
## The FFI also works the other way: `{.exportc.}` makes a Nim proc callable
## from C, and `nim c --app:lib` builds a DLL/.so.
##
## On this Windows setup Nim uses the MinGW-w64 gcc shipped with Nim; the
## same code works with gcc/clang on Linux and macOS.

const tryExercises {.booldefine.} = false

import std/unittest

# ---------------------------------------------------------------------------
# Everyday pragmas
# ---------------------------------------------------------------------------

proc fastAdd(a, b: int): int {.inline.} = a + b   # ask C to inline it

# {.deprecated.} makes every USE of the proc print a warning with the
# message, guiding users to the replacement. (Not called here, to keep the
# build free of warnings.)
proc oldName(x: int): int {.deprecated: "use fastAdd instead".} = x

# {.used.} silences the "declared but not used" hint for something that is
# intentionally unused (e.g. kept for debugging).
proc debugHelper(): string {.used.} = "only for debugging"

# {.push pragma.} ... {.pop.} applies pragmas to every declaration in
# between. Here: turn off overflow and bounds checks for a hot loop (do
# this only for code you have tested well).
{.push overflowChecks: off, boundChecks: off.}
proc wrappingSum(xs: openArray[int32]): int32 =
  for x in xs: result += x          # may wrap around instead of raising
{.pop.}

# {.noinit.} skips zero-initialization of a big local buffer that you fill
# yourself anyway.
proc filledBuffer(): int =
  var buf {.noinit.}: array[1024, int]
  for i in 0..<buf.len: buf[i] = i
  buf[1023]

# A compile-time-only proc ({.compileTime.}) used to build a constant.
proc makeTable(): array[5, int] {.compileTime.} =
  for i in 0..4: result[i] = i * i * i
const Cubes = makeTable()

proc pragmaExamples(): seq[string] =
  result.add $fastAdd(2, 3)
  result.add $wrappingSum([high(int32), 1'i32])   # wrapped around
  result.add $filledBuffer()
  result.add $Cubes

# ---------------------------------------------------------------------------
# Calling C library functions
# ---------------------------------------------------------------------------
# `importc` names the C symbol (defaults to the Nim name), `header` tells
# Nim which header to #include in the generated C. `nodecl` / `dynlib`
# are alternatives for symbols without a header or in a shared library.

proc strlen(s: cstring): csize_t {.importc, header: "<string.h>".}
proc cAbs(x: cint): cint {.importc: "abs", header: "<stdlib.h>".}
proc toupper(c: cint): cint {.importc, header: "<ctype.h>".}
proc snprintf(buf: cstring, size: csize_t, fmt: cstring): cint
  {.importc, header: "<stdio.h>", varargs.}

# qsort takes a comparison callback. The callback must use the C calling
# convention: {.cdecl.}. `pointer` is C's `void*`.
# (Nim's `proc (a, b: pointer)` is `int (*)(void*, void*)` to C, while the header
# says `const void*`: GCC 14 makes that mismatch an error, so it is told that it
# is only a warning.)
{.passC: "-Wno-error=incompatible-pointer-types".}
proc qsort(base: pointer, n, size: csize_t,
           cmp: proc (a, b: pointer): cint {.cdecl.})
  {.importc, header: "<stdlib.h>".}

proc compareInts(a, b: pointer): cint {.cdecl.} =
  let x = cast[ptr cint](a)[]
  let y = cast[ptr cint](b)[]
  cint(x > y) - cint(x < y)

proc libcExamples(): seq[string] =
  result.add $strlen("hello")          # string -> cstring implicitly
  result.add $cAbs(-42)
  result.add $chr(toupper(cint(ord('q'))))
  var buf = newString(32)
  let n = snprintf(buf.cstring, csize_t(buf.len), "%d-%s-%.2f", 7.cint,
                   "seven".cstring, 7.0)
  buf.setLen(n)                        # snprintf returns the length
  result.add buf
  var xs = @[5.cint, 2, 9, 1, 7]
  qsort(addr xs[0], csize_t(xs.len), csize_t(sizeof(cint)), compareInts)
  result.add $xs

# ---------------------------------------------------------------------------
# Your own C code: {.compile.} and exportc
# ---------------------------------------------------------------------------
# `{.compile: "cdemo.c".}` compiles that C file (path relative to this
# source) and links it into the program. Its header `cdemo.h` sits next to
# it; naming it in `header:` makes the generated C include it, so the C
# compiler sees the real prototypes and the CPoint struct. (The source
# file's folder is on the C include path.) Without a header, Nim would emit
# its own prototype, which is fine for simple functions but cannot describe
# a C struct.

{.compile: "cdemo.c".}

{.push importc, cdecl, header: "cdemo.h".}   # applies to all until pop
proc c_add(a, b: cint): cint
proc c_mean(xs: ptr cdouble, n: cint): cdouble
proc c_map_ints(xs: ptr cint, n: cint, f: proc (x: cint): cint {.cdecl.})
proc c_sum_of_squares(n: cint): cint
{.pop.}

# A C struct as a Nim object. `bycopy` passes it by value like C does.
type
  CPoint {.importc: "CPoint", header: "cdemo.h", bycopy.} = object
    x, y: cint
proc c_make_point(x, y: cint): CPoint {.importc, cdecl, header: "cdemo.h".}

# Called FROM C (cdemo.c declares `extern int nim_square(int)`).
proc nimSquare(x: cint): cint {.exportc: "nim_square", cdecl.} = x * x

proc tripleIt(x: cint): cint {.cdecl.} = x * 3

proc ownCExamples(): seq[string] =
  result.add $c_add(40, 2)
  var data = @[1.0, 2.0, 6.0]
  result.add $c_mean(addr data[0], cint(data.len))
  var ints = @[1.cint, 2, 3]
  c_map_ints(addr ints[0], cint(ints.len), tripleIt)   # Nim callback
  result.add $ints
  result.add $c_sum_of_squares(3)                      # C calls Nim
  let p = c_make_point(3, 4)
  result.add $p.x & "," & $p.y

# ---------------------------------------------------------------------------
# emit: inline C
# ---------------------------------------------------------------------------
# {.emit.} pastes C code into the generated file. Handy for a tiny helper;
# for anything larger use a .c file. The `/*TYPESECTION*/` style markers and
# backtick-quoted Nim symbols are available for advanced uses.

{.emit: """
static int c_clamp(int x, int lo, int hi) {
  return x < lo ? lo : (x > hi ? hi : x);
}
""".}

proc c_clamp(x, lo, hi: cint): cint {.importc, nodecl.}

proc emitExamples(): seq[string] =
  result.add $c_clamp(150, 0, 100) & " " & $c_clamp(-5, 0, 100)

proc runExamples() =
  echo "== Everyday pragmas =="
  for s in pragmaExamples(): echo "  ", s
  echo "\n== C library functions =="
  for s in libcExamples(): echo "  ", s
  echo "\n== Our own C file =="
  for s in ownCExamples(): echo "  ", s
  echo "\n== emit =="
  for s in emitExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc upperViaC(s: string): string =
  ## TODO: return s in upper case using the imported C `toupper` on every
  ## char: upperViaC("abc1") == "ABC1".
  ## Hint: `chr(toupper(cint(ord(c))))` for each char c.
  result = ""

proc compareDesc(a, b: pointer): cint {.cdecl.} =
  ## TODO: a qsort comparator that sorts cints in DESCENDING order.
  ## Hint: like compareInts with x and y swapped.
  0

proc sortDescending(xs: var seq[cint]) =
  ## TODO: sort xs in descending order with the imported `qsort` and your
  ## compareDesc. Do nothing for an empty seq (addr xs[0] would fail).
  discard

proc meanViaC(xs: seq[float]): float =
  ## TODO: return the mean computed by the C function c_mean (0.0 for an
  ## empty seq, without touching xs[0]).
  ## Hint: c_mean(addr xs[0], cint(xs.len)) needs a `var` copy of xs,
  ## because `addr` requires a mutable location (or use `unsafeAddr`).
  result = -1.0

when isMainModule:
  runExamples()
  echo ""

  suite "lesson21 examples":
    test "pragmas":
      check pragmaExamples() == @["5", "-2147483648", "1023", "[0, 1, 8, 27, 64]"]
    test "libc":
      check libcExamples() == @["5", "42", "Q", "7-seven-7.00", "@[1, 2, 5, 7, 9]"]
    test "own C":
      check ownCExamples() == @["42", "3.0", "@[3, 6, 9]", "14", "3,4"]
    test "emit":
      check emitExamples() == @["100 0"]

  suite "lesson21 exercises":
    test "exercise: upperViaC":
      when tryExercises:
        check upperViaC("abc1") == "ABC1"
        check upperViaC("") == ""
      else:
        skip()
    test "exercise: sortDescending":
      when tryExercises:
        var xs = @[3.cint, 1, 4, 1, 5]
        sortDescending(xs)
        check xs == @[5.cint, 4, 3, 1, 1]
        var empty: seq[cint]
        sortDescending(empty)
        check empty.len == 0
      else:
        skip()
    test "exercise: meanViaC":
      when tryExercises:
        check meanViaC(@[2.0, 4.0]) == 3.0
        check meanViaC(@[]) == 0.0
      else:
        skip()
