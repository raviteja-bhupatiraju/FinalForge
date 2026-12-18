## Lesson 02: var, let, const and identifiers
## ==========================================
##
## Nim has three ways to give a name to a value, and the difference between
## them is *when* the value is fixed:
##
## ========  =====================================  ==========================
## keyword   meaning                                similar to
## ========  =====================================  ==========================
## `var`     a mutable variable                     `let mut` (Rust), `var` (JS)
## `let`     set once at run time, then read-only   `let` (Rust), `final` (Java)
## `const`   computed at COMPILE time               `const` (Rust), `constexpr`
## ========  =====================================  ==========================
##
## Prefer `let` for values that never change after they are computed and
## `const` for values known when the program is compiled. Use `var` only when
## you actually mutate. Readers then know at a glance what can change.
##
## This lesson also covers Nim's unusual identifier rules: identifiers are
## "style insensitive", so `userName`, `user_name` and `username` are the same
## name. More on that below.

const tryExercises {.booldefine.} = false

import std/unittest

# ---------------------------------------------------------------------------
# var: mutable variables
# ---------------------------------------------------------------------------
# A declaration names the variable and either its type, its initial value,
# or both. With only a value, the type is inferred from it. With only a type,
# the variable starts at its type's default value: 0 for numbers, false for
# bool, "" for strings, an empty seq, nil for references. Nim never leaves a
# variable with garbage contents (unlike C).

proc varExamples(): string =
  var count = 10           # type inferred: int
  var ratio: float = 0.5   # explicit type and value
  var name: string         # explicit type, default value ""
  var flag: bool           # default false
  count += 5               # mutation is fine: it is a var
  ratio = ratio * 2
  name = "nim"
  # A `var` section declares several variables with one keyword:
  var
    x = 1
    y = 2
  x = x + y
  result = $count & " " & $ratio & " " & name & " " & $flag & " " & $x
  # `$` converts a value to a string (lesson 08).

# ---------------------------------------------------------------------------
# let: single assignment
# ---------------------------------------------------------------------------
# `let` values are computed at run time (they may depend on input, the clock,
# a proc call...) but can not be reassigned. `area = 3` below would be a
# compile error: "'area' cannot be assigned to".

proc letExamples(width, height: int): int =
  let area = width * height
  let
    border = 2 * (width + height)
    total = area + border
  result = total

# ---------------------------------------------------------------------------
# const: compile-time constants
# ---------------------------------------------------------------------------
# A `const` must be computable by the compiler. Nim can run a large part of
# the language at compile time (lesson 18), so a const can call ordinary
# procs, as long as they do not do I/O or touch run-time state.

proc fib(n: int): int =
  if n < 2: n else: fib(n - 1) + fib(n - 2)

const
  SecondsPerMinute = 60
  SecondsPerHour = 60 * SecondsPerMinute
  SecondsPerDay = 24 * SecondsPerHour
  Fib20 = fib(20)          # computed by the compiler, stored in the binary
  Greeting = "hi " & "there"

# Constants are conventionally written in PascalCase (`MaxSize`), types too.
# Variables and procs use camelCase. That is only a convention: see the next
# section for what the compiler actually cares about.

# ---------------------------------------------------------------------------
# Style-insensitive identifiers
# ---------------------------------------------------------------------------
# Two identifiers are the same if they are equal after:
#   * removing all underscores, and
#   * lowercasing every character EXCEPT the first.
# So `maxValue`, `max_value` and `maxvalue` are one identifier, while
# `MaxValue` is different (its first letter differs).
#
# Why? It lets you call a C library written in snake_case with your preferred
# camelCase, and nobody has to fight about naming. The compiler option
# `--styleCheck:hint` (or `:error`) can enforce a consistent spelling in your
# own code. The first-letter rule keeps the common idiom `var foo: Foo`
# working: `foo` (a variable) and `Foo` (a type) are different names.

proc styleExamples(): string =
  var user_name = "ann"
  userName = userName & "!"   # the same variable as user_name
  result = username           # still the same one

# ---------------------------------------------------------------------------
# Backticks: keywords and odd characters as identifiers
# ---------------------------------------------------------------------------
# Wrapping a name in backticks lets you use a keyword (`type`, `var`, `end`)
# as an identifier. This is handy when mirroring a JSON field or a C API.
# Backticks also name operators: `+` is the name of the plus proc (lesson 20).

proc backtickExamples(): int =
  let `type` = 3        # `type` is a keyword; backticks make it a name
  let `end` = 4
  result = `+`(`type`, `end`)   # calling the + operator like a normal proc

# ---------------------------------------------------------------------------
# Scope and shadowing
# ---------------------------------------------------------------------------
# A variable lives until the end of the block that declares it. Unlike Rust,
# Nim does NOT let you redeclare a name in the same scope (`let x = 1` twice
# is an error), but an inner block may shadow an outer name.

proc shadowExample(): string =
  let x = "outer"
  block:
    let x = "inner"       # a different variable that hides the outer one
    result = x
  result = result & "/" & x

proc runExamples() =
  echo "== var =="
  echo varExamples()
  echo "\n== let =="
  echo "letExamples(3, 4) = ", letExamples(3, 4)
  echo "\n== const =="
  echo "SecondsPerDay = ", SecondsPerDay
  echo "Fib20 (computed at compile time) = ", Fib20
  echo "Greeting = ", Greeting
  echo "\n== Style insensitivity =="
  echo "styleExamples() = ", styleExamples()
  echo "\n== Backticks =="
  echo "backtickExamples() = ", backtickExamples()
  echo "\n== Shadowing =="
  echo shadowExample()

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc secondsIn(days, hours, minutes: int): int =
  ## TODO: return the total number of seconds in the given days, hours and
  ## minutes. secondsIn(1, 0, 0) == 86400, secondsIn(0, 1, 30) == 5400.
  ## Hint: use the constants SecondsPerDay, SecondsPerHour, SecondsPerMinute.
  result = 0

proc sumTo(n: int): int =
  ## TODO: return 1 + 2 + ... + n using a `var` accumulator and a loop
  ## (sumTo(0) == 0, sumTo(4) == 10).
  ## Hint: `var total = 0` then `for i in 1..n: total += i`. The implicit
  ## `result` variable (lesson 05) is a var too, so you may use it directly.
  result = 0

const
  ## TODO: change this constant so it holds the number of seconds in a week,
  ## computed from SecondsPerDay (not typed in as a literal number).
  SecondsPerWeek = 0

when isMainModule:
  runExamples()
  echo ""

  suite "lesson02 examples":
    test "var":
      check varExamples() == "15 1.0 nim false 3"
    test "let":
      check letExamples(3, 4) == 26
    test "const":
      check SecondsPerDay == 86_400     # underscores may group digits
      check Fib20 == 6765
    test "style insensitivity":
      check styleExamples() == "ann!"
    test "backticks":
      check backtickExamples() == 7
    test "shadowing":
      check shadowExample() == "inner/outer"

  suite "lesson02 exercises":
    test "exercise: secondsIn":
      when tryExercises:
        check secondsIn(1, 0, 0) == 86_400
        check secondsIn(0, 1, 30) == 5_400
        check secondsIn(2, 3, 4) == 2 * 86_400 + 3 * 3_600 + 4 * 60
      else:
        skip()
    test "exercise: sumTo":
      when tryExercises:
        check sumTo(0) == 0
        check sumTo(4) == 10
        check sumTo(100) == 5050
      else:
        skip()
    test "exercise: SecondsPerWeek":
      when tryExercises:
        check SecondsPerWeek == 604_800
      else:
        skip()
