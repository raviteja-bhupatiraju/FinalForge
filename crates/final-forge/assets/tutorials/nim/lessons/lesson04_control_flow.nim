## Lesson 04: Control flow: if, case, when, loops and blocks
## =========================================================
##
## Nim's control flow is familiar from Python and C, with a few twists:
##
## * `if` and `case` are expressions: they can produce a value.
## * `case` must be exhaustive. For a type with many values (int, string)
##   you need an `else` branch; for a small enum the compiler checks that
##   every value is covered.
## * `when` is a compile-time `if`: the branches not taken are not compiled
##   at all, so they may even contain code that would not type check on
##   this platform. It replaces C's `#ifdef`.
## * `for` loops iterate over *iterators* (lesson 10); `a..b` is an inclusive
##   range, `a..<b` excludes the end.
## * `block` makes a new scope and, with a label, a target for `break`, which
##   is how you leave nested loops.

const tryExercises {.booldefine.} = false

import std/unittest

# ---------------------------------------------------------------------------
# if / elif / else
# ---------------------------------------------------------------------------
# The condition must be a `bool`: there is no truthiness, so write
# `if s.len > 0:` rather than `if s:`.

proc grade(score: int): char =
  if score >= 90: 'A'
  elif score >= 80: 'B'
  elif score >= 70: 'C'
  else: 'F'

proc maxOf(a, b: int): int =
  # if as an expression, inline. Both branches must have the same type.
  result = if a > b: a else: b

# ---------------------------------------------------------------------------
# case
# ---------------------------------------------------------------------------
# A branch can list several values and ranges, separated by commas. There is
# no fall through (no `break` needed). `case` works on ordinal types (ints,
# chars, enums, bools) and on strings.

proc describeChar(c: char): string =
  case c
  of 'a', 'e', 'i', 'o', 'u': "vowel"
  # Branches may not overlap: writing `of 'a'..'z'` here would be the error
  # "duplicate case label", because the vowels are already taken. So the
  # consonants are listed as the ranges between the vowels.
  of 'b'..'d', 'f'..'h', 'j'..'n', 'p'..'t', 'v'..'z': "consonant"
  of '0'..'9': "digit"
  else: "other"

proc httpStatus(code: int): string =
  case code
  of 200: "OK"
  of 301, 302: "redirect"
  of 400..499: "client error"
  of 500..599: "server error"
  else: "unknown"

proc command(s: string): string =
  case s
  of "start", "go": "starting"
  of "stop": "stopping"
  else: "unknown command: " & s

# ---------------------------------------------------------------------------
# when: compile-time branching
# ---------------------------------------------------------------------------
# `when` conditions must be known at compile time: constants, `defined(x)`
# for -d:x switches, platform checks like `defined(windows)`, and type
# tests. Code in a false branch is skipped entirely.

proc platformName(): string =
  when defined(windows): "windows"
  elif defined(macosx): "macOS"
  elif defined(linux): "linux"
  else: "another OS"

# ---------------------------------------------------------------------------
# while, for, break and continue
# ---------------------------------------------------------------------------

proc collatzLength(start: int): int =
  ## Number of steps for the Collatz sequence from `start` to reach 1.
  var n = start
  while n != 1:
    n = if n mod 2 == 0: n div 2 else: 3 * n + 1
    inc result         # `inc x` is x += 1 (and `dec x` is x -= 1)

proc loopExamples(): seq[string] =
  var s = ""
  for i in 1..5: s.add $i            # 1 to 5 inclusive
  result.add s
  s = ""
  for i in 0..<5: s.add $i           # 0 to 4
  result.add s
  s = ""
  for i in countdown(10, 0, 3): s.add $i & " "   # 10 7 4 1
  result.add s
  s = ""
  for i in countup(0, 10, 5): s.add $i & " "     # 0 5 10
  result.add s
  s = ""
  for i in 1..10:
    if i mod 2 == 0: continue        # skip even numbers
    if i > 7: break                  # leave the loop
    s.add $i
  result.add s
  s = ""
  for ch in "nim": s.add ch & "."    # strings iterate over their chars
  result.add s
  s = ""
  for i, ch in "abc": s.add $i & ch  # index and value
  result.add s

# ---------------------------------------------------------------------------
# block and labeled break
# ---------------------------------------------------------------------------
# `break` leaves the innermost loop. To leave several at once, name an outer
# block and `break thatName`. A block can also be an expression whose value
# is its last line.

proc findPair(target: int): string =
  result = "none"
  block search:
    for a in 1..9:
      for b in a..9:
        if a * b == target:
          result = $a & "x" & $b
          break search          # leaves both loops

proc blockValue(): int =
  let x = block:
    var acc = 0
    for i in 1..4: acc += i
    acc * 10                    # the value of the block
  result = x

proc runExamples() =
  echo "== if =="
  for s in [95, 85, 72, 10]: echo "grade(", s, ") = ", grade(s)
  echo "maxOf(3, 9) = ", maxOf(3, 9)
  echo "\n== case =="
  for c in ['e', 'x', '7', '#']: echo c, ": ", describeChar(c)
  for code in [200, 302, 404, 503, 42]: echo code, ": ", httpStatus(code)
  echo command("go"), " / ", command("fly")
  echo "\n== when =="
  echo "compiled for ", platformName()
  echo "\n== Loops =="
  for line in loopExamples(): echo "  ", line
  echo "collatzLength(27) = ", collatzLength(27)
  echo "\n== Blocks =="
  echo "findPair(42) = ", findPair(42)
  echo "blockValue() = ", blockValue()

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc fizzBuzz(n: int): string =
  ## TODO: return "FizzBuzz" if n is divisible by 15, "Fizz" if by 3, "Buzz"
  ## if by 5, and otherwise the number as a string ($n).
  ## Hint: test 15 first, with if/elif/else.
  result = ""

proc daysInMonth(month: int, leap: bool): int =
  ## TODO: return the number of days in month 1..12 (February has 29 days
  ## when `leap` is true, else 28). Return 0 for an invalid month.
  ## Hint: one `case month` with branches like `of 4, 6, 9, 11: 30`.
  result = 0

proc firstSquareAbove(limit: int): int =
  ## TODO: return the smallest perfect square strictly greater than `limit`
  ## (firstSquareAbove(10) == 16, firstSquareAbove(16) == 25).
  ## Hint: `var i = 1` and a `while i * i <= limit: inc i` loop.
  result = 0

proc countPrimes(n: int): int =
  ## TODO: return how many primes are in 2..n (countPrimes(10) == 4).
  ## Hint: two nested `for` loops; use a `block` or a bool flag to stop
  ## testing divisors once one is found.
  result = 0

when isMainModule:
  runExamples()
  echo ""

  suite "lesson04 examples":
    test "if":
      check grade(95) == 'A'
      check grade(85) == 'B'
      check grade(10) == 'F'
      check maxOf(3, 9) == 9
    test "case":
      check describeChar('e') == "vowel"
      check describeChar('x') == "consonant"
      check describeChar('7') == "digit"
      check describeChar('#') == "other"
      check httpStatus(404) == "client error"
      check command("go") == "starting"
    test "when":
      check platformName().len > 0
    test "loops":
      check loopExamples() == @["12345", "01234", "10 7 4 1 ", "0 5 10 ",
                                "1357", "n.i.m.", "0a1b2c"]
      check collatzLength(1) == 0
      check collatzLength(27) == 111
    test "blocks":
      check findPair(42) == "6x7"
      check findPair(97) == "none"
      check blockValue() == 100

  suite "lesson04 exercises":
    test "exercise: fizzBuzz":
      when tryExercises:
        check fizzBuzz(1) == "1"
        check fizzBuzz(9) == "Fizz"
        check fizzBuzz(10) == "Buzz"
        check fizzBuzz(30) == "FizzBuzz"
      else:
        skip()
    test "exercise: daysInMonth":
      when tryExercises:
        check daysInMonth(1, false) == 31
        check daysInMonth(2, false) == 28
        check daysInMonth(2, true) == 29
        check daysInMonth(11, true) == 30
        check daysInMonth(13, false) == 0
      else:
        skip()
    test "exercise: firstSquareAbove":
      when tryExercises:
        check firstSquareAbove(0) == 1
        check firstSquareAbove(10) == 16
        check firstSquareAbove(16) == 25
      else:
        skip()
    test "exercise: countPrimes":
      when tryExercises:
        check countPrimes(1) == 0
        check countPrimes(10) == 4
        check countPrimes(100) == 25
      else:
        skip()
