## Lesson 10: Iterators, anonymous procs and closures
## ==================================================
##
## A `for` loop in Nim always runs an *iterator*: `for x in s` is short for
## `for x in items(s)`, and `for i, x in s` for `for i, x in pairs(s)`. You
## can write your own iterators with `yield`, which makes custom containers
## loopable. There are two kinds:
##
## * inline iterators (the default): the compiler pastes the iterator body
##   into the loop, replacing `yield` with the loop body. Zero overhead, but
##   they can only be used in `for` loops.
## * closure iterators ({.closure.}): real objects that keep their state
##   between calls, can be stored in variables and resumed later, like
##   Python generators.
##
## Procs are values too. An anonymous proc (`proc (x: int): int = x * 2`) can
## be passed to other procs. If it refers to variables of the enclosing proc
## it becomes a *closure*, capturing those variables. `std/sugar` adds the
## `=>` lambda syntax, `->` for proc types, and `collect` for building
## collections (like Python list comprehensions).

const tryExercises {.booldefine.} = false

import std/[unittest, sugar, sequtils, sets]

# ---------------------------------------------------------------------------
# Inline iterators
# ---------------------------------------------------------------------------

iterator countTo(n: int): int =
  var i = 1
  while i <= n:
    yield i                 # hand i to the loop body, then continue here
    inc i

iterator fibonacci(limit: int): int =
  var (a, b) = (0, 1)
  while a <= limit:
    yield a
    (a, b) = (b, a + b)

# An iterator may yield tuples, giving several loop variables.
iterator enumerateWords(s: string): (int, string) =
  var n = 0
  var word = ""
  for c in s & " ":
    if c == ' ':
      if word.len > 0:
        yield (n, word)
        inc n
        word = ""
    else:
      word.add c

proc inlineExamples(): seq[string] =
  var s = ""
  for i in countTo(5): s.add $i
  result.add s
  result.add $toSeq(fibonacci(50))      # toSeq collects an iterator
  for n, w in enumerateWords("iterators are neat"):
    result.add $n & ":" & w

# ---------------------------------------------------------------------------
# items, pairs and mitems for your own types
# ---------------------------------------------------------------------------
# Define `items` and `for x in myValue` works. `pairs` enables
# `for i, x in myValue`, and `mitems` (yielding `var T`) lets the loop body
# modify the elements in place.

type
  Stack = object
    data: seq[int]

proc push(s: var Stack, x: int) = s.data.add x

iterator items(s: Stack): int =
  for i in countdown(s.data.high, 0):   # top of the stack first
    yield s.data[i]

iterator pairs(s: Stack): (int, int) =
  var depth = 0
  for x in s:                           # uses items above
    yield (depth, x)
    inc depth

iterator mitems(s: var Stack): var int =
  for i in 0..s.data.high:
    yield s.data[i]

proc stackExamples(): seq[string] =
  var st: Stack
  for x in [1, 2, 3]: st.push x
  var s = ""
  for x in st: s.add $x
  result.add s
  for depth, x in st: result.add $depth & "=" & $x
  for x in st.mitems: x *= 10
  result.add $st.data

# ---------------------------------------------------------------------------
# Closure iterators
# ---------------------------------------------------------------------------
# A closure iterator is a value of type `iterator(): T`. Call it to get the
# next value; `finished(it)` tells whether it has ended. Each instance has
# its own state.

proc makeCounter(start, step: int): iterator(): int =
  result = iterator(): int =
    var x = start
    while true:
      yield x
      x += step

iterator letters(): char {.closure.} =
  for c in "abc": yield c

proc closureIteratorExamples(): seq[string] =
  let byTen = makeCounter(0, 10)
  result.add $byTen() & " " & $byTen() & " " & $byTen()
  let other = makeCounter(5, 1)         # independent state
  result.add $other() & " " & $byTen()
  let it = letters                      # an instance of the closure iterator
  var s = ""
  while true:
    let c = it()
    if finished(it): break              # check AFTER calling
    s.add c
  result.add s

# ---------------------------------------------------------------------------
# Anonymous procs and proc types
# ---------------------------------------------------------------------------
# A proc type is written like a proc header without a name:
# `proc (x: int): int`. With std/sugar the same type is `int -> int`, and a
# lambda is `x => x * 2` (types inferred from where it is used).

proc applyToAll(xs: seq[int], f: proc (x: int): int): seq[int] =
  for x in xs: result.add f(x)

proc twice(x: int): int = x * 2

proc anonymousExamples(): seq[string] =
  let xs = @[1, 2, 3]
  result.add $applyToAll(xs, twice)                          # a named proc
  result.add $applyToAll(xs, proc (x: int): int = x * x)     # anonymous
  result.add $applyToAll(xs, x => x + 100)                   # sugar lambda
  result.add $xs.map(x => $x & "!")                          # with sequtils
  # A lambda stored in a variable needs typed parameters: without a call
  # site to infer them from, `(a, b) => a + b` would be a generic proc.
  let plus: (int, int) -> int = (a: int, b: int) => a + b
  result.add $plus(2, 3)

# ---------------------------------------------------------------------------
# Closures
# ---------------------------------------------------------------------------
# An inner proc that uses a local variable of its outer proc captures it.
# The variable is shared, not copied: the closure sees later changes and can
# change it itself. The captured variables live on (on the heap) as long as
# the closure does.

proc makeAccumulator(): proc (x: int): int =
  var total = 0                # captured by the closure below
  result = proc (x: int): int =
    total += x
    total

proc closureExamples(): seq[string] =
  let acc = makeAccumulator()
  discard acc(10)
  discard acc(5)
  result.add $acc(1)                    # 16: total survived between calls
  let acc2 = makeAccumulator()          # a fresh `total`
  result.add $acc2(1)
  var factor = 2
  let scale = proc (x: int): int = x * factor
  factor = 3                            # the closure sees the new value
  result.add $scale(10)
  # Pitfall: closures created in a loop share the loop variable unless you
  # capture its current value. `capture` from std/sugar does that:
  var procs: seq[proc (): int]
  for i in 1..3:
    capture i:
      procs.add proc (): int = i * 100
  result.add $procs.mapIt(it())

# ---------------------------------------------------------------------------
# collect
# ---------------------------------------------------------------------------
# `collect` turns a loop into a seq (or set, or table): the last expression
# in the loop body is added. Think of it as a list comprehension.

proc collectExamples(): seq[string] =
  let squares = collect:
    for i in 1..5: i * i
  result.add $squares
  let evens = collect:
    for i in 1..10:
      if i mod 2 == 0: i
  result.add $evens
  let pairs = collect:
    for a in 1..2:
      for b in ['x', 'y']: $a & b
  result.add $pairs
  # `collect(container)` fills the container you pass. Wrapping the value in
  # braces `{c}` adds it with `incl` (for sets), so this builds a HashSet
  # (std/sets) of the distinct letters:
  let charSet = collect(initHashSet()):
    for c in "hello": {c}
  result.add $charSet.len & " " & $('l' in charSet)

proc runExamples() =
  echo "== Inline iterators =="
  for s in inlineExamples(): echo "  ", s
  echo "\n== items, pairs, mitems =="
  for s in stackExamples(): echo "  ", s
  echo "\n== Closure iterators =="
  for s in closureIteratorExamples(): echo "  ", s
  echo "\n== Anonymous procs =="
  for s in anonymousExamples(): echo "  ", s
  echo "\n== Closures =="
  for s in closureExamples(): echo "  ", s
  echo "\n== collect =="
  for s in collectExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

iterator evensUpTo(n: int): int =
  ## TODO: yield the even numbers 0, 2, 4, ... up to and including n.
  ## Hint: `countup(0, n, 2)` or a while loop with `yield`.
  discard

proc makeAdder(n: int): proc (x: int): int =
  ## TODO: return a closure that adds n to its argument:
  ## makeAdder(5)(10) == 15.
  ## Hint: `result = proc (x: int): int = x + n` (or `x => x + n`).
  result = proc (x: int): int = 0

proc applyTwice(f: proc (x: int): int, x: int): int =
  ## TODO: return f(f(x)). applyTwice(x => x * 3, 2) == 18.
  result = 0

proc oddSquares(n: int): seq[int] =
  ## TODO: return the squares of the odd numbers in 1..n using `collect`:
  ## oddSquares(6) == @[1, 9, 25].
  ## Hint: `collect: for i in 1..n: (if i mod 2 == 1: i * i)`. Write the
  ## if on its own line inside the loop.
  result = @[]

when isMainModule:
  runExamples()
  echo ""

  suite "lesson10 examples":
    test "inline iterators":
      check inlineExamples() == @["12345", "@[0, 1, 1, 2, 3, 5, 8, 13, 21, 34]",
        "0:iterators", "1:are", "2:neat"]
    test "items, pairs, mitems":
      check stackExamples() == @["321", "0=3", "1=2", "2=1", "@[10, 20, 30]"]
    test "closure iterators":
      check closureIteratorExamples() == @["0 10 20", "5 30", "abc"]
    test "anonymous procs":
      check anonymousExamples() == @["@[2, 4, 6]", "@[1, 4, 9]",
        "@[101, 102, 103]", "@[\"1!\", \"2!\", \"3!\"]", "5"]
    test "closures":
      check closureExamples() == @["16", "1", "30", "@[100, 200, 300]"]
    test "collect":
      check collectExamples() == @["@[1, 4, 9, 16, 25]", "@[2, 4, 6, 8, 10]",
        "@[\"1x\", \"1y\", \"2x\", \"2y\"]", "4 true"]

  suite "lesson10 exercises":
    test "exercise: evensUpTo":
      when tryExercises:
        check toSeq(evensUpTo(7)) == @[0, 2, 4, 6]
        check toSeq(evensUpTo(4)) == @[0, 2, 4]
      else:
        skip()
    test "exercise: makeAdder":
      when tryExercises:
        let add5 = makeAdder(5)
        check add5(10) == 15
        check makeAdder(-1)(1) == 0
      else:
        skip()
    test "exercise: applyTwice":
      when tryExercises:
        check applyTwice(x => x * 3, 2) == 18
        check applyTwice(makeAccumulator(), 1) == 2
      else:
        skip()
    test "exercise: oddSquares":
      when tryExercises:
        check oddSquares(6) == @[1, 9, 25]
        check oddSquares(0).len == 0
      else:
        skip()
