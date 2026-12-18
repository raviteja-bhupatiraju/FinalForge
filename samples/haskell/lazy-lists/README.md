# Lazy Lists

Most languages compute everything you write.  Haskell computes what you use.  That turns
infinite lists, self-referential definitions and "define it, don't loop for it" into
everyday tools.  Uses `containers` (shipped with GHC).

* `src/Streams.hs`: the primes defined with the primes, Fibonacci defined with itself
  (`zipWith (+) fibs (tail fibs)`), Hamming numbers, Pascal's triangle, Collatz and look-and-say.
* `src/Knot.hs`: "tying the knot".  `repMin` replaces every leaf with the minimum leaf in a
  single pass; `evalSheet` evaluates a spreadsheet by letting a `Map` refer to itself, so
  formulas can be listed in any order.
* `app/Main.hs`: prints a taste of each.
* `test/Spec.hs`: known values, and one check that only passes because of laziness.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `fibs` and say it aloud: "0, then 1, then the pairwise sums of fibs and the tail of
fibs".  Evaluate the first four items by hand; you will see the list feeding itself.
Then `repMin`: ask why `Leaf m` is allowed to mention `m` before `m` is known.

Evaluate expressions in GHCi (`cabal repl`): `take 5 (drop 100 primes)`.

## Try this

1. Define `perfectSquares` with `map` and `[1 ..]`, then the squares that are also triangular.
2. Make `evalSheet` report a cycle instead of `<<loop>>`: track which cells are being
   evaluated (hint: pass a path of visited names through `eval`).
3. Write `sieve :: [Int] -> [Int]` the classic way (`sieve (p:xs) = p : sieve [x | x <- xs, x `mod` p /= 0]`)
   and compare its speed with `primes` for the 2000th prime.
4. Make `lookAndSay` give the length of each term and spot the growth rate (about 1.30 per step).
