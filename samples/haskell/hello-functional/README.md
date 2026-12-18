# Hello Functional

A first look at what makes Haskell different, with nothing but `base`.

* `src/Shapes.hs`: a sum type (`Shape`), functions defined by pattern matching,
  a type class (`HasArea`) with two instances, and `Maybe` instead of null.
* `app/Main.hs`: lists, `map`, `filter`, `foldr` and `sortBy` instead of loops.
* `test/Spec.hs`: tests written as plain functions returning `Bool`.

Press F9 to build and run, hover over any name to see its type, and try the
code lens above a function: "add signature" and "evaluate" (`-- >>> area (Circle 1)`).
