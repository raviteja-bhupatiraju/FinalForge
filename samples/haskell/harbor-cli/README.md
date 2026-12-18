# Command-Line Tool (optparse)

Most programs need a command line, and most command-line code is a pile of string checks.
`optparse-applicative` instead lets you *describe* the options as a value; the library derives parsing,
validation, error messages and `--help`.  Needs `optparse-applicative` (cabal downloads it the first
time) and hspec for the tests.

* `src/Catalog.hs`: the domain (products, categories, prices); knows nothing about the command line.
* `src/Cli.hs`: the `Command` type (what the user asked for) and `commandParser` built with `<$>`/`<*>`:
  `option`, `strArgument`, `optional`, `value`, `showDefault`, a custom `ReadM` for categories (`maybeReader`),
  validation with `readerError`, and `hsubparser` for subcommands.  `parseArgs` runs the parser on a list of
  strings **without** touching the real command line, so it is an ordinary pure function.
* `app/Main.hs`: with arguments it behaves like a real tool (`execParser`: help, errors, exit codes); with none,
  as when you press F9, it demonstrates eight invocations including the failing ones and `--help`.
* `test/Spec.hs` (hspec): parsing, validation and the generated help, all as plain function calls.

## Run it

Press F9: with no arguments it demonstrates example invocations. To try the real tool, put arguments (for example `price TR-01 -n 3`) under *Run > Run Configurations > Arguments*, or run `cabal run harbor-cli -- --help` in a terminal. Run the tests from the Test Explorer (or `cabal test`).

## How to read it

Compare the `Price` constructor in `data Command` with `priceCommand`: the parser has the same shape
as the value it produces.  That is the whole trick of the Applicative style.  Then notice what is
absent: no `if length args < 2`, no manual `--help`, and no `exitWith`.

Try it for real: *Run > Run Configurations > Arguments* and enter `price TR-01 -n 3 -d 10`, or
`--help`; or use `cabal run harbor-cli -- list --sort price` in a terminal.

## Try this

1. Add a `--json` flag (`switch`) to `list` and print the products as JSON lines.
2. Add a subcommand `order` that takes several `strArgument`s (`some`) and totals them.
3. Add `--version` with `simpleVersioner "0.1.0"`.
4. Let `--category` accept a comma-separated list, with a custom `ReadM`.
