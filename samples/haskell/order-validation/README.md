# Order Validation

What do you do when a value may be missing, or wrong?  Not exceptions, not null: you return
a value that says so, and the type system makes you look at it.  Harbor Foods order forms
give the example; no libraries.

* `src/Validation.hs`: a `Validation` type, like `Either`, whose `Applicative` instance
  collects errors.  Fifteen lines.
* `src/Order.hs`: the small checks (`nonEmpty`, `email`, `quantity`, `line`), written once as
  `Either String a`, then combined two ways: `validateFirst` (do-notation, stops at the first
  problem) and `validateAll` (`<$>`/`<*>`, reports all problems).  `price` is a plain `Maybe` lookup.
* `app/Main.hs`: four orders, each checked both ways, so you can compare the output.
* `test/Spec.hs`: both styles agree on good orders and differ on bad ones.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `validateFirst`, which looks like imperative code, then `validateAll`, which has the same
checks in a different shape.  Why can't the first style collect errors?  Because
`mapM line ls` needs the earlier result before it can run the later step; with `<*>` the
steps are independent, so nothing stops us running all of them.

## Try this

1. Add a rule "an order of more than 50 kg in total needs a note" and see which style
   is easier to extend.
2. Add a `Maybe`-returning `discount :: String -> Maybe Int` and use `<|>` (from
   `Control.Applicative`) to try a customer-specific price before the catalog price.
3. Make errors a record (`field`, `message`) instead of a `String`, and print them grouped by field.
4. Replace `Validation [String]` with `Validation (Set String)` so that equal errors collapse.
