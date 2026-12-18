# Type Class Zoo

Type classes are Haskell's answer to interfaces, operator overloading and templates, all
at once.  This sample visits the ones you meet first, with no libraries.

* `src/Shapes.hs`: a `Shape` class with a default method; three unrelated types that are
  shapes; `AnyShape`, an existential wrapper that lets one list hold all of them;
  and deriving (`Eq`, `Ord`, `Enum`, `Bounded`, `Read`) on `Size`.
* `src/Containers.hs`: a search tree with hand-written `Functor`, `Foldable` and
  `Traversable` instances, and a `Stats` type with `Semigroup` and `Monoid`.  Deriving
  `Functor` shows what the compiler can write for you.
* `app/Main.hs`: uses all of it.  Note how much `Tree` can do (`sum`, `length`,
  `maximum`, `elem`, `toList`) after you define a single `foldr`.
* `test/Spec.hs`: instance laws (functor identity, monoid identity) and behavior.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `class Shape` first, then one instance, then `describe`: a default that uses the other
methods.  In `Containers.hs` read `Foldable Tree` (one function) and then `app/Main.hs`
to count what you got for free.  Hover over `traverse` in the IDE to see its type: the same
`traverse` gives "all or nothing" with `Maybe` and "every combination" with lists.

## Try this

1. Add `data Hexagon` with its own `Shape` instance and add one to the list in `Main`.
2. Make `Pair` a `Foldable` and `Traversable` by deriving (`DeriveFoldable`, `DeriveTraversable`).
3. Write a `newtype Longest = Longest String` with a `Monoid` instance (keep the longer
   string) and find the longest menu entry with `foldMap` instead of `foldl'`.
4. Break the `Semigroup Stats` instance (use `max` for `smallest`) and see which test fails.
