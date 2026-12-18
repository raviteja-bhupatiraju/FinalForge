# First-Class Modules: Pluggable Rules

Modules are usually fixed at compile time, like a table of contents. A **first-class module** packs a
module into a value, so a program can pick one while it runs: from a config file, a command-line flag, a
plug-in list. This sample prices a Harbor Foods cart with rules and prints the result in a chosen format.

## Run it

F9 builds and runs `bin/main.ml`. `dune test` runs the alcotest suite.

## How to read `lib/pricing.ml`

1. `module type RULE` - the interface every rule satisfies.
2. `Bulk_tea`, `Free_delivery`, `Delivery_fee` - ordinary modules, checked against `RULE`.
3. `percent_off` - a *function that returns a module*: `(module struct ... end)`.
4. `registry`, `find_rule` - a list of `(module RULE)` values looked up by name.
5. `apply_rule ((module R : RULE) : (module RULE))` - unpack with a pattern, then use `R.name` and `R.adjust`.
6. `FORMAT`, `Text`, `Csv`, `format_of_name` - the same trick for output formats.

## Try this

* Write a `Loyalty` rule module that takes 5% off after a given spend, and add it to `registry`.
* Add a `Json` format module (you have a JSON sample next door).
* Make `percent_off` reject a `percent` over 100. How would you report that: `option` or `result`?
* Compare with a functor (see "Modules and Functors"): when is a functor the better tool?
