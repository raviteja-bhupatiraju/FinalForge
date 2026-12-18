# Expression Evaluator

A calculator in three small pieces, base only:

* `src/Parser.hs`: a parser is a function; `Functor`, `Applicative`, `Monad` and
  `Alternative` instances let you build big parsers by combining small ones.
* `src/Expr.hs`: the expression tree (`Expr`), the grammar as parser combinators,
  and `eval`, which returns `Either String Double` instead of throwing.
* `app/Main.hs`: a read-eval-print loop (`2 * (3 + 4)`, `1 / 0`, `2 +`).

Try it: F9, then type expressions. Change the grammar (add `^`, or unary minus) and
let the type checker show everything you must update.
