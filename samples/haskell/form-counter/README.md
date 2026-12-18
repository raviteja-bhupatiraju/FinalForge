# Form Counter (Elm-style)

A window whose logic is pure.

* `lib/Counter.hs`: the **model** (`Model`), the **messages** (`Msg`), the **update**
  function (`Msg -> Model -> Model`) and the **view** (`Model -> View`, what the screen
  shows, as plain data). Nothing but `base`; no window needed to test it.
* `src/unit1.rfm`: the form, designed in Final Forge (open it to move things around).
* `src/Unit1.hs`: the handlers. Each one only turns an event into a message:
  `dispatch form Increment`. `dispatch` is the whole loop: update the model, run `view`,
  copy the `View` into the controls.
* `src/Unit1Form.hs` and `src/Unit1Wire.hs` are generated and kept in step with the form.

## Where the state lives (honestly)

The model is immutable, but a program that reacts to events needs *somewhere* to keep the
current one. Here it is a top-level `IORef` (`model` in `Unit1.hs`, the usual `NOINLINE`
`unsafePerformIO` idiom). It is read and replaced in one place, `dispatch`, with
`atomicModifyIORef'`. The alternatives are a `StateT Model IO` loop (but CCL's callbacks are plain `IO`, so
you would still need an `IORef` at the boundary) or keeping the model in the controls themselves
(what the Button and Event Demo does). Everything inside the `IORef` is pure and tested.

F9 builds and runs it (cabal, with CCL linked in statically); `cabal test` runs `test/Spec.hs`.
