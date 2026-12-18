# Form To-Do List (Elm-style)

The same architecture as the Form Counter sample, with a model that has a little structure.

* `lib/Todo.hs`: `Model` (items, the text being typed, the next id), `Msg`, the pure `update`
  and the pure `view` (the list lines, the status text, which buttons are enabled).
  Nothing but `base`; `test/Spec.hs` runs the whole interaction without a window.
* `src/unit1.rfm`: the form: an `Edit` for the new item, `Add`, `Toggle`, `Remove` and
  `Clear done` buttons, a `ListBox`, a status `Label`.
* `src/Unit1.hs`: each handler turns an event into a message (`dispatch form (Toggle i)`);
  `dispatch` updates the model held in one `IORef` and `render` copies the `View` into the controls.

## Where the state lives (honestly)

An immutable model still needs a home between events. Here it is one top-level `IORef`
(`NOINLINE` + `unsafePerformIO`, the usual idiom), changed in exactly one place with
`atomicModifyIORef'`. The controls are a *cache* of the view, not a second source of truth:
`render` writes them, the handlers never read them except for what the user just did
(the selected row, the text of the `Edit`). When `render` sets the `Edit`'s text it first checks that
it differs, because setting it would fire `OnChange` again.

F9 builds and runs it; `cabal test` runs the pure tests.
