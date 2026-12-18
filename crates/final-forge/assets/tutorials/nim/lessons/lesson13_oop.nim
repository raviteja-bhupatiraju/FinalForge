## Lesson 13: Inheritance and methods
## ==================================
##
## Nim supports classic object-oriented programming, but keeps it opt-in:
##
## * An object type can inherit from another with `object of Base`. The root
##   of a hierarchy must be inheritable: inherit from `RootObj` (or mark the
##   base `{.inheritable.}`). Only single inheritance exists.
## * Ordinary procs are statically dispatched: the compiler picks the
##   overload from the *declared* type. `method` declares a dynamically
##   dispatched routine: the *run-time* type of the first argument picks the
##   implementation, like a virtual function in C++/Java.
## * The `of` operator tests the run-time type (like `instanceof`), and a
##   type conversion `Dog(animal)` downcasts (checked: raises an
##   `ObjectConversionDefect` when wrong).
## * `procCall` calls the base implementation (like `super.method()`).
##
## Inheritance is almost always used with `ref` types, because a value of a
## derived object type does not fit in a variable of the base object type
## (it would be sliced). Many Nim programmers prefer composition, object
## variants (lesson 12), procs and generics; reach for methods when you need
## open, extensible dispatch at run time (plugins, GUI widgets, game
## entities).

const tryExercises {.booldefine.} = false

import std/[unittest, math]

# ---------------------------------------------------------------------------
# A hierarchy
# ---------------------------------------------------------------------------

type
  Animal = ref object of RootObj     # the root of our hierarchy
    name: string
    legs: int

  Dog = ref object of Animal          # Dog has name, legs and tricks
    tricks: seq[string]

  Bird = ref object of Animal
    canFly: bool

  Puppy = ref object of Dog

  Cow = ref object of Animal          # used in the exercises

# `{.base.}` marks the root of a method family. The base implementation is
# used for any type that does not override it.
method speak(a: Animal): string {.base.} =
  a.name & " makes a sound"

method speak(d: Dog): string =
  d.name & " says woof"

method speak(b: Bird): string =
  b.name & (if b.canFly: " sings from a tree" else: " squawks")

# Puppy overrides speak and calls Dog's version with procCall. A plain
# `speak(Dog(p))` would dispatch dynamically again, back to Puppy, forever.
method speak(p: Puppy): string =
  procCall(speak(Dog(p))) & " (in a tiny voice)"

method describe(a: Animal): string {.base.} =
  a.name & " has " & $a.legs & " legs"

# A plain proc: statically dispatched on the declared type.
proc kind(a: Animal): string = "animal"
proc kind(d: Dog): string = "dog"

proc newDog(name: string): Dog =
  Dog(name: name, legs: 4, tricks: @["sit"])

proc hierarchyExamples(): seq[string] =
  let zoo: seq[Animal] = @[
    newDog("Rex"),
    Bird(name: "Tweety", legs: 2, canFly: true),
    Bird(name: "Pingu", legs: 2, canFly: false),
    Puppy(name: "Bit", legs: 4),
    Animal(name: "Thing", legs: 6)]
  for a in zoo:
    result.add a.speak            # dynamic dispatch on the run-time type
  result.add zoo[1].describe      # inherited base method
  # Static vs dynamic: zoo[0] is declared Animal, so the PROC picks Animal.
  result.add zoo[0].kind & " / " & Dog(zoo[0]).kind

# ---------------------------------------------------------------------------
# of and conversions
# ---------------------------------------------------------------------------

proc typeChecks(): seq[string] =
  let a: Animal = Puppy(name: "Bit", legs: 4)
  result.add $(a of Animal) & " " & $(a of Dog) & " " & $(a of Puppy) & " " &
             $(a of Bird)
  if a of Dog:
    let d = Dog(a)                # downcast: safe because we checked
    d.tricks.add "roll over"
    result.add $d.tricks
  try:
    discard Bird(a)               # wrong downcast
  except ObjectConversionDefect:
    result.add "not a Bird"
  let up: Animal = newDog("Ace")  # upcasting is implicit
  result.add up.name

# ---------------------------------------------------------------------------
# Abstract base methods
# ---------------------------------------------------------------------------
# Nim has no `abstract` keyword. A common idiom is a base method that raises
# (or asserts), documenting that every subtype must override it.

type
  Shape = ref object of RootObj
  Circle = ref object of Shape
    r: float
  Square = ref object of Shape
    side: float

method area(s: Shape): float {.base.} =
  raise newException(CatchableError, "area not implemented")

method area(c: Circle): float = PI * c.r * c.r
method area(s: Square): float = s.side * s.side

method name(s: Shape): string {.base.} = "shape"
method name(c: Circle): string = "circle"

proc shapeExamples(): seq[string] =
  let shapes: seq[Shape] = @[Circle(r: 1), Square(side: 2)]
  for s in shapes:
    result.add s.name & " " & $round(s.area, 2)
  try:
    discard Shape().area
  except CatchableError as e:
    result.add e.msg

# ---------------------------------------------------------------------------
# Non-ref objects can inherit too
# ---------------------------------------------------------------------------
# Useful for sharing fields. Beware: assigning a derived VALUE to a base
# variable copies only the base part ("object slicing"); Nim refuses most
# such conversions at compile time.

type
  Base = object of RootObj
    id: int
  Derived = object of Base
    extra: string

proc valueInheritance(): string =
  let d = Derived(id: 7, extra: "x")
  result = $d.id & d.extra & " " & $(d of Base)

proc runExamples() =
  echo "== Dynamic dispatch =="
  for s in hierarchyExamples(): echo "  ", s
  echo "\n== of and conversions =="
  for s in typeChecks(): echo "  ", s
  echo "\n== Abstract base methods =="
  for s in shapeExamples(): echo "  ", s
  echo "\n== Value inheritance =="
  echo "  ", valueInheritance()

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

method speak(c: Cow): string =
  ## TODO: make cows say "<name> says moo".
  ## Hint: like `speak(d: Dog)`.
  result = ""

proc countDogs(animals: seq[Animal]): int =
  ## TODO: return how many animals are Dogs (Puppies count, they are Dogs).
  ## Hint: the `of` operator.
  result = 0

proc totalLegs(animals: seq[Animal]): int =
  ## TODO: return the sum of the `legs` fields.
  result = 0

method describe(d: Dog): string =
  ## TODO: return the base description followed by " and knows N tricks",
  ## e.g. "Rex has 4 legs and knows 1 tricks".
  ## Hint: `procCall describe(Animal(d))` gives the base text.
  result = ""

when isMainModule:
  runExamples()
  echo ""

  suite "lesson13 examples":
    test "dynamic dispatch":
      check hierarchyExamples() == @["Rex says woof", "Tweety sings from a tree",
        "Pingu squawks", "Bit says woof (in a tiny voice)", "Thing makes a sound",
        "Tweety has 2 legs", "animal / dog"]
    test "of and conversions":
      check typeChecks() == @["true true true false", "@[\"roll over\"]",
                              "not a Bird", "Ace"]
    test "abstract base":
      check shapeExamples() == @["circle 3.14", "shape 4.0",
                                 "area not implemented"]
    test "value inheritance":
      check valueInheritance() == "7x true"

  suite "lesson13 exercises":
    test "exercise: Cow speaks":
      when tryExercises:
        let a: Animal = Cow(name: "Bess", legs: 4)
        check a.speak == "Bess says moo"
      else:
        skip()
    test "exercise: countDogs":
      when tryExercises:
        let zoo: seq[Animal] = @[newDog("A"), Cow(name: "B"), Puppy(name: "C"),
                                 Bird(name: "D")]
        check countDogs(zoo) == 2
        check countDogs(@[]) == 0
      else:
        skip()
    test "exercise: totalLegs":
      when tryExercises:
        let zoo: seq[Animal] = @[newDog("A"), Bird(name: "D", legs: 2)]
        check totalLegs(zoo) == 6
      else:
        skip()
    test "exercise: describe for dogs":
      when tryExercises:
        let rex: Animal = newDog("Rex")
        check rex.describe == "Rex has 4 legs and knows 1 tricks"
        let bird: Animal = Bird(name: "Tweety", legs: 2)
        check bird.describe == "Tweety has 2 legs"
      else:
        skip()
