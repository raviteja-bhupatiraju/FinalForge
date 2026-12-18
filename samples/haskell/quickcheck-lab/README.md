# QuickCheck Lab

Examples test the cases you thought of. *Properties* test the cases you did not: you state a rule
("reversing twice gives the original"), the machine generates hundreds of inputs, and when
one breaks the rule it *shrinks* it to a minimal case you can read.  QuickCheck started in
Haskell and is why property testing exists in every language now.  Needs `QuickCheck`
(cabal downloads it the first time) and `tasty` for the tests.

* `src/Queue.hs`: a FIFO queue from two lists; `src/BadQueue.hs`: the same with one planted bug.
* `src/Rle.hs`, `src/Split.hs`: run-length encoding and splitting a bill into cents.
* `src/Props.hs`: the properties, an `Arbitrary` instance for operations with custom `shrink`,
  a generator that makes strings with runs (`genRuns`, using `listOf`, `elements`, `choose`), `forAll`,
  `cover`, and **the model test**: run the same random operations on the real queue and on a plain
  list, and demand equal answers.
* `app/Main.hs`: runs the properties with a fixed seed and then shows QuickCheck catching the bug,
  with the shrunk counterexample.
* `test/Spec.hs` (tasty): each property as a `testProperty`, `expectFailure` for the bug, and a few
  example tests for contrast.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Open `BadQueue.hs` and try to find the bug without running anything.  Then run the
program and read the counterexample: it is a handful of operations, with small numbers, because of
`shrink`.  Then read `prop_model`: the model test is the most useful pattern in the library
(it works for caches, parsers, databases, anything with a simple specification).

## Try this

1. Remove the `shrink` method from `instance Arbitrary Op` and run again: the counterexample is
   still found but much bigger. (QuickCheck can still drop list elements, but not simplify numbers.)
2. Change the frequencies to `(1, Push ..)` and `(2, Pop)`: the bug now needs far more tests to
   show up, or is never found.  Use `cover` or `classify` to measure what your generator produces.
3. Add a property that `splitBill` is monotone: more cents never reduce any share.
4. Write `prop_decodeEncode` for the opposite direction (`encode (decode runs) == runs`) and see why
   it fails for runs with zero counts or equal neighbors; fix it with a better generator
   (or a smart constructor).
