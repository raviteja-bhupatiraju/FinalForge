## Lesson 09: Tuples, objects, ref objects and distinct types
## ==========================================================
##
## Nim builds compound data from a few kinds of types:
##
## * `tuple`: a lightweight group of values, typed by its structure. Two
##   tuple types with the same field names and types are the same type.
##   Great for returning several values from a proc.
## * `object`: a named record type (like a C struct or Rust struct). Two
##   object types are different even if their fields match. Objects are
##   VALUES: assigning copies, and they live inline (stack or inside their
##   container), with no allocation.
## * `ref object`: an object allocated on the heap and accessed through a
##   reference (a managed pointer). Assigning a ref shares the object. A ref
##   can be `nil`. This is what Java, C# or Python give you for every class.
## * `distinct`: a new type with the same representation as an existing one
##   but incompatible with it, so meters and feet cannot be mixed by
##   accident.
##
## Inheritance and methods are lesson 13; object variants lesson 12.

const tryExercises {.booldefine.} = false

import std/unittest

# ---------------------------------------------------------------------------
# Tuples
# ---------------------------------------------------------------------------

type
  Point2 = tuple[x, y: int]          # a named tuple type (just an alias)

proc divide(a, b: int): tuple[quotient, remainder: int] =
  (a div b, a mod b)                  # field names are optional when building

proc tupleExamples(): seq[string] =
  let p: Point2 = (x: 1, y: 2)
  result.add $p                       # (x: 1, y: 2)
  result.add $p.x & " " & $p[1]       # by name or by index
  let anon = (3, "three", 3.0)        # anonymous tuple
  result.add $anon
  let (q, r) = divide(17, 5)          # unpacking
  result.add $q & " " & $r
  let (_, onlyR) = divide(9, 4)       # `_` skips a field
  result.add $onlyR
  var a = 1
  var b = 2
  (a, b) = (b, a)                     # swap via tuple assignment
  result.add $a & $b
  let same: tuple[x, y: int] = p      # structural: same type as Point2
  result.add $(same == p) & " " & $((1, 2) < (1, 3))   # compare field by field

# ---------------------------------------------------------------------------
# Objects
# ---------------------------------------------------------------------------
# Fields may have default values (new in Nim 2). Construct an object with
# `TypeName(field: value, ...)`; omitted fields get their default.

type
  Person = object
    name: string
    age: int
    email: string = "unknown"         # default value

  Rect = object
    x, y, width, height: float

proc greet(p: Person): string = "Hi, " & p.name & " (" & $p.age & ")"

proc birthday(p: var Person) = inc p.age     # mutate through var

func area(r: Rect): float = r.width * r.height

proc objectExamples(): seq[string] =
  var ann = Person(name: "Ann", age: 30)
  result.add ann.greet
  result.add ann.email                       # the default
  ann.birthday
  result.add $ann.age
  var copy = ann                             # VALUE semantics: a full copy
  copy.name = "Bob"
  result.add ann.name & " " & copy.name
  result.add $(ann == Person(name: "Ann", age: 31))   # == compares fields
  result.add $ann                            # $ shows all fields
  let r = Rect(width: 3, height: 4)          # int literals convert to float
  result.add $r.area
  # Pitfall: a variable declared WITHOUT a value is zero-filled, which
  # ignores the field defaults. `Person()` and `default(Person)` apply them.
  var blank: Person
  result.add "[" & blank.name & "] " & $blank.age & " [" & blank.email & "]"
  let built = Person()
  result.add "[" & built.name & "] " & $built.age & " [" & built.email & "]"
  result.add default(Person).email

# ---------------------------------------------------------------------------
# ref objects
# ---------------------------------------------------------------------------
# `ref object` declares a type whose values are references. `Node(...)`
# allocates a new one; `new(x)` allocates a zeroed one. Memory is freed
# automatically when the last reference goes away (ARC/ORC, lesson 16).
# A ref may be `nil`: check before use, because dereferencing nil crashes
# the program (a NilAccessDefect or a segmentation fault).

type
  Node = ref object
    value: int
    next: Node                    # nil marks the end of the list

  Counter = ref object
    hits: int

proc push(head: Node, value: int): Node =
  Node(value: value, next: head)  # the new node points at the old head

proc listToString(head: Node): string =
  var cur = head
  while cur != nil:
    result.add $cur.value
    if cur.next != nil: result.add " -> "
    cur = cur.next

proc refExamples(): seq[string] =
  var list: Node = nil
  for v in [3, 2, 1]: list = push(list, v)
  result.add listToString(list)
  let c1 = Counter()
  let c2 = c1                     # SHARED: both names see one object
  c2.hits += 5                    # c2 is a let, but the object is mutable
  result.add $c1.hits
  result.add $(c1 == c2) & " " & $(Counter() == Counter())  # identity
  var maybe: Counter
  result.add $maybe.isNil
  new(maybe)
  result.add $maybe.isNil & " " & $maybe.hits
  result.add $list[].value        # `[]` dereferences explicitly (rarely needed)

# You can also take an existing object type and make a ref to it:
# `ref Person` is a heap-allocated Person.
proc refToObject(): string =
  let p: ref Person = new Person
  p.name = "Cy"
  result = p.name & " " & p.email

# ---------------------------------------------------------------------------
# distinct types
# ---------------------------------------------------------------------------
# `distinct` makes a new type that does not mix with its base type. Nothing
# from the base type carries over automatically, not even `+` or `$`: you
# convert explicitly or "borrow" operations (lesson 20 shows {.borrow.}).

type
  Meters = distinct float
  Feet = distinct float
  UserId = distinct int

proc `$`(m: Meters): string = $float(m) & " m"
proc `+`(a, b: Meters): Meters = Meters(float(a) + float(b))

proc distinctExamples(): seq[string] =
  let a = Meters(1.5)
  let b = Meters(2.0)
  result.add $(a + b)
  # `a + Feet(3.0)` does not compile: type mismatch. That is the point.
  let id = UserId(42)
  result.add $int(id)               # convert back to read the int
  result.add $compiles(a + Feet(1.0))   # `compiles` asks the compiler

proc runExamples() =
  echo "== Tuples =="
  for s in tupleExamples(): echo "  ", s
  echo "\n== Objects =="
  for s in objectExamples(): echo "  ", s
  echo "\n== ref objects =="
  for s in refExamples(): echo "  ", s
  echo "  ", refToObject()
  echo "\n== distinct =="
  for s in distinctExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc minMax(xs: openArray[int]): tuple[lo, hi: int] =
  ## TODO: return the smallest and largest element of a non-empty xs as a
  ## named tuple: minMax([3, 1, 4]) == (lo: 1, hi: 4).
  ## Hint: start with `result = (xs[0], xs[0])` and update result.lo and
  ## result.hi in a loop.
  result = (0, 0)

proc containsPoint(r: Rect, px, py: float): bool =
  ## TODO: return true when the point (px, py) is inside r or on its edge:
  ## r.x <= px <= r.x + r.width, and the same for y with height.
  ## Hint: combine four comparisons with `and`.
  result = false

proc sumList(head: Node): int =
  ## TODO: return the sum of all values in the linked list (0 for nil).
  ## Hint: copy `listToString`: walk with `var cur = head` until nil.
  result = 0

proc toMeters(f: Feet): Meters =
  ## TODO: convert feet to meters (1 foot = 0.3048 m).
  ## Hint: unwrap with float(f), multiply, wrap with Meters(...).
  result = Meters(0.0)

when isMainModule:
  runExamples()
  echo ""

  suite "lesson09 examples":
    test "tuples":
      check tupleExamples() == @["(x: 1, y: 2)", "1 2", "(3, \"three\", 3.0)",
        "3 2", "1", "21", "true true"]
    test "objects":
      check objectExamples() == @["Hi, Ann (30)", "unknown", "31", "Ann Bob",
        "true", "(name: \"Ann\", age: 31, email: \"unknown\")", "12.0",
        "[] 0 []", "[] 0 [unknown]", "unknown"]
    test "refs":
      check refExamples() == @["1 -> 2 -> 3", "5", "true false", "true",
        "false 0", "1"]
      check refToObject() == "Cy unknown"
    test "distinct":
      check distinctExamples() == @["3.5 m", "42", "false"]

  suite "lesson09 exercises":
    test "exercise: minMax":
      when tryExercises:
        check minMax([3, 1, 4]) == (lo: 1, hi: 4)
        let (lo, hi) = minMax([7])
        check lo == 7 and hi == 7
      else:
        skip()
    test "exercise: containsPoint":
      when tryExercises:
        let r = Rect(x: 0, y: 0, width: 10, height: 5)
        check r.containsPoint(5, 2)
        check r.containsPoint(10, 5)
        check not r.containsPoint(11, 2)
        check not r.containsPoint(3, -1)
      else:
        skip()
    test "exercise: sumList":
      when tryExercises:
        check sumList(nil) == 0
        check sumList(push(push(push(nil, 1), 2), 3)) == 6
      else:
        skip()
    test "exercise: toMeters":
      when tryExercises:
        check abs(float(toMeters(Feet(10.0))) - 3.048) < 1e-9
        check float(toMeters(Feet(0.0))) == 0.0
      else:
        skip()
