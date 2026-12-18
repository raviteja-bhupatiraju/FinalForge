## Lesson 14: Exceptions, defer and Defects
## ========================================
##
## Nim reports errors with exceptions, much like Python, Java or C#:
## `raise` throws, `try`/`except`/`finally` catches and cleans up. Exceptions
## are `ref object`s that inherit from `Exception`, and the hierarchy has two
## very different halves:
##
## * `CatchableError` (and subtypes such as `ValueError`, `IOError`,
##   `OSError`, `KeyError`): expected failures that a program should handle,
##   such as a missing file or bad user input.
## * `Defect` (`IndexDefect`, `OverflowDefect`, `RangeDefect`,
##   `NilAccessDefect`, `AssertionDefect`, ...): BUGS. An index out of bounds
##   is not something to recover from, it is something to fix. With the
##   `--panics:on` switch Defects terminate the program immediately and
##   cannot be caught; even without it, do not use them for control flow.
##
## Other points:
##
## * `defer` schedules a statement to run when the current scope exits, by
##   any route (normal end, return, exception), like Go's defer.
## * `try` is an expression: `let n = try: parseInt(s) except ValueError: 0`.
## * The effect system (lesson 15) can track which exceptions a proc may
##   raise, giving you checked exceptions where you want them.
## * For "expected absence" many APIs return `Option[T]` (std/options) or a
##   bool instead of raising; exceptions are for failures.

const tryExercises {.booldefine.} = false

import std/[unittest, strutils]

# ---------------------------------------------------------------------------
# try / except / finally
# ---------------------------------------------------------------------------

proc parseNumber(s: string): string =
  try:
    let n = parseInt(s)            # raises ValueError on bad input
    result = "parsed " & $n
  except ValueError as e:          # `as e` binds the exception object
    result = "ValueError: " & e.msg
  finally:
    result.add " [finally ran]"    # runs whether or not an exception occurred

proc tryAsExpression(s: string): int =
  try: parseInt(s) except ValueError: -1

proc multipleExcepts(action: int): string =
  try:
    case action
    of 0: raise newException(KeyError, "no such key")
    of 1: raise newException(IOError, "disk on fire")
    of 2: raise newException(ValueError, "bad value")
    else: result = "fine"
  except KeyError, IOError:        # either one
    result = "key or io: " & getCurrentExceptionMsg()
  except CatchableError:           # anything else catchable (catch-all)
    result = "other: " & $getCurrentException().name

# ---------------------------------------------------------------------------
# Raising and custom exceptions
# ---------------------------------------------------------------------------
# `newException(Type, "message")` creates an exception object; `raise`
# throws it. Define your own types by inheriting from CatchableError (or a
# more specific one like ValueError), forming a hierarchy callers can catch
# at the level they care about.

type
  AppError = object of CatchableError
  ConfigError = object of AppError
    line: int                      # exceptions can carry extra fields
  NetworkError = object of AppError

  AgeError = object of ValueError  # used in the exercises

proc loadConfig(text: string): seq[string] =
  let lines = text.splitLines()      # a seq[string]
  for i, line in lines:
    if line.len > 0 and '=' notin line:
      var e = newException(ConfigError, "line " & $(i + 1) & ": missing '='")
      e.line = i + 1
      raise e
    if line.len > 0: result.add line

proc hierarchyExample(text: string): string =
  try:
    result = $loadConfig(text).len & " settings"
  except ConfigError as e:
    result = "config error at line " & $e.line & " (" & e.msg & ")"
  except AppError:                 # would catch NetworkError too
    result = "some app error"

# Re-raising: a bare `raise` inside `except` rethrows the current exception.
# To wrap a low-level error in a higher-level one, pass it as `parentException`.
proc fetch(url: string): string =
  try:
    if not url.startsWith("http"):
      raise newException(ValueError, "bad scheme")
    result = "ok"
  except ValueError as e:
    raise newException(NetworkError, "cannot fetch " & url, e)

proc chainExample(): string =
  try:
    discard fetch("ftp://x")
  except NetworkError as e:
    result = e.msg & " <- " & e.parent.msg

# ---------------------------------------------------------------------------
# defer
# ---------------------------------------------------------------------------
# A `defer` statement runs at the end of the enclosing scope (block or proc),
# in reverse order when there are several. It keeps clean-up next to setup.

proc deferExample(fail: bool, log: var seq[string]) =
  log.add "open"
  defer: log.add "close"            # runs last
  defer: log.add "flush"            # runs before close (reverse order)
  if fail:
    raise newException(IOError, "write failed")
  log.add "write"

proc runDefer(fail: bool): seq[string] =
  try:
    deferExample(fail, result)
  except IOError:
    result.add "caught"

# ---------------------------------------------------------------------------
# Defects
# ---------------------------------------------------------------------------
# `assert cond` checks a condition in debug builds (removed by -d:danger
# and by --assertions:off); `doAssert cond` always checks. Both raise an
# AssertionDefect. Defects are shown here being caught ONLY to demonstrate
# them; in real code, let them crash and fix the bug.

proc defectExamples(): seq[string] =
  try:
    doAssert 1 + 1 == 3, "math is broken"
  except AssertionDefect as e:
    result.add "AssertionDefect: " & e.msg.split(" ")[^3 .. ^1].join(" ")
  try:
    var s = @[1, 2, 3]
    let i = s.len
    discard s[i]
  except IndexDefect:
    result.add "IndexDefect"
  result.add $(IndexDefect is Defect) & " " & $(ValueError is CatchableError) &
             " " & $(ValueError is Defect)

proc runExamples() =
  echo "== try / except / finally =="
  echo "  ", parseNumber("42")
  echo "  ", parseNumber("4x2")
  echo "  tryAsExpression(\"7\") = ", tryAsExpression("7"),
       ", tryAsExpression(\"x\") = ", tryAsExpression("x")
  for a in 0..3: echo "  ", multipleExcepts(a)
  echo "\n== Custom exceptions =="
  echo "  ", hierarchyExample("a=1\nb=2")
  echo "  ", hierarchyExample("a=1\noops\nc=3")
  echo "  ", chainExample()
  echo "\n== defer =="
  echo "  ", runDefer(false)
  echo "  ", runDefer(true)
  echo "\n== Defects =="
  for s in defectExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc parseAge(s: string): int =
  ## TODO: parse s as an integer age. Raise AgeError with a message when s
  ## is not a number or the value is outside 0..150; otherwise return it.
  ## Hint: wrap parseInt in try/except ValueError and raise
  ## newException(AgeError, "..."); then check the range.
  result = 0

proc parseOr(s: string, fallback: int): int =
  ## TODO: return parseInt(s), or `fallback` if parsing raises ValueError.
  ## Hint: try as an expression.
  result = 0

proc collectErrors(inputs: openArray[string]): seq[string] =
  ## TODO: call parseAge on every input; collect "ok" for successes and the
  ## string "error" for every AgeError, keeping going after errors.
  ## collectErrors(["5", "x", "200"]) == @["ok", "error", "error"].
  ## Hint: a try/except inside the loop.
  result = @[]

proc guarded(log: var seq[string], fail: bool) =
  ## TODO: add "start" to log, then use `defer` so that "end" is ALWAYS added
  ## last, then raise a ValueError("boom") if fail is true, else add "work".
  ## Expected logs: @["start", "work", "end"] or (raising) @["start", "end"].
  discard

when isMainModule:
  runExamples()
  echo ""

  suite "lesson14 examples":
    test "try/except/finally":
      check parseNumber("42") == "parsed 42 [finally ran]"
      check parseNumber("x").startsWith("ValueError: ")
      check tryAsExpression("x") == -1
      check multipleExcepts(0) == "key or io: no such key"
      check multipleExcepts(1) == "key or io: disk on fire"
      check multipleExcepts(2) == "other: ValueError"
      check multipleExcepts(3) == "fine"
    test "custom exceptions":
      check hierarchyExample("a=1\nb=2") == "2 settings"
      check hierarchyExample("a=1\noops") ==
        "config error at line 2 (line 2: missing '=')"
      check chainExample() == "cannot fetch ftp://x <- bad scheme"
      expect ConfigError:
        discard loadConfig("bad")
    test "defer":
      check runDefer(false) == @["open", "write", "flush", "close"]
      check runDefer(true) == @["open", "flush", "close", "caught"]
    test "defects":
      check defectExamples() == @["AssertionDefect: math is broken",
                                  "IndexDefect", "true true false"]

  suite "lesson14 exercises":
    test "exercise: parseAge":
      when tryExercises:
        check parseAge("42") == 42
        check parseAge("0") == 0
        expect AgeError:
          discard parseAge("abc")
        expect AgeError:
          discard parseAge("151")
        expect AgeError:
          discard parseAge("-1")
      else:
        skip()
    test "exercise: parseOr":
      when tryExercises:
        check parseOr("12", 0) == 12
        check parseOr("twelve", 7) == 7
      else:
        skip()
    test "exercise: collectErrors":
      when tryExercises:
        check collectErrors(["5", "x", "200"]) == @["ok", "error", "error"]
        check collectErrors([]).len == 0
      else:
        skip()
    test "exercise: guarded":
      when tryExercises:
        var log: seq[string]
        guarded(log, false)
        check log == @["start", "work", "end"]
        var log2: seq[string]
        expect ValueError:
          guarded(log2, true)
        check log2 == @["start", "end"]
      else:
        skip()
