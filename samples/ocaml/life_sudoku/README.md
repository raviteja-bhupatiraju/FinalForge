# Life and Sudoku

Two puzzles, two functional ideas.

**Game of Life** - the world is an immutable *set* of live cells, and one generation is a pure function
`step : t -> t`. No grid, no array to mutate, an unbounded world. `Life.history` is a lazy `Seq` of all
generations, so "show generation 45" is just `Seq.drop 45`. Includes Gosper's glider gun, which fires a
new glider every 30 generations.

**Sudoku** - a backtracking solver that returns *all solutions as a lazy sequence*. The trick that makes it
fast is choosing the empty cell with the fewest legal digits first. Laziness makes "is this puzzle unique?"
cheap: ask for at most two solutions.

## Run it

F9 builds and runs `bin/main.ml`: four glider-gun snapshots, then four puzzles (everyday, very hard, too few clues, contradictory).
`dune test` checks oscillators, glider motion, the gun's population, and the solver.

## How to read it

* `lib/life.ml`: `neighbours`, then `step` (count neighbors with a `Map`, then apply the rules in one fold).
* `lib/sudoku.ml`: `peers`, `candidates`, `most_constrained`, then `solutions`, the whole search in a dozen lines.

## Try this

* Add the "Lightweight spaceship" or the "Pulsar" as new patterns in `life.ml` and run them.
* Make `Life.step` wrap around a 40x20 torus.
* The empty grid has far too many solutions to count; use `Seq.take 1000` to sample some and see how they differ.
* Add a `hint : grid -> (int * int) option` that returns a cell with exactly one candidate.
