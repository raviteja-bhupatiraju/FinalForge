# Effects and Handlers (OCaml 5)

OCaml 5 added **effects**: think of an exception that the handler can *resume*. The code that performs an
effect pauses; the handler decides what to do and may continue it later, as often as once. That one primitive
is enough to build generators, schedulers and async/await as ordinary libraries (it is how Eio works).

## Run it

F9 builds and runs `bin/main.ml`, which walks through the four steps. `dune test` runs the tests.

## How to read it, in order (lib/)

1. `console.ml` - the simplest use: code that `say`s things, with two handlers (print, or collect into a
   list for tests). Same program, two meanings.
2. `gen.ml` - `to_seq` turns any "call me for each item" function into a lazy `Seq`. A tree walk becomes a
   stream you can stop after the first hit; `same_fringe` compares two trees without building lists.
3. `sched.ml` - a round-robin scheduler with `fork` and `yield` in 25 lines; the queue holds continuations.
4. `async.ml` - promises, `async`, `await`, `sleep`, and a virtual-time event loop. Three "network requests"
   run at once; the total time is the slowest one, not the sum.

## Things to know

* `continue k v` resumes the paused code, returning `v` from `perform`. A continuation can be used once.
* `Effect.Deep` handlers stay installed while the continuation runs; that is why the scheduler only ever
  has to call `continue`.
* Unhandled effects raise `Effect.Unhandled`. Effects are not (yet) tracked in types.

## Try this

* Add an `Ask` effect to `console.ml` that the handler answers with a customer's name.
* In `Sched`, add `Sched.join`, which waits for a forked task (hint: look at how `Async` stores waiters).
* Make `Async.run` print how much *real* time it used. Why is it near zero?
* Add `Async.all : 'a promise list -> 'a list`.
