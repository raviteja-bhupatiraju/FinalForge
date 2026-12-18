# Tiny Type Checker

How does Haskell know the type of `\f x -> f (f x)` without being told?  This sample is the
algorithm, the one behind ML, OCaml and Haskell: *Hindley-Milner type inference*, in about 100 lines of
logic, plus a parser and an evaluator so that you can type programs and see what happens.  No libraries
beyond `containers`.

* `src/Syntax.hs`: expressions, types, and *type schemes* (`forall a. a -> a`).
* `src/Parser.hs`: a hand-written tokenizer and recursive-descent parser (`\x -> ..`, `let`, `if`, `+ - * ==`, application).
* `src/Infer.hs`: the checker. Fresh variables, `unify` (make two types equal), the occurs check (the reason
  `\x -> x x` is rejected), `generalize` and `instantiate` (let-polymorphism).  The `Infer` monad is
  a hand-written State-plus-Either.
* `src/Eval.hs`: a small evaluator for programs that passed.
* `app/Main.hs`: fourteen examples (or your own as command-line arguments): types, values, and three kinds
  of errors.
* `test/Spec.hs`: known types, errors, evaluation.

## Run it

Press F9 to build and run the examples; pass your own expressions as arguments. Run the tests from the Test Explorer (or `cabal test`).

## How to read it

Read the `infer` function for `EApp` first: infer the function, infer the argument, make a fresh type for the
result, and `unify tf (TFun tx r)`.  That one line is function application.  Then read `unify` (it
is 8 lines) and notice `bind`'s occurs check.  Finally compare the `ELam` and `ELet` equations: lambda
parameters get `Forall []` (monomorphic), `let` names get `generalize` (polymorphic).  That difference
is why `let id = \x -> x in if id true then id 1 else 2` works and `\id -> if id true then id 1 else 2` does not; both are in the examples.

Run it with your own expressions: in the IDE, add them as arguments (`"\\x -> x + 1"`).

## Try this

1. Add pairs: `EPair`, `EFst`, `ESnd` and `TPair`, with unification for pairs.
2. Add lists (`[]`, `::`, and a `TList`) and infer the type of `map` written with `fix`.
3. Make error messages say *where* the problem is by threading the expression through `Mismatch`.
4. Make `let` recursive (bind `x` to a fresh variable before inferring its definition) and drop `fix`.
