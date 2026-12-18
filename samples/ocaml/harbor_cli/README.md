# Harbor Inventory CLI

A small command-line tool of the kind you actually write: it reads JSON, filters and sorts records, and has
subcommands, flags, `--help` and proper error messages. It shows three libraries that most OCaml programs use:

* **Yojson** - JSON values as a variant (`` `Assoc ``, `` `List ``, `` `String `` ...).
* **ppx_deriving** - `[@@deriving show, eq, ord]` writes printers and comparisons for your types.
* **cmdliner** - declare the arguments; get parsing, help pages and validation.

## Run it

F9 runs `bin/main.ml` with no arguments (it lists the built-in sample inventory). In a terminal:

```
dune exec bin/main.exe -- list --category tea --sort price
dune exec bin/main.exe -- low-stock --threshold 6
dune exec bin/main.exe -- value --category pantry
dune exec bin/main.exe -- show oil-olv
dune exec bin/main.exe -- list --json > inventory.json
dune exec bin/main.exe -- list --file inventory.json
dune exec bin/main.exe -- --help
```

`dune test` runs the CLI in-process and checks its output and error messages.

## How to read it

1. `lib/inventory.ml` - the types, JSON decoding (`item_of_json` returns `result`), and plain query functions.
2. `lib/cli.ml` - arguments (`Arg.enum`, `opt`, `pos`, `flag`), one `Cmd.v` per subcommand, and `Cmd.group`.
   Output goes through an `out` function, which is why the tests can capture it.
3. `bin/main.ml` - three lines: build the command, evaluate it, exit with its status.

## Try this

* Add `--max-price` to `list`. Follow the compiler from `run` outward.
* Add a `restock SKU N` command that writes the updated JSON to a file.
* Replace the hand-written decoding with `[@@deriving yojson]` (package `ppx_deriving_yojson`). What do you gain, and what format changes?
* Add a new `category` (say `Snacks`) and see where the compiler asks for changes.
