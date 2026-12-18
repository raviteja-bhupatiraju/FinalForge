# Functions, Folds and Lazy Streams

The ideas that make functional programming feel different, in one file you can read top to bottom:

1. **Currying and partial application** - `add 5` is a function. Pipelines (`|>`) and composition (`>>`) follow.
2. **Folds** - one loop, many functions. `map`, `filter` and `rev` re-built from `fold_left`/`fold_right`,
   then a real use: Harbor Foods revenue per product.
3. **Lazy streams** - `Seq` holds infinite sequences (all the primes, all the Fibonacci numbers) and only
   computes what you take.
4. **Memoization** - a function that adds a cache to another function, including the "open recursion" trick
   for recursive ones.

## Run it

F9 builds and runs `bin/main.ml`. `dune test` runs the alcotest suite.

## How to read it

Top to bottom: `lib/fp.ml` is organized in four numbered sections, each a few small definitions with the reason in the comment. Then `bin/main.ml` uses them, and `test/test_fp.ml` pins down the behavior.

## Things to notice

* `fib_slow 25` makes about 250,000 calls; `fib_fast 25` makes 26. Same code, one cache.
* `longest_collatz 10_000` searches ten thousand sequences, but never builds a list of them.
* `primes` is infinite and has a type like any other value: `int Seq.t`.

## Try this

* Write `take_while_prime_below : int -> int list` with `Seq.take_while`.
* Add `Seq.scan` to show running revenue totals through the day.
* Memoize the Collatz length so the search reuses earlier answers.
* Rewrite `length` with `fold_right`. Which is better for a million elements, and why?
