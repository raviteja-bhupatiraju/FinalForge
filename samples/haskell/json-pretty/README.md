# JSON Pretty Printer

JSON in about 200 lines, no libraries.  One data type says what a JSON document
can be; every function is then "one equation per constructor".  This is the shape
of most Haskell programs: define the data first, and the code writes itself.

* `src/Json.hs`: the `Json` type (six constructors), `render` (compact), `pretty`
  (indented), `depth`, and `query`, which follows a path like
  `[Key "orders", Index 0, Key "customer"]` and answers `Maybe Json`.
* `src/JsonParser.hs`: a parser built by hand from small functions (`Functor`,
  `Applicative`, `Monad`, `Alternative` instances).  `many`, `some` and `<|>` come
  for free once the instances exist.
* `app/Main.hs`: parses a Harbor Foods order document, pretty prints it, asks
  questions of it, and shows three malformed inputs failing with messages.
* `test/Spec.hs`: round trips (`parse (render x) == x`), queries, error cases.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Start with the `data Json` declaration and then `render`: six patterns, six answers.
Next read `query`: `foldl` with `>>=` threads a `Maybe` through the path, so the
first wrong turn turns the whole answer into `Nothing`.  Last, the parser: a
`Parser a` is just a function `String -> Either String (a, String)`.

## Try this

1. Add `render`/`pretty` support for a new constructor and let -Wall show you every
   function that needs a new equation.
2. The error for `[1, 2,` mentions `'{'`, which is misleading: `<|>` reports the error
   of its last alternative.  Make the parser remember the error that got furthest.
3. Write `mapStrings :: (String -> String) -> Json -> Json` that upper-cases every string
   value, and test that `depth` does not change.
4. Add `Key "orders" : Index 0 : ...` helpers such as `path "orders.0.customer"`.
