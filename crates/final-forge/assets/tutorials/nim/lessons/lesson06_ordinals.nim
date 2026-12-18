## Lesson 06: Ordinal types: enums, subranges and sets
## ===================================================
##
## An *ordinal type* is a type whose values can be counted: integers, `char`,
## `bool`, enums and subranges of these. Every ordinal value has a position
## (`ord`), a successor (`succ`) and a predecessor (`pred`), and every ordinal
## type has a smallest and largest value (`low`, `high`). Ordinals are what
## `case` statements, array indices and sets are built on.
##
## This lesson covers:
##
## * enums: named constants with their own type (safer than C's ints);
##   enums with explicit values ("holey" enums) and with custom string forms;
## * subranges: `range[0..100]`, `Natural`, `Positive`, checked at run time;
## * sets: compact bit sets of a small ordinal type, with fast union,
##   intersection and membership tests.

const tryExercises {.booldefine.} = false

import std/[unittest, strutils]

# ---------------------------------------------------------------------------
# Enums
# ---------------------------------------------------------------------------
# Enum types are declared in a `type` section. Values are numbered from 0.
# Unlike C, an enum is its own type: you cannot pass an int where a Weekday
# is expected without an explicit conversion.

type
  Weekday = enum
    Mon, Tue, Wed, Thu, Fri, Sat, Sun

  # Each value can have a custom string form, used by `$` and parseEnum.
  Suit = enum
    Hearts = "♥", Diamonds = "♦", Clubs = "♣", Spades = "♠"

  # Values may be given explicit numbers. If there are gaps the enum is
  # "holey": ord still works, but succ/pred and iteration are unreliable,
  # so the compiler warns about some uses. Good for mirroring C constants.
  HttpCode = enum
    hcOk = 200, hcNotFound = 404, hcServerError = 500

  # Both at once: (number, string).
  Level = enum
    lvDebug = (10, "DEBUG"), lvInfo = (20, "INFO"), lvError = (40, "ERROR")

  # {.pure.} enums: since Nim 1.4 every enum value may be written
  # qualified (`Color.red`), and ambiguous unqualified names are reported.
  # The common "prefix" style above (hc, lv) avoids clashes altogether.
  Color {.pure.} = enum
    red, green, blue

proc enumExamples(): seq[string] =
  let d = Wed
  result.add $d                          # "Wed"
  result.add $ord(d)                     # 2
  result.add $succ(d) & " " & $pred(d)   # Thu Tue
  result.add $low(Weekday) & ".." & $high(Weekday)
  result.add $Weekday(4)                 # int -> enum conversion: Fri
  result.add $Spades                     # custom string: ♠
  result.add $ord(hcNotFound)            # 404
  result.add $lvInfo & "=" & $ord(lvInfo)
  result.add $Color.green
  result.add $parseEnum[Weekday]("Sat")  # string -> enum (strutils)
  var days = ""
  for day in Weekday: days.add ($day)[0] # iterate all values
  result.add days
  result.add $Weekday.high.ord.succ      # chained: 7

# case over an enum must cover every value (or use else). Adding a value to
# the enum later makes the compiler point at every case you need to update.
proc isWorkday(d: Weekday): bool =
  case d
  of Mon..Fri: true
  of Sat, Sun: false

# ---------------------------------------------------------------------------
# Subranges
# ---------------------------------------------------------------------------
# `range[a..b]` is a subtype of the base type that only allows a..b.
# Assignments are checked at compile time for constants and at run time
# otherwise; a bad value raises a RangeDefect. The system module defines
#   Natural  = range[0..high(int)]
#   Positive = range[1..high(int)]
# which document intent in parameter lists.

type
  Percent = range[0..100]
  Digit = range['0'..'9']

proc toPercent(x: int): string =
  try:
    let p = Percent(x)          # checked conversion
    result = $p & "%"
  except RangeDefect:
    result = "out of range"

proc repeatStar(n: Natural): string =  # negative n would be a RangeDefect
  for _ in 1..n: result.add '*'

proc subrangeExamples(): seq[string] =
  result.add toPercent(42)
  result.add toPercent(101)
  result.add $low(Percent) & ".." & $high(Percent)
  let d: Digit = '7'
  result.add $(ord(d) - ord('0'))
  result.add repeatStar(3)

# ---------------------------------------------------------------------------
# Sets
# ---------------------------------------------------------------------------
# `set[T]` holds values of an ordinal type T with at most 2^16 values
# (char, int8, uint16, enums, small ranges...). It is stored as a bit
# vector, so membership tests and set algebra are single CPU instructions.
# Literals use braces: {'a', 'e'..'i'}.
#
#   a + b   union          a * b   intersection     a - b   difference
#   x in a  membership     a <= b  subset           a == b  equality
#   card(a) number of elements; incl(a, x) / excl(a, x) add / remove.

const
  Vowels = {'a', 'e', 'i', 'o', 'u'}
  Weekend = {Sat, Sun}

type
  Permission = enum
    canRead, canWrite, canExecute
  Permissions = set[Permission]     # the idiomatic "flags" type

proc setExamples(): seq[string] =
  let letters = {'a'..'f'}
  result.add $(letters * Vowels)              # {'a', 'e'}
  result.add $(letters - Vowels)              # {'b', 'c', 'd', 'f'}
  result.add $card(letters + Vowels)          # 9
  result.add $('e' in Vowels) & " " & $('z' notin Vowels)
  result.add $({'a', 'e'} <= Vowels)          # subset: true
  var perms: Permissions = {canRead}
  perms.incl canWrite
  result.add $perms
  perms.excl canRead
  result.add $(canWrite in perms) & " " & $(canRead in perms)
  result.add $(Weekend + {Fri})

proc countVowels(s: string): int =
  for c in s.toLowerAscii:
    if c in Vowels: inc result

proc runExamples() =
  echo "== Enums =="
  for s in enumExamples(): echo "  ", s
  echo "isWorkday(Wed) = ", isWorkday(Wed), ", isWorkday(Sun) = ", isWorkday(Sun)
  echo "\n== Subranges =="
  for s in subrangeExamples(): echo "  ", s
  echo "\n== Sets =="
  for s in setExamples(): echo "  ", s
  echo "countVowels(\"Nim is Elegant\") = ", countVowels("Nim is Elegant")

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc nextDay(d: Weekday): Weekday =
  ## TODO: return the following day, wrapping around: nextDay(Mon) == Tue,
  ## nextDay(Sun) == Mon.
  ## Hint: `succ(d)` fails on the last value (RangeDefect); check
  ## `d == high(Weekday)` first, or compute with ord and `mod`.
  result = d

proc isWeekend(d: Weekday): bool =
  ## TODO: return true for Sat and Sun.
  ## Hint: the `Weekend` set constant and the `in` operator.
  result = false

proc lettersIn(s: string): set[char] =
  ## TODO: return the set of lowercase ASCII letters 'a'..'z' that occur in s
  ## (other characters are ignored). lettersIn("Abba!") == {'a', 'b'}.
  ## Hint: loop over `s.toLowerAscii` and `result.incl c` when c is in
  ## 'a'..'z'.
  result = {}

proc commonLetters(a, b: string): int =
  ## TODO: return how many different letters the two strings share,
  ## ignoring case: commonLetters("Nim", "Rust") == 0,
  ## commonLetters("hello", "world") == 2 ('l' and 'o').
  ## Hint: intersect two `lettersIn` sets and take `card`.
  result = 0

when isMainModule:
  runExamples()
  echo ""

  suite "lesson06 examples":
    test "enums":
      let e = enumExamples()
      check e[0] == "Wed"
      check e[1] == "2"
      check e[2] == "Thu Tue"
      check e[3] == "Mon..Sun"
      check e[4] == "Fri"
      check e[5] == "♠"
      check e[6] == "404"
      check e[7] == "INFO=20"
      check e[8] == "green"
      check e[9] == "Sat"
      check e[10] == "MTWTFSS"
      check e[11] == "7"
      check isWorkday(Fri)
      check not isWorkday(Sat)
    test "subranges":
      check subrangeExamples() == @["42%", "out of range", "0..100", "7", "***"]
    test "sets":
      let s = setExamples()
      check s[0] == "{'a', 'e'}"
      check s[1] == "{'b', 'c', 'd', 'f'}"
      check s[2] == "9"
      check s[3] == "true true"
      check s[4] == "true"
      check s[5] == "{canRead, canWrite}"
      check s[6] == "true false"
      check s[7] == "{Fri, Sat, Sun}"
      check countVowels("Nim is Elegant") == 5

  suite "lesson06 exercises":
    test "exercise: nextDay":
      when tryExercises:
        check nextDay(Mon) == Tue
        check nextDay(Sat) == Sun
        check nextDay(Sun) == Mon
      else:
        skip()
    test "exercise: isWeekend":
      when tryExercises:
        check isWeekend(Sat)
        check isWeekend(Sun)
        check not isWeekend(Fri)
      else:
        skip()
    test "exercise: lettersIn":
      when tryExercises:
        check lettersIn("Abba!") == {'a', 'b'}
        check lettersIn("123") == {}
        check card(lettersIn("The quick brown fox jumps over the lazy dog")) == 26
      else:
        skip()
    test "exercise: commonLetters":
      when tryExercises:
        check commonLetters("Nim", "Rust") == 0
        check commonLetters("hello", "world") == 2
        check commonLetters("ABC", "cab") == 3
      else:
        skip()
