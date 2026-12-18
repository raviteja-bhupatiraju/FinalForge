# Typed Expressions (GADTs)

GADTs let a data type say, constructor by constructor, what type it produces.  The result
is an expression language where "adding a number to a boolean" is a compile error, and the
evaluator `eval :: Expr a -> a` has no error case at all.  Base only (GHC 9.x).

* `src/Typed.hs`: `Expr a` with `IntE`, `BoolE`, `Add`, `If`, `Pair`, `Fst`...; `eval`, `pretty`,
  `size` and `optimize` (a rewrite that the compiler knows keeps the type).
* `src/Surface.hs`: the realistic half.  Input arrives as a loose tree (`Untyped`), so a
  checker must decide: `check :: Untyped -> Either String Some`, where `Some` is "an `Expr a`
  for some `a`, together with a run-time `Ty a` that names it".  `tyEq` returns `Refl`, a proof that
  convinces GHC that two types are the same in a branch.
* `app/Main.hs`: typed expressions, then six untyped trees, three of which are rejected.
* `test/Spec.hs`: evaluation, optimization, accepted and rejected input.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Start with the `data Expr :: Type -> Type where` block and compare the type of `If`
(both branches must have the same `a`) with what an ordinary data type could say.  Then
read `eval`: every equation returns a different type, and GHC accepts it.  Finally read
`check` for `UIf`, where `case tyEq tt te of Just Refl -> ...` is where the knowledge
"these two types are equal" enters.

## Try this

1. Uncomment (or write) `Add (BoolE True) (IntE 1)` in `app/Main.hs` and read the error.
2. Add `Neg :: Expr Int -> Expr Int` and let -Wall list every function that needs a case.
3. Add a `Div` constructor, and see why `eval :: Expr a -> a` can no longer be total;
   make it `Maybe` or restrict the divisor's type.
4. Add `Fun` and `App` for a small lambda calculus (hard: it needs types for functions
   in `Ty` and an environment).
