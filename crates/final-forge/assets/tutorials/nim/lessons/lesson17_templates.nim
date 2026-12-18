## Lesson 17: Templates
## ====================
##
## A *template* is a simple form of macro: a piece of code that the compiler
## pastes in at each call site, with the arguments substituted. Templates
## look like procs and are called like procs, but no call happens at run
## time. Think C preprocessor macros, but type-aware, scoped and hygienic.
##
## Why use one instead of a proc?
##
## * Lazy arguments: an argument is substituted as code, so it is evaluated
##   only if (and as often as) the template body uses it. A logging template
##   can skip building an expensive message when logging is off.
## * Code blocks as arguments: `withLock lock: body`, `benchmark "x": body`.
##   Many "control structures" in Nim's standard library are templates
##   (`mapIt`, `withValue`, `check` in unittest...).
## * Zero overhead small helpers, and access to compile-time information
##   such as `instantiationInfo()` (the caller's file and line).
##
## Parameter kinds:
##
## * `untyped`: the argument is passed as raw syntax, not yet checked. Use
##   it for code blocks and for names the template introduces.
## * `typed`: the argument is type checked first, then passed.
## * a concrete type (`int`, `string`): checked like a proc argument.
##
## Templates are *hygienic*: variables declared inside a template get fresh
## hidden names, so they cannot clash with the caller's variables. Use
## `{.inject.}` (or a `{.dirty.}` template) when you WANT the caller to see
## a name, like the `it` of `mapIt`.
##
## Macros (lesson 18) go further: they receive the syntax tree and can
## compute any code they like.

const tryExercises {.booldefine.} = false

import std/[unittest, strutils]

# ---------------------------------------------------------------------------
# A first template
# ---------------------------------------------------------------------------

template square(x: int): int = x * x

template unless(cond: bool, body: untyped) =
  # A new "statement": runs body when cond is false.
  if not cond:
    body

proc basicExamples(): seq[string] =
  result.add $square(7)
  unless 2 + 2 == 5:
    result.add "math still works"
  # The last parameter of type untyped can be given as an indented block
  # after a colon, which is how `unless` above reads like a keyword.

# ---------------------------------------------------------------------------
# Lazy evaluation
# ---------------------------------------------------------------------------
# A proc evaluates its arguments before the call. A template substitutes
# the argument expression, so it runs only if the body reaches it.

var expensiveCalls = 0

proc expensiveMessage(): string =
  inc expensiveCalls
  "computed message"

var logEnabled = false
var logLines: seq[string]

template log(msg: string) =
  if logEnabled:
    logLines.add msg          # msg is evaluated here, and only here

proc lazyExamples(): seq[string] =
  expensiveCalls = 0
  logLines.setLen 0
  logEnabled = false
  log expensiveMessage()      # not evaluated: logging is off
  result.add $expensiveCalls
  logEnabled = true
  log expensiveMessage()      # evaluated now
  result.add $expensiveCalls & " " & $logLines

# Pitfall: an argument used twice is evaluated twice.
var sideEffects = 0
proc next(): int =
  inc sideEffects
  sideEffects

template doubleIt(x: int): int = x + x     # evaluates x twice

proc evaluatedTwice(): string =
  sideEffects = 0
  let v = doubleIt(next())                 # next() + next() = 1 + 2
  result = $v & " (next() ran " & $sideEffects & " times)"
  # Fix: bind the argument to a local first:
  #   template doubleOnce(x: int): int = (let y = x; y + y)

# ---------------------------------------------------------------------------
# Block arguments
# ---------------------------------------------------------------------------

template repeatTimes(n: int, body: untyped) =
  for i in 1..n:
    body

template withSection(output: var seq[string], title: string, body: untyped) =
  output.add "[" & title & "]"
  body
  output.add "[/" & title & "]"

proc blockExamples(): seq[string] =
  var s = ""
  repeatTimes 3:
    s.add "ab"
  result.add s
  withSection(result, "intro"):
    result.add "hello"

# ---------------------------------------------------------------------------
# Hygiene, inject and dirty
# ---------------------------------------------------------------------------
# `tmp` inside `swapValues` is hygienic: renamed behind the scenes, so the
# caller's own `tmp` is not touched.

template swapValues(a, b: untyped) =
  let tmp = a
  a = b
  b = tmp

# Here the caller's body is meant to use `it`, so it is injected.
template forEachIt(xs: seq[int], body: untyped) =
  for item in xs:
    let it {.inject.} = item
    body

# A {.dirty.} template turns hygiene off for the whole template.
template defineCounter(name: untyped) {.dirty.} =
  var name = 0
  proc `inc name`() = inc name   # builds the identifier "inc" & name

proc hygieneExamples(): seq[string] =
  var tmp = 1
  var other = 2
  swapValues(tmp, other)
  result.add $tmp & " " & $other           # works despite the name clash
  var total = 0
  forEachIt(@[1, 2, 3]):
    total += it * 10
  result.add $total
  defineCounter(clicks)
  incclicks()
  incclicks()
  result.add $clicks

# ---------------------------------------------------------------------------
# typed vs untyped, and compile-time info
# ---------------------------------------------------------------------------

template typeName(x: typed): string = $typeof(x)

template here(): string =
  # instantiationInfo gives the file and line of the template's CALLER.
  let info = instantiationInfo()
  info.filename & ":" & $info.line

template declareVar(name: untyped, value: typed) =
  # name is untyped: it does not exist yet, the template creates it.
  var name {.inject.} = value

proc typedExamples(): seq[string] =
  result.add typeName(1.5) & " " & typeName(@["a"])
  result.add here().split(':')[0]
  declareVar(answer, 42)
  result.add $answer

proc runExamples() =
  echo "== Basics =="
  for s in basicExamples(): echo "  ", s
  echo "\n== Lazy evaluation =="
  for s in lazyExamples(): echo "  ", s
  echo "  ", evaluatedTwice()
  echo "\n== Block arguments =="
  for s in blockExamples(): echo "  ", s
  echo "\n== Hygiene and inject =="
  for s in hygieneExamples(): echo "  ", s
  echo "\n== typed, untyped, instantiationInfo =="
  for s in typedExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

template whileCounting(counter: var int, cond: bool, body: untyped) =
  ## TODO: run body while cond is true, incrementing `counter` once per
  ## iteration (before running body).
  ## Hint: a `while cond:` loop containing `inc counter` and `body`. The
  ## condition must be re-evaluated each time: that is why it is passed to
  ## a template and not to a proc.
  discard

template orDefault(expr, fallback: untyped): untyped =
  ## TODO: evaluate expr; if it raises a CatchableError, evaluate and return
  ## fallback instead. orDefault(parseInt("x"), -1) == -1.
  ## fallback must NOT be evaluated when expr succeeds.
  ## Hint: `try: expr except CatchableError: fallback` is an expression.
  fallback

template withIndex(xs: openArray[string], body: untyped) =
  ## TODO: loop over xs and make `idx` (the index) and `item` (the element)
  ## visible inside body.
  ## Hint: `for i, x in xs:` then `let idx {.inject.} = i` and
  ## `let item {.inject.} = x`, then `body`.
  discard

when isMainModule:
  runExamples()
  echo ""

  suite "lesson17 examples":
    test "basics":
      check basicExamples() == @["49", "math still works"]
    test "lazy evaluation":
      check lazyExamples() == @["0", "1 @[\"computed message\"]"]
      check evaluatedTwice() == "3 (next() ran 2 times)"
    test "block arguments":
      check blockExamples() == @["ababab", "[intro]", "hello", "[/intro]"]
    test "hygiene":
      check hygieneExamples() == @["2 1", "60", "2"]
    test "typed":
      check typedExamples() == @["float64 seq[string]", "lesson17_templates.nim",
                                 "42"]

  suite "lesson17 exercises":
    test "exercise: whileCounting":
      when tryExercises:
        var n = 0
        var x = 1
        whileCounting(n, x < 100):
          x *= 3
        check n == 5
        check x == 243
      else:
        skip()
    test "exercise: orDefault":
      when tryExercises:
        check orDefault(parseInt("12"), -1) == 12
        check orDefault(parseInt("x"), -1) == -1
        var fallbackRuns = 0
        let v = orDefault(parseInt("5"), (inc fallbackRuns; 0))
        check v == 5
        check fallbackRuns == 0
      else:
        skip()
    test "exercise: withIndex":
      when tryExercises:
        var parts: seq[string]
        withIndex(["a", "b"]):
          parts.add $idx & item
        check parts == @["0a", "1b"]
      else:
        skip()
