# OCaml

Final Forge treats OCaml as a language of its own, next to Rust, Go, Zig, Nim and Haskell: it builds
projects with dune into native code (`ocamlopt`), runs them, edits them with `ocamllsp` (ocaml-lsp-server,
built on Merlin), runs their tests in the Test Explorer, debugs the native programs with lldb or gdb, and
installs the whole toolchain in your home folder.

## What you need

opam (the package manager), a switch with the OCaml compiler, and dune. *Tools > Set Up Languages* installs
all of it for your account (no administrator rights): it downloads the opam release binary into
`~/.local/bin`, runs `opam init`, makes the switch `default` with `ocaml-base-compiler.5.3.0` and installs
dune; then `ocaml-lsp-server`, `ocamlformat` and `merlin`. The compiler is built from source: allow 5 to 15
minutes and about 2 GB. The steps are shown first and run with progress in the Output pane; Cancel stops them.

opam builds packages from source, so these programs must exist: `gcc`, `make`, `patch`, `unzip`, `bzip2`,
`curl` and `git` (and `bubblewrap` for opam's build sandbox; without it the install turns the sandbox off and
says so). *Tools > Check Dependencies* lists what is missing with your distribution's package names, for example
`sudo apt install build-essential patch unzip bzip2 curl git bubblewrap` on Debian and Ubuntu.

| Tool | What it is for | How it is found |
| --- | --- | --- |
| `dune` | build, run, test, format | the path set in *Tools > Options > Languages*, the project's `_opam/bin`, the `PATH` of `opam env`, then the `PATH` |
| `ocamllsp` | the language server | the same places |
| `ocamlformat` | formatting (through ocamllsp, or `dune fmt`) | the same places; needs a `.ocamlformat` file in the project |
| `ocamlfind`, `ocamlopt` | single files, native compiler | the same places |
| `utop`, `odoc`, `menhir`, `alcotest`, `ppx_expect` | optional: toplevel, documentation, parser generator, tests | *Tools > Set Up Languages* installs them |

The switch matters: every tool is looked for in the project's `_opam` folder (a local switch made with
`opam switch create .`), then in the environment `opam env` gives (which is what `eval $(opam env)` sets in a
shell), then on the `PATH`. Every command the IDE starts (dune, ocamlfind, the language server, the tests)
runs with that environment, so you do not have to start the IDE from a shell with the switch active.
*Tools > Options > OCaml > Switch* picks another switch. *Tools > OCaml > opam: Show Environment* prints what
was found. ocamllsp must be built for the switch's OCaml version: a switch that has it is fine, and
`opam install ocaml-lsp-server ocamlformat` in the project's switch fixes a mismatch.

**On Windows**, *Tools > Set Up Languages* runs `winget install OCaml.opam` and then `opam init --bare`; opam sets
up its own Cygwin environment on first use and needs git (`winget install --id Git.Git`; close and reopen Final Forge
after installing it, then Retry). opam's root is `%LOCALAPPDATA%\opam` (`$OPAMROOT` overrides it on every system; on
Linux and macOS it is `~/.opam`), the switch is `%LOCALAPPDATA%\opam\default`, and the IDE finds winget's opam
even when its alias is not on the `PATH` yet. It runs the language server with `opam exec`. Windows and macOS have
not been verified as much as Linux.

## Projects

An OCaml project is a folder with a `dune-project`, a `*.opam` file, a `dune-workspace`, a local switch (`_opam`),
or a Makefile beside `.ml` files. *File > New Items > OCaml* has:

- **Application**: an empty main form (`Form1`, centered) with its unit and the program that shows it, using CCL (see *Forms*).
- **Button and Event Demo**: the same form with `Button1` and `Label1`; the click handler is written and counts the clicks.
- **Console Application**: a library with a greeting, a program (`bin/main.ml`) with arguments and an exit code, and a test.
- **Library**: a documented function with its interface (`.mli`) and a test.
- **Unit Test Project**: test executables with a tiny assertion helper.
- **dune Project with Alcotest**: an Alcotest suite whose cases appear one by one in the Test Explorer.
- Samples (in the OCaml category, named *Sample: ...*): 23 complete dune projects, each with a README (what it shows, how to read it,
  "Try this" exercises) and tests, built and run with the real toolchain. They go beyond the tutorials; start
  with the first three and pick by interest:
  - Basics: **Hello Functional**, **Expression Calculator**, **Modules and Functors**.
  - Data and errors: **JSON Tree and Pretty Printer** (variants, parser), **Orders: Option, Result and let\***
    (error pipelines, an error-collecting applicative), **Polymorphic Variants: Shipments**,
    **Functions, Folds and Lazy Streams** (currying, folds, `Seq`, memoization).
  - Types and modules: **Typed Expressions with GADTs**, **First-Class Modules: Pluggable Rules**,
    **Monads by Hand** (State, Reader, Writer), **Persistent Data** (zippers, red-black tree).
  - Languages: **Parser Combinators: a Tiny Lisp**, **Type Inference: Hindley-Milner**.
  - OCaml 5 and testing: **Effects and Handlers** (generators, scheduler, async/await),
    **Parallel Map-Reduce with Domains**, **Eio: Concurrent Order Server**,
    **Property-Based Testing with QCheck** (shrinking).
  - Tools and fun: **Harbor Inventory CLI** (Yojson, ppx_deriving, cmdliner), **Word Lab** (frequencies, Markov text),
    **Life and Sudoku**.
  - Forms: **Counter** and **To-do List** (the Elm architecture, below) and **Control Gallery**, every kind of CCL control on one
    form, page by page, with its handlers in `unit1.ml`.
  Samples that use libraries (alcotest, qcheck, domainslib, eio_main, cmdliner, yojson, ppx_deriving) need them
  installed in your switch: `opam install alcotest qcheck qcheck-alcotest domainslib eio_main cmdliner yojson ppx_deriving`.

The file types are `.ml`, `.mli`, `.mll` (ocamllex), `.mly` (menhir), `.mld` (odoc), and dune's `dune`,
`dune-project`, `dune-workspace` and `*.opam`.

## Build, run, test

F9 runs `dune build` and then the first executable of the project's `dune` files (`bin/` first). The samples build
and run with F9 without alcotest: only `dune test` (and the Test Explorer) builds their test executables, which
need alcotest (or qcheck) in the switch.
Compiler messages are read into Messages and Problems with their file, line and column:

```text
File "bin/main.ml", line 3, characters 10-15:
3 | let x = foo 1
              ^^^^^
Error: Unbound value foo
```

Warnings (`Warning 8 [partial-match]`, and `Error (warning 32 ...)` in dune's dev profile) are listed too, with the
rest of the message. An `.ml` file outside any dune project is compiled with `ocamlfind ocamlopt` (add
`(* packages: lwt yojson *)` at the top for findlib packages) and then run.

*Tools > OCaml* has `dune build`, `build @all`, `test`, `test --watch`, `exec`, `clean`, `fmt` and `promote`.

The Test Explorer finds dune's tests from the `dune` files: each `(test ...)` or `(tests (names ...))` executable,
each library with `(inline_tests)` (ppx_inline_test, ppx_expect) and each cram test (`foo.t`). Alcotest cases are
listed too (from the `test_case "name"` calls) and get their own results. Running runs one `dune build @alias`
command with `--display=short`. When an expect or cram test prints something different, the diff shows in the test's
output; *dune Promote* accepts the new output.

## The language server

ocamllsp starts with the project's root and the switch's environment. A project that was never built is built once (dune build, in Messages) when its first `.ml` file opens, and ocamllsp restarts after it: ocamllsp needs dune's build configuration to know the project's own libraries. The IDE uses:

- completion with documentation, hover with the type (and the extended hover, which expands the type of the
  expression under the mouse), signature help;
- go to definition, declaration, type definition, references, rename, document and workspace symbols, highlights;
- code lenses: the type of each top-level value above it; clicking one writes `val name : type` into the `.mli` (*View > Code Lens* turns them off);
- inlay hints: the types of let-bound names and of function parameters (*Tools > Options > OCaml*);
- semantic tokens, folding, selection ranges, formatting with ocamlformat;
- diagnostics, also for dune files (*dune diagnostics*);
- code actions (Ctrl+.): **Destruct** (case-split: fills the cases of a `match`), **Construct** (fills a typed hole
  `_` with a typed expression), add missing cases, inline, type-annotate, remove type annotation, open or close a
  module name in identifiers.

ocamllsp's own requests are commands in *Tools > OCaml* (and the command palette):

| Command | Request | What it does |
| --- | --- | --- |
| Switch Between .ml and .mli (Alt+O) | `ocamllsp/switchImplIntf` | opens the other file of the pair |
| Generate .mli from .ml | `ocamllsp/inferIntf` | writes the interface the compiler infers |
| Show Type of Selection (and more or less detail) | `ocamllsp/typeEnclosing` | the type of the selection or of the expression at the caret; more detail expands aliases |
| Next and Previous Typed Hole | `ocamllsp/jumpToTypedHole` | jumps to the next or previous `_` |

ocamlformat formats only where a `.ocamlformat` file exists: *Create .ocamlformat...* writes one with a
profile of your choice and the installed version. *Restart Language Server* and *Show OCaml LSP Log* are in the same menu.

Without ocamllsp OCaml files are still highlighted (a small lexer: nested comments, strings, attributes) and the
status bar says how to install the server.

## Debugging

OCaml's native code carries DWARF, so lldb and gdb debug it (dune's default profile passes `-g`). Set a
breakpoint and press F5 as in any language; frames show as `Module.function`. *Break on Panic* stops in
`caml_raise_exn`. Debugging bytecode with `ocamlearlybird` is not wired in.

## Forms

OCaml has CCL forms like Nim, Zig and Go: design a form in the designer, and the program is an OCaml dune project that
loads it. *File > New Items > OCaml > Application* (or *Button and Event Demo*) makes:

```text
dune-project
ccl/dune            written by Final Forge before every build (not committed): the `ccl` library
bin/dune            (executable (name main) (modes byte exe) (libraries ccl))
bin/main.ml         the program; Final Forge keeps the lists between its `rust-studio:` comments
bin/unit1.rfm       the form, designed in Final Forge
bin/unit1.ml        your code: one function per event handler
bin/unit1_form.ml   generated from the form (do not edit): the components as record fields
```

**How the bindings work.** CCL's C ABI (`libccl`, the same runtime Nim, Zig and Go use, built once and cached in
`~/.cache/final-forge/ccl-runtime`) is reached through plain C stubs (`bindings/ocaml/ccl/ccl_stubs.c`) that dune compiles
as the `ccl` library; a native program links the library, so no opam package is needed beyond dune and a C compiler. (ctypes is not required: it would add a package and a libffi dependency for what a
few dozen small stubs do, and C stubs link exactly like Nim's and Zig's programs do.) The typed modules are generated by
`ccl-bindgen classes ocaml DIR` from CCL's own reflection: one module per class (`Ccl.Button`, `Ccl.Edit`, ...), with
`Ccl.Button.caption` / `set_caption` for each property, labeled arguments for methods
(`Ccl.ListBox.insert box ~index:0 ~text:"x"`), variants for enumerations (`Ccl.Button.align`, `AlClient`), and
`on_click`-style binders for events that take closures. Only the classes a form uses are registered, and so linked.
`Ccl.Args.MouseArgs`, `KeyArgs`, ... type the arguments of events; `Ccl.Consts` has the enumerations of the C ABI
(`shift`, `mouse_button`, `close_action`, `modal_result`) as variants.

**Handlers are wired by name.** There is no reflection in OCaml, so each handler is registered under the method name
the form uses:

```ocaml
let button1_click (self : Unit1_form.t) (_sender : Ccl.Button.t) =
  Ccl.Label.set_caption self.label1 "Clicked"

let () = Unit1_form.on "Button1Click" (fun self ev -> button1_click self (Ccl.Button.of_component (Ccl.Event.sender ev)))
```

`self` is the form with its components as fields (`self.label1`, `self.edit1`), `Unit1_form.create` binds every method the
`.rfm` names before it loads the form, and `Unit1.create app` (the last line of the unit) makes sure the unit is linked
and initialized before the form exists. Double-clicking an event in the designer adds the function and its registration
line and puts the caret in the body; renaming a handler in the inspector renames the function and the registered name;
removing the event removes an empty handler (never one with code). The generated file follows the designer.

F9 builds the CCL runtime once (cached per CCL and set of component packages; the first build takes a few minutes),
points `ccl/dune` at it, builds the program and starts it. In a Debug build (the Auto run mode) that is the bytecode
program: `dune build ./bin/main.bc`, then `ocamlrun`, which loads the stub library dune built next to the `ccl` library
(on Windows it uses CCL's DLL). There is no native link and no new `.exe`, so a change to a handler shows up in about
1.5 s on Windows instead of 4 to 7 s. Release builds and debugging build the native `main.exe` from the same project.
A form project made before this has no `(modes byte exe)` in `bin/dune` and stays native until you add it; Final Forge
adds it itself when the file is still the one it wrote, and otherwise says so in the build output. Compiler messages
appear in Messages as for any OCaml project. Limits: inherited forms and frames (their `.rfm` chains) are not supported for OCaml yet; threads other
than the one that made the app must not call CCL (the queue and progress functions of the C ABI are not bound).

Two samples show a style that suits OCaml, the Elm architecture (*Samples*): **Counter** and **To-do List** keep the whole
state in an immutable record, describe what happens as a variant of messages, compute the next state with a pure `update`
function in a library that `dune test` checks without a window, and make the controls show the model in a `view`
function; handlers only send messages.

## Notes

The editor comments with `(* ... *)` (OCaml has no line comments; they nest). Syntax tables for OCaml's tree-sitter
grammars are about 9 MB, so they are an optional build feature (`code-editor-ocaml`); the default build uses the lexer.
