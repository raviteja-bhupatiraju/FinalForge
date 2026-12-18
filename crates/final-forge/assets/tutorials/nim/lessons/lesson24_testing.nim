## Lesson 24: Testing with unittest
## ================================
##
## Every lesson so far has ended with `std/unittest` tests. This lesson
## looks at the framework itself, and at the other ways Nim code is tested.
##
## std/unittest in one screen:
##
## * `suite "name":` groups tests and may define `setup:` and `teardown:`
##   blocks that run before and after EACH test in the suite.
## * `test "name":` runs its body and reports [OK], [FAILED] or [SKIPPED].
##   An exception escaping the body fails the test (and prints it).
## * `check expr` records a failure and prints the expression with the
##   values of its parts, then CONTINUES the test, so one run shows every
##   broken check.
## * `require expr` is like check but STOPS the test on failure (use it
##   when later lines would crash, e.g. before indexing a seq).
## * `expect ErrorType: body` passes only if body raises that exception.
## * `checkpoint "msg"` records context that is printed only if the test
##   fails; `fail()` fails explicitly; `skip()` marks the test skipped.
## * The program's exit code is non-zero if any test failed, which is what
##   CI systems and `nimble test` look at.
## * You can run a subset: `bin/lesson24_testing "lesson24 examples::*"`
##   (arguments are "suite::test" patterns with `*` wildcards).
##
## Assertions in normal code:
##
## * `assert cond, "msg"`: checked in debug and release builds, removed with
##   `-d:danger` or `--assertions:off`. For internal invariants.
## * `doAssert cond, "msg"`: always checked. For conditions that must hold
##   even in optimized builds, and for quick test scripts.
## * `doAssertRaises(ValueError): code` checks that code raises.
##
## Beyond unittest:
##
## * `nimble test` runs the package's tests; by default every
##   `tests/t*.nim`, or a custom `task test` in the .nimble file. This tour
##   uses a custom task that runs every lesson; the Final Forge Test
##   Explorer runs it too.
## * `testament` is the Nim compiler's own test runner (ships with Nim). It
##   runs test files in separate processes, compares output against
##   expected output written in a header, and can test that code FAILS to
##   compile with a given error. Use it for larger projects.
## * Runnable examples: a `runnableExamples:` block inside a proc's doc
##   comment is compiled and run by `nim doc`, keeping docs honest.

const tryExercises {.booldefine.} = false

import std/[unittest, strutils]

# ---------------------------------------------------------------------------
# Code under test: a small bank account
# ---------------------------------------------------------------------------

type
  InsufficientFunds = object of CatchableError
  Account = object
    owner: string
    balance: int          # in cents
    history: seq[string]

proc newAccount(owner: string, opening = 0): Account =
  ## Creates an account.
  runnableExamples:
    let a = newAccount("Ann", 100)
    doAssert a.balance == 100
  doAssert opening >= 0, "opening balance must not be negative"
  Account(owner: owner, balance: opening)

proc deposit(a: var Account, cents: int) =
  if cents <= 0:
    raise newException(ValueError, "deposit must be positive")
  a.balance += cents
  a.history.add "+" & $cents

proc withdraw(a: var Account, cents: int) =
  if cents > a.balance:
    raise newException(InsufficientFunds,
      "balance " & $a.balance & " < " & $cents)
  a.balance -= cents
  a.history.add "-" & $cents

proc runExamples() =
  echo "== A bank account =="
  var acc = newAccount("Ann", 1000)
  acc.deposit 250
  acc.withdraw 400
  echo "  balance: ", acc.balance, ", history: ", acc.history
  try:
    acc.withdraw 10_000
  except InsufficientFunds as e:
    echo "  refused: ", e.msg
  echo "\n== Assertions =="
  doAssert acc.balance == 850
  echo "  doAssert passed"
  doAssertRaises(ValueError):
    acc.deposit -5
  echo "  doAssertRaises(ValueError) passed"
  try:
    doAssert acc.owner == "Bob", "wrong owner"
  except AssertionDefect as e:
    echo "  doAssert failed as expected: ", e.msg.split(" ")[^2 .. ^1].join(" ")
  echo "\n(The tests below use setup/teardown, check, require and expect.)"

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc isLeapYear(year: int): bool =
  ## TODO: Gregorian leap years: divisible by 4, except centuries, except
  ## every 400 years. 2024 and 2000 are leap years, 1900 and 2023 are not.
  result = false

proc toRoman(n: int): string =
  ## TODO: convert 1..3999 to a Roman numeral: 4 -> "IV", 1994 -> "MCMXCIV".
  ## Raise a ValueError for numbers outside 1..3999.
  ## Hint: a table of (value, symbol) pairs from 1000 "M", 900 "CM", ...
  ## down to 1 "I"; subtract the largest value that fits, repeatedly.
  result = ""

proc transfer(src, dst: var Account, cents: int) =
  ## TODO: move cents from src to dst using withdraw and deposit. If src
  ## does not have enough money, InsufficientFunds must propagate and
  ## NEITHER account may change.
  ## Hint: withdraw first: it raises before changing anything.
  discard

when isMainModule:
  runExamples()
  echo ""

  suite "lesson24 examples":
    # setup runs before every test in this suite, teardown after each.
    # Variables declared in setup are visible in the tests.
    var teardowns = 0
    setup:
      var acc = newAccount("Ann", 1000)
    teardown:
      inc teardowns

    test "deposit adds to the balance":
      acc.deposit 500
      check acc.balance == 1500
      check acc.history == @["+500"]

    test "each test gets a fresh account from setup":
      check acc.balance == 1000
      check acc.history.len == 0

    test "withdraw too much raises":
      expect InsufficientFunds:
        acc.withdraw 5000
      check acc.balance == 1000          # unchanged

    test "invalid deposit raises ValueError":
      expect ValueError:
        acc.deposit 0

    test "require stops early":
      acc.withdraw 100
      require acc.history.len == 1       # guard before indexing
      check acc.history[0] == "-100"

    test "checkpoint adds context to failures":
      for amount in [100, 200, 300]:
        checkpoint "depositing " & $amount   # printed only on failure
        acc.deposit amount
      check acc.balance == 1600

    test "teardown ran after every earlier test":
      check teardowns == 6

  suite "lesson24 exercises":
    test "exercise: isLeapYear":
      when tryExercises:
        check isLeapYear(2024)
        check isLeapYear(2000)
        check not isLeapYear(1900)
        check not isLeapYear(2023)
      else:
        skip()
    test "exercise: toRoman":
      when tryExercises:
        check toRoman(4) == "IV"
        check toRoman(9) == "IX"
        check toRoman(1994) == "MCMXCIV"
        check toRoman(3999) == "MMMCMXCIX"
        expect ValueError:
          discard toRoman(0)
      else:
        skip()
    test "exercise: transfer":
      when tryExercises:
        var a = newAccount("A", 500)
        var b = newAccount("B", 0)
        transfer(a, b, 200)
        check a.balance == 300
        check b.balance == 200
        expect InsufficientFunds:
          transfer(a, b, 1000)
        check a.balance == 300
        check b.balance == 200
      else:
        skip()
