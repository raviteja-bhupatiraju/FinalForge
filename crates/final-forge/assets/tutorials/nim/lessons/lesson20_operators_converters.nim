## Lesson 20: Operators, converters and borrowing for distinct types
## =================================================================
##
## In Nim an operator is just a proc with a symbolic name. `a + b` calls the
## proc named `+` with arguments a and b, so overloading an operator for your
## own type is the same as writing a proc:
##
##   proc `+`(a, b: Vec2): Vec2 = ...
##
## Some names have special meaning:
##
## * `$` converts to a string; echo, string interpolation and `$` on
##   containers (seqs of your type) all use it.
## * `==` and `<` (and `<=`) are used by `!=`, `>`, `>=`, `max`, `min`,
##   `sort` (through `cmp`), tables, sets...
## * `[]` and `[]=` implement indexing (`x[i]`, `x[i] = v`), and `{}` too.
## * `contains` implements `in` and `notin`.
## * `+=`, `-=`... can be defined separately for efficiency, otherwise you
##   write them yourself.
## * You can invent new operators from the characters  + - * / \ < > = @ $
##   ~ & % ! ? ^ . |  e.g. `~=` or `<+>`. Their precedence is decided by the
##   first character (`*` binds tighter than `+`, which is tighter than `<`
##   ...), and operators ending in `=` (except comparisons) are assignments.
##
## A `converter` is a proc the compiler may call implicitly to convert one
## type to another. Powerful, but it hides what is going on: use sparingly.
##
## `{.borrow.}` reuses the base type's implementation for a `distinct` type
## (lesson 09), so you can give `Meters` exactly the operations that make
## sense (`+`, `<`) and not the ones that do not (`*` of two lengths is an
## area, not a length).

const tryExercises {.booldefine.} = false

import std/[unittest, algorithm, math, strutils, sequtils]

# ---------------------------------------------------------------------------
# Arithmetic operators for a vector type
# ---------------------------------------------------------------------------

type
  Vec2 = object
    x, y: float

proc `+`(a, b: Vec2): Vec2 = Vec2(x: a.x + b.x, y: a.y + b.y)
proc `-`(a, b: Vec2): Vec2 = Vec2(x: a.x - b.x, y: a.y - b.y)
proc `-`(a: Vec2): Vec2 = Vec2(x: -a.x, y: -a.y)            # unary minus
proc `+=`(a: var Vec2, b: Vec2) =                           # in place
  a.x += b.x
  a.y += b.y
proc `$`(v: Vec2): string = "(" & $v.x & ", " & $v.y & ")"
proc length(v: Vec2): float = sqrt(v.x * v.x + v.y * v.y)

# A brand-new operator: approximately equal.
proc `~=`(a, b: float): bool = abs(a - b) < 1e-9

proc vectorExamples(): seq[string] =
  let a = Vec2(x: 1, y: 2)
  let b = Vec2(x: 3, y: 4)
  result.add $(a + b) & " " & $(b - a) & " " & $(-a)
  var c = a
  c += b
  c += b
  result.add $c
  result.add $(b.length ~= 5.0) & " " & $(0.1 + 0.2 ~= 0.3)
  result.add $(@[a, b])                  # seq's $ uses our $
  result.add $(a == Vec2(x: 1, y: 2))    # objects get == for free

# ---------------------------------------------------------------------------
# Comparison: ==, <, cmp
# ---------------------------------------------------------------------------
# Defining `<` gives you `>` (Nim rewrites `a > b` to `b < a`); `<=` is
# separate. `sort` uses `cmp`, which returns negative, zero or positive.

type
  Version = object
    major, minor, patch: int

proc `$`(v: Version): string = $v.major & "." & $v.minor & "." & $v.patch

proc cmp(a, b: Version): int =
  result = cmp(a.major, b.major)
  if result == 0: result = cmp(a.minor, b.minor)
  if result == 0: result = cmp(a.patch, b.patch)

proc `<`(a, b: Version): bool = cmp(a, b) < 0
proc `<=`(a, b: Version): bool = cmp(a, b) <= 0

proc parseVersion(s: string): Version =
  let p = s.split('.')
  Version(major: parseInt(p[0]), minor: parseInt(p[1]), patch: parseInt(p[2]))

proc mapToVersions(xs: seq[string]): seq[Version] =
  for x in xs: result.add parseVersion(x)

proc compareExamples(): seq[string] =
  let v1 = parseVersion("1.10.0")
  let v2 = parseVersion("1.9.3")
  result.add $(v2 < v1) & " " & $(v1 > v2) & " " & $(v1 <= v1)
  result.add $max(v1, v2)
  var vs = @["2.0.0", "1.2.3", "1.10.0", "1.2.0"].mapToVersions
  vs.sort(cmp)                            # our cmp
  result.add $vs

# ---------------------------------------------------------------------------
# Indexing and `in`
# ---------------------------------------------------------------------------

type
  Grid = object
    w, h: int
    cells: seq[char]

proc newGrid(w, h: int): Grid =
  Grid(w: w, h: h, cells: newSeqWith(w * h, '.'))   # sequtils

proc `[]`(g: Grid, x, y: int): char = g.cells[y * g.w + x]
proc `[]=`(g: var Grid, x, y: int, c: char) = g.cells[y * g.w + x] = c
proc contains(g: Grid, c: char): bool = c in g.cells
proc `$`(g: Grid): string =
  for y in 0..<g.h:
    if y > 0: result.add '/'
    for x in 0..<g.w: result.add g[x, y]

proc indexExamples(): seq[string] =
  var g = newGrid(3, 2)
  g[1, 0] = '#'                     # calls `[]=`
  g[2, 1] = '@'
  result.add $g
  result.add $g[1, 0]               # calls `[]`
  result.add $('@' in g) & " " & $('X' notin g)   # calls contains

# ---------------------------------------------------------------------------
# Converters
# ---------------------------------------------------------------------------
# With this converter a `Percent` can be passed where a float is expected.

type
  Percent = object
    value: float

converter toFraction(p: Percent): float = p.value / 100

proc applyRate(amount: float, rate: float): float = amount * rate

proc converterExamples(): seq[string] =
  let tax = Percent(value: 25)
  result.add $applyRate(80.0, tax)  # tax converted implicitly to 0.25
  let f: float = tax                # also on assignment
  result.add $f

# ---------------------------------------------------------------------------
# Borrowing for distinct types
# ---------------------------------------------------------------------------

type
  Meters = distinct float
  Cents = distinct int

proc `+`(a, b: Meters): Meters {.borrow.}
proc `<`(a, b: Meters): bool {.borrow.}
proc `==`(a, b: Meters): bool {.borrow.}
proc `$`(m: Meters): string = $float(m) & "m"   # custom, not borrowed

proc `+`(a, b: Cents): Cents {.borrow.}
proc `==`(a, b: Cents): bool {.borrow.}
proc `*`(a: Cents, k: int): Cents = Cents(int(a) * k)

proc borrowExamples(): seq[string] =
  let a = Meters(1.5)
  let b = Meters(2.5)
  result.add $(a + b) & " " & $(a < b) & " " & $(a == b)
  result.add $compiles(a * b)              # not borrowed: no meaningful
                                           # meters * meters
  result.add $compiles(a + 1.0)            # no mixing with plain floats
  result.add $int(Cents(250) + Cents(199) * 2)

proc runExamples() =
  echo "== Vector operators =="
  for s in vectorExamples(): echo "  ", s
  echo "\n== Comparisons and cmp =="
  for s in compareExamples(): echo "  ", s
  echo "\n== Indexing and in =="
  for s in indexExamples(): echo "  ", s
  echo "\n== Converters =="
  for s in converterExamples(): echo "  ", s
  echo "\n== Borrowing =="
  for s in borrowExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc `*`(v: Vec2, k: float): Vec2 =
  ## TODO: scale a vector: Vec2(x: 1, y: 2) * 3.0 == Vec2(x: 3, y: 6).
  result = Vec2()

proc `-`(a, b: Cents): Cents =
  ## TODO: delete this body and borrow int's `-` instead: write
  ## `proc `-`(a, b: Cents): Cents {.borrow.}` (no `=` and no body).
  Cents(0)

proc `$`(c: Cents): string =
  ## TODO: format cents as dollars: $Cents(1999) == "$19.99",
  ## $Cents(5) == "$0.05".
  ## Hint: int(c) div 100 and int(c) mod 100; pad with `align(.., 2, '0')`.
  result = ""

type
  IntRange = object
    lo, hi: int

proc contains(r: IntRange, x: int): bool =
  ## TODO: make `x in r` true when lo <= x <= hi.
  result = false

when isMainModule:
  runExamples()
  echo ""

  suite "lesson20 examples":
    test "vector operators":
      check vectorExamples() == @["(4.0, 6.0) (2.0, 2.0) (-1.0, -2.0)",
        "(7.0, 10.0)", "true true", "@[(1.0, 2.0), (3.0, 4.0)]", "true"]
    test "comparisons":
      check compareExamples() == @["true true true", "1.10.0",
                                   "@[1.2.0, 1.2.3, 1.10.0, 2.0.0]"]
    test "indexing":
      check indexExamples() == @[".#./..@", "#", "true true"]
    test "converters":
      check converterExamples() == @["20.0", "0.25"]
    test "borrowing":
      check borrowExamples() == @["4.0m true false", "false", "false", "648"]

  suite "lesson20 exercises":
    test "exercise: Vec2 * float":
      when tryExercises:
        check Vec2(x: 1, y: 2) * 3.0 == Vec2(x: 3, y: 6)
      else:
        skip()
    test "exercise: borrowed Cents -":
      when tryExercises:
        check Cents(500) - Cents(120) == Cents(380)
      else:
        skip()
    test "exercise: $ for Cents":
      when tryExercises:
        check $Cents(1999) == "$19.99"
        check $Cents(5) == "$0.05"
        check $Cents(300) == "$3.00"
      else:
        skip()
    test "exercise: contains for IntRange":
      when tryExercises:
        let r = IntRange(lo: 1, hi: 10)
        check 5 in r
        check 10 in r
        check 11 notin r
      else:
        skip()
