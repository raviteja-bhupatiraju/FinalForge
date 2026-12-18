# Orders: Option, Result and let*

How do you write code that can fail without exceptions or `null`? You return a value that says so.
`option` ("an answer or nothing") and `result` ("an answer or an error") are ordinary variants, and the
`let*` operator makes chains of them read like straight-line code.

## Run it

F9 builds and runs `bin/main.ml` (three Harbor Foods orders). `dune test` runs the alcotest suite.

## How to read `lib/order.ml`

1. The data and the `error` variant: every way an order can go wrong has a name.
2. `let*` and `traverse`: "and then" for results, and "apply to every element, stop at the first failure".
3. `parse_line`, `price_line`: small functions that each do one check.
4. `process`: the whole pipeline, five lines. Read it aloud: parse, then check, then price, then coupon.
5. `Validation` and `process_all`: the same checks, but independent, so ALL errors are collected.
   This is an *applicative*: `let+ a = .. and+ b = ..` runs both sides and combines the failures.
6. `unit_price_pair`: the same `let*` for `option`.

## Try this

* Add a new error `Too_expensive` when the total exceeds $500, and see which `match` the compiler flags.
* Make `process` return the *last* error instead of the first (hint: do not use `traverse`).
* Add a coupon that only works for orders over $50.
* Write `sequence : ('a, 'e) result list -> ('a list, 'e) result` using `traverse`.
