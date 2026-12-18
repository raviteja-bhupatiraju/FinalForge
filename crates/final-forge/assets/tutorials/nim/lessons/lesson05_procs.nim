## Lesson 05: Procs and funcs: parameters, overloading, UFCS, varargs
## ==================================================================
##
## A *procedure* (`proc`) is Nim's function. This lesson covers:
##
## * declaring procs, the implicit `result` variable, and `return`;
## * `func`: a proc that promises to have no side effects;
## * parameters: immutable by default, `var` parameters for in/out values,
##   default values, named arguments, and `varargs`;
## * overloading: several procs with the same name and different parameter
##   types;
## * the uniform function call syntax (UFCS): `x.f(y)` is the same as
##   `f(x, y)`, so any proc can be called "like a method";
## * operators are procs with symbolic names;
## * `{.discardable.}` and forward declarations.
##
## Methods with dynamic dispatch (`method`) come in lesson 13, iterators in
## lesson 10, and generics in lesson 11.

const tryExercises {.booldefine.} = false

import std/[unittest, strutils]

# ---------------------------------------------------------------------------
# Declaring procs and the result variable
# ---------------------------------------------------------------------------
# `proc name(param: Type, ...): ReturnType =` followed by an indented body.
# Every proc with a return type has an implicit variable named `result`,
# initialized to the type's default value. Whatever `result` holds when the
# proc ends is returned. You can also `return value`, or let the last
# expression of the body be the value. Idiomatic Nim uses `result` a lot,
# because it lets you build the answer step by step.

proc square(x: int): int =
  x * x                          # last expression is the value

proc factorial(n: int): int =
  result = 1                     # result starts at 0; set it to 1
  for i in 2..n:
    result *= i                  # build it up; returned at the end

proc firstNegative(xs: openArray[int]): int =
  for x in xs:
    if x < 0:
      return x                   # early return
  return 0

# Parameters of several names can share a type: `(a, b: int)`.
proc hypotSquared(a, b: int): int = a * a + b * b

# ---------------------------------------------------------------------------
# func: no side effects
# ---------------------------------------------------------------------------
# `func` is shorthand for `proc ... {.noSideEffect.}`. The compiler checks
# that it does not touch global variables or do I/O (no `echo`!). A func is
# easier to reason about and test. Lesson 15 explains the effect system.

func celsius(f: float): float = (f - 32.0) * 5.0 / 9.0

# ---------------------------------------------------------------------------
# var parameters
# ---------------------------------------------------------------------------
# Parameters are read-only inside the proc (the compiler may pass big ones
# by pointer, but you cannot modify them). A `var` parameter is passed by
# reference and CAN be modified; the caller must pass a mutable variable.
# This is how a proc returns several values (tuples are another way, see
# lesson 09).

proc addTax(price: var float, rate: float) =
  price = price * (1.0 + rate)

proc swapInts(a, b: var int) =
  let tmp = a
  a = b
  b = tmp

# ---------------------------------------------------------------------------
# Default values and named arguments
# ---------------------------------------------------------------------------
# A parameter with a default may be omitted. Any argument can be passed by
# name, which documents the call and lets you skip defaults in the middle.

proc formatPrice(amount: float, currency = "USD", decimals = 2): string =
  formatFloat(amount, ffDecimal, decimals) & " " & currency

# ---------------------------------------------------------------------------
# varargs
# ---------------------------------------------------------------------------
# `varargs[T]` accepts any number of T arguments (or an array/seq of T).
# Inside, it behaves like an `openArray[T]`.
# `varargs[string, `$`]` is special: each argument is converted with `$`
# first, so the caller may pass any printable types. That is how `echo` is
# declared.

proc total(nums: varargs[int]): int =
  for n in nums: result += n

proc joinAll(sep: string, parts: varargs[string, `$`]): string =
  for i, p in parts:
    if i > 0: result.add sep
    result.add p

# ---------------------------------------------------------------------------
# Overloading
# ---------------------------------------------------------------------------
# Procs may share a name if their parameter types differ. The compiler picks
# the best match at compile time (no run-time cost). Overloading on the
# return type alone is not allowed.

proc describe(x: int): string = "int " & $x
proc describe(x: float): string = "float " & $x
proc describe(x: string): string = "string \"" & x & "\""
proc describe(x: int, y: int): string = "two ints " & $x & "," & $y

# ---------------------------------------------------------------------------
# UFCS: method call syntax
# ---------------------------------------------------------------------------
# `a.f(b)` means `f(a, b)`, and `a.f` means `f(a)`. Nim has no special
# member functions: any proc whose first parameter has type T can be called
# as if it were a method of T. This makes it easy to "extend" types you did
# not write and to chain calls left to right.

proc double(x: int): int = x * 2
proc addTo(x, y: int): int = x + y

proc ufcsExamples(): seq[int] =
  result.add double(5)          # ordinary call
  result.add 5.double           # method syntax without parentheses
  result.add 5.double()         # with parentheses
  result.add 5.double.addTo(1)  # chained: addTo(double(5), 1)
  result.add "hello".len        # len("hello")

# ---------------------------------------------------------------------------
# Operators are procs
# ---------------------------------------------------------------------------
# An operator is a proc whose name is made of operator characters, written
# in backticks when declared. You can overload them for your own types and
# even define new ones (lesson 20).

proc `**`(base, exp: int): int =
  result = 1
  for _ in 1..exp: result *= base     # `_` ignores the loop variable

# ---------------------------------------------------------------------------
# discardable, forward declarations, nested procs
# ---------------------------------------------------------------------------
# A proc marked {.discardable.} may be called without using its result.
# Useful for "fluent" APIs where the return value is optional.

var log: seq[string]

proc record(msg: string): int {.discardable.} =
  log.add msg
  log.len                              # the new length, if anyone cares

# Nim reads a module top to bottom; a proc must be declared before it is
# used. For mutual recursion, declare the signature first (no body) and
# define it later.
proc isOdd(n: int): bool              # forward declaration

proc isEven(n: int): bool =
  if n == 0: true else: isOdd(n - 1)

proc isOdd(n: int): bool =
  if n == 0: false else: isEven(n - 1)

# Procs can be nested; the inner proc sees the outer proc's variables.
proc sumOfSquares(xs: openArray[int]): int =
  proc sq(x: int): int = x * x
  for x in xs: result += sq(x)

proc runExamples() =
  echo "== result, return and expressions =="
  echo "square(7) = ", square(7), ", factorial(10) = ", factorial(10)
  echo "firstNegative([3, 1, -4, -1]) = ", firstNegative([3, 1, -4, -1])
  echo "hypotSquared(3, 4) = ", hypotSquared(3, 4)
  echo "\n== func =="
  echo "celsius(212.0) = ", celsius(212.0)
  echo "\n== var parameters =="
  var price = 100.0
  addTax(price, 0.25)
  echo "price after addTax = ", price
  var a = 1
  var b = 2
  swapInts(a, b)
  echo "after swapInts: a = ", a, ", b = ", b
  echo "\n== Defaults and named arguments =="
  echo formatPrice(9.5)
  echo formatPrice(9.5, "EUR")
  echo formatPrice(9.5, decimals = 1)
  echo formatPrice(currency = "JPY", amount = 1200, decimals = 1)
  echo "\n== varargs =="
  echo "total() = ", total(), ", total(1, 2, 3) = ", total(1, 2, 3)
  echo "total([10, 20]) = ", total([10, 20])
  echo joinAll(", ", 1, "two", 3.0, true, 'c')
  echo "\n== Overloading =="
  echo describe(1), " | ", describe(1.5), " | ", describe("x"), " | ",
    describe(1, 2)
  echo "\n== UFCS =="
  echo ufcsExamples()
  echo "\n== Operators =="
  echo "2 ** 10 = ", 2 ** 10
  echo "`+`(2, 3) = ", `+`(2, 3)
  echo "\n== discardable and forward declarations =="
  record("first")                   # result ignored: allowed
  let n = record("second")
  echo "log has ", n, " entries: ", log
  echo "isEven(10) = ", isEven(10), ", isOdd(7) = ", isOdd(7)
  echo "sumOfSquares([1, 2, 3]) = ", sumOfSquares([1, 2, 3])

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc divMod(a, b: int, quotient, remainder: var int) =
  ## TODO: store `a div b` in `quotient` and `a mod b` in `remainder`.
  ## Hint: assign to the var parameters; the caller sees the change.
  discard

proc clampTo(x: int, lo = 0, hi = 100): int =
  ## TODO: return x limited to the range lo..hi: lo if x < lo, hi if x > hi,
  ## else x. The tests call it as clampTo(150), clampTo(-5, lo = -3) and
  ## clampTo(7, hi = 5).
  ## Hint: an if/elif/else expression.
  result = 0

proc average(nums: varargs[float]): float =
  ## TODO: return the arithmetic mean of the numbers, or 0.0 when there are
  ## none. average(1.0, 2.0, 6.0) == 3.0.
  ## Hint: sum them in a loop, then divide by `float(nums.len)`.
  result = 0.0

proc shout(s: string): string =
  ## TODO: return s in upper case followed by "!" ("hi" -> "HI!").
  ## The test calls it with method syntax: "hi".shout.
  ## Hint: strutils (already imported) has `toUpperAscii`.
  result = ""

when isMainModule:
  runExamples()
  echo ""

  suite "lesson05 examples":
    test "result and return":
      check square(7) == 49
      check factorial(5) == 120
      check firstNegative([1, 2]) == 0
      check firstNegative([1, -2, -3]) == -2
    test "func":
      check celsius(212.0) == 100.0
    test "var parameters":
      var p = 10.0
      addTax(p, 0.5)
      check p == 15.0
      var x = 1
      var y = 2
      swapInts(x, y)
      check (x, y) == (2, 1)
    test "defaults and named arguments":
      check formatPrice(9.5) == "9.50 USD"
      check formatPrice(9.25, decimals = 1, currency = "EUR") == "9.2 EUR"
    test "varargs":
      check total() == 0
      check total(1, 2, 3) == 6
      check joinAll("-", 1, "a", true) == "1-a-true"
    test "overloading":
      check describe(1) == "int 1"
      check describe(2.5) == "float 2.5"
      check describe("s") == "string \"s\""
      check describe(1, 2) == "two ints 1,2"
    test "UFCS":
      check ufcsExamples() == @[10, 10, 10, 11, 5]
    test "operators":
      check 3 ** 4 == 81
    test "forward declarations":
      check isEven(10)
      check not isEven(7)
      check sumOfSquares([1, 2, 3]) == 14

  suite "lesson05 exercises":
    test "exercise: divMod":
      when tryExercises:
        var q, r: int
        divMod(17, 5, q, r)
        check q == 3
        check r == 2
      else:
        skip()
    test "exercise: clampTo":
      when tryExercises:
        check clampTo(50) == 50
        check clampTo(150) == 100
        check clampTo(-5) == 0
        check clampTo(-5, lo = -3) == -3
        check clampTo(7, hi = 5) == 5
      else:
        skip()
    test "exercise: average":
      when tryExercises:
        check average() == 0.0
        check average(1.0, 2.0, 6.0) == 3.0
        check average([4.0]) == 4.0
      else:
        skip()
    test "exercise: shout":
      when tryExercises:
        check "hi".shout == "HI!"
        check shout("Nim rocks") == "NIM ROCKS!"
      else:
        skip()
