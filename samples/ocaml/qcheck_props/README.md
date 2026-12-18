# Property-Based Testing with QCheck

Example-based tests check what you thought of. **Property-based tests** state a law ("decoding an
encoding gives back the original", "sorting twice equals sorting once") and let QCheck try hundreds of
random inputs, including ones you would never write. When a law fails, QCheck **shrinks** the input to
a minimal counterexample, which is usually all you need to see the bug.

## Run it

F9 builds and runs `bin/main.ml`: QCheck finds two bugs and prints the simplest input for each.
`dune test` runs all the properties (about a second).

## How to read it

1. `lib/props.ml` - the code under test: run-length encoding, two sorts, splitting money, `dedupe`, and a
   functional queue. Two functions (`buggy_split`, `buggy_dedupe`) contain plausible bugs on purpose.
2. `test/test_props.ml` - the laws, grouped by technique:
   * **round trip** (`decode (encode s) = s`)
   * **invariants** (output ordered, neighbors differ)
   * **oracle** (agree with `List.sort`)
   * **model-based** (a queue against a plain list, driven by a generated list of operations)
   * **custom generators**: `QCheck.make ~print gen`, with `oneof_weighted` for the operation mix
   * **shrinking**: the last two tests *expect* a counterexample and look at how small it got.
3. `bin/main.ml` - the same, narrated.

## Try this

* Change `split_evenly` so it gives the extra cent to the *last* people. Which laws still hold?
* Break `merge` (use `<` instead of `<=`). Which property notices, and what is the shrunk list?
* Add `Fqueue.peek` and extend the model test to check it.
* Write a property for `dedupe` that it keeps the *first* occurrence of each element in order.
