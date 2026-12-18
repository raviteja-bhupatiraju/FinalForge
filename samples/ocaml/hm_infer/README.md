# Type Inference: Hindley-Milner

You can write `fun f -> fun x -> f (f x)` in OCaml without a single type, and the compiler answers
`('a -> 'a) -> 'a -> 'a`. This sample is that algorithm, small enough to read: a tiny functional language
(`fun`, `let`, `let rec`, `if`, integers, booleans, lists) with a parser, a type inferencer and an interpreter.

## Run it

F9 builds and runs `bin/main.ml`: a dozen programs with their inferred types, results, or errors.
`dune test` runs the alcotest suite.

## How to read it (lib/)

1. `syntax.ml` - the expression type and a recursive-descent parser. Skim it.
2. `infer.ml` - the point of the sample. Read in this order: the `ty` type, `show_ty`, `apply` and `compose`
   (substitutions), `unify`, `generalize`/`instantiate`, then `infer`, one case per construct.
3. `eval.ml` - an interpreter. `let rec` uses a *lazy* environment entry that refers to itself.
4. `toplevel.ml` - type check first, then run.

## Ideas to hold on to

* **Unification**: "make these two types equal by choosing values for variables".
* **Occurs check**: why `fun x -> x x` has no type.
* **Let-polymorphism**: `let id = fun x -> x` may be used at int and bool; `(fun id -> ...) (fun x -> x)` may not.
  The test `polymorphism` shows both. Only `let` generalizes.

## Try this

* Add a `pair` type (`TApp ("pair", [a; b])`) with `fst` and `snd` in `initial_env`.
* Add a `string` type, a string literal and `^`.
* Make the error message say *which* expression failed (track a position in the AST).
* Read the `Let_rec` case. Why does it unify BEFORE generalizing?
