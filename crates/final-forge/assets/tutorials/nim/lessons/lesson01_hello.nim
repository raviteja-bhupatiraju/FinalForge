## Lesson 01: Hello, Nim: echo, comments and indentation
## =====================================================
##
## Welcome to the Nim Tour. Each lesson is one runnable Nim file. Read it from
## top to bottom: the comments are the tutorial, the code is the example.
##
## How to use this tour in Final Forge
## -----------------------------------
## * F9 runs the lesson in the active editor. The IDE compiles it with
##   `nim c --outdir:bin lessons/<lesson>.nim` and runs `bin/<lesson>`; the
##   output (a short walkthrough followed by test results) appears in the
##   Output pane.
## * Ctrl+Alt+PgDn / Ctrl+Alt+PgUp move to the next / previous lesson, and
##   Shift+Ctrl+Alt+L shows the lesson list with done marks.
## * Every lesson ends with exercises. Find the procs marked TODO, write their
##   bodies, then press Ctrl+Alt+K (Help > Language Tours > Check Lesson). That
##   runs `nim c -r -d:tryExercises --outdir:bin lessons/<lesson>.nim`, which
##   switches the exercise tests on. When every test passes and none is
##   skipped, the lesson is marked done.
## * The Test Explorer runs `nimble test`, which runs every lesson.
##
## From a terminal, the same thing is:
##
##   nim c -r lessons/lesson01_hello.nim                    # walkthrough + tests
##   nim c -r -d:tryExercises lessons/lesson01_hello.nim    # also the exercises
##
## What Nim is
## -----------
## Nim is a statically typed, compiled language with a Python-like syntax. The
## compiler translates Nim to C (or C++, or JavaScript) and then calls a C
## compiler, so programs run at C speed and talk to C libraries easily. Memory
## is managed automatically (by reference counting with ARC/ORC in Nim 2, see
## lesson 16), and the language has a powerful macro system (lesson 18).
##
## If you know Python, the look will feel familiar. If you know C, Rust or
## Go, the semantics will: values have fixed types known at compile time,
## and there is no interpreter at run time.

# ---------------------------------------------------------------------------
# The exercise switch. Every lesson starts with this line. `booldefine` means
# the value can be overridden from the command line: `-d:tryExercises` makes
# it true. Lesson 18 explains compile-time defines in depth.
const tryExercises {.booldefine.} = false

import std/unittest    # the standard unit test framework (lesson 24)

# ---------------------------------------------------------------------------
# Comments
# ---------------------------------------------------------------------------
# A `#` starts a comment that runs to the end of the line.
#
# `##` is a documentation comment: `nim doc` turns it into HTML. Doc comments
# belong to the thing they follow (a module, a proc, a type field), so the
# block at the very top of this file documents the module itself.
#
#[ A multi-line comment is written between #[ and ]#.
   Multi-line comments #[ can be nested ]#, which makes it easy to comment
   out a block of code that already contains comments. ]#

proc greet(name: string): string =
  ## Returns a friendly greeting. This `##` line documents `greet`.
  result = "Hello, " & name & "!"   # `&` joins (concatenates) strings

# ---------------------------------------------------------------------------
# Indentation is syntax
# ---------------------------------------------------------------------------
# Like Python, Nim uses indentation instead of braces to group statements.
# A colon (or `=` after a proc header) opens a block; the indented lines below
# belong to it. Use spaces: TABS ARE NOT ALLOWED in Nim source. Two spaces
# per level is the community convention.
#
# Statements end at the end of the line; semicolons are only needed to put
# two statements on one line. A long expression may continue on the next
# line if the line ends with an operator, a comma or an open bracket.

proc describeNumber(n: int): string =
  if n < 0:
    "negative"         # the last expression of a block can be its value
  elif n == 0:
    "zero"
  else:
    "positive"

proc longSum(): int =
  # The expression continues after a trailing operator:
  result = 1 + 2 + 3 +
           4 + 5 + 6

# ---------------------------------------------------------------------------
# discard: values must be used
# ---------------------------------------------------------------------------
# In Nim you cannot silently ignore the return value of a proc. Writing
# `greet("Ann")` on its own line is a compile error ("expression has to be
# used or discarded"). This catches bugs where a result was meant to be
# checked. When you really do not need a value, say so with `discard`.
# (Lesson 05 shows the {.discardable.} pragma, which lifts this rule for one
# proc.)

proc ignoreAValue() =
  discard greet("nobody")    # computed and thrown away, on purpose

# `discard` on its own is also the "do nothing" statement, like Python's
# `pass`: an empty block is not allowed, so write `discard` there.
proc nothingYet() =
  discard

# ---------------------------------------------------------------------------
# echo
# ---------------------------------------------------------------------------
# `echo` prints its arguments followed by a newline. It accepts any number of
# arguments of any type that can be turned into a string (with the `$`
# operator, lesson 08) and prints them without separators.
#
# Calling a proc does not always need parentheses: `echo "hi"` is a "command
# call". `echo("hi")` means the same.

proc runExamples() =
  echo "== echo =="
  echo "Hello, world!"
  echo "Several ", "arguments ", 42, " ", 3.5, " ", true
  echo("With parentheses works too")

  echo "\n== A proc call =="
  echo greet("Nim")

  echo "\n== Indentation and if as an expression =="
  for n in [-5, 0, 7]:
    echo n, " is ", describeNumber(n)
  echo "longSum() = ", longSum()

  echo "\n== String literals =="
  echo "escapes: tab[\t] quote[\"] backslash[\\]"
  echo r"raw string: C:\no\escapes\here"     # r"..." ignores escapes
  echo """triple quoted
strings can span lines"""

  echo "\n== discard =="
  ignoreAValue()
  nothingYet()
  echo "ignoreAValue() and nothingYet() ran and printed nothing"

  echo "\n== Two statements on one line =="
  var a = 1; var b = 2
  echo "a + b = ", a + b

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------
# The procs below are stubs. Replace each body as the TODO says, then press
# Ctrl+Alt+K. Until then their tests show as [SKIPPED].

proc farewell(name: string): string =
  ## TODO: return "Goodbye, <name>." For example farewell("Ann") must return
  ## "Goodbye, Ann." (with the final period).
  ## Hint: look at how `greet` joins strings with `&`.
  result = ""

proc signOf(n: int): int =
  ## TODO: return -1 for negative numbers, 0 for zero and 1 for positive
  ## numbers.
  ## Hint: copy the shape of `describeNumber`; an if/elif/else can be the
  ## last expression of a proc.
  result = 0

# ---------------------------------------------------------------------------
# Running it all
# ---------------------------------------------------------------------------
# `when isMainModule:` is true only when this file is the program being built,
# not when another module imports it (like `if __name__ == "__main__"` in
# Python). `when` is a compile-time `if` (lesson 04).

when isMainModule:
  runExamples()
  echo ""

  # A `suite` groups tests; each `test` runs its body and reports [OK] or
  # [FAILED]. `check` reports the failing expression and its values.
  suite "lesson01 examples":
    test "greet joins strings":
      check greet("Nim") == "Hello, Nim!"
    test "describeNumber":
      check describeNumber(-1) == "negative"
      check describeNumber(0) == "zero"
      check describeNumber(10) == "positive"
    test "longSum":
      check longSum() == 21

  suite "lesson01 exercises":
    test "exercise: farewell":
      when tryExercises:
        check farewell("Ann") == "Goodbye, Ann."
        check farewell("Nim") == "Goodbye, Nim."
      else:
        skip()
    test "exercise: signOf":
      when tryExercises:
        check signOf(-7) == -1
        check signOf(0) == 0
        check signOf(12) == 1
      else:
        skip()
