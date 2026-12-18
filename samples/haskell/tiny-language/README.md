# Tiny Language, Two Parsers

A small language with variables, arithmetic and `print`, parsed twice, so you can compare
writing a parser from scratch with using the library everyone uses.  Needs `megaparsec`
and `parser-combinators` (cabal downloads them the first time) and `hspec` for tests.

```
# Harbor Foods weekly order
trout  = 3 * 18.5
subtotal = trout + 48; tax = subtotal * 0.08
print subtotal + tax
print 2 ^ 3 ^ 2
```

* `src/Lang.hs`: the syntax tree (`Expr`, `Stmt`) and an interpreter (`run`); errors are `Either`.
* `src/HandParser.hs`: about 60 lines of parsing from nothing: `Functor`/`Applicative`/`Monad`/
  `Alternative` instances, then a grammar in the order of precedence (`expr`, `term`, `power`...).
* `src/MegaParser.hs`: the same grammar with megaparsec.  The precedence ladder becomes a table
  (`makeExprParser`), lexing helpers come with the library, and errors carry line and column.
* `app/Main.hs`: parses a script with both, proves the trees are equal, runs it, and shows the
  error messages for a script with a mistake: compare them.
* `test/Spec.hs` (hspec): both parsers agree on good programs and reject bad ones; precedence;
  interpreter errors.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `HandParser.hs` from the bottom: `parseProgram` uses `program`, which uses `statement`,
which uses `expr`.  Then open `MegaParser.hs` next to it: the `expr` table says in four rows what
`expr`/`term`/`power`/`unary` say in a page.  Finally run the program and read the two error
messages for the broken script.

## Try this

1. Add the operator `%` (remainder) to both parsers and to `Lang`.  Which file needs the
   fewest changed lines?
2. The hand-made error is vague: `many` backtracks, so it points at the start of the
   statement. Track the position in the `Parser` state, and keep the error that got furthest.
3. Add `if` expressions: `print if x then 1 else 2`, parsed with a keyword.  Megaparsec makes
   keywords easier with `try` and `notFollowedBy`.
4. Make `-2 ^ 2` come out as `-4` in the hand-made parser and check that the test's
   "both agree" still holds.
