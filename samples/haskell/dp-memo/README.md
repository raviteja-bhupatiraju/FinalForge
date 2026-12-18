# Dynamic Programming with Lazy Arrays

Dynamic programming has a reputation for index gymnastics: fill a table, in the right order,
without off-by-one errors.  Lazy languages offer a nicer way: say what each cell *is*, with
cells referring to other cells, and let evaluation order take care of itself.  Uses `array`
(ships with GHC).

* `src/Dp.hs`: `fibMemo` (a lazy list as a memo table), `editDistance` and `suggest` ("did you
  mean...?"), `lcs` (longest common subsequence, rebuilt by walking the table), `knapsack` (which
  crates go in the truck), `coinWays` and `minCoins`.
* `app/Main.hs`: Harbor Foods flavored demos: fixing typos in product names, loading a truck.
* `test/Spec.hs`: textbook answers (kitten/sitting = 3, 292 ways to change a dollar, ...)
  and invariants (symmetry, capacity, value matches the items).

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `editDistance`: `table` is defined with `array ... [((i,j), cell i j) | ...]`, and `cell i j`
mentions `table`.  A cell is only computed when something demands it, so each is computed once;
that *is* memoization.  Then read `cell` as the recurrence from a textbook.

## Try this

1. Time `fibMemo 5000` and compare with a naive `fib`; then change `memo !! i` to a lazy `Array`.
2. Make `editDistance` return the edit script (a list of steps), by walking the table as `lcs` does.
3. Solve "longest increasing subsequence" with the same technique.
4. Use `Data.Array.ST` or `Data.Map` and compare: the lazy array is shorter, the ST version is
   usually faster (it avoids a thunk per cell).
