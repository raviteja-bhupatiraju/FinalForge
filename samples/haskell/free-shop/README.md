# Free Monad Shop

A *free monad* turns a list of instructions into a programming language whose programs are
plain data.  You write programs once; an *interpreter* decides what the instructions mean.
This is how Haskell programmers separate "what" from "how" (and how tests avoid mocks).

* `src/Free.hs`: 30 lines: `Free f a`, its `Monad` instance, `liftF` (one instruction becomes
  a program) and `foldFree` (run a program in any monad).
* `src/Shop.hs`: the instructions (`LookupPrice`, `Say`, `Charge`), the smart constructors,
  the programs `buy` and `basket` written in do-notation, and three interpreters:
  `runPure` (balance and messages returned as values), `runIO` (prints; balance in an `IORef`)
  and `instructions` (a dry run that counts).
* `app/Main.hs`: runs one program four times.
* `test/Spec.hs` (tasty): exact outputs with no I/O, and a check that the IO and pure
  interpreters agree.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `buy` as if it were ordinary code: `found <- lookupPrice item`.  Then read `runPure`:
each instruction is a constructor, and the continuation `k` is called with the answer we
choose.  The program does not know who answered.  Compare with `runIO`, which answers with
the real world.  Notice `Charge` carries `Bool -> next`: that is how an instruction
"returns" a value.

## Try this

1. Add a `Discount String (Maybe Int -> next)` instruction for coupons and use it in `buy`.
   Which interpreters have to change?  (All of them: GHC points to each with -Wall.)
2. Write a fourth interpreter that collects every instruction it sees into a list, as text,
   to print the program's script.
3. Make `runPure` return the log in an error case: use `Either` for "payment limit exceeded"
   and stop the program.
4. Compare with the `Transformer Stack` sample: both separate language from interpretation;
   one with a stack of effects, the other with data.
