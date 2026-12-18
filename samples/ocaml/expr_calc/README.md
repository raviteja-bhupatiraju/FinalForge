# Expression Calculator

Text becomes tokens, tokens become a tree, the tree becomes a number: three small functions over
variants (`lib/calc.ml`), a driver (`bin/main.ml`) and tests (`test/test_calc.ml`).

* F9 builds and runs the driver with a few expressions; `dune exec bin/main.exe -- "2 * (3 + 4)"` takes one.
* `dune test` (or the Test Explorer) runs the tests.

What to look at: the `expr` type and `eval`, where pattern matching follows the shape of the data;
`parse_expr` and its mutually recursive helpers, which are the grammar written as functions;
`eval` returning `result` so that "division by zero" is a value, not a crash.

Try this: add a `^` (power) operator. The compiler's warnings will show you every place to change.
