# Lenses by Hand

Getting and changing something deep inside nested records is a chore in most languages. A
*lens* is a path to the part, as a value: you can read through it, write through it, and chain paths with
plain `(.)`.  This sample builds the idea from scratch in under 100 lines, in the same form
the `lens` and `optics` packages use.  Needs only `containers`.

* `src/Lens.hs`: the whole idea. `type Lens s a = forall f. Functor f => (a -> f a) -> s -> f s`.
  Choose the functor `Identity` and you modify, `Const` and you read, `Const [a]` and you
  collect.  Also: `Traversal` (many foci), `traversed`, `both`, `ix`, `at`, operators
  `^.`, `.~`, `%~`, `^..`, and a simple `Prism'`.
* `src/Model.hs`: Harbor Foods' company, depots and managers as nested records, with
  hand-written lenses (the boilerplate `makeLenses` would generate).
* `app/Main.hs`: reads and writes deep inside the company in one line each.
* `test/Spec.hs`: the three lens laws (get-set, set-get, set-set) checked on samples, and behavior.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Start with `lens` and `view`, and ask yourself what `Const` does to `fmap`: it ignores the
function and keeps the value, so the "update" never happens and the focus falls out. Then
look at `over`, where `Identity` makes `fmap` plain application.  The punchline is that
`manager . age` is a lens too, because composing two such functions gives another.

`traversed` has the same type shape but for many foci: `depots . traversed . stock . traversed`
means "every number in every depot". Run `app/Main.hs` and read each line against the path.

## Optics map

| optic | foci | has |
|---|---|---|
| Lens | exactly 1 | view, over, set |
| Traversal | 0 or more | toListOf, over, set |
| Prism | 0 or 1, and can build | preview, review |
| Iso | exactly 1, reversible | both directions |

`Prism'` here is a plain record and converts to a `Traversal` with `prismT`.  The `lens` and
`optics` packages generalize all four with one family of types (profunctors), so a
prism composes with `(.)` directly; try them after this: `cabal install --lib lens` or add
`optics` to `build-depends`.

## Try this

1. Write `_Right'` and use it on a list of `Either`s.
2. Write an `Iso` `celsiusF :: Iso' Double Double` as two functions, and a function `from`
   that flips it.
3. Add a `Product` record to the model and let `Depot` hold a list of them; write lenses and an
   expression that raises every price by 5%.
4. Write `filtered :: (a -> Bool) -> Traversal a a` (focus only if the test passes) and use it
   to restock only depots with trout below 10.
