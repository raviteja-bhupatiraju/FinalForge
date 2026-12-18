## Lesson 15: The effect system: raises, func, noSideEffect, tags
## ==============================================================
##
## Besides types, the Nim compiler tracks *effects*: what a proc may do
## beyond computing its result. It infers them for every proc, and you can
## state them as pragmas to have the compiler enforce a promise:
##
## ======================  ==================================================
## pragma                  promise
## ======================  ==================================================
## `{.raises: [A, B].}`    may raise only exceptions of these types
## `{.raises: [].}`        raises nothing catchable (checked exceptions!)
## `{.noSideEffect.}`      does not touch global state or do I/O
## `func`                  shorthand for `proc ... {.noSideEffect.}`
## `{.tags: [T].}`         performs only the listed kinds of effects
## `{.forbids: [T].}`      must not perform these effects (Nim 2)
## `{.gcsafe.}`            does not access GC'd global memory (threads)
## ======================  ==================================================
##
## Unlike Java's checked exceptions you only write `raises` where you want
## the guarantee (an API boundary, a callback that must not throw, a thread
## entry point). Everywhere else, inference does the work silently. Defects
## are never tracked: any proc may raise an IndexDefect, because those are
## bugs, not part of the contract.
##
## The examples use `compiles(...)` to ask the compiler whether a piece of
## code would be accepted, so the walkthrough can show rejected code
## without failing to build.

const tryExercises {.booldefine.} = false

# strictFuncs makes `func` stricter: it may not even mutate objects reached
# through a ref parameter. It is opt-in in Nim 2.2; this lesson enables it.
{.experimental: "strictFuncs".}

import std/[unittest, strutils, math]

# ---------------------------------------------------------------------------
# raises
# ---------------------------------------------------------------------------

proc parsePositive(s: string): int {.raises: [ValueError].} =
  # parseInt may raise ValueError; so may we. Listing it is enforced: if
  # this body could raise an IOError, compilation would fail.
  result = parseInt(s)
  if result <= 0:
    raise newException(ValueError, "not positive: " & s)

proc parseOrZero(s: string): int {.raises: [].} =
  # Promises to raise nothing: every ValueError must be handled inside.
  try:
    result = parsePositive(s)
  except ValueError:
    result = 0

proc inferred(s: string): int = parsePositive(s) * 2   # inferred: ValueError

proc raisesExamples(): seq[string] =
  result.add $parseOrZero("12") & " " & $parseOrZero("-3") & " " &
             $parseOrZero("abc")
  # A raises: [] proc may not call something that raises ValueError...
  result.add $compiles((proc (s: string): int {.raises: [].} = inferred(s)))
  # ...unless it catches it, or lists it.
  result.add $compiles(
    (proc (s: string): int {.raises: [ValueError].} = inferred(s)))
  # Defects are not tracked, so indexing is allowed in raises: [] code.
  result.add $compiles((proc (s: seq[int]): int {.raises: [].} = s[0]))

# ---------------------------------------------------------------------------
# func and noSideEffect
# ---------------------------------------------------------------------------
# A func may read its parameters and call other funcs, but not read or
# write global variables, call procs with side effects, or do I/O. That
# makes it deterministic: same inputs, same output. `debugEcho` is a
# special echo allowed in funcs for debugging.

var counter = 0            # a global variable

func area(w, h: float): float = w * h
func clampPercent(x: int): int = max(0, min(100, x))
func diagonal(w, h: float): float = sqrt(w * w + h * h)   # std/math funcs

proc bump(): int =         # a side effect: modifies a global
  inc counter
  counter

type Box = ref object
  value: int

proc funcExamples(): seq[string] =
  result.add $area(2, 3) & " " & $clampPercent(150) & " " & $diagonal(3, 4)
  result.add $compiles((func (): int = counter))      # reads a global: no
  result.add $compiles((func (): int = bump()))       # calls a proc with
                                                      # side effects: no
  result.add $compiles((func (x: int): int = x + 1))  # pure: yes
  # With strictFuncs, mutating through a ref parameter is rejected too:
  result.add $compiles((func (b: Box) = b.value = 1))
  # A plain proc may of course do all of these:
  result.add $compiles((proc (b: Box) = b.value = bump()))

# ---------------------------------------------------------------------------
# Tags
# ---------------------------------------------------------------------------
# Tags classify effects. The standard library tags I/O procs with types like
# ReadIOEffect, WriteIOEffect, ExecIOEffect, TimeEffect. You can define
# your own tags (any type, usually `object of RootEffect`) and then require
# that a proc does or does not perform them. This is a neat way to keep, for
# example, database access out of your pure business logic.

type
  DbEffect = object of RootEffect

proc queryDb(sql: string): int {.tags: [DbEffect].} = sql.len

proc businessRule(x: int): int {.tags: [].} = x * 2   # no effects allowed

proc tagExamples(): seq[string] =
  result.add $queryDb("select 1") & " " & $businessRule(21)
  result.add $compiles((proc (): int {.tags: [].} = queryDb("x")))
  result.add $compiles((proc (): int {.forbids: [DbEffect].} = queryDb("x")))
  result.add $compiles((proc (): int {.forbids: [DbEffect].} = businessRule(1)))
  # Writing to a file is tagged WriteIOEffect. (`echo` itself is special:
  # it is deliberately untracked so you can always add debug output.)
  result.add $compiles((proc () {.tags: [].} = stdout.write "hi"))

# ---------------------------------------------------------------------------
# Effects of callbacks: effectsOf
# ---------------------------------------------------------------------------
# A proc that calls a callback has the callback's effects. `effectsOf: f`
# says "my effects are whatever f's are", so passing a harmless callback
# keeps the caller's `raises: []` promise intact.

proc applyTo(xs: seq[int], f: proc (x: int): int {.nimcall.}): seq[int]
    {.effectsOf: f.} =
  for x in xs: result.add f(x)

proc triple(x: int): int {.nimcall.} = x * 3

proc safeTriples(xs: seq[int]): seq[int] {.raises: [].} =
  applyTo(xs, triple)       # fine: triple raises nothing

# ---------------------------------------------------------------------------
# gcsafe
# ---------------------------------------------------------------------------
# A proc is gcsafe if it does not access global variables that contain
# GC-managed memory (strings, seqs, refs, closures), directly or through
# the procs it calls. Thread entry points must be gcsafe (lesson 23)
# because each thread may not safely share such data without locks.

var names: seq[string]      # a global with managed memory
var total = 0               # a global int is plain memory

proc gcsafeExamples(): seq[string] =
  result.add $compiles((proc () {.gcsafe.} = names.add "x"))
  result.add $compiles((proc () {.gcsafe.} = inc total))
  # When you have made access safe yourself (e.g. with a lock), you can
  # tell the compiler with a {.gcsafe.}: block (use with care):
  let ok = compiles((proc () {.gcsafe.} =
    {.gcsafe.}:
      names.add "x"))
  result.add $ok

proc runExamples() =
  echo "== raises =="
  for s in raisesExamples(): echo "  ", s
  echo "\n== func and noSideEffect =="
  for s in funcExamples(): echo "  ", s
  echo "\n== tags =="
  for s in tagExamples(): echo "  ", s
  echo "\n== effectsOf =="
  echo "  ", safeTriples(@[1, 2, 3])
  echo "\n== gcsafe =="
  for s in gcsafeExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc toPort(s: string): int {.raises: [].} =
  ## TODO: parse s as a TCP port. Return the number if it is a valid integer
  ## in 1..65535, otherwise return -1. The {.raises: [].} pragma means no
  ## exception may escape, so handle parseInt's ValueError inside.
  ## Hint: try/except ValueError around parseInt.
  result = 0

func wordCount(s: string): int =
  ## TODO: return the number of words separated by whitespace:
  ## wordCount("  the quick  fox ") == 3. This is a func, so no globals, no
  ## echo.
  ## Hint: strutils' `splitWhitespace` is a func too: use its `.len`.
  result = 0

func discounted(prices: seq[float], percent: float): seq[float] =
  ## TODO: return a new seq with every price reduced by `percent` percent,
  ## rounded to 2 decimals: discounted(@[10.0, 3.0], 25) == @[7.5, 2.25].
  ## Hint: `round(p * (1 - percent / 100), 2)` (std/math is imported).
  result = @[]

when isMainModule:
  runExamples()
  echo ""

  suite "lesson15 examples":
    test "raises":
      check raisesExamples() == @["12 0 0", "false", "true", "true"]
    test "func":
      check funcExamples() == @["6.0 100 5.0", "false", "false", "true", "false",
                                "true"]
    test "tags":
      check tagExamples() == @["8 42", "false", "false", "true", "false"]
    test "effectsOf":
      check safeTriples(@[1, 2]) == @[3, 6]
    test "gcsafe":
      check gcsafeExamples() == @["false", "true", "true"]

  suite "lesson15 exercises":
    test "exercise: toPort":
      when tryExercises:
        check toPort("8080") == 8080
        check toPort("0") == -1
        check toPort("70000") == -1
        check toPort("http") == -1
      else:
        skip()
    test "exercise: wordCount":
      when tryExercises:
        check wordCount("  the quick  fox ") == 3
        check wordCount("") == 0
      else:
        skip()
    test "exercise: discounted":
      when tryExercises:
        check discounted(@[10.0, 3.0], 25) == @[7.5, 2.25]
        check discounted(@[], 50).len == 0
      else:
        skip()
