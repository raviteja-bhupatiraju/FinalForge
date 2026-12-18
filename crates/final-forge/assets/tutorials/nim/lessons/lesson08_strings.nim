## Lesson 08: Strings, chars, strutils and strformat
## =================================================
##
## A Nim `string` is a mutable, growable sequence of bytes (think `seq[char]`
## with extras). It has value semantics like seq: assigning copies (or moves).
## Strings are conventionally UTF-8, but the basic operations work on bytes:
## `s.len` is the number of BYTES and `s[i]` is a `char` (one byte). For
## Unicode-aware work there is `std/unicode` with its `Rune` type.
##
## * `$x` converts almost anything to a string (you can define `$` for your
##   own types: lesson 20).
## * `&` concatenates; `add` appends in place (faster in loops).
## * `std/strutils`: split, join, strip, replace, find, parseInt, ...
## * `std/strformat`: string interpolation with `fmt"..."` or `&"..."`.
## * `cstring`: a C `char*`, for talking to C (lesson 21).

const tryExercises {.booldefine.} = false

import std/[unittest, strutils, strformat, unicode]

# std/unicode also defines toUpper, toLower, reversed... for strings and runes.
# Some names exist in both strutils and unicode with the same parameter types
# (`splitWhitespace`, `strip`, `split`...). Calling such a proc unqualified is
# a compile error, "ambiguous call", that names both candidates. Fix it by
# qualifying the call with the module name, `strutils.splitWhitespace(s)`,
# or by importing only what you need: `from std/unicode import runes`.

# ---------------------------------------------------------------------------
# Basics
# ---------------------------------------------------------------------------

proc basicExamples(): seq[string] =
  var s = "Hello"
  s.add ", world"                   # append in place
  s &= "!"                          # same as s = s & "!"
  result.add s
  result.add $s.len & " " & s[0] & " " & s[^1]
  result.add s[0..4]                # slicing gives a new string
  var t = s                         # a copy
  t[0] = 'J'                        # strings are mutable
  result.add t[0..4] & " vs " & s[0..4]
  result.add $("apple" < "banana") & " " & $("abc" == "abc")
  result.add $42 & $3.5 & $true & $'c' & $(@[1, 2])
  var count = 0
  for c in "mississippi":
    if c == 's': inc count
  result.add $count
  result.add $("ss" in "mississippi")   # substring test (strutils.contains)

# ---------------------------------------------------------------------------
# strutils
# ---------------------------------------------------------------------------

proc strutilsExamples(): seq[string] =
  result.add $"a,b,,c".split(',')
  result.add $strutils.splitWhitespace("  lots   of   space ")
  result.add @["x", "y", "z"].join("-")
  result.add "  trim me  ".strip() & "|"
  result.add "hello".toUpperAscii & " " & "HELLO".toLowerAscii
  result.add "Nim is fun".replace("fun", "great")
  result.add $"banana".find("na") & " " & $"banana".rfind("na") & " " &
             $"banana".find("xyz")
  result.add $"report.txt".endsWith(".txt") & " " & $"report".startsWith("rep")
  result.add "ab".repeat(3) & " " & '-'.repeat(5)
  result.add $(parseInt("42") + 1) & " " & $(parseFloat("2.5") * 2)
  result.add "7".align(3, '0') & "|" & "left".alignLeft(6) & "|"
  result.add $"banana".count('a') & " " & $"line1\nline2".splitLines()
  result.add $"12345".allCharsInSet(Digits) & " " & $isDigit('7')
  result.add "$1 has $2 legs" % ["spider", "8"]      # positional format
  result.add "word".capitalizeAscii

# ---------------------------------------------------------------------------
# strformat
# ---------------------------------------------------------------------------
# `fmt"..."` interpolates expressions inside {}. A format spec after `:`
# controls width, alignment (<, >, ^), padding, precision and type, like
# Python's format mini-language. `&"..."` is the same but processes escape
# sequences such as \n (fmt with a raw string literal does not). `{x=}`
# prints the expression and its value, handy for debugging.

proc strformatExamples(): seq[string] =
  let name = "Ada"
  let age = 36
  let pi = 3.14159265
  result.add fmt"{name} is {age} years old"
  result.add fmt"{age * 2} {name.len} {name.toUpperAscii}"   # any expression
  result.add fmt"[{name:>6}] [{name:<6}] [{name:^7}]"
  result.add fmt"{pi:.2f} {pi:8.3f} {age:05} {255:x} {255:b}"
  result.add &"tab\tseparated"
  result.add fmt"{age=}"
  result.add fmt"literal braces: {{ and }}"

# ---------------------------------------------------------------------------
# Unicode
# ---------------------------------------------------------------------------
# "héllo" is 6 bytes but 5 code points: the é takes two bytes in UTF-8.
# std/unicode works on `Rune`s (code points). For full grapheme handling
# (emoji with modifiers, combining accents) you need a third party library.

proc unicodeExamples(): seq[string] =
  let s = "héllo wörld"
  result.add $s.len & " bytes, " & $s.runeLen & " runes"
  result.add s.toUpper                     # unicode.toUpper handles é and ö
  result.add unicode.reversed("añb")       # reverses runes, not bytes
  var runes: seq[string]
  for r in "añ€".runes: runes.add $r & "=" & $r.int
  result.add runes.join(" ")
  result.add $"€".toRunes.len & " " & $("€"[0].ord)

# ---------------------------------------------------------------------------
# cstring
# ---------------------------------------------------------------------------
# A `cstring` is a pointer to a zero-terminated char array, exactly C's
# `char*`. A Nim string converts to cstring implicitly when calling C
# (lesson 21); converting back uses `$`. Keep the Nim string alive while C
# uses the pointer: the cstring does not own the memory.

proc cstringExamples(): string =
  let s = "from Nim"
  let c: cstring = s.cstring
  result = $c.len & " " & $c

proc runExamples() =
  echo "== Basics =="
  for s in basicExamples(): echo "  ", s
  echo "\n== strutils =="
  for s in strutilsExamples(): echo "  ", s
  echo "\n== strformat =="
  for s in strformatExamples(): echo "  ", s
  echo "\n== Unicode =="
  for s in unicodeExamples(): echo "  ", s
  echo "\n== cstring =="
  echo "  ", cstringExamples()

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc isPalindrome(s: string): bool =
  ## TODO: return true if s reads the same backwards, ignoring case and
  ## everything except ASCII letters and digits:
  ## isPalindrome("A man, a plan, a canal: Panama") == true.
  ## Hint: build a cleaned lowercase string (`isAlphaNumeric`,
  ## `toLowerAscii` work on chars), then compare it with its reverse
  ## (algorithm's `reversed` returns a seq; or compare s[i] with s[^(i+1)]).
  result = false

proc titleCase(s: string): string =
  ## TODO: capitalize the first letter of every space-separated word and
  ## lowercase the rest: titleCase("hello NIM world") == "Hello Nim World".
  ## Hint: split(' '), capitalizeAscii(w.toLowerAscii), join(" ").
  result = ""

proc formatRow(item: string, qty: int, price: float): string =
  ## TODO: return a fixed-width row: item left aligned in 8 columns, qty
  ## right aligned in 4, price right aligned in 9 with 2 decimals:
  ## formatRow("apple", 3, 1.5) == "apple      3     1.50".
  ## Hint: fmt"{item:<8}{qty:>4}{price:>9.2f}".
  result = ""

proc reverseWords(s: string): string =
  ## TODO: reverse the order of words separated by single spaces:
  ## reverseWords("one two three") == "three two one".
  ## Hint: split, then `reversed` from std/algorithm (import it) or walk the
  ## seq backwards with `countdown`.
  result = ""

when isMainModule:
  runExamples()
  echo ""

  suite "lesson08 examples":
    test "basics":
      check basicExamples() == @["Hello, world!", "13 H !", "Hello",
        "Jello vs Hello", "true true", "423.5truec@[1, 2]", "4", "true"]
    test "strutils":
      let s = strutilsExamples()
      check s[0] == "@[\"a\", \"b\", \"\", \"c\"]"
      check s[1] == "@[\"lots\", \"of\", \"space\"]"
      check s[2] == "x-y-z"
      check s[3] == "trim me|"
      check s[4] == "HELLO hello"
      check s[5] == "Nim is great"
      check s[6] == "2 4 -1"
      check s[7] == "true true"
      check s[8] == "ababab -----"
      check s[9] == "43 5.0"
      check s[10] == "007|left  |"
      check s[11] == "3 @[\"line1\", \"line2\"]"
      check s[12] == "true true"
      check s[13] == "spider has 8 legs"
      check s[14] == "Word"
    test "strformat":
      check strformatExamples() == @["Ada is 36 years old", "72 3 ADA",
        "[   Ada] [Ada   ] [  Ada  ]", "3.14    3.142 00036 ff 11111111",
        "tab\tseparated", "age=36", "literal braces: { and }"]
    test "unicode":
      check unicodeExamples() == @["13 bytes, 11 runes", "HÉLLO WÖRLD", "bña",
                                   "a=97 ñ=241 €=8364", "1 226"]
    test "cstring":
      check cstringExamples() == "8 from Nim"

  suite "lesson08 exercises":
    test "exercise: isPalindrome":
      when tryExercises:
        check isPalindrome("A man, a plan, a canal: Panama")
        check isPalindrome("racecar")
        check isPalindrome("")
        check not isPalindrome("Nim")
      else:
        skip()
    test "exercise: titleCase":
      when tryExercises:
        check titleCase("hello NIM world") == "Hello Nim World"
        check titleCase("a") == "A"
      else:
        skip()
    test "exercise: formatRow":
      when tryExercises:
        check formatRow("apple", 3, 1.5) == "apple      3     1.50"
        check formatRow("kiwi", 12, 0.255).len == 21
      else:
        skip()
    test "exercise: reverseWords":
      when tryExercises:
        check reverseWords("one two three") == "three two one"
        check reverseWords("solo") == "solo"
      else:
        skip()
