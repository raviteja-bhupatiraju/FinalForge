# Monads by Hand: State, Reader, Writer

"Monad" sounds scary and is not. It is a pattern for chaining steps that carry something extra: a changing
value (State), a read-only setting (Reader), or a log (Writer). Two functions define one - `return` and
`bind` - and OCaml's `let*` is `bind` spelled nicely. This sample writes all three from scratch.

## Run it

F9 builds and runs `bin/main.ml`. `dune test` runs the tests, including the three monad laws.

## How to read `lib/monads.ml`

1. `MONAD` - the two-function interface. `Syntax` - a functor that gives *any* monad `let*`, `let+`,
   `and+`, `map_m`, `fold_m` for free.
2. `State` - a function `state -> answer * newState`. Look at `bind`: that is the whole idea.
3. `Reader` - a function `env -> answer`. `Writer` - an answer paired with a log.
4. Then the uses: **labeling a tree** (State replaces threading a counter by hand), an **RPN calculator**
   (the stack is the state), an **invoice** (Reader hands the configuration to every step), and **gcd with
   an explanation** (Writer).

## Try this

* Make `binary` report an error when the stack has fewer than two numbers (hint: put a `result` or `option`
  in the state, or define a `State_result` monad by hand).
* Add `Writer.listen`, or give `Reader` a `local` that changes the currency.
* Write the Maybe monad (`option`) as a `MONAD` module and run `map_m` with it.
* Break the left-identity law on purpose (make `return` also bump the state) and watch `laws` fail.
