## Lesson 03: Basic types: integers, floats, bool, char
## ====================================================
##
## Nim is statically typed: every value has a type known at compile time, and
## the compiler does not convert between numeric types behind your back. The
## built-in scalar types are:
##
## * Signed integers: `int` (pointer sized: 64 bits on a 64-bit machine) and
##   `int8`, `int16`, `int32`, `int64`.
## * Unsigned integers: `uint`, `uint8` (alias `byte`), `uint16`, `uint32`,
##   `uint64`.
## * Floats: `float` (= `float64`, a C double) and `float32`.
## * `bool`: `true` or `false`.
## * `char`: a single byte (an 8-bit character, NOT a Unicode code point; see
##   lesson 08 for Unicode `Rune`s).
##
## Two things surprise newcomers:
##
## 1. Signed integer overflow is checked. In a normal (debug) build,
##    `high(int8) + 1` raises an `OverflowDefect` instead of wrapping around.
##    A Defect is a bug, not an expected error (lesson 14). Release builds
##    keep the checks too unless you pass `-d:danger`.
## 2. Unsigned integers wrap around silently (they are meant for bit
##    manipulation and C interop), so prefer `int` for counting.

const tryExercises {.booldefine.} = false

import std/[unittest, math]

# ---------------------------------------------------------------------------
# Integer literals and sizes
# ---------------------------------------------------------------------------
# A plain literal like `42` is an `int`. A suffix picks another type:
# `42'i8`, `42'u16`, `42'i64`, `1.5'f32`. Prefixes give other bases:
# `0xFF` (hex), `0b1010` (binary), `0o17` (octal). Underscores separate
# digits for readability: `1_000_000`.

proc literalExamples(): seq[string] =
  # `$` turns a number into its string form; `seq[string]` is a growable
  # list of strings (lesson 07).
  result.add $0xFF
  result.add $0b1010
  result.add $0o17
  result.add $1_000_000
  result.add $(42'i8)
  result.add $sizeof(int8) & " " & $sizeof(int32) & " " & $sizeof(int)

# Every integer type knows its range: `low(T)` and `high(T)`.
proc rangeExamples(): string =
  result = "int8: " & $low(int8) & ".." & $high(int8) &
           ", uint8: " & $low(uint8) & ".." & $high(uint8)

# ---------------------------------------------------------------------------
# Arithmetic
# ---------------------------------------------------------------------------
# `+ - *` work as usual. Division has three operators:
#   * `div` is integer division (truncates toward zero),
#   * `mod` is the matching remainder (its sign follows the dividend, like C),
#   * `/` on two ints gives a FLOAT.
# Bit operations are words: `and or xor not shl shr`. (`and`, `or`, `not`
# are also the boolean operators; the types decide which one you get.)

proc arithmeticExamples(): string =
  let a = 17
  let b = 5
  result = $(a div b) & " " & $(a mod b) & " " & $(a / b) & " " &
           $(-17 div 5) & " " & $(-17 mod 5) & " " &
           $(0b1100 and 0b1010) & " " & $(0b1100 or 0b1010) & " " &
           $(0b1100 xor 0b1010) & " " & $(1 shl 4)

# ---------------------------------------------------------------------------
# Conversions are explicit
# ---------------------------------------------------------------------------
# `int + float` does not compile. Convert with the type name used like a
# proc: `float(i)`, `int(f)` (truncates), `int8(x)` (checked: raises a
# RangeDefect if the value does not fit). `std/math` adds `round`, `floor`,
# `ceil`, `trunc`, and `toInt` rounds a float to the nearest int.
#
# Small int literals convert implicitly when the value fits ("var b: int8 =
# 100" is fine) and widening between integer types is implicit too (an
# int8 can be passed where an int is expected), but never between int and
# float.

proc conversionExamples(): string =
  let i = 7
  let f = 2.75
  let sum = float(i) + f                 # int -> float explicitly
  result = $sum & " " & $int(f) & " " & $toInt(f) & " " & $round(f, 1) &
           " " & $floor(-f) & " " & $int8(100)

# Converting to an unsigned type or truncating bits on purpose: use the
# type conversion on a value that fits, or mask it first.
proc lowByte(x: int): uint8 =
  uint8(x and 0xFF)

# ---------------------------------------------------------------------------
# Overflow is a Defect
# ---------------------------------------------------------------------------
# Catching a Defect is possible in the default build mode, but it is meant
# for demonstration and last-resort logging only: a correct program avoids
# the overflow in the first place. (With `--panics:on`, Defects abort the
# program and cannot be caught at all.)

proc addInt8(a, b: int8): string =
  try:
    result = $(a + b)
  except OverflowDefect:
    result = "overflow!"

proc unsignedWraps(): uint8 =
  var x: uint8 = 250
  x += 10            # unsigned arithmetic wraps: 260 - 256 = 4
  result = x

# ---------------------------------------------------------------------------
# Floats
# ---------------------------------------------------------------------------
# Floats are IEEE 754 doubles. The usual caveat applies: 0.1 + 0.2 is not
# exactly 0.3, so compare with a tolerance (`almostEqual` from std/math).
# Division by zero gives `Inf` or `NaN`, not an exception.

proc floatExamples(): string =
  let x = 0.1 + 0.2
  result = $(x == 0.3) & " " & $almostEqual(x, 0.3) & " " & $(1.0 / 0.0) &
           " " & $isNaN(0.0 / 0.0) & " " & $sqrt(2.0) & " " & $(2.0 ^ 10)

# ---------------------------------------------------------------------------
# bool and char
# ---------------------------------------------------------------------------
# `and`, `or`, `not`, `xor` on bools short-circuit as expected. There is no
# truthiness: `if 1:` is a type error; write `if x != 0:`.
#
# A `char` literal uses single quotes: 'a', '\n', '\t', '\x41'. `ord(c)`
# gives its code, `chr(n)` builds a char from a code. Chars compare by code,
# so 'a' < 'b' and you can test ranges with `in 'a'..'z'`.

proc charExamples(): string =
  let c = 'A'
  result = $ord(c) & " " & $chr(ord(c) + 2) & " " & $(c in 'A'..'Z') & " " &
           $('a' < 'b') & " " & $(true xor false)

proc runExamples() =
  echo "== Literals =="
  for s in literalExamples(): echo "  ", s
  echo "\n== Ranges =="
  echo rangeExamples()
  echo "\n== Arithmetic: div mod / and or xor shl =="
  echo arithmeticExamples()
  echo "\n== Conversions: float(i)+f int(f) toInt(f) round floor int8 =="
  echo conversionExamples()
  echo "lowByte(0x1234) = ", lowByte(0x1234)
  echo "\n== Overflow =="
  echo "100'i8 + 20'i8 = ", addInt8(100, 20)
  echo "100'i8 + 50'i8 = ", addInt8(100, 50)
  echo "uint8 250 + 10 = ", unsignedWraps()
  echo "\n== Floats =="
  echo floatExamples()
  echo "\n== bool and char =="
  echo charExamples()

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc celsiusToFahrenheit(c: float): float =
  ## TODO: convert degrees Celsius to Fahrenheit: F = C * 9 / 5 + 32.
  ## Hint: write the constants as floats (9.0, 5.0, 32.0) so no int sneaks in.
  result = 0.0

proc digitSum(n: int): int =
  ## TODO: return the sum of the decimal digits of n (n >= 0).
  ## digitSum(0) == 0, digitSum(1234) == 10.
  ## Hint: `n mod 10` is the last digit, `n div 10` drops it; loop with
  ## `while`, using a `var` copy of n.
  result = 0

proc rot13(c: char): char =
  ## TODO: rotate lowercase letters 13 places ('a' -> 'n', 'n' -> 'a',
  ## 'z' -> 'm'); return every other char unchanged.
  ## Hint: `if c in 'a'..'z': chr((ord(c) - ord('a') + 13) mod 26 + ord('a'))`.
  result = c

proc fitsInInt8(x: int): bool =
  ## TODO: return true when x can be converted to int8 without a RangeDefect.
  ## Hint: compare with low(int8) and high(int8).
  result = false

when isMainModule:
  runExamples()
  echo ""

  suite "lesson03 examples":
    test "literals":
      check literalExamples() == @["255", "10", "15", "1000000", "42", "1 4 8"]
    test "ranges":
      check rangeExamples() == "int8: -128..127, uint8: 0..255"
    test "arithmetic":
      check arithmeticExamples() == "3 2 3.4 -3 -2 8 14 6 16"
    test "conversions":
      check conversionExamples() == "9.75 2 3 2.8 -3.0 100"
      check lowByte(0x1234) == 0x34'u8
    test "overflow":
      check addInt8(100, 20) == "120"
      check addInt8(100, 50) == "overflow!"
      check unsignedWraps() == 4
    test "floats":
      check floatExamples() == "false true inf true 1.4142135623730951 1024.0"
    test "chars":
      check charExamples() == "65 C true true true"

  suite "lesson03 exercises":
    test "exercise: celsiusToFahrenheit":
      when tryExercises:
        check celsiusToFahrenheit(0.0) == 32.0
        check celsiusToFahrenheit(100.0) == 212.0
        check almostEqual(celsiusToFahrenheit(-40.0), -40.0)
      else:
        skip()
    test "exercise: digitSum":
      when tryExercises:
        check digitSum(0) == 0
        check digitSum(1234) == 10
        check digitSum(99999) == 45
      else:
        skip()
    test "exercise: rot13":
      when tryExercises:
        check rot13('a') == 'n'
        check rot13('n') == 'a'
        check rot13('z') == 'm'
        check rot13('!') == '!'
        check rot13('A') == 'A'
      else:
        skip()
    test "exercise: fitsInInt8":
      when tryExercises:
        check fitsInInt8(127)
        check fitsInInt8(-128)
        check not fitsInInt8(128)
        check not fitsInInt8(-129)
      else:
        skip()
