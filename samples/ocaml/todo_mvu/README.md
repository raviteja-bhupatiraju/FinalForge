# To-do List (Model, View, Update)

The counter's loop with more to it, in OCaml:

* `lib/todo_core.ml`: the **model** (a record with a list of item records and a filter), the **messages** (a variant, some
  carrying data) and the pure **update**. `visible`, `remaining`, `row` and `summary` derive what the screen shows from
  the model; nothing is stored twice. `dune test` checks all of it without a window.
* `bin/unit1.ml`: the **view** rebuilds the list box and the status text from the model; the handlers send messages. A
  row is found by position, but a message carries the item's **id**, because the filter changes the rows.
* `bin/unit1.rfm`: the form, designed in Final Forge. `bin/unit1_form.ml` is generated from it: do not edit.

Run it: F9 builds the CCL runtime once (cached), then `dune build`, and runs the program (OCaml with dune and a C compiler).

Try this: a `Rename of int * string` message, an "active items first" ordering in `visible`, or saving the list: `model` is
plain data, so `Marshal` or a few lines of text are enough.
