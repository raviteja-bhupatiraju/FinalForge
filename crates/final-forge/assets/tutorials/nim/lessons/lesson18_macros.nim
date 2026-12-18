## Lesson 18: Macros and compile-time execution
## ============================================
##
## Nim can run Nim code inside the compiler. That gives two related powers:
##
## 1. Compile-time execution: `const` values, `static:` blocks and
##    `{.compileTime.}` procs run during compilation, in Nim's built-in
##    virtual machine. Lookup tables, parsed configuration, embedded files
##    (`staticRead`) are computed once, at build time.
## 2. Macros: procs that run at compile time, receive the abstract syntax
##    tree (AST) of their arguments as `NimNode` values, and return new AST
##    that replaces the macro call. Unlike templates (lesson 17), a macro
##    can inspect its input and compute arbitrary code: generate procs from
##    a list of names, build a parser from a grammar, implement a DSL.
##
## The tools live in `std/macros`:
##
## * `dumpTree: code` prints the AST of `code` while compiling, and
##   `n.treeRepr` / `n.repr` turn a NimNode into text. Start every macro by
##   looking at the tree of the code you want to generate.
## * `quote do: ...` builds AST from a code template, with `x` in backticks
##   inserting a NimNode.
## * `newCall`, `newLit`, `ident`, `infix`, `newStmtList`, `newProc`...
##   build AST node by node.
##
## Rule of thumb: use a proc if you can, a template if you need syntax
## substitution, and a macro only when you need to compute code.

const tryExercises {.booldefine.} = false

import std/[unittest, macros, strutils]

# ---------------------------------------------------------------------------
# Compile-time execution
# ---------------------------------------------------------------------------

proc primesUpTo(n: int): seq[int] =
  for k in 2..n:
    var isPrime = true
    for d in 2..<k:
      if d * d > k: break
      if k mod d == 0:
        isPrime = false
        break
    if isPrime: result.add k

const SmallPrimes = primesUpTo(30)       # computed by the compiler

# A table of squares built at compile time and stored in the binary.
const Squares = block:
  var a: array[10, int]
  for i in 0..9: a[i] = i * i
  a

# {.compileTime.} procs and variables exist only during compilation.
proc shout(s: string): string {.compileTime.} = s.toUpperAscii & "!"
const Banner = shout("built at compile time")

# staticRead embeds a file's contents (path relative to this source file).
# Here: this very lesson, to count its lines at build time.
const ThisFile = staticRead("lesson18_macros.nim")
const LineCount = ThisFile.countLines

# A static: block runs code during compilation, e.g. sanity checks.
static:
  doAssert SmallPrimes.len == 10, "the prime table is wrong"

# when + defined() selects code at compile time; `-d:verbose` defines it.
# {.strdefine.} / {.intdefine.} constants take values: `-d:greeting=Hi`.
const greeting {.strdefine.} = "Hello"
const verbose = defined(verbose)

proc compileTimeExamples(): seq[string] =
  result.add $SmallPrimes
  result.add $Squares[9]
  result.add Banner
  result.add $(LineCount > 100)
  result.add greeting & " " & $verbose
  result.add $(static(primesUpTo(10).len))   # static(expr) forces CT eval

# ---------------------------------------------------------------------------
# Looking at the AST
# ---------------------------------------------------------------------------
# `dumpTree: echo x + 1` would print, during compilation:
#
#   StmtList
#     Command
#       Ident "echo"
#       Infix
#         Ident "+"
#         Ident "x"
#         IntLit 1
#
# The macro below returns that text as a string literal instead, so we can
# show it at run time. `untyped` means the argument is not checked: it can
# mention names that do not exist.

macro treeOf(code: untyped): string =
  result = newLit(code.treeRepr)

macro codeOf(code: untyped): string =
  result = newLit(code.repr)                 # the AST printed back as code

proc astExamples(): seq[string] =
  result.add treeOf(x + 1)
  result.add codeOf(foo(bar, 2 * baz))

# ---------------------------------------------------------------------------
# quote do: code templates inside macros
# ---------------------------------------------------------------------------
# `show(expr)` returns "expr = value" for any printable expression. The
# macro needs both the source text (from the AST) and the value (by
# evaluating the expression), which a template could not provide as nicely.

macro show(expr: untyped): string =
  let text = expr.repr
  result = quote do:
    `text` & " = " & $(`expr`)

proc quoteExamples(): seq[string] =
  let a = 6
  let b = 7
  result.add show(a * b)
  result.add show(@[a, b].len + 1)

# ---------------------------------------------------------------------------
# Building AST by hand
# ---------------------------------------------------------------------------
# `sumAll(a, b, c)` expands to `a + b + c`. varargs[untyped] receives the
# arguments as a node whose children we iterate.

macro sumAll(args: varargs[untyped]): untyped =
  if args.len == 0:
    return newLit(0)
  result = args[0]
  for i in 1..<args.len:
    result = infix(result, "+", args[i])     # builds the node (result + arg)

# A macro that inspects its argument: refuse anything but a string literal.
macro shoutLit(s: untyped): string =
  if s.kind != nnkStrLit:
    error("shoutLit needs a string literal", s)  # a compile error at s
  result = newLit(s.strVal.toUpperAscii)

proc handBuiltExamples(): seq[string] =
  result.add $sumAll(1, 2, 3, 4)
  result.add $sumAll()
  result.add shoutLit("quiet")
  result.add $compiles(shoutLit(42))

# ---------------------------------------------------------------------------
# A macro that generates procs
# ---------------------------------------------------------------------------
# `genAccessors(Config, host, port)` creates procs `getHost` and `getPort`.
# The generated code is ordinary Nim: you could have typed it yourself.

type Config = object
  host: string
  port: int

macro genAccessors(T: typedesc, fields: varargs[untyped]): untyped =
  result = newStmtList()
  for f in fields:
    let name = ident("get" & f.strVal.capitalizeAscii)
    result.add quote do:
      proc `name`(c: `T`): auto = c.`f`

genAccessors(Config, host, port)

# The same idea with an enum: generate a proc for every value of a list.
macro genChecks(names: varargs[untyped]): untyped =
  result = newStmtList()
  for n in names:
    let procName = ident("is" & n.strVal.capitalizeAscii)
    let text = newLit(n.strVal)
    result.add quote do:
      proc `procName`(s: string): bool = s == `text`

genChecks(yes, no)

proc generatedExamples(): seq[string] =
  let c = Config(host: "localhost", port: 8080)
  result.add c.getHost & ":" & $c.getPort
  result.add $isYes("yes") & " " & $isNo("yes")

# ---------------------------------------------------------------------------
# Pragma macros
# ---------------------------------------------------------------------------
# A macro can be used as a pragma: `proc f() {.traced.}` passes the whole
# proc definition to `traced`, which returns a modified one. Here we insert
# a line at the start of the body that records each call.

var traceLog: seq[string]

macro traced(p: untyped): untyped =
  result = p
  let name = newLit(p.name.repr)
  let body = p.body
  result.body = quote do:
    traceLog.add "enter " & `name`
    `body`

proc addOne(x: int): int {.traced.} = x + 1
proc greet(who: string): string {.traced.} = "hi " & who

proc pragmaExamples(): seq[string] =
  traceLog.setLen 0
  result.add $addOne(1) & " " & greet("Nim")
  result.add $traceLog

proc runExamples() =
  echo "== Compile-time execution =="
  for s in compileTimeExamples(): echo "  ", s
  echo "\n== The AST =="
  for s in astExamples(): echo s.indent(2)
  echo "\n== quote do =="
  for s in quoteExamples(): echo "  ", s
  echo "\n== Building AST by hand =="
  for s in handBuiltExamples(): echo "  ", s
  echo "\n== Generated procs =="
  for s in generatedExamples(): echo "  ", s
  echo "\n== Pragma macros =="
  for s in pragmaExamples(): echo "  ", s

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

macro countArgs(args: varargs[untyped]): int =
  ## TODO: return (as an int literal) the number of arguments:
  ## countArgs(a, b, c) == 3, countArgs() == 0. The arguments are never
  ## evaluated, so they may be undeclared names.
  ## Hint: `newLit(args.len)`.
  result = newLit(-1)

macro product(args: varargs[untyped]): untyped =
  ## TODO: like `sumAll`, but multiply: product(2, 3, 4) == 24, and
  ## product() == 1.
  ## Hint: copy sumAll; use "*" and start from newLit(1) when empty.
  result = newLit(0)

macro repeatCode(n: static int, body: untyped): untyped =
  ## TODO: expand to `n` copies of body, one after another.
  ## Hint: `result = newStmtList()` and `result.add body.copyNimTree` n times.
  result = newStmtList()

proc primesBelow50(): seq[int] =
  ## TODO: change this proc to return the primes below 50 (`primesUpTo` does
  ## the work). The test checks the constant PrimesBelow50 below, which the
  ## compiler computes by running this proc.
  result = @[]

const PrimesBelow50 = primesBelow50()

when isMainModule:
  runExamples()
  echo ""

  suite "lesson18 examples":
    test "compile-time execution":
      check compileTimeExamples() == @["@[2, 3, 5, 7, 11, 13, 17, 19, 23, 29]",
        "81", "BUILT AT COMPILE TIME!", "true", "Hello false", "4"]
    test "AST":
      let a = astExamples()
      check a[0] == "Infix\n  Ident \"+\"\n  Ident \"x\"\n  IntLit 1"
      check a[1] == "foo(bar, 2 * baz)"
    test "quote do":
      check quoteExamples() == @["a * b = 42", "@[a, b].len + 1 = 3"]
    test "hand-built AST":
      check handBuiltExamples() == @["10", "0", "QUIET", "false"]
    test "generated procs":
      check generatedExamples() == @["localhost:8080", "true false"]
    test "pragma macros":
      check pragmaExamples() == @["2 hi Nim", "@[\"enter addOne\", \"enter greet\"]"]

  suite "lesson18 exercises":
    test "exercise: countArgs":
      when tryExercises:
        check countArgs(a, b, c) == 3
        check countArgs() == 0
      else:
        skip()
    test "exercise: product":
      when tryExercises:
        check product(2, 3, 4) == 24
        check product() == 1
        check product(1.5, 2.0) == 3.0
      else:
        skip()
    test "exercise: repeatCode":
      when tryExercises:
        var s = ""
        repeatCode(3):
          s.add "ha"
        check s == "hahaha"
      else:
        skip()
    test "exercise: PrimesBelow50":
      when tryExercises:
        check PrimesBelow50.len == 15
        check PrimesBelow50[^1] == 47
      else:
        skip()
