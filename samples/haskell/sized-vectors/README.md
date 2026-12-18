# Sized Vectors

What if the *length* of a list were part of its type?  Then `head []` is a type error,
`zip` of different lengths is a type error, and `append` knows the length of its result.
This is the entry point to "dependent-type-like" Haskell: `DataKinds`, `GADTs` and
`TypeFamilies`, with no libraries.

* `src/Vec.hs`: `Nat` (numbers as data and as types), `Vec n a` with `vhead`, `vtail`,
  `vzip`, `vappend` (result length `Plus m n`, a *type family* run by the compiler), `Fin n`
  (an index that cannot be out of range), `SNat` (a length available at run time) and
  `SomeVec` (a vector whose length is only known at run time, such as one read from a file).
* `src/Matrix.hs`: a matrix is a vector of vectors, so `mulM` only accepts shapes that fit.
* `app/Main.hs`: prices times quantities, a matrix product, and a vector built from words.
* `test/Spec.hs`: behavior and a few algebraic laws.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read the type of `vhead :: Vec ('S n) a -> a`: the tick means a constructor promoted to a type.
"Vec of length S n" cannot be `VNil`, so there is no case to forget.  Then read `vappend`
and notice that GHC *proves* the result has length `Plus m n` from the equations of `Plus`.

Hover over things in the IDE: the inferred types are the documentation.

## Try this

1. In `app/Main.hs` write `vhead VNil`.  Read the error, then remove the line.
2. Write `vlast :: Vec ('S n) a -> a` (hint: pattern match on the tail needs a helper
   for the case where the tail is empty).
3. Add `vconcat :: Vec m (Vec n a) -> Vec (Times m n) a` and the type family `Times`.
4. Make `vreverse` return a `Vec n a`.  It is a classic puzzle: it needs a lemma
   that `Plus n ('S m)` equals `'S (Plus n m)`.  Consider why Idris or Agda find this easier.
