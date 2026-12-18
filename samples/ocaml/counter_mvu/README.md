# Counter (Model, View, Update)

A form driven the Elm way, in OCaml:

* `lib/counter_core.ml`: the **model** (an immutable record), the **messages** (a variant) and the pure
  **update** function. No window in sight, so `dune test` (or the Test Explorer) checks it with plain asserts.
* `bin/unit1.ml`: the **view** (a function from a model to control properties) and the handlers. A handler turns an
  event into a message; `dispatch` runs `update` and then `view`. The model lives in one `ref`; everything else is
  immutable.
* `bin/unit1.rfm`: the form, designed in Final Forge (open it in the designer; a double click on an event adds a
  handler to `unit1.ml`). `bin/unit1_form.ml` is generated from it: do not edit.
* `bin/main.ml`: the program; Final Forge keeps the lists between its `rust-studio:` comments.

Run it: F9 builds the CCL runtime once (cached), then `dune build`, and runs the program. It needs OCaml with dune and a
C compiler; the CCL bindings are C stubs linked statically, no extra opam package.

Try this: add a message (`Double`), handle it in `update` (the compiler lists every `match` that now lacks a case),
add a button and a handler that sends it.
