## Lesson 16: Memory: ARC/ORC, destructors, move, sink and lent
## ============================================================
##
## Nim 2 manages memory with *ORC*: deterministic reference counting (ARC)
## plus a cycle collector for reference cycles. There is no tracing garbage
## collector pausing your program and no manual `free` for normal code:
##
## * Values (ints, objects, tuples, arrays) live inline: on the stack or
##   inside their owner. Strings and seqs own a heap buffer that is freed
##   when the owner goes away.
## * A `ref` points to a reference-counted heap object. When the last
##   reference disappears the object is destroyed immediately, at a
##   predictable point (like C++ `shared_ptr` or Swift, not like Java).
## * Assignment copies value types, but the compiler turns the copy into a
##   cheap MOVE when the source is not used afterwards ("last use"). So
##   returning a big seq or passing it on does not copy it.
## * Types can customize what happens on destroy, copy and move by defining
##   *hooks*: `=destroy`, `=copy`, `=sink`, `=wasMoved`, `=dup`. This is how
##   you wrap a C resource (a file handle, a malloc'd buffer, a GPU texture)
##   so it is released automatically: RAII, as in C++ and Rust.
##
## `--mm:orc` is the default; `--mm:arc` drops the cycle collector (fine if
## you never create ref cycles, or break them yourself), and `--mm:refc` is
## the old garbage collector kept for compatibility.

const tryExercises {.booldefine.} = false

import std/[unittest, strutils]

# ---------------------------------------------------------------------------
# Value vs reference semantics, a quick reminder
# ---------------------------------------------------------------------------

type
  PointV = object         # value type
    x, y: int
  PointR = ref object     # reference type
    x, y: int

proc semanticsExamples(): seq[string] =
  var a = PointV(x: 1)
  var b = a               # copy
  b.x = 99
  result.add $a.x & " " & $b.x
  let c = PointR(x: 1)
  let d = c               # same object, refcount 2
  d.x = 99
  result.add $c.x & " " & $d.x

# ---------------------------------------------------------------------------
# A resource type with hooks
# ---------------------------------------------------------------------------
# `Buffer` owns raw memory obtained with `alloc0` (Nim's malloc). Without
# hooks, copying a Buffer would copy the pointer and both copies would free
# it: a double free. The hooks make it behave like a proper value.
#
# The `events` log records which hook ran, so the walkthrough can show it.

var events: seq[string]

type
  Buffer = object
    data: ptr UncheckedArray[byte]
    len: int
    name: string

proc `=destroy`(b: Buffer) =
  # Called when a Buffer goes out of scope (and was not moved away).
  # Nim 2 hooks take `x: T` (not `var T`) for =destroy.
  if b.data != nil:
    {.cast(gcsafe).}: events.add "destroy " & b.name
    dealloc(b.data)
  `=destroy`(b.name)      # destroy the fields we manage ourselves too

proc `=wasMoved`(b: var Buffer) =
  # Puts a moved-from Buffer into a state where =destroy does nothing.
  b.data = nil
  b.len = 0

proc `=copy`(dest: var Buffer, src: Buffer) =
  # Deep copy: allocate our own memory. Called for `a = b` when b is used
  # again later.
  if dest.data == src.data: return            # self assignment
  `=destroy`(dest)
  `=wasMoved`(dest)
  dest.len = src.len
  dest.name = src.name & "'"
  if src.data != nil:
    dest.data = cast[ptr UncheckedArray[byte]](alloc0(src.len))
    copyMem(dest.data, src.data, src.len)
  events.add "copy " & src.name

proc `=dup`(src: Buffer): Buffer =
  # A copy into a fresh location (=copy without a previous destination).
  # Optional: the compiler can do it with =wasMoved + =copy, but =dup is
  # more efficient.
  result.len = src.len
  result.name = src.name & "'"
  if src.data != nil:
    result.data = cast[ptr UncheckedArray[byte]](alloc0(src.len))
    copyMem(result.data, src.data, src.len)
  events.add "dup " & src.name

proc `=sink`(dest: var Buffer, src: Buffer) =
  # A move: steal src's memory. The compiler resets src afterwards.
  `=destroy`(dest)
  dest.data = src.data
  dest.len = src.len
  dest.name = src.name
  events.add "sink " & src.name

proc newBuffer(name: string, size: int): Buffer =
  result = Buffer(len: size, name: name)
  result.data = cast[ptr UncheckedArray[byte]](alloc0(size))

proc `[]=`(b: var Buffer, i: int, v: byte) = b.data[i] = v
proc `[]`(b: Buffer, i: int): byte = b.data[i]

proc consume(b: sink Buffer) =
  # `sink` (explained below): this proc takes ownership of its argument.
  events.add "consumed " & b.name

proc hookScenarios(): seq[string] =
  events.setLen 0
  block:
    var a = newBuffer("a", 4)    # constructed in place: no hook
    a[0] = 7
    var b = a                    # a is used below, so this must COPY
    b[0] = 9
    events.add "a[0]=" & $a[0] & " b[0]=" & $b[0]
  # leaving the block destroys b and a (in reverse order)
  result.add events.join(", ")

  events.setLen 0
  block:
    var a = newBuffer("x", 4)
    var b = a                    # last use of a: a MOVE, no copy, no hook
                                 # (the compiler simply transfers it)
    events.add "moved len=" & $b.len
  result.add events.join(", ")

  events.setLen 0
  block:
    var a = newBuffer("m", 2)
    var b = newBuffer("n", 2)
    b = move(a)                  # explicit move into an existing value:
                                 # =sink (which destroys b's old memory)
    events.add "a.len=" & $a.len # a was reset by =wasMoved
  result.add events.join(", ")

  events.setLen 0
  block:
    var a = newBuffer("s", 2)
    consume(a)                   # a is used again below: the sink
                                 # parameter gets a duplicate (=dup)
    events.add "after consume a.len=" & $a.len
  result.add events.join(", ")

# ---------------------------------------------------------------------------
# sink and lent parameters
# ---------------------------------------------------------------------------
# `sink T` says "this proc takes ownership". If the caller's argument is at
# its last use it is moved in; otherwise the compiler copies it. Use it for
# procs that store their argument (constructors, `add` to a container).
#
# `lent T` as a return type returns a borrowed view instead of a copy,
# for accessors into containers. (`var T` returns a mutable view.)

type
  Library = object
    books: seq[string]

proc addBook(lib: var Library, title: sink string) =
  lib.books.add title          # moved into the seq, not copied

proc firstBook(lib: Library): lent string =
  lib.books[0]                 # no copy of the string

proc sinkLentExamples(): seq[string] =
  var lib: Library
  var t = "Dune".repeat(1)
  lib.addBook t                # last use of t: moved
  lib.addBook "Emma"
  result.add lib.firstBook & " " & $lib.books.len
  # ensureMove(x) is like a move, but a COMPILE error if it cannot be one,
  # which documents and enforces that no copy happens.
  var big = newSeq[int](1000)
  let taken = ensureMove(big)
  result.add $taken.len

# ---------------------------------------------------------------------------
# Move-only types
# ---------------------------------------------------------------------------
# Marking =copy (and =dup) with {.error.} forbids copies entirely, making a
# type move-only, like Rust's non-Clone types or C++ unique_ptr.

type
  UniqueToken = object
    id: int

proc `=copy`(dest: var UniqueToken, src: UniqueToken) {.error.}
proc `=dup`(src: UniqueToken): UniqueToken {.error.}

proc moveOnlyExamples(): seq[string] =
  var t1 = UniqueToken(id: 1)
  let t2 = move(t1)                 # moving is fine
  result.add $t2.id
  # Copying is rejected when the compiler inserts the copy, after type
  # checking, so `compiles` cannot show it. Writing
  #   let t3 = t2
  #   echo t2.id, t3.id
  # fails to build with: Error: '=copy' is not available for type
  # <UniqueToken>; requires a copy because it's not the last read of 't2'.
  let t3 = t2                       # fine: t2 is not used after this
  result.add $t3.id

# ---------------------------------------------------------------------------
# Cycles and ORC
# ---------------------------------------------------------------------------
# Reference counting alone cannot free a cycle (A points to B, B points to
# A: both counts stay above zero). ORC's cycle collector finds such garbage.
# With --mm:arc the cycle would leak. If you know a type can never form
# cycles, mark it {.acyclic.} so ORC skips it (faster).

type
  Person = ref object
    name: string
    friend: Person          # may point back: a potential cycle

  Leaf {.acyclic.} = ref object
    value: int

proc cycleExample(): string =
  let a = Person(name: "A")
  let b = Person(name: "B", friend: a)
  a.friend = b              # a cycle; ORC will collect it when unreachable
  result = a.friend.friend.name
  GC_runOrc()               # run the cycle collector now (normally automatic)

proc runExamples() =
  echo "== Value vs ref =="
  for s in semanticsExamples(): echo "  ", s
  echo "\n== Hooks =="
  for s in hookScenarios(): echo "  ", s
  echo "\n== sink and lent =="
  for s in sinkLentExamples(): echo "  ", s
  echo "\n== Move-only types =="
  for s in moveOnlyExamples(): echo "  ", s
  echo "\n== Cycles =="
  echo "  ", cycleExample()
  echo "  Leaf is acyclic: ", Leaf(value: 1).value

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

type
  Stamp = object
    id: int
    generation: int

proc `=copy`(dest: var Stamp, src: Stamp) =
  ## TODO: make every copy one generation newer: dest gets src.id and
  ## src.generation + 1. (Moves do not call =copy, so they keep the
  ## generation.)
  dest.id = src.id
  dest.generation = src.generation

proc drain(src: var seq[int]): seq[int] =
  ## TODO: return all elements of src and leave src empty, WITHOUT copying
  ## the elements.
  ## Hint: `result = move(src)`; move resets src to an empty seq.
  result = @[]

proc longest(xs: seq[string]): lent string =
  ## TODO: return (a borrowed view of) the longest string in a non-empty xs;
  ## the first one if several are equally long.
  ## Hint: find the index first, then return `xs[best]`.
  xs[0]

when isMainModule:
  runExamples()
  echo ""

  suite "lesson16 examples":
    test "value vs ref":
      check semanticsExamples() == @["1 99", "99 99"]
    test "hooks":
      let s = hookScenarios()
      check s[0] == "copy a, a[0]=7 b[0]=9, destroy a', destroy a"
      check s[1] == "moved len=4, destroy x"
      check s[2] == "destroy n, sink m, a.len=0, destroy m"
      check s[3] == "dup s, consumed s', destroy s', after consume a.len=2, destroy s"
    test "sink and lent":
      check sinkLentExamples() == @["Dune 2", "1000"]
    test "move-only":
      check moveOnlyExamples() == @["1", "1"]
    test "cycles":
      check cycleExample() == "A"

  suite "lesson16 exercises":
    test "exercise: Stamp =copy":
      when tryExercises:
        let a = Stamp(id: 7)
        var b = a                # a is used again below: copy
        check b.generation == 1
        var c: Stamp
        c = b                    # b used again below: copy
        check c.generation == 2
        check a.generation == 0 and b.generation == 1
      else:
        skip()
    test "exercise: drain":
      when tryExercises:
        var s = @[1, 2, 3]
        let got = drain(s)
        check got == @[1, 2, 3]
        check s.len == 0
      else:
        skip()
    test "exercise: longest":
      when tryExercises:
        check longest(@["a", "abc", "ab", "xyz"]) == "abc"
        check longest(@["solo"]) == "solo"
      else:
        skip()
