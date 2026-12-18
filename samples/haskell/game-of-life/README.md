# Game of Life

Conway's Game of Life is the "hello world" of simulation, and here it is a single pure function:
`step :: Board -> Board` on a `Set` of live cells.  Because the board is a set, not an array,
the universe is unbounded: patterns can grow and glide without ever hitting an edge.

* `src/Life.hs`: `step` (each live cell *votes* for its neighbors; a cell lives with 3 votes, or 2 if
  it was alive), `generations = iterate step` (an infinite lazy list of boards), `parse`/`render` for
  text pictures, and famous patterns: `glider`, `blinker`, `block`, `rPentomino`, `gosperGun`.
* `app/Main.hs`: a glider walking, a blinker flashing, the R-pentomino's population after 1103
  generations, and the glider gun's output.
* `test/Spec.hs`: still lifes, oscillators, the glider's displacement, and two famous facts
  (the R-pentomino ends with 116 cells; the gun adds one glider = 5 cells per 30 generations).

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `step` once: `Map.fromListWith (+)` counts votes, and one list comprehension applies
the rules.  Then notice what is *not* there: no loops over a grid, no bounds, no mutation.
`generations !! 1103` is "the board after 1103 steps", computed on demand.

## Try this

1. Add a pattern of your own (the "acorn" `.O.....`, `...O...`, `OO..OOO`) and watch it for 5206 generations.
2. Write `period :: Board -> Maybe Int` that finds how many steps until a pattern repeats
   (up to translation, so gliders count).
3. Change the rules (HighLife: born with 3 *or 6*) by passing the rules to `step` as a function.
4. Write `animate :: Board -> IO ()` that prints a generation every 200 ms with `threadDelay`.
