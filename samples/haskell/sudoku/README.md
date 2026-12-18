# Sudoku Solver

A sudoku solver is a famous exercise because backtracking search is usually messy: an explicit
stack, undo steps, flags.  In Haskell the *list monad* gives you the whole thing: a function
returns a list of all possible results, choosing is a `<-` over candidates, and failure is the
empty list.  No libraries beyond `containers`.

* `src/Sudoku.hs`: `parse` / `render`; `peerTable` (the 20 cells that share a row, column or box
  with each cell, built once as an array); `candidates`; `solutions` (the search); `solve`.
* `app/Main.hs`: four puzzles: easy, a famously hard one, one with too few clues (many solutions) and a
  contradictory one.  It also checks uniqueness with `take 2 (solutions g)`.
* `test/Spec.hs`: parsing, candidates, solutions are complete and keep the clues, uniqueness.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `solutions` slowly. The list comprehension `[solved | d <- cs, solved <- solutions (...)]`
means "for each candidate digit, for each solution of the grid with that digit placed".  The
recursion bottoms out when no cells are empty (`[g]`: one solution, this grid).  A cell with no candidates
makes `cs` empty and the whole branch vanishes: that is backtracking.

The line picking the cell with the fewest candidates (`minimumBy (comparing (length . snd))`) is the
whole optimization.  Replace it with `head empties` and time the hard puzzle.

## Try this

1. Make `solutions` choose the first empty cell instead, and time the hard puzzle (`cabal run`).
2. Count the nodes visited by threading a counter, or use `Debug.Trace` on `solutions`.
3. Write `hint :: Grid -> Maybe (Int, Int)` that finds a cell with exactly one candidate.
4. Generate a puzzle: start from a solved grid, remove cells one at a time, and keep a removal
   only if `take 2 (solutions g)` still has length 1.
