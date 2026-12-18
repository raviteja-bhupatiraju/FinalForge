## Lesson 11: Generics, type classes, static and concepts
## ======================================================
##
## Generics let one proc or type work with many types. Nim generics are
## compiled by *instantiation*: for every set of type arguments the compiler
## generates a specialized copy, like C++ templates or Rust monomorphisation.
## No boxing, no run-time cost.
##
## * Generic parameters go in square brackets: `proc first[T](xs: seq[T]): T`.
##   They are usually inferred from the arguments.
## * Constraints restrict what T may be: `[T: SomeNumber]`, `[T: int | float]`.
##   Names like `SomeNumber`, `SomeInteger`, `SomeFloat`, `SomeOrdinal` are
##   built-in *type classes*.
## * `static[T]` parameters take compile-time VALUES, e.g. a matrix size.
## * Concepts describe the operations a type must support ("anything with an
##   `area` proc") and work as constraints, similar to C++20 concepts or
##   (loosely) Rust traits; the check is structural.
##
## Unlike Rust, the body of a generic is type checked when it is
## instantiated, not when it is declared, so an error in a generic proc
## shows up at the first call with a type that does not fit.

const tryExercises {.booldefine.} = false

import std/[unittest, strutils]

# ---------------------------------------------------------------------------
# Generic procs
# ---------------------------------------------------------------------------

proc firstOr[T](xs: openArray[T], fallback: T): T =
  if xs.len > 0: xs[0] else: fallback

proc swapPair[A, B](p: (A, B)): (B, A) = (p[1], p[0])

proc genericProcExamples(): seq[string] =
  result.add $firstOr([3, 4], 0)                 # T = int, inferred
  result.add firstOr(newSeq[string](), "empty")  # T = string
  result.add $firstOr[float]([], 1.5)            # explicit instantiation
  result.add $swapPair((1, "one"))

# ---------------------------------------------------------------------------
# Generic types
# ---------------------------------------------------------------------------

type
  Stack[T] = object
    items: seq[T]

  Pair[K, V] = object
    key: K
    value: V

proc push[T](s: var Stack[T], x: T) = s.items.add x
proc pop[T](s: var Stack[T]): T = s.items.pop()
proc len[T](s: Stack[T]): int = s.items.len
proc isEmpty[T](s: Stack[T]): bool = s.items.len == 0

proc genericTypeExamples(): seq[string] =
  var ints: Stack[int]
  ints.push 1
  ints.push 2
  result.add $ints.pop & " " & $ints.len
  var words = Stack[string]()
  words.push "hello"
  result.add words.pop & " " & $words.isEmpty
  let p = Pair[string, int](key: "answer", value: 42)
  result.add p.key & "=" & $p.value

# ---------------------------------------------------------------------------
# Constraints and type classes
# ---------------------------------------------------------------------------
# Without a constraint, `sum` would accept a seq of strings and then fail
# inside with a confusing error about `+`. The constraint gives a clear error
# at the call site instead.

proc sum[T: SomeNumber](xs: openArray[T]): T =
  for x in xs: result += x

proc describe[T: int | string](x: T): string =
  # `when T is ...` picks code per instantiation at compile time.
  when T is int: "an int: " & $x
  else: "a string: " & x

# A type class can also be used directly as a parameter type; each call
# with a different type creates a new instantiation ("implicit generic").
proc half(x: SomeFloat): auto = x / 2      # `auto` infers the return type

# typedesc parameters receive a TYPE as an argument.
proc defaultOf(T: typedesc): string = $default(T)

proc constraintExamples(): seq[string] =
  result.add $sum([1, 2, 3]) & " " & $sum([0.5, 0.25])
  result.add describe(7)
  result.add describe("seven")
  result.add $half(3.0) & " " & $half(1.0'f32)
  result.add defaultOf(int) & " [" & defaultOf(string) & "] " & defaultOf(bool)
  result.add $compiles(sum(["a", "b"]))      # rejected by the constraint

# ---------------------------------------------------------------------------
# static[T]: values as generic parameters
# ---------------------------------------------------------------------------
# A `static` parameter must be known at compile time and can be used in
# types, so a Matrix's size is part of its type: multiplying a 2x3 by a 2x3
# matrix is a compile-time error.

type
  Matrix[R, C: static int] = object
    data: array[R, array[C, int]]

proc `*`[R, K, C: static int](a: Matrix[R, K], b: Matrix[K, C]): Matrix[R, C] =
  for i in 0..<R:
    for j in 0..<C:
      for k in 0..<K:
        result.data[i][j] += a.data[i][k] * b.data[k][j]

proc repeatChar(c: char, n: static int): string =
  # n is a compile-time constant here; `when` can branch on it.
  when n > 3: "long " & c.repeat(n)
  else: c.repeat(n)

proc staticExamples(): seq[string] =
  let a = Matrix[2, 3](data: [[1, 2, 3], [4, 5, 6]])
  let b = Matrix[3, 1](data: [[1], [1], [1]])
  let c = a * b                                   # Matrix[2, 1]
  result.add $c.data
  result.add $compiles(a * a)                     # 2x3 * 2x3: rejected
  result.add repeatChar('x', 2) & " / " & repeatChar('y', 5)

# ---------------------------------------------------------------------------
# Concepts
# ---------------------------------------------------------------------------
# A concept lists requirements. `Self` stands for the type being checked.
# Any type with matching procs satisfies the concept: no "implements"
# declaration needed. Concepts are still marked experimental in the manual,
# but this form works well for constraints.

type
  Shape = concept
    proc area(s: Self): float
    proc name(s: Self): string

  Square = object
    side: float
  Circle = object
    r: float

proc area(s: Square): float = s.side * s.side
proc name(s: Square): string = "square"
proc area(c: Circle): float = 3.0 * c.r * c.r        # a rough circle
proc name(c: Circle): string = "circle"

proc report(s: Shape): string =                      # generic over Shape
  s.name & " with area " & $s.area

proc biggest[T: Shape](shapes: openArray[T]): float =
  for s in shapes: result = max(result, s.area)

proc conceptExamples(): seq[string] =
  result.add report(Square(side: 2))
  result.add report(Circle(r: 1))
  result.add $biggest([Square(side: 1), Square(side: 3)])
  result.add $(Square is Shape) & " " & $(int is Shape)

proc runExamples() =
  echo "== Generic procs =="
  for s in genericProcExamples(): echo "  ", s
  echo "\n== Generic types =="
  for s in genericTypeExamples(): echo "  ", s
  echo "\n== Constraints and type classes =="
  for s in constraintExamples(): echo "  ", s
  echo "\n== static parameters =="
  for s in staticExamples(): echo "  ", s
  echo "\n== Concepts =="
  for s in conceptExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc largest[T](xs: openArray[T]): T =
  ## TODO: return the largest element of a non-empty xs, for any type with
  ## `<` (ints, floats, strings...): largest(["b", "c", "a"]) == "c".
  ## Hint: start with xs[0] and compare each element with `<` or `>`.
  result = default(T)

proc countIf[T](xs: openArray[T], pred: proc (x: T): bool): int =
  ## TODO: return how many elements satisfy `pred`.
  ## countIf([1, 2, 3, 4], proc (x: int): bool = x > 2) == 2.
  result = 0

proc mean[T: SomeNumber](xs: openArray[T]): float =
  ## TODO: return the average of the numbers as a float (0.0 if empty).
  ## Works for ints and floats: mean([1, 2]) == 1.5, mean([1.0, 2.0]) == 1.5.
  ## Hint: convert each element with float(x) before adding.
  result = 0.0

proc dot[N: static int](a, b: array[N, float]): float =
  ## TODO: return the dot product sum(a[i] * b[i]); N is the length, known
  ## at compile time. dot([1.0, 2.0], [3.0, 4.0]) == 11.0.
  ## Hint: `for i in 0..<N:`.
  result = 0.0

when isMainModule:
  runExamples()
  echo ""

  suite "lesson11 examples":
    test "generic procs":
      check genericProcExamples() == @["3", "empty", "1.5", "(\"one\", 1)"]
    test "generic types":
      check genericTypeExamples() == @["2 1", "hello true", "answer=42"]
    test "constraints":
      check constraintExamples() == @["6 0.75", "an int: 7", "a string: seven",
        "1.5 0.5", "0 [] false", "false"]
    test "static":
      check staticExamples() == @["[[6], [15]]", "false", "xx / long yyyyy"]
    test "concepts":
      check conceptExamples() == @["square with area 4.0",
        "circle with area 3.0", "9.0", "true false"]

  suite "lesson11 exercises":
    test "exercise: largest":
      when tryExercises:
        check largest([3, 9, 2]) == 9
        check largest(["b", "c", "a"]) == "c"
        check largest([-1.5]) == -1.5
      else:
        skip()
    test "exercise: countIf":
      when tryExercises:
        check countIf([1, 2, 3, 4], proc (x: int): bool = x > 2) == 2
        check countIf(["a", "bb", "cc"], proc (s: string): bool = s.len == 2) == 2
      else:
        skip()
    test "exercise: mean":
      when tryExercises:
        check mean([1, 2]) == 1.5
        check mean([1.0, 2.0, 6.0]) == 3.0
        check mean(newSeq[int]()) == 0.0
      else:
        skip()
    test "exercise: dot":
      when tryExercises:
        check dot([1.0, 2.0], [3.0, 4.0]) == 11.0
        check dot([1.0, 0.0, 2.0], [5.0, 9.0, 0.5]) == 6.0
      else:
        skip()
