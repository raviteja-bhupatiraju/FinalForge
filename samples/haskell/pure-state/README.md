# Pure State

How can a language without assignments keep state?  By passing it along, and
by hiding the passing in a `Monad`.  Base only.

* `src/State.hs`: `newtype State s a = State (s -> (a, s))` with its `Functor`,
  `Applicative` and `Monad` instances, and `get`, `put`, `modify`, `evalState`.
* `src/Machine.hs`: a stack machine (`push`, `pop`, `add`) in do-notation, and a
  linear congruential random generator that yields the same numbers every run.
* `app/Main.hs`: runs both.

Open `State.hs` and hover over `>>=`: that one function is all "state" is.
