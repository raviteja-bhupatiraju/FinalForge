## Lesson 12: Object variants (case objects)
## =========================================
##
## Often a value is "one of several shapes": a JSON value is a number OR a
## string OR a list; an expression tree node is a literal OR an addition OR
## a negation. Rust and Swift model this with enums carrying data, Haskell
## and OCaml with algebraic data types, C with a tagged union.
##
## Nim's answer is the *object variant*: an object with a discriminator
## field (usually an enum) and a `case` section declaring which other fields
## exist for each value of the discriminator.
##
## * Reading a field that does not belong to the current kind raises a
##   `FieldDefect` at run time (checked in debug builds), instead of reading
##   garbage like a C union would.
## * The discriminator can only be set when constructing the object (or
##   when assigning a whole new object), so a value cannot silently turn
##   into another kind with stale fields.
## * A `case` over the kind must be exhaustive, so adding a new kind makes
##   the compiler point at every place that needs updating.
##
## The classic example is an abstract syntax tree (AST) and an evaluator,
## which is also the heart of the capstone (lesson 25).

const tryExercises {.booldefine.} = false

import std/[unittest, math]

# ---------------------------------------------------------------------------
# A first variant: shapes
# ---------------------------------------------------------------------------

type
  ShapeKind = enum
    skCircle, skRect, skTriangle

  Shape = object
    name: string                 # fields before `case` exist for all kinds
    case kind: ShapeKind         # the discriminator
    of skCircle:
      radius: float
    of skRect:
      width, height: float
    of skTriangle:
      a, b, c: float             # the three side lengths

proc area(s: Shape): float =
  case s.kind
  of skCircle: PI * s.radius * s.radius
  of skRect: s.width * s.height
  of skTriangle:
    # Heron's formula
    let p = (s.a + s.b + s.c) / 2
    sqrt(p * (p - s.a) * (p - s.b) * (p - s.c))

proc formatArea(x: float): string   # forward declaration, defined below

proc shapeExamples(): seq[string] =
  let shapes = @[
    Shape(name: "coin", kind: skCircle, radius: 1),
    Shape(name: "door", kind: skRect, width: 1, height: 2),
    Shape(name: "sail", kind: skTriangle, a: 3, b: 4, c: 5)]
  for s in shapes:
    result.add s.name & " " & $s.kind & " " & formatArea(s.area)
  # Reading the wrong field is a FieldDefect:
  try:
    result.add $shapes[0].width
  except FieldDefect:
    result.add "FieldDefect: a circle has no width"

# formatArea was used above before its body: the forward declaration before
# shapeExamples makes that legal (lesson 05).
proc formatArea(x: float): string =
  $(round(x * 100) / 100)

# ---------------------------------------------------------------------------
# An expression tree
# ---------------------------------------------------------------------------
# Several kinds may share a branch (`of ekAdd, ekMul:`). Recursive variants
# use `ref` so a node can contain other nodes.

type
  ExprKind = enum
    ekNum, ekVar, ekNeg, ekAdd, ekMul

  Expr = ref object
    case kind: ExprKind
    of ekNum:
      value: float
    of ekVar:
      name: string
    of ekNeg:
      operand: Expr
    of ekAdd, ekMul:             # both binary operators have two children
      left, right: Expr

# Small constructor procs make trees pleasant to build.
proc num(v: float): Expr = Expr(kind: ekNum, value: v)
proc variable(n: string): Expr = Expr(kind: ekVar, name: n)
proc neg(e: Expr): Expr = Expr(kind: ekNeg, operand: e)
proc `+`(a, b: Expr): Expr = Expr(kind: ekAdd, left: a, right: b)
proc `*`(a, b: Expr): Expr = Expr(kind: ekMul, left: a, right: b)

proc `$`(e: Expr): string =
  case e.kind
  of ekNum: $e.value
  of ekVar: e.name
  of ekNeg: "-" & $e.operand
  of ekAdd: "(" & $e.left & " + " & $e.right & ")"
  of ekMul: "(" & $e.left & " * " & $e.right & ")"

# The evaluator: `x` is the value used for every variable (kept simple; the
# capstone uses a table of variables).
proc eval(e: Expr, x: float): float =
  case e.kind
  of ekNum: e.value
  of ekVar: x
  of ekNeg: -eval(e.operand, x)
  of ekAdd: eval(e.left, x) + eval(e.right, x)
  of ekMul: eval(e.left, x) * eval(e.right, x)

# A tree transformation: constant folding. It returns a new tree where every
# subtree without variables is replaced by its value.
proc fold(e: Expr): Expr =
  case e.kind
  of ekNum, ekVar: e
  of ekNeg:
    let o = fold(e.operand)
    if o.kind == ekNum: num(-o.value) else: neg(o)
  of ekAdd, ekMul:
    let l = fold(e.left)
    let r = fold(e.right)
    if l.kind == ekNum and r.kind == ekNum:
      num(if e.kind == ekAdd: l.value + r.value else: l.value * r.value)
    elif e.kind == ekAdd: l + r
    else: l * r

proc exprExamples(): seq[string] =
  # 2 * x + -(3 + 4)
  let e = num(2) * variable("x") + neg(num(3) + num(4))
  result.add $e
  result.add $eval(e, 10)
  result.add $fold(e)
  result.add $e.kind & " " & $e.left.kind

# ---------------------------------------------------------------------------
# Changing the kind
# ---------------------------------------------------------------------------
# Assigning to the discriminator of an existing value (`s.kind = skRect`) is
# only allowed when it keeps the same branch; switching branches is rejected
# (a compile error, or a FieldDefect at run time when the new kind is only
# known then). To switch, assign a whole new object: the old branch's fields
# are dropped together with the old value.

proc changeKind(): string =
  var s = Shape(kind: skCircle, radius: 2)
  s = Shape(kind: skRect, width: 3, height: 4)
  result = $s.kind & " " & $s.area

proc runExamples() =
  echo "== Shapes =="
  for s in shapeExamples(): echo "  ", s
  echo "\n== Expression trees =="
  for s in exprExamples(): echo "  ", s
  echo "\n== Changing the kind =="
  echo "  ", changeKind()

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc perimeter(s: Shape): float =
  ## TODO: return the perimeter: 2 * PI * radius for a circle,
  ## 2 * (width + height) for a rectangle, a + b + c for a triangle.
  ## Hint: copy the shape of `area`: one `case s.kind` with three branches.
  result = 0.0

proc countNodes(e: Expr): int =
  ## TODO: return the number of nodes in the tree. num(1) has 1 node,
  ## num(1) + num(2) has 3, neg(variable("x")) has 2.
  ## Hint: 1 + the counts of the children; ekAdd and ekMul share a branch.
  result = 0

proc variables(e: Expr): seq[string] =
  ## TODO: return the variable names in the tree, left to right, including
  ## duplicates: variables(variable("x") * num(2) + variable("y")) ==
  ## @["x", "y"].
  ## Hint: recursion; `result.add variables(child)` appends a whole seq.
  result = @[]

when isMainModule:
  runExamples()
  echo ""

  suite "lesson12 examples":
    test "shapes":
      check shapeExamples() == @["coin skCircle 3.14", "door skRect 2.0",
        "sail skTriangle 6.0", "FieldDefect: a circle has no width"]
    test "expressions":
      check exprExamples() == @["((2.0 * x) + -(3.0 + 4.0))", "13.0",
        "((2.0 * x) + -7.0)", "ekAdd ekMul"]
    test "changing the kind":
      check changeKind() == "skRect 12.0"

  suite "lesson12 exercises":
    test "exercise: perimeter":
      when tryExercises:
        check perimeter(Shape(kind: skRect, width: 1, height: 2)) == 6.0
        check perimeter(Shape(kind: skTriangle, a: 3, b: 4, c: 5)) == 12.0
        check abs(perimeter(Shape(kind: skCircle, radius: 1)) - 2 * PI) < 1e-9
      else:
        skip()
    test "exercise: countNodes":
      when tryExercises:
        check countNodes(num(1)) == 1
        check countNodes(num(1) + num(2)) == 3
        check countNodes(neg(variable("x"))) == 2
        check countNodes(num(2) * variable("x") + neg(num(3) + num(4))) == 8
      else:
        skip()
    test "exercise: variables":
      when tryExercises:
        check variables(variable("x") * num(2) + variable("y")) == @["x", "y"]
        check variables(neg(variable("a") + variable("a"))) == @["a", "a"]
        check variables(num(1)).len == 0
      else:
        skip()
