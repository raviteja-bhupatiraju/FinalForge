# Polymorphic Variants: Shipments

Ordinary variants are closed and need a declaration. **Polymorphic variants** (`` `Shipped ``) are open: the
compiler works out the set of tags from how you use them. This sample tracks Harbor Foods parcels and shows
the two things they are best at.

## Run it

F9 builds and runs `bin/main.ml`. `dune test` runs the alcotest suite.

## How to read `lib/shipping.ml`

1. **Status types from pieces** - `waiting`, `moving`, `finished`, then `status = [ waiting | moving | finished ]`.
   `#finished` in a pattern matches any tag in that piece. `extended` adds a tag without touching old code.
2. **Errors that grow** - each check function returns `Error (`Its_own_tag)`. `ship` chains four of them with
   `let*` and *no error type is declared*; hover over `ship` and read the inferred union.
3. `error_message` uses `[< ... ]` ("at most these tags"): add a new error to `ship` and this stops compiling
   until you handle it. That is the exhaustive check, for free.

## Try this

* Add `` `Lost_in_transit `` as a new `moving` status. Which functions complain?
* Add a `check_country` step to `ship` with a new error and see how the type of `ship` changes.
* What goes wrong if you give `error_message` the type `[> ...]`? (Try it.)
* Polymorphic variants trade some precision for flexibility. When would you prefer a plain variant?
