# Transformer Stack Interpreter

Real programs need several effects at once: settings, changing state, errors, output.  Monad
transformers stack them.  This sample writes an interpreter for a small imperative
language (variables, `while`, `if`, `print`) once, and runs it on three different stacks.
Needs `mtl` (ships with GHC), `containers`, and `hspec` for the tests.

* `src/Interp.hs`: the language, then `eval`/`exec` written against *capabilities*
  (`MonadReader`, `MonadState`, `MonadError`, `MonadWriter`), then three runners, each a
  different order of `ReaderT`, `StateT`, `ExceptT` and `Writer`.  Three example programs:
  `countdown`, `broken` (divides by zero after printing) and `forever` (stopped by the step limit).
* `app/Main.hs`: runs `broken` on all three stacks and prints what survives the error.
* `test/Spec.hs` (hspec): the interpreter, and one test per stack for what it keeps.

## Run it

Press F9 to build and run the program. Run the tests from the Test Explorer (or `cabal test` in a terminal).

## How to read it

Read `exec` first.  Its type, `MonadEval m => Stmt -> m ()`, says nothing about *how* state or
errors work, only that they exist.  Then read the three `type` synonyms and the runners:

| stack | on error you keep |
|---|---|
| `StateT Store (ExceptT e (Writer w))` | the log; the state is lost |
| `ExceptT e (StateT Store (Writer w))` | state and log |
| `StateT Store (WriterT w (Either e))` | nothing |

Rule of thumb: the effect closer to the bottom survives errors of the effects above it.

## Try this

1. Add a `Raise String` statement and an `EvalError` constructor for it.
2. Add a `Catch [Stmt] [Stmt]` statement that runs the second block when the first fails.
   You will need `catchError`; check on which stack the state is rolled back.
3. Write a fourth runner in the `IO` monad: `ReaderT Config (StateT Store (ExceptT EvalError IO))` with
   `MonadIO`, printing as it goes instead of collecting a log.
4. Add a `Config` field `maxVars` and make assignments past the limit fail.
