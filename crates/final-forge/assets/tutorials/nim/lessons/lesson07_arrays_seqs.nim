## Lesson 07: Arrays, seqs, openArray and slices
## =============================================
##
## Nim has two main sequence containers:
##
## * `array[N, T]`: a fixed number of elements, size known at compile time,
##   stored inline (on the stack or inside another object). Like a C array or
##   Rust's `[T; N]`.
## * `seq[T]`: a growable, heap-allocated list, like Python's list, C++'s
##   `std::vector` or Rust's `Vec<T>`.
##
## Both have VALUE semantics: assigning one to another variable copies the
## elements (Nim 2 often turns the copy into a cheap move when the source is
## not used again; see lesson 16). Both are bounds checked: a bad index
## raises an `IndexDefect`.
##
## Procs that only need "some contiguous elements" take an `openArray[T]`
## parameter, which accepts arrays, seqs and slices of them without copying.
##
## `std/sequtils` adds functional helpers (map, filter, foldl and the
## `...It` templates), and `std/algorithm` sorting and searching.

const tryExercises {.booldefine.} = false

import std/[unittest, sequtils, algorithm]

# ---------------------------------------------------------------------------
# Arrays
# ---------------------------------------------------------------------------
# `array[5, int]` is indexed 0..4. The index type can be any ordinal range,
# so `array[1..12, string]` is indexed from 1, and an array indexed by an
# enum is a neat, type-safe lookup table.

type
  Direction = enum north, east, south, west

const
  # Indexed by the enum: every Direction must have an entry.
  Opposite: array[Direction, Direction] = [south, west, north, east]
  Arrow: array[Direction, string] = [north: "^", east: ">", south: "v", west: "<"]

proc arrayExamples(): seq[string] =
  var a: array[5, int]                  # all zeros
  a[0] = 10
  a[4] = 50
  result.add $a
  result.add $a.len & " " & $low(a) & ".." & $high(a)
  var months: array[1..3, string] = ["Jan", "Feb", "Mar"]
  result.add months[1] & " " & months[3]
  var b = a                             # a COPY: changing b leaves a alone
  b[0] = 99
  result.add $a[0] & " " & $b[0]
  result.add $Opposite[east] & " " & Arrow[west]
  let grid = [[1, 2], [3, 4]]           # nested arrays: array[2, array[2, int]]
  result.add $grid[1][0]

# ---------------------------------------------------------------------------
# Seqs
# ---------------------------------------------------------------------------
# `@[1, 2, 3]` turns an array literal into a seq. `newSeq[T](n)` makes n
# default elements; `newSeqOfCap[T](n)` an empty seq with room for n.

proc seqExamples(): seq[string] =
  var s = @[3, 1, 4]
  s.add 1                               # append
  s.add [5, 9]                          # append several
  result.add $s
  s.insert(0, 0)                        # insert value 0 at index 0
  result.add $s
  s.delete(0)                           # remove index 0, keeps order (O(n))
  s.del(0)                              # remove index 0 by moving the last
  result.add $s                         # element into its place (O(1))
  result.add $s.len & " " & $(4 in s) & " " & $s.find(5) & " " & $s.find(7)
  let last = s.pop()                    # remove and return the last element
  result.add $last & " " & $s
  var zeros = newSeq[int](3)
  zeros.setLen(5)                       # grow (new slots are 0) or shrink
  result.add $zeros
  var t = s                             # copy
  t[0] = 100
  result.add $s[0] & " " & $t[0]
  var empty: seq[string]                # an empty seq, not nil
  result.add $empty.len

# ---------------------------------------------------------------------------
# openArray parameters
# ---------------------------------------------------------------------------
# An openArray is a (pointer, length) view. It can only be used as a
# parameter type. It is always indexed from 0, even if the array was not.

proc sumAll(xs: openArray[int]): int =
  for x in xs: result += x

proc doubleAll(xs: var openArray[int]) =     # mutable view
  for i in 0..<xs.len: xs[i] *= 2

proc openArrayExamples(): seq[int] =
  var arr = [1, 2, 3]
  var sq = @[10, 20]
  result.add sumAll(arr)                    # an array
  result.add sumAll(sq)                     # a seq
  result.add sumAll([4, 5])                 # a literal
  result.add sumAll(arr.toOpenArray(1, 2))  # part of an array, no copy
  doubleAll(sq)
  result.add sq

# ---------------------------------------------------------------------------
# Slices and backwards indices
# ---------------------------------------------------------------------------
# `s[a..b]` returns a new seq (or string) with elements a through b.
# `^1` means "last", `^2` the one before it, so `s[1..^2]` drops the first
# and last elements. Slices can also be assigned to, which may change the
# length of a seq.

proc sliceExamples(): seq[string] =
  let s = @[10, 20, 30, 40, 50]
  result.add $s[1..3]
  result.add $s[^1] & " " & $s[^2]
  result.add $s[1..^2]
  result.add $s[2..^1]
  result.add $s[0..<2]
  var t = s
  t[1..2] = @[0, 0, 0]       # replace 2 elements with 3
  result.add $t
  let r = 1..3               # a slice value (type HSlice) can be stored
  result.add $s[r]

# ---------------------------------------------------------------------------
# sequtils and algorithm
# ---------------------------------------------------------------------------
# `map` and `filter` take a proc; the `...It` variants are templates that
# take an expression where `it` is the current element, which is shorter
# and avoids a closure. Lesson 10 shows `=>` lambdas and `collect`.

proc sequtilsExamples(): seq[string] =
  let nums = @[5, 3, 8, 1, 9, 2]
  result.add $nums.mapIt(it * 10)
  result.add $nums.filterIt(it mod 2 == 0)
  result.add $nums.foldl(a + b)                 # 28
  result.add $nums.anyIt(it > 8) & " " & $nums.allIt(it > 0)
  result.add $nums.countIt(it < 4)
  result.add $toSeq(1..4)
  result.add $zip(@[1, 2], @["a", "b"])
  result.add $deduplicate(@[1, 1, 2, 3, 3])
  result.add $concat(@[1], @[2, 3])
  result.add $nums.sorted()
  result.add $nums.sorted(SortOrder.Descending)
  result.add $nums.reversed()
  result.add $nums.max & " " & $nums.min
  var mutable = nums
  mutable.sort()                                # in place
  result.add $mutable.binarySearch(8)           # index of 8 in sorted data

proc runExamples() =
  echo "== Arrays =="
  for s in arrayExamples(): echo "  ", s
  echo "\n== Seqs =="
  for s in seqExamples(): echo "  ", s
  echo "\n== openArray =="
  echo "  ", openArrayExamples()
  echo "\n== Slices =="
  for s in sliceExamples(): echo "  ", s
  echo "\n== sequtils and algorithm =="
  for s in sequtilsExamples(): echo "  ", s
  echo "\n== Bounds checks =="
  try:
    let s = @[1, 2, 3]
    var i = 3
    echo s[i]
  except IndexDefect:
    echo "  s[3] raised IndexDefect: ", getCurrentExceptionMsg()

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc rotateLeft(s: seq[int], k: int): seq[int] =
  ## TODO: return s rotated left by k places (k >= 0, may exceed s.len):
  ## rotateLeft(@[1, 2, 3, 4], 1) == @[2, 3, 4, 1]. Empty input -> @[].
  ## Hint: let n = k mod s.len; then `s[n..^1] & s[0..<n]` (`&` joins seqs).
  result = @[]

proc evensSquared(xs: openArray[int]): seq[int] =
  ## TODO: return the squares of the even numbers in xs, in order:
  ## evensSquared([1, 2, 3, 4]) == @[4, 16].
  ## Hint: `xs.filterIt(...).mapIt(...)`.
  result = @[]

proc maxIndex(xs: openArray[int]): int =
  ## TODO: return the index of the largest element (the first one if there
  ## are ties), or -1 for an empty input.
  ## Hint: `for i, x in xs:` gives index and value.
  result = -2

proc letterCounts(s: string): array['a'..'z', int] =
  ## TODO: count how often each lowercase letter occurs in s; ignore other
  ## characters. letterCounts("banana")['a'] == 3.
  ## Hint: result is an array indexed by char; `inc result[c]`.
  discard

when isMainModule:
  runExamples()
  echo ""

  suite "lesson07 examples":
    test "arrays":
      check arrayExamples() == @["[10, 0, 0, 0, 50]", "5 0..4", "Jan Mar",
                                 "10 99", "west <", "3"]
    test "seqs":
      check seqExamples() == @["@[3, 1, 4, 1, 5, 9]", "@[0, 3, 1, 4, 1, 5, 9]",
        "@[9, 1, 4, 1, 5]", "5 true 4 -1", "5 @[9, 1, 4, 1]",
        "@[0, 0, 0, 0, 0]", "9 100", "0"]
    test "openArray":
      check openArrayExamples() == @[6, 30, 9, 5, 20, 40]
    test "slices":
      check sliceExamples() == @["@[20, 30, 40]", "50 40", "@[20, 30, 40]",
        "@[30, 40, 50]", "@[10, 20]", "@[10, 0, 0, 0, 40, 50]", "@[20, 30, 40]"]
    test "sequtils":
      let s = sequtilsExamples()
      check s[0] == "@[50, 30, 80, 10, 90, 20]"
      check s[1] == "@[8, 2]"
      check s[2] == "28"
      check s[3] == "true true"
      check s[4] == "3"
      check s[5] == "@[1, 2, 3, 4]"
      check s[6] == "@[(1, \"a\"), (2, \"b\")]"
      check s[7] == "@[1, 2, 3]"
      check s[8] == "@[1, 2, 3]"
      check s[9] == "@[1, 2, 3, 5, 8, 9]"
      check s[10] == "@[9, 8, 5, 3, 2, 1]"
      check s[11] == "@[2, 9, 1, 8, 3, 5]"
      check s[12] == "9 1"
      check s[13] == "4"
    test "bounds checks":
      expect IndexDefect:
        let s = @[1]
        var i = 1
        discard s[i]

  suite "lesson07 exercises":
    test "exercise: rotateLeft":
      when tryExercises:
        check rotateLeft(@[1, 2, 3, 4], 1) == @[2, 3, 4, 1]
        check rotateLeft(@[1, 2, 3, 4], 6) == @[3, 4, 1, 2]
        check rotateLeft(@[1, 2], 0) == @[1, 2]
        check rotateLeft(@[], 3) == newSeq[int]()
      else:
        skip()
    test "exercise: evensSquared":
      when tryExercises:
        check evensSquared([1, 2, 3, 4]) == @[4, 16]
        check evensSquared([1, 3]).len == 0
      else:
        skip()
    test "exercise: maxIndex":
      when tryExercises:
        check maxIndex([3, 9, 2, 9]) == 1
        check maxIndex([-5]) == 0
        check maxIndex(newSeq[int]()) == -1
      else:
        skip()
    test "exercise: letterCounts":
      when tryExercises:
        let c = letterCounts("banana!")
        check c['a'] == 3
        check c['n'] == 2
        check c['b'] == 1
        check c['z'] == 0
      else:
        skip()
