# Parser Combinators: a Tiny Lisp

How does a parser work? Here it is in about 100 lines. A *parser* is a function from text and position to
"a value and the new position, or an error". *Combinators* are small functions that glue parsers together:
`many`, `<|>` ("or"), `between`, `chainl1`. A grammar becomes ordinary OCaml code. Then the same library
reads a Lisp, and `minilisp.ml` evaluates it with closures and recursion.

## Run it

F9 builds and runs `bin/main.ml`: a small Lisp program (factorial, Fibonacci, `map`, closures), then a few
deliberate mistakes with their error messages. `dune test` runs the alcotest suite.

## How to read it

1. `lib/parser.ml`, top to bottom: `return`, `bind` (spelled `let*`), `map` (`let+`), `<|>`, `satisfy`,
   `many`, `chainl1`, then tokens (`lexeme`, `integer`) and `run`, which turns an offset into "line 3, column 7".
2. `lib/minilisp.ml`, the **reader** (`atom`, `sexp`, `list`) is 15 lines because Lisp syntax is trivial.
3. The **evaluator** (`eval`, `apply`) is a `match` over the shapes of Lisp code. Notice how a
   `Closure` carries the scope it was created in; that is all a closure is.
4. `test/test_minilisp.ml` defines an arithmetic grammar with correct precedence in four lines, using only the library.

## Try this

* Add `quote` / the `'x` shorthand to the reader.
* Add `cond`, or strings (a `string_lit` parser plus a `Str` value).
* `many` stops quietly at the first failure; make `many1` produce a better message.
* Make comments `#| ... |#`. Only `blank` has to change.
