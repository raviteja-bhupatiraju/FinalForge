# Template consistency across languages

New Items offers templates in eight language categories (Rust, Nim, Zig, Python, Web (JS/TS), Craw, Go, C/C++).
They were written one language at a time and did not agree on names, on what "Application" means, or on whether a
form app has a button to test event handling with.  This file records the matrix before the change, the
inconsistencies, the common set that replaces it, and what was checked.

## 1. The matrix before the change

`F` = a form (`.rfm`/`.crawform`), `B` = a button on it, `H` = a handler in the unit, `T` = a test, `R` = README.md,
`G` = .gitignore.

| Language | Template (title) | Key | Generates |
|---|---|---|---|
| Rust | Application | `application` | F (Form1 480x360, not centered), unit1.rs empty, main.rs; no R, G |
| Rust | MDI Application, Dynamic Package, 14 app templates (Text Editor ... Setup Wizard) | `mdi_application`, `component_package`, `text_editor` ... | F B H (each a real application) |
| Rust | Console Application | `console` | clap + anyhow, R G, tests |
| Rust | Library Crate | `library` | one function, T, R G |
| Rust | ~31 more (REST API, egui, PyO3 ...) | | no forms |
| Go | Console Program | `go_console` | main + greet, T, G (no R) |
| Go | Library Module | `go_library` | function, table test, example |
| Go | Module with Tests and Benchmarks | `go_tests` | tests, example, benchmark, fuzz |
| Go | HTTP Server, Command-Line Tool | `go_http_server`, `go_cli` | |
| Go | Application with a Form | `go_application` | F, unit1.go empty, main.go (not centered) |
| Nim | Application | `nim_application` | F, unit1.nim empty, unit1_form.nim |
| Nim | Console Program | `nim_console` | prints a greeting (no args, no exit code), no G R |
| Nim | 3 polyglot modules | | |
| Zig | Application | `zig_application` | F, unit1.zig empty |
| Zig | Console Program | `zig_console` | prints a greeting, no G R |
| Zig | 3 polyglot modules | | |
| Python | Application (uv) | `python_uv_app` | a **console** program (named "Application") |
| Python | Application (Pixi) | `python_pixi_app` | a console program |
| Craw | Application | `craw_application` | F (centered not set), main.craw empty |
| Craw | Console Program | `craw_console` | |
| Craw | Components and Forms, Login Form (sample) | `craw_components`, `craw_login_sample` | F B H |
| C/C++ | C++ console app (C++23), C console app (C23) | `cpp_console`, `c_console` | |
| C/C++ | C++ library with CMake and a test | `cpp_library` | T |
| Web | Application (HTML, CSS, JavaScript) | `web_application` | a *greeting page* with a form, a button and a counter |
| Web | Node.js: Console Program | `node_application` | |

Nothing in any language but Rust (the app templates) and Craw (the login sample) let you "toss in a button and test
event handling" without writing the form yourself.

## 2. The inconsistencies

1. **Names.**  "Application" meant an empty form in Rust/Go/Nim/Zig/Craw, a console program in Python, a demo page in
   the web.  "Console Application" / "Console Program" / "console app"; "Library Crate" / "Library Module" /
   "library with CMake and a test".
2. **No common starting point for event handling.**  Only Rust's app templates and Craw's login form show a click handler;
   none is the *empty form plus one button and one label*.
3. **The empty form was not the same everywhere**: Craw's was a login form until hours before; Rust, Go, Nim, Zig left
   `Position` at its default (not centered), C/C++ and Python had no form at all.
4. **Order.**  In a language's list the form app came first in some, the console first in others; polyglot
   modules, samples and tours were mixed in without a rule.
5. **Missing pieces.**  Nim, Zig, Craw, Web had no library template; Nim/Zig/Craw consoles ignored the command line and
   the exit code; Go's README, Nim's and Zig's .gitignore were missing; C/C++ had no form template.
6. **Grouping in All languages** listed every wizard flat, so one could not compare "Application" across languages.

## 3. The common set

Defined once in `ide/src/lang/common.rs` (`Common`, `TABLE`), identical names, order and behavior wherever the type
makes sense:

| # | Title | Key | Behavior |
|---|---|---|---|
| 1 | **Application** | `app_empty` | the standard entry and an *empty* main form: `Form1`, 480 x 360, centered, with an empty paired unit |
| 2 | **Button and Event Demo** | `app_button_demo` | the empty form plus `Button1` (`Click me`, 24,24, 120x32) and `Label1` (`Ready`, 24,72, 432x24, anchored left/top/right) whose `OnClick` is already wired in the unit and counts: `Clicked 1 time`, `Clicked 2 times` |
| 3 | **Console Application** | `console` | hello world, the first argument as the name, exit code 0 |
| 4 | **Library** | `library` | one documented function (`add`) and a test in the language's own convention |
| 5 | **Unit Test Project** | `unit_test` | only where the language has a project made of tests: Go |

Not a common type: *Command-line Tool* (redundant with Console: Rust and Go keep theirs as extras).

New Items lists the common types first in each language's category, then a separator row, then the language's own
extras in their old order (Rust: MDI Application, Dynamic Package, the app templates, then the templates; Python:
Pixi console, extensions ...).  In **All languages** the common types are grouped by type (every language's Application,
then every language's Button and Event Demo, ...) in the order of the language list, then the separator, then everything
else.  Search results are flat.  Template keys of extras are unchanged.

Per language (`TABLE` in `ide/src/lang/common.rs`):

| Language | Application | Button and Event Demo | Console Application | Library | Unit Test Project | Status |
|---|---|---|---|---|---|---|
| Rust | `application` | `button_demo` (new variant `Wizard::ButtonDemo`) | `console` | `library` ("Library Crate" renamed) | skipped: the Library has `cargo test` | implemented |
| Go | `go_application` | `go_button_demo` | `go_console` | `go_library` | `go_tests` (renamed) | implemented |
| Nim | `nim_application` | `nim_button_demo` | `nim_console` (args, exit code) | `nim_library` (new, nimble test) | skipped (the Library has `nimble test`) | implemented |
| Zig | `zig_application` | `zig_button_demo` | `zig_console` (args) | `zig_library` (new, `zig build test`) | skipped | implemented |
| Python | `python_application` | `python_button_demo` | `python_uv_app` (renamed; Pixi is an extra) | `python_library` (new, uv + pytest) | skipped (pytest is in the Library) | analogue, see below |
| Craw | `craw_application` | `craw_button_demo` | `craw_console` | `craw_library` (new) | skipped | implemented |
| C/C++ | `cpp_application` | `cpp_button_demo` | `cpp_console` | `cpp_library` | skipped (CTest is in the Library) | implemented through the C API |
| OCaml | `ocaml_application` | `ocaml_button_demo` | `ocaml_console` | `ocaml_library` | `ocaml_tests` | implemented through the C API (dune, C stubs linked statically; see docs/src/guides/ocaml.markdown) |
| Haskell | `haskell_application` | `haskell_button_demo` | `haskell_console` | `haskell_library` | `haskell_tests` | implemented through the C API (`foreign import ccall`, cabal, `ccl-ffi` package; see docs/src/guides/haskell.markdown) |
| Web (JS/TS) | `web_application` | `web_button_demo` | `node_application` (Node.js) | `web_library` (new, `node --test`) | skipped | analogue, see below |

### Where it does not fit, and the closest honest analogue

* **Python.**  There is no pure-Python binding of CCL: a Python program cannot make a CCL form.  *Python: Application* and
  *Python: Button and Event Demo* are therefore a Rust crate that hosts Python (Python4Rust): the same `unit1.rfm` with
  the form, `Button1` and `Label1` (the Button1/Label1 blocks are byte-identical) plus three non-visual components
  (`PythonEngine1`, `AppModule`, `FormWrapper`), a `unit1.rs` that is empty (Application) or forwards the click to Python,
  and `src/handlers.py` with the Python handler (`app.form.Label1.Caption`).  F9 is `cargo run`; it needs Python 3.10+.
* **Web (JS/TS).**  A browser has no CCL form.  *Web: Application* is an empty page (`<main id="Form1">`, 480 px wide),
  *Web: Button and Event Demo* the same page with `#Button1` and `#Label1` and a click handler in `app.js`.  The old
  greeting page is kept as the extra *Web: Greeting Page*.
* **C/C++.**  Feasible: `ccl.h` and `ccl_classes.h` are plain C, and `ccl_load_form`, `ccl_find`, `ccl_register_method`
  and `ccl_run` are all that a form app needs.  The projects are CMake projects (`src/main.cpp`, `src/unit1.hpp/.cpp`,
  `src/unit1.rfm`).  CMake finds the prebuilt CCL C library (`libccl.a`) through `ccl-runtime.cmake`, which Final Forge writes
  before every build (it first builds the runtime, cached per CCL, exactly as for Nim, Zig and Go:
  `~/.cache/final-forge/ccl-runtime/<os>-<arch>-<hash>/lib/libccl.a`, `%LOCALAPPDATA%\FinalForge\ccl-runtime\...` on
  Windows); the README of the project says so and gives the `cmake -DCCL_LIB=...` line for building by hand.  The form is
  compiled in as a string (`file(CONFIGURE)` makes `unit1_rfm.h`).  Limits: Final Forge does not write C++ handler stubs or
  keep the component list in `unit1.cpp` in step with the designer (there is no `FormUnits` for C++); a C version
  (`ccl.h` is C) is not offered: the C++ one is the template, C stays a console extra.
* **OCaml.**  Forms through CCL's C ABI like Nim, Zig and Go: `bindings/ocaml/ccl` (hand-written C stubs and core modules) plus the
  modules `ccl-bindgen classes ocaml` generates, as the dune library `ccl` that Final Forge's `ccl/dune` assembles from the runtime
  cache before each build.  The unit is `bin/unit1.ml` (handlers, each registered by the method name the form uses),
  `bin/unit1_form.ml` is generated.  Not supported: inherited forms and frames.
* **Unit Test Project.**  Only Go has a project made of tests; everywhere else the Library already carries a test in
  the language's convention (`cargo test`, `nimble test`, `zig build test`, `pytest`, CTest, `node --test`).

## 4. What was verified

* Tests (`ide/src/lang/common.rs`, `wizard_cats.rs`): every language lists the common types first, in the same order, with the
  same titles and the table's keys, then one separator; All languages groups by type; the table names real wizards; every
  common template makes a project with README.md and .gitignore; the form of the Button and Event Demo is the same bytes
  in Rust, Go, Nim, Zig and C++ (and the Button1/Label1 blocks are compared on their own), is what the designer saves (load
  and write give the same text), and the empty form is the same everywhere; each demo's handler is in its unit.
* Built and run on dn1 (Xvnc, xdotool click, scrot): Rust, Nim, Zig, C++ (CMake against `libccl.a`), Python (Python4Rust)
  and Craw (interpreter) show `Ready`, then `Clicked 1 time`, `Clicked 2 times`...; the consoles of Rust, Nim, Zig, C++, Python,
  Node print the greeting for their first argument and exit 0; the libraries' tests pass (cargo, nimble, zig, uv/pytest, CTest,
  node --test).
* Not run: Go (no Go toolchain on dn1: its templates are generated and tested, not built), Windows builds of the C++ form
  project (MSVC link of the Rust static library), Craw's `Library` test (the available Craw build has no `assert`) and
  Craw's `craw build` (the interpreter was used).
