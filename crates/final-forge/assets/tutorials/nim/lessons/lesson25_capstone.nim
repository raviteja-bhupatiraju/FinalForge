## Lesson 25: Capstone: a tiny expression language
## ===============================================
##
## Time to combine what the tour has covered into one small but complete
## program: an interpreter for a calculator language with variables and
## functions:
##
##   > r = 2
##   > area = pi * r ^ 2
##   > max(area, 10) / 2
##
## The classic pipeline has three stages, each a section below:
##
## 1. The LEXER (tokenizer) turns the source text into a seq of tokens:
##    numbers, names, operators, parentheses. (strings and chars, lesson 08;
##    enums, lesson 06; objects, lesson 09)
## 2. The PARSER turns tokens into a syntax tree of `Node` objects, an
##    object variant (lesson 12), using *recursive descent*: one proc per
##    precedence level, each calling the next tighter one.
## 3. The EVALUATOR walks the tree and computes a value, looking variables
##    up in an environment (a `Table`, std/tables) and calling built-in
##    functions stored as procs (lesson 10).
##
## Errors are exceptions (lesson 14) in a small hierarchy, so a caller can
## catch all language errors as `CalcError` or a specific stage's error.
## Everything is tested with unittest (lesson 24).
##
## Grammar (lowest precedence first; `^` is right associative):
##
##   statement := NAME "=" expr | expr
##   expr      := term (("+" | "-") term)*
##   term      := power (("*" | "/" | "%") power)*
##   power     := unary ("^" power)?
##   unary     := "-" unary | primary
##   primary   := NUMBER | NAME | NAME "(" [expr ("," expr)*] ")" | "(" expr ")"
##
## Note how `-2 ^ 2` parses: power := unary ("^" power), so the unary minus
## binds tighter than `^` here and the value is 4. (Python and maths give
## -4; real languages make different choices. Changing it is a nice
## experiment once you have read the parser.)

const tryExercises {.booldefine.} = false

import std/[unittest, strutils, tables, math, strformat]

# ---------------------------------------------------------------------------
# Errors
# ---------------------------------------------------------------------------

type
  CalcError = object of CatchableError   # any error of the language
    pos: int                             # position in the source, or -1
  LexError = object of CalcError
  ParseError = object of CalcError
  EvalError = object of CalcError

proc calcError[T: CalcError](_: typedesc[T], msg: string, pos = -1): ref T =
  ## Creates an exception of type T with a position. Generic over the
  ## exception type via typedesc (lesson 11).
  result = newException(T, msg)
  result.pos = pos

# ---------------------------------------------------------------------------
# 1. Lexer
# ---------------------------------------------------------------------------

type
  TokenKind = enum
    tkNum, tkName, tkOp, tkLParen, tkRParen, tkComma, tkAssign, tkEnd

  Token = object
    kind: TokenKind
    text: string       # the source text of the token
    value: float       # for tkNum
    pos: int           # index of the first character

const OperatorChars = {'+', '-', '*', '/', '%', '^'}

# Named `lex`, not `tokenize`: strutils already has an ITERATOR called
# tokenize, and in a `for` loop Nim prefers an iterator over a proc of the
# same name. `for tok in tokenize(src)` would then call the strutils
# iterator and fail with a puzzling "undeclared field: 'kind'" error.
proc lex(src: string): seq[Token] =
  var i = 0
  while i < src.len:
    let c = src[i]
    case c
    of ' ', '\t':
      inc i
    of '0'..'9', '.':
      let start = i
      while i < src.len and src[i] in {'0'..'9', '.'}: inc i
      let text = src[start ..< i]
      try:
        result.add Token(kind: tkNum, text: text, value: parseFloat(text),
                         pos: start)
      except ValueError:
        raise calcError(LexError, "bad number '" & text & "'", start)
    of 'a'..'z', 'A'..'Z', '_':
      let start = i
      while i < src.len and src[i] in IdentChars: inc i   # strutils set
      result.add Token(kind: tkName, text: src[start ..< i], pos: start)
    of '(':
      result.add Token(kind: tkLParen, text: "(", pos: i); inc i
    of ')':
      result.add Token(kind: tkRParen, text: ")", pos: i); inc i
    of ',':
      result.add Token(kind: tkComma, text: ",", pos: i); inc i
    of '=':
      result.add Token(kind: tkAssign, text: "=", pos: i); inc i
    else:
      if c in OperatorChars:
        result.add Token(kind: tkOp, text: $c, pos: i)
        inc i
      else:
        raise calcError(LexError, "unexpected character '" & c & "'", i)
  result.add Token(kind: tkEnd, text: "end of input", pos: src.len)

# ---------------------------------------------------------------------------
# 2. Syntax tree and parser
# ---------------------------------------------------------------------------

type
  NodeKind = enum
    nkNum, nkVar, nkNeg, nkBinary, nkCall, nkAssign

  Node = ref object
    case kind: NodeKind
    of nkNum:
      value: float
    of nkVar:
      name: string
    of nkNeg:
      operand: Node
    of nkBinary:
      op: char
      left, right: Node
    of nkCall:
      fn: string
      args: seq[Node]
    of nkAssign:
      target: string
      expr: Node

proc fmtNum(x: float): string =
  ## Prints 3.0 as "3" and 2.5 as "2.5".
  if x == floor(x) and abs(x) < 1e15: $int(x) else: $x

proc `$`(n: Node): string =
  ## Fully parenthesised form, handy for checking how something parsed.
  case n.kind
  of nkNum: fmtNum(n.value)
  of nkVar: n.name
  of nkNeg: "(-" & $n.operand & ")"
  of nkBinary: "(" & $n.left & " " & n.op & " " & $n.right & ")"
  of nkCall:
    var parts: seq[string]
    for a in n.args: parts.add $a
    n.fn & "(" & parts.join(", ") & ")"
  of nkAssign: n.target & " = " & $n.expr

type
  Parser = object
    tokens: seq[Token]
    pos: int

proc peek(p: Parser): Token = p.tokens[p.pos]

proc advance(p: var Parser): Token =
  result = p.tokens[p.pos]
  if result.kind != tkEnd: inc p.pos

proc expect(p: var Parser, kind: TokenKind, what: string): Token =
  if p.peek.kind != kind:
    raise calcError(ParseError,
      "expected " & what & " but found '" & p.peek.text & "'", p.peek.pos)
  p.advance()

proc isOp(t: Token, ops: set[char]): bool =
  t.kind == tkOp and t.text[0] in ops

proc parseExpr(p: var Parser): Node     # forward declaration: recursion

proc parsePrimary(p: var Parser): Node =
  let t = p.advance()
  case t.kind
  of tkNum:
    Node(kind: nkNum, value: t.value)
  of tkName:
    if p.peek.kind == tkLParen:          # a function call
      discard p.advance()
      var args: seq[Node]
      if p.peek.kind != tkRParen:
        args.add p.parseExpr()
        while p.peek.kind == tkComma:
          discard p.advance()
          args.add p.parseExpr()
      discard p.expect(tkRParen, "')'")
      Node(kind: nkCall, fn: t.text, args: args)
    else:
      Node(kind: nkVar, name: t.text)
  of tkLParen:
    let inner = p.parseExpr()
    discard p.expect(tkRParen, "')'")
    inner
  else:
    raise calcError(ParseError, "unexpected '" & t.text & "'", t.pos)

proc parseUnary(p: var Parser): Node =
  if p.peek.isOp({'-'}):
    discard p.advance()
    Node(kind: nkNeg, operand: p.parseUnary())
  else:
    p.parsePrimary()

proc parsePower(p: var Parser): Node =
  result = p.parseUnary()
  if p.peek.isOp({'^'}):
    discard p.advance()
    result = Node(kind: nkBinary, op: '^', left: result, right: p.parsePower())

proc parseTerm(p: var Parser): Node =
  result = p.parsePower()
  while p.peek.isOp({'*', '/', '%'}):
    let op = p.advance().text[0]
    result = Node(kind: nkBinary, op: op, left: result, right: p.parsePower())

proc parseExpr(p: var Parser): Node =
  result = p.parseTerm()
  while p.peek.isOp({'+', '-'}):
    let op = p.advance().text[0]
    result = Node(kind: nkBinary, op: op, left: result, right: p.parseTerm())

proc parseStatement(p: var Parser): Node =
  # Assignment needs two tokens of lookahead: NAME followed by "=".
  if p.peek.kind == tkName and p.tokens[p.pos + 1].kind == tkAssign:
    let name = p.advance().text
    discard p.advance()
    result = Node(kind: nkAssign, target: name, expr: p.parseExpr())
  else:
    result = p.parseExpr()
  if p.peek.kind != tkEnd:
    raise calcError(ParseError, "unexpected '" & p.peek.text & "'", p.peek.pos)

proc parse(src: string): Node =
  var p = Parser(tokens: lex(src))
  p.parseStatement()

# ---------------------------------------------------------------------------
# 3. Evaluator
# ---------------------------------------------------------------------------

type
  Builtin = proc (args: seq[float]): float {.nimcall.}
  Env = object
    vars: Table[string, float]

proc checkArity(name: string, args: seq[float], n: int) =
  if args.len != n:
    raise calcError(EvalError,
      name & " expects " & $n & " argument(s), got " & $args.len)

proc biSqrt(args: seq[float]): float =
  checkArity("sqrt", args, 1)
  if args[0] < 0: raise calcError(EvalError, "sqrt of a negative number")
  sqrt(args[0])

proc biAbs(args: seq[float]): float =
  checkArity("abs", args, 1)
  abs(args[0])

proc biMax(args: seq[float]): float =
  if args.len == 0: raise calcError(EvalError, "max needs arguments")
  max(args)                              # std/math max of an openArray

proc biMin(args: seq[float]): float =
  if args.len == 0: raise calcError(EvalError, "min needs arguments")
  min(args)

const Builtins = {"sqrt": Builtin(biSqrt), "abs": Builtin(biAbs),
                  "max": Builtin(biMax), "min": Builtin(biMin)}.toTable

proc newEnv(): Env =
  result.vars = {"pi": PI, "e": E}.toTable

proc eval(n: Node, env: var Env): float =
  case n.kind
  of nkNum: n.value
  of nkVar:
    if n.name notin env.vars:
      raise calcError(EvalError, "unknown variable '" & n.name & "'")
    env.vars[n.name]
  of nkNeg: -eval(n.operand, env)
  of nkBinary:
    let a = eval(n.left, env)
    let b = eval(n.right, env)
    case n.op
    of '+': a + b
    of '-': a - b
    of '*': a * b
    of '/':
      if b == 0: raise calcError(EvalError, "division by zero")
      a / b
    of '%':
      if b == 0: raise calcError(EvalError, "division by zero")
      floorMod(a, b)
    of '^': pow(a, b)
    else: raise calcError(EvalError, "unknown operator " & n.op)
  of nkCall:
    if n.fn notin Builtins:
      raise calcError(EvalError, "unknown function '" & n.fn & "'")
    var args: seq[float]
    for a in n.args: args.add eval(a, env)
    Builtins[n.fn](args)
  of nkAssign:
    let v = eval(n.expr, env)
    env.vars[n.target] = v
    v

proc run(src: string, env: var Env): float =
  ## Lex, parse and evaluate one statement.
  eval(parse(src), env)

proc session(lines: openArray[string]): seq[string] =
  ## Runs lines like an interactive session would, collecting the output.
  ## Errors are reported and the session continues.
  var env = newEnv()
  for line in lines:
    try:
      result.add &"> {line}  =>  {fmtNum(run(line, env))}"
    except CalcError as e:
      let where = if e.pos >= 0: &" at column {e.pos + 1}" else: ""
      result.add &"> {line}  =>  {e.name}{where}: {e.msg}"

proc runExamples() =
  echo "== Tokens =="
  for tok in lex("area = pi * r^2"):
    echo "  ", alignLeft($tok.kind, 9), " ", tok.text
  echo "\n== Parse trees =="
  for src in ["1 + 2 * 3", "(1 + 2) * 3", "2 ^ 3 ^ 2", "-x + max(1, y, 3)",
              "z = 10 % 4"]:
    echo &"  {src:<20} {parse(src)}"
  echo "\n== A session =="
  for line in session(["r = 2", "area = pi * r ^ 2", "max(area, 10) / 2",
                       "sqrt(16) + abs(-3)", "1 / 0", "foo + 1", "2 * (3 + 4",
                       "3 $ 4", "sqrt(1, 2)", "17 % 5"]):
    echo "  ", line

# ---------------------------------------------------------------------------
# Exercises
# ---------------------------------------------------------------------------

proc toRpn(n: Node): string =
  ## TODO: return the tree in Reverse Polish Notation, tokens separated by
  ## single spaces: "1 + 2 * 3" -> "1 2 3 * +", "-x" -> "x neg",
  ## "max(1, 2)" -> "1 2 max/2" (name/argument count),
  ## "y = 1 + 2" -> "1 2 + y =". Print numbers with fmtNum.
  ## Hint: recursion with one branch per NodeKind; children first, then the
  ## operator.
  result = ""

proc freeVars(n: Node): seq[string] =
  ## TODO: return the names of the variables READ by the expression, each
  ## once, in order of first appearance: "a * b + a" -> @["a", "b"].
  ## Assignment targets are not reads: "y = x" -> @["x"].
  ## Hint: a recursive helper that appends nkVar names when not already in
  ## the seq (`notin` works on seqs).
  result = @[]

proc runProgram(src: string): float =
  ## TODO: run several statements separated by ';' in one fresh environment
  ## and return the value of the last one: "a = 2; b = a * 5; b + 1" == 11.
  ## Skip empty statements ("1;;2;" == 2). Return 0.0 if there are none.
  ## Errors propagate as CalcError.
  ## Hint: newEnv(), split(';'), strip each part, call run(part, env).
  result = -1.0

when isMainModule:
  runExamples()
  echo ""

  proc value(src: string): float =
    var env = newEnv()
    run(src, env)

  suite "lesson25 lexer":
    test "token kinds":
      var kinds: seq[TokenKind]
      for t in lex("x = max(1.5, y) ^ 2"): kinds.add t.kind
      check kinds == @[tkName, tkAssign, tkName, tkLParen, tkNum, tkComma,
                       tkName, tkRParen, tkOp, tkNum, tkEnd]
    test "numbers and positions":
      let ts = lex("  12.5+x")
      check ts[0].value == 12.5
      check ts[0].pos == 2
      check ts[2].text == "x"
    test "lexer errors":
      expect LexError:
        discard lex("3 $ 4")
      expect LexError:
        discard lex("1.2.3")

  suite "lesson25 parser":
    test "precedence and associativity":
      check $parse("1 + 2 * 3") == "(1 + (2 * 3))"
      check $parse("(1 + 2) * 3") == "((1 + 2) * 3)"
      check $parse("1 - 2 - 3") == "((1 - 2) - 3)"
      check $parse("2 ^ 3 ^ 2") == "(2 ^ (3 ^ 2))"
      check $parse("-2 ^ 2") == "((-2) ^ 2)"
    test "calls and assignment":
      check $parse("max(1, x + 1)") == "max(1, (x + 1))"
      check $parse("f()") == "f()"
      check $parse("y = 2 * x") == "y = (2 * x)"
    test "parse errors":
      expect ParseError:
        discard parse("2 * (3 + 4")
      expect ParseError:
        discard parse("1 2")
      expect ParseError:
        discard parse("* 3")
      try:
        discard parse("1 + )")
        fail()
      except ParseError as e:
        check e.pos == 4

  suite "lesson25 evaluator":
    test "arithmetic":
      check value("1 + 2 * 3") == 7
      check value("2 ^ 3 ^ 2") == 512
      check value("17 % 5") == 2
      check value("-7 % 3") == 2              # floorMod: result has b's sign
      check value("10 / 4") == 2.5
    test "variables and functions":
      var env = newEnv()
      check run("r = 3", env) == 3
      check abs(run("pi * r ^ 2", env) - 28.274333882308138) < 1e-9
      check run("max(r, 10, 2) + min(4, r)", env) == 13
      check run("sqrt(16) + abs(-2)", env) == 6
    test "evaluation errors":
      expect EvalError:
        discard value("1 / 0")
      expect EvalError:
        discard value("nope + 1")
      expect EvalError:
        discard value("frobnicate(1)")
      expect EvalError:
        discard value("sqrt(1, 2)")
    test "all errors are CalcErrors":
      for bad in ["3 $ 4", "(1", "1 / 0"]:
        expect CalcError:
          discard value(bad)
    test "session":
      let s = session(["a = 4", "a * 2", "b"])
      check s[0] == "> a = 4  =>  4"
      check s[1] == "> a * 2  =>  8"
      check s[2] == "> b  =>  EvalError: unknown variable 'b'"

  suite "lesson25 exercises":
    test "exercise: toRpn":
      when tryExercises:
        check toRpn(parse("1 + 2 * 3")) == "1 2 3 * +"
        check toRpn(parse("(1 + 2) * 3")) == "1 2 + 3 *"
        check toRpn(parse("-x")) == "x neg"
        check toRpn(parse("max(1, 2)")) == "1 2 max/2"
        check toRpn(parse("y = 1 + 2")) == "1 2 + y ="
        check toRpn(parse("2.5 ^ n")) == "2.5 n ^"
      else:
        skip()
    test "exercise: freeVars":
      when tryExercises:
        check freeVars(parse("a * b + a")) == @["a", "b"]
        check freeVars(parse("y = x")) == @["x"]
        check freeVars(parse("max(p, -q, 1)")) == @["p", "q"]
        check freeVars(parse("42")).len == 0
      else:
        skip()
    test "exercise: runProgram":
      when tryExercises:
        check runProgram("a = 2; b = a * 5; b + 1") == 11
        check runProgram("1;;2;") == 2
        check runProgram("") == 0
        expect EvalError:
          discard runProgram("x = 1; y + 1")
      else:
        skip()
