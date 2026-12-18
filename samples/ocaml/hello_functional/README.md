# Hello Functional

A tour of OCaml's functional core in one file, `bin/main.ml`:

1. functions are values (`compose`, partial application);
2. variants and pattern matching (`shape`, `area`), with the compiler checking every case;
3. immutable lists, recursion and tail recursion;
4. `option` and `result` instead of null and exceptions;
5. a module with a signature that hides its representation (`Counter`);
6. the pipe `|>`.

Press F9 to build with `dune build` and run it, or `dune exec bin/main.exe` in a terminal.
Hover over any name in the editor to see its type; the language server (`ocamllsp`) shows
the signature of each top-level value above it as a code lens.

Try this: delete the `Triangle` case of `area` and read the warning the compiler gives.
