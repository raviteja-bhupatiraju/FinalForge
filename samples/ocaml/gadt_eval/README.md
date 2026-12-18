# Typed Expressions with GADTs

A normal expression tree lets you write `1 + true` and only complains when it runs. A **GADT** (generalized
algebraic data type) lets every constructor say what type it produces, so the type checker rejects
nonsense *before the program exists*. And `eval` can return a plain `int` or `bool`, with no
"is this really an int?" checks.

## Run it

F9 builds and runs `bin/main.ml`. `dune test` runs the alcotest suite.

## How to read `lib/typed.ml`

1. `type _ expr` - each line is `Constructor : argument types -> result type`. Compare `Add` and `If`.
2. `eval : type a. a expr -> a` - the answer type follows the tree's type. This is the "wow" moment.
3. `simplify` - a rewriting pass that the compiler proves type-preserving.
4. `untyped`, `ty`, `eq`, `packed` and `check` - how to get from text-shaped data (which could be wrong)
   to a typed tree (which cannot). `Refl` is a proof that two types are equal; matching on it teaches the
   compiler something new. `Pack` hides the type until you look inside.

## Try this

* In `bin/main.ml` change `Int 3` to `Bool true` and watch the error appear in the editor.
* Add `Div` and a `Gt` constructor. The compiler lists every function that now needs a case.
* Add a `Str : string -> string expr` and `Concat`. You need a `TStr` witness in `ty`, too.
* Why can `check` not return `Ok (e : int expr)` directly? (Hint: what type does `1 < 2` have?)
