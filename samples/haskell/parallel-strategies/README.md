# Parallel Strategies

The pure functional promise pays off here: code that has no side effects can be evaluated in
any order, so making it parallel is a *performance* decision that never changes the *result*.
Needs `parallel`, `deepseq` and `async` (cabal downloads them the first time).

* `src/Work.hs`: slow pure functions (`countPrimesTo`, `collatzLength`, `primesPerBlock`) and their
  parallel twins: `longestCollatzPar` differs from `longestCollatz` by `` `using` parListChunk 2000 rdeepseq``,
  and `primesPerBlockPar` replaces `map` with `parMap rseq`.  `wordLengthsPar` shows a strategy for
  nested data (`parList rdeepseq`).
* `app/Main.hs`: times sequential against parallel (the program is built with `-threaded -N`,
  so it uses all your cores), then `concurrently` and `race` from `async` for I/O.
* `test/Spec.hs` (hspec): every parallel function gives exactly the sequential answer.

## Run it

Press F9 to build and run; the program uses all your cores. Run the tests from the Test Explorer (or `cabal test`).

## How to read it

Read `longestCollatz` and `longestCollatzPar` side by side: the algorithm is identical.
Run the program, compare the timings (the speed-up is about the number of cores, minus overhead),
then run it with `+RTS -N1` and with `+RTS -s` (add `-rtsopts` already set) to see how many sparks were
created, converted or "fizzled".

## Try this

1. Change the chunk size 2000 to 1 and to 400000. Which is faster, and why?
2. Replace `rdeepseq` by `rseq` in `longestCollatzPar` and watch the speed-up vanish: `rseq` forces a
   pair only to its first constructor, so the slow `collatzLength n` inside is never run in the spark.
3. Write `parSumTree` for a tree type using `parTraversable`, or `rparWith`.
4. Use `mapConcurrently` from `async` for ten `threadDelay`-based fake downloads, and add a
   timeout with `System.Timeout`.
