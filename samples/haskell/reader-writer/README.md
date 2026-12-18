# Reader and Writer from Scratch

The "Pure State" sample builds `State`.  Here are its two simpler cousins, each in about
twenty lines and no libraries.

* **Reader**: a value (settings) everyone may look at.  `Reader r a` is just `r -> a`; the monad
  gives every step the same `r`, and `local` runs one computation with a modified `r`.
* **Writer**: a result plus a log.  `Writer w a` is just `(a, w)`; the monad appends logs with `<>`,
  so `w` can be a list of messages, a counter (`Sum Int`), a set...

Files:

* `src/Reader.hs` and `src/Writer.hs`: the types, instances and helpers.
* `src/Invoice.hs`: a Harbor Foods invoice that needs tax and discount settings (Reader),
  Euclid's algorithm that logs each step (Writer), and step counting with `Sum`.
* `app/Main.hs`: prints invoices under three configurations and a gcd with its reasoning.
* `test/Spec.hs`: the behavior and a check of the Writer law (grouping logs does not matter).

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `Reader.hs` first and look at `>>=`: it is one line.  Then compare `discounted` with the
version you would write without Reader (a `Config` argument on every function, passed down by
hand).  In `Writer.hs`, look at what `>>=` does with the two logs.

The real libraries (`mtl`, `transformers`) have the same types and more.  The "Transformer
Stack" sample combines Reader, Writer, State and Either in one interpreter.

## Try this

1. Add a `shippingCents` field to `Config` and a `shipping` step in `invoice`.
2. Write `censor :: (w -> w) -> Writer w a -> Writer w a` (like `local` for logs).
3. Log gcd steps with a `Data.Monoid.Sum` counter instead of text, then with a pair of both
   (tuples of Monoids are Monoids).
4. Implement `Monad` for `(->) r` yourself and notice it is the Reader again.
