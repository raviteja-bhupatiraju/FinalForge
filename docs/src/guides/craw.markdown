# Craw

[Craw](https://github.com/raviteja-bhupatiraju/Craw) is a Python-like
language that is translated to Rust. Final Forge treats it as a language of
its own, next to Rust, Nim, Zig and Python.

## What you need

The Craw tools: one program, `craw`, which is the compiler and, as
`craw repl`, `craw lsp` and `craw dap`, the interpreter, the language server
and the debugger. (An older Craw has these as the programs `crawler`,
`craw-lsp` and `craw-dap`; the IDE uses them when the `craw` beside them has no
modes.) The
IDE looks for `craw` in this order: the path set in *Tools > Options > Languages*
(the older programs are looked for beside it), the `CRAW_BIN_DIR`
environment variable, the `craw` folder that the Windows installer puts
beside the IDE, the `PATH`, and `~/.cargo/bin`. `craw` needs `rustc` to
compile; the interpreter, the server and the debugger do not.

*Help > Check Environment* shows whether Craw is found; its wrench button
(or *Tools > Set Up Languages*) installs the tools from the Craw
repository with Cargo, after showing you the command. When the tools are
missing, the first `.craw` file you open says how to get them (once per
session).

## Projects and files

A project is a folder with a `craw.toml` (`name`, `entry`). The templates
are the common ones, first in the list in every language (*Craw: Application*,
*Craw: Button and Event Demo*, *Craw: Console Application*: a function, a data class,
pipes and a comprehension, and *Craw: Library* with a `test_*.craw`), and
*Craw: Rust Interop* (a form whose buttons run inline Rust and a Rust file of the project, see
[Rust inside Craw](#rust-inside-craw)), *Craw: Components and Forms* (components with published
properties and a Click event, a `.crawform` form and a `main.craw` that
builds the form and presses the button), *Craw: Shared Library (C ABI)* (a `.dll` or `.so` that C, Rust,
Python or C# can call, see [A shared library](#a-shared-library-c-abi)) and *Craw: Python Extension (PyO3)*
(a native Python module written in Craw, see [A Python extension](#a-python-extension-pyo3)). A loose `.craw` file also runs on
its own.

## Editing

`craw lsp` gives completion, hover, signature help, go to definition,
references, rename, symbols, folding, formatting, inlay hints, code actions,
call hierarchy and diagnostics. Highlighting starts from a line scanner and
is refined by the server's semantic tokens. *Craw: Organize Imports* is in
the Refactor menu.

## Rust inside Craw

Rust is part of Craw, not a foreign island: you write it inline, you keep it in Rust files of the project, and
Final Forge treats both as Rust, with rust-analyzer's completion, hover, signature help, go to definition,
references, rename, quick fixes, inlay hints, highlighting and error checking.

### The syntax

```python
from rust.helpers import checksum, new_gauge, gauge_push, gauge_report   # functions of src/rust/helpers.rs

def hello_click(sender):
    text = sender.form().find("input_edit").text
    letters = ®(text.to_string().chars().count() as i64)       # an inline expression
    cores = rust:                                                  # a block: its last expression is the value
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        threads as i64
    print(f"{letters} letters, {cores} threads, checksum {checksum(text)}")
```

- **Inline Rust:** a `rust:` block (a value when it ends in an expression, otherwise statements that end in
  `;`), `®( ... )` / `⚙( ... )` / `🦀( ... )` expressions and a `🦀` statement line. The text is copied into the
  generated program, so a Craw variable is a Rust local of type `CrawValue` there (`text.to_string()`).
  Values handed back must convert: `i64`, `f64`, `bool`, `String`, `usize`, `Vec<_>`, `HashMap<String, _>`
  (write `42i64`, not `42`). Top-level lines that start with `use`, `extern`, `let` or `fn` are Rust items.
  A top-level `fn name(...)` is callable from Craw as `name(...)`; inline Rust of the same file reaches it as
  `__craw_rs_name`.
- **Rust files:** the `*.rs` files of a `rust/` folder (or `src/rust/`) next to the entry file or next to
  `craw.toml` are modules of the generated crate, so `rustc` and rust-analyzer see one crate. Inline Rust names
  them (`helpers::checksum(...)`) and they can use Craw's value type (`use crate::CrawValue;`).
  `from rust.helpers import checksum, new_gauge` (or `import *`) makes the module's public functions and
  constants callable from Craw. The signature decides the conversion: integers, `f64`, `bool`, `String` and
  `&str`, `Vec<T>` and `&[T]`, `Option<T>` (`None` when empty), `Result<T, E>` (an `Expected`),
  `HashMap<String, V>` (a dict), tuples (as results), `CrawValue`, and any other type, such as your own
  `struct`, is a handle that Craw only passes from one Rust function to the next (`g = new_gauge()`,
  `gauge_push(g, 2.0)`; `&T` and `&mut T` parameters are borrowed from the handle). A function Craw cannot
  call (generic, `async`, a method) is reported when you import it.
- **Not in the interpreter:** `craw repl` cannot run inline Rust or Rust files; Run Without Compiling says so.
  F9 (`craw build`) compiles them with the program, also for the Android target.

### What rust-analyzer gives you where

`craw lsp` starts a rust-analyzer on a *shadow crate* (`.craw/shadow` beside the entry: `craw shadow` writes it
and the editor refreshes it as you type): the generated program with your Rust files as modules, and a source
map from each inline Rust line and column to the Craw text. Outside inline Rust, `craw lsp` answers as before.

| Where | You get |
| --- | --- |
| Inside `rust:` blocks, `®( )`, top-level Rust items | completion with documentation (also `helpers::` and Craw variables), hover, signature help, go to definition (std, `rust/*.rs`), references, rename, quick fixes and refactorings, inlay hints, highlighting, errors and warnings from rust-analyzer, rustc and clippy at the exact Craw line and column (in Problems and as squiggles) |
| `from rust.helpers import ...` | completion of the module and function names with their signatures, hover and parameter info on an imported name at its import and at every call (the Rust signature and doc comment), go to definition on a name (opens `rust/helpers.rs` at the function) |
| `src/rust/*.rs` | the normal Rust editor: a second rust-analyzer on the same shadow crate (completion, hover, F12, errors, `cargo`-style lint) while the file belongs to the Craw project; the Problems pane lists its errors; changes there are seen by inline Rust; the crates of `craw.toml` `[dependencies]` (`sha2::Sha256::`) complete too |

Details: the check command is `clippy` when *Tools > Options > Rust > Clippy on save* is on, otherwise `rustc`'s
check (`craw.rust.check` in the server settings: `check`, `clippy`, `off`; `craw.rust.analyzerPath` names
rust-analyzer; `craw.rust.enable` turns the whole thing off). Only diagnostics inside inline Rust are shown;
the generated code around it is never reported. `craw build` errors inside inline Rust are reported at the Craw
line and column too (`main.craw:24:18: error[E0308]: mismatched types ...`), errors in a `rust/*.rs` file at the
file itself. There is no "inline Rust (not analyzed)" note any more.

The shadow crate reads `src/rust/*.rs` by path from outside its folder. Final Forge tells rust-analyzer about those
folders (`vfs.extraIncludes`, read from the shadow crate's `rust-analyzer.toml`), because rust-analyzer ignores that
key in the file: without it the Rust file is "ready" but detached, and completes nothing. The first completion
after opening a project waits for `craw shadow` and rust-analyzer to load the crate (seconds; longer with a debug build
of Craw). A request outside inline Rust (Craw code, imports) never waits for the shadow crate, so typing in a
large program stays as fast as in plain Craw.

Limits: rename and references work on Rust symbols and stop at the Craw boundary (renaming a Rust function does
not edit its `from rust.helpers import` lines), and a Craw name used inside `®( )` is a plain `CrawValue`, so
rust-analyzer offers `CrawValue`'s methods there. Edits to a `rust/*.rs` file unsaved in the editor reach inline
Rust's analysis when saved.

Try it: *File > New > Craw: Rust Interop* is a small app (a form whose buttons run Rust, and further buttons that show
Craw's own features: data classes with match, pipes, generators, templates and macros, Ok/Err, components and
matrices) with `main.craw`, the
form and `src/rust/helpers.rs`: put the caret after `std::thread::` or `helpers::` and press <kbd>Ctrl</kbd>+<kbd>Space</kbd>.

### Using crates

A project can use crates from crates.io (or local ones) in its Rust code. List them under `[dependencies]` in
`craw.toml`, with Cargo's syntax (features, `path = "../my-crate"`, `[features]` and target tables work too):

```toml
[dependencies]
sha2 = "0.10"
regex = "1"
```

The crate is then an ordinary Rust path: `use sha2::{Digest, Sha256};` in `src/rust/helpers.rs`, `regex::Regex::new(...)`
in an inline `rust:` block or `®( )`, and Craw reaches it through the helper functions
(`from rust.helpers import sha256_hex`). It works in Debug and Release, compiled (`craw build`) and interpreted.
*File > New > Craw: Rust Interop* already does this: its *Crates (sha2 + regex)* button computes a SHA-256 in
`helpers.rs`, counts matches with `regex` inline and in `helpers.rs`, and shows the result in a label.

A crate that is used but not listed is reported where it is used ("`reqwest` is not a dependency: add it under
[dependencies] in craw.toml"); <kbd>Ctrl</kbd>+<kbd>1</kbd> on it adds the latest release from crates.io to
`craw.toml` (creating the file in a scratch project), and the manifest shows a hint at the end of a line whose crate has a
newer release, with a one-click update (see [Packages](packages.markdown)).

The first build downloads the crates, so it needs an internet connection and says "Fetching and building the project's
Rust dependencies"; later builds use Cargo's cache and work offline. Cargo builds them in `.craw/deps-debug` and
`.craw/deps-release` beside the entry (Debug and Release each get their own build, with the optimization level the
program itself uses); your own `Cargo.lock` is only read, never changed. A `Cargo.toml` above the entry works as well
as `craw.toml`. Building needs a `craw` that builds dependencies (this version on); an older one fails on the crate paths.

## A shared library (C ABI)

*Craw: Shared Library (C ABI)* makes a `.dll` on Windows and a `.so` on Linux from Craw functions, for any
program with a C foreign function interface (C, C++, Rust, Python `ctypes`, C#). The project has
`src/mathlib.craw` (the functions: `add`, `fib`, `is_prime`, `dot` of two arrays, `shout` for text, and a
counter, listed once at its end in `c_api::export!(add, fib, ...)`), `src/rust/c_api.rs` (the registry and the
`extern "C"` functions that export them), `include/mathlib.h`,
`examples/c/main.c`, `examples/python/use.py`, and `scripts/build.sh` and `build.ps1`.

**Build** (F9) runs the script and puts the library in `dist/` (and next to the examples); nothing is run,
because a library is not a program. `craw build` has no library mode, so the script runs `craw build` (which
checks the project and writes the Rust) and then has `rustc` compile that Rust again as a `cdylib`. A project
is built this way when its `craw.toml` says `kind = "shared-library"`.

Every exported function returns a status (0 is ok, 1 failed; `mathlib_last_error()` says why) and writes its
result through an out pointer. Integers are `int64_t`, floats `double`, text is NUL-terminated UTF-8, arrays are
a pointer and a length, and a counter shows an opaque handle with its `_free` function. Text that the library
returns is released with `mathlib_string_free`. Each thread that calls the library gets its own copy of the
Craw program, so call a handle's functions on the thread that made it. The project's `README.md` lists the
functions, the ownership rules, how to add a function (add its name to the `export!` list, then write its
`extern "C"` function and header line) and the limits.

`export!` is a Rust `macro_rules!` in `c_api.rs`, called from the `rust:` block at the end of `mathlib.craw`.
A Craw `macro` or `template` cannot make the list: it takes a fixed number of arguments, cannot turn a name into a
string, and nothing is substituted inside a `rust:` block.

## A Python extension (PyO3)

*Craw: Python Extension (PyO3)* makes a native Python module, `craw_ext`, whose functions and class are written
in Craw and exposed with [PyO3](https://pyo3.rs): the Craw counterpart of *Python Extension (PyO3)*, with the same
small API (`word_count(text)`, `checksum(data)`, `stats(numbers)` and a `Counter` class). The project has
`src/craw_ext.craw` (the functions, listed once in `registry::export!(...)`), `src/rust/py_api.rs` (the
`#[pymodule]`, the `#[pyfunction]`s and a `#[pyclass(unsendable)]` `Counter` that call them),
`src/rust/registry.rs`, `tests/test_module.py` (pytest) and `scripts/build.sh` and `build.ps1`. `craw.toml`
names `pyo3` under `[dependencies]` and says `kind = "python-extension"`.

**Build** (F9) runs the script and puts the module in `dist/` (`craw_ext.so`, or `craw_ext.pyd` on Windows);
nothing is run. The script runs `craw build`, which builds pyo3 and checks the project, and has `rustc`
compile the generated Rust again as a `cdylib` against the same crates; no Cargo wrapper or maturin is
needed. On the command line: `bash scripts/build.sh`, then `python -m pytest` (the tests find `dist/`).
It needs Python 3.9 or newer (the module uses the stable ABI), Rust, and `python3` on the `PATH` at build time.

A function that returns `Err("message")` raises `ValueError` in Python; a Craw runtime error raises
`RuntimeError`. Craw values are not thread safe, so a `Counter` can only be used on the thread that made it (Python
raises an error otherwise), and each thread runs its own copy of the Craw program. The README lists what Craw
lacks and the design works around (a library build mode, bitwise operators, a whitespace `split`, `min` and `max`)
and how to add a function: write the `def`, add its name to the `export!` list, and add a `#[pyfunction]` that calls it.

## Running and debugging

- **F9** runs the program (**Ctrl+F9** only builds). With the Debug
  configuration nothing is compiled: the program runs in the interpreter
  (`craw repl`) and starts at once. With the Release configuration, or with
  the run mode set to *Compiled* (*Tools > Options > Craw*, or *Craw: Cycle
  the Run Mode*), the build is `craw build [--debug] <entry>` (Craw writes
  Rust, rustc compiles it into `.craw/` beside the entry). A program with Rust
  interop is compiled when the installed interpreter cannot run it. On a loose
  file they use just that file; in a project, its entry.
- **Run > Run Without Compiling** runs the file in the interpreter
  (`craw repl`) at once, with its output in the Output pane; **Ctrl+F2**
  stops it.
- **Craw: Open REPL** opens `craw repl` in a terminal tab.
- **Debug > Start Debugging** debugs a project with `craw dap` (the
  interpreter under the debugger); *Craw: Debug Current File* debugs the
  active file.

## Designing forms in Craw

A `.crawform` file opens in the same visual designer the Rust forms use, with a
**Design** page and a text page (*View > View Form as Text*, Alt+F12). **F12**
goes to the form's code, the paired `.craw`, and back. The text is Craw's own form format, so everything you do
on the surface is a small, exact edit of that text; your comments, blank lines
and everything you did not touch stay as they were.

To start, *File > New > Other > Craw: Application* makes a project with one
empty form, `Form1`, like the Application of every other language
(`main.crawform`), and the program (`main.craw`), which shows the window with
`ui.load_form`. *Craw: Button and Event Demo* adds `Button1` and `Label1` and the click handler `button1_click` in `main.craw`. *Craw: Login Form (sample)* is the same project with a finished
sign-in window, for reading. *File > New
Form* in a Craw project adds `formN.crawform` with its `formN.craw`. F9 runs
the program: a real window.

![A Craw form (the sign-in sample) in the designer: the form's components on the surface, the Structure tree, the Object Inspector with the class's published properties and the palette of the ui components.](../images/craw-form-designer.png)

### The surface

- **Palette.** The component classes (`component` classes) of the form's
  context: the standard `ui` library (page *Standard*: Label, Button, Edit,
  Memo, CheckBox, ComboBox, ListBox, Panel, GroupBox, grids, ...) and the
  components your project's `.craw` files beside the form define (one page per
  file). Click a class and click on the form, or drag it. Classes that are not
  `component`s are not offered.
- **Look.** Where a class is (or extends) one CCL has under that name (Button,
  Label, Edit, Memo, CheckBox, RadioButton, ComboBox, ListBox, Panel, GroupBox,
  grids, bars) the surface draws that CCL control, the one the running window
  uses. Any other class is drawn as a card with its glyph, name and caption.
- **Move and resize** by mouse or keyboard (arrows nudge, Shift+arrows resize),
  with the grid, snapping and alignment guides, multi-select, the Align and
  Size commands, Bring to Front / Send to Back, tab order, copy, cut and paste
  (also between forms), and undo and redo: all of the Rust designer's. Only
  `left`, `top`, `width` and `height` change in the file.
- **Object Inspector.** *Properties* lists the class's `published` properties:
  whole numbers, floats, strings, booleans, lists of strings (one per line), a
  reference to another component (a drop-down of the form's components) and
  colors (`Color` typed properties, `#rrggbb`). A string property whose doc
  comment holds `choices: a, b, c` is a drop-down; the standard library's
  `align`, `orientation`, `scroll_bars`, `window_state` and `modal_result` are
  too. A property set back to its default is removed from the file.
- **Events.** *Events* lists the class's `event`s as `OnClick`, `OnChange`...
  Double-click one (or double-click the component for its first event) to name
  a handler: Final Forge adds `def name(sender):` to the paired `.craw` (the
  file with the form's name) and opens it there; the form gets
  `on Click = name`. A handler already in the paired file is found, not
  repeated.
- **Structure.** The tree of components; select there, rename (every reference
  to the component follows), delete, duplicate (copy and paste) and drag to
  reorder or move into another container (a class with `add_child`).
- **Messages.** `craw lsp`'s diagnostics of the form (unknown class, property or
  event, wrong value type, a handler that is not in the paired file) are listed
  under Messages and counted in the status line. A change the server refuses
  (a name that is not an identifier, say) is undone on the surface and says why.
  Text you type on the text page that does not parse leaves the surface as it
  was (the last good form) and keeps you in the text with the error.
- **Outside edits.** A form changed in another editor is reloaded when you have
  no unsaved changes here (you are asked when you have).

![Double-clicking OnDblClick in the Events page added the handler to main.craw and opened it.](../images/craw-form-handler.png)

### Placing components: left, top, width, height

A component is placed by four published properties: `left`, `top`, `width`,
`height` (whole pixels in the parent, as the `ui` library has them; `x`, `y`, `w`
and `h` are understood too). A class of your own gets them by extending the
`ui` library's `Control`, or by declaring
`published property left = 0` and the other three. A class without them still
shows on the surface, stacked in its parent, but its place cannot be saved.

### The form in the program

`ui.load_form("main.crawform")` builds the window from the file and binds
`on Click = handler` to your functions. A program that prefers generated code
can keep it in its `.craw` between the lines
`# --- form code: generated from NAME.crawform on save; do not edit between these lines ---`
and `# --- end of form code ---`: saving the form rewrites what is between them
(`craw/formGenerate`).

Components are found by name with `form.find("label1")`. Craw's language server does not type what
`find()` returns, so completion on it knows no properties. Annotate the variable and it does:

```text
label: ui.Label = form.find("label1")
label.caption = "Hello"
```

### Also

- *Craw: Show Form Components* lists the objects in Messages;
  *Craw: Add Event Handler Stub to the Paired File* works from the text.
- The requests behind it (`craw/formClasses`, `formParse`, `formEdit` with
  `reorderComponent`, `formHandlerStub`, `formGenerate`) are in Craw's
  `docs/ide-integration.md`.

## Android and Skia

The same Craw program, with the same `.crawform` forms, runs in a **Skia window on the desktop** and on an
**Android phone or emulator**. Two templates in *File > New* are made for it, designed in the form designer
with the Material controls (`MdAppBar`, `MdNavBar`, `MdCard`, `MdListTile`, `MdSwitch`, `MdTextField`,
`MdSlider`...):

- **Craw: Android App**: an app bar, a navigation bar, cards, a list tile, switches, a check box, a text
  field, a slider, a progress bar, segmented buttons and a floating action button, Material Light, aligned
  and anchored so the screen adapts; `main.craw` has the handlers.
- **Craw: Android Gallery (all controls)**: `Shell.crawform` (the navigation shell) and one designed form per
  page (Material, Modern, Classic, Data, Dialogs, All), the same forms as the Rust gallery in Craw's format
  (`templates/android_gallery/rfm_to_crawform.py` makes them from `samples/android/gallery/forms`).

- **Craw: Control Gallery (all controls)**: the CCL Component Gallery itself for the default desktop window (native
  Windows or GTK, no Skia): the Rust gallery's 29 pages in its 12 categories as designed forms (`Shell.crawform`
  for the window, one `.crawform` per page), generated from `samples/gallery/src/gallery_form.rfm` by
  `templates/control_gallery/make_forms.py`. `main.craw` puts each page into its tab and writes each control's
  events into the status line. Properties and events Craw's classes lack are left out (`drops.txt` lists them).

- **Craw: Skia / Material Gallery**: the one-form gallery every language has: `main.crawform` is a Material app
  bar and navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs controls
  (made from the shared `Gallery.rfm` by `templates/skia_gallery/make_crawform.py`), and `main.craw` has three
  handlers: `filled_button_click` counts clicks in the app bar title, `dark_switch_change` calls
  `ui.set_dark`, `nav_select` shows the page name. The project's `ccl-widgetset` file says `skia`, so the IDE
  builds CCL's library with Skia for it (once) in Debug (interpreted or compiled) and Release.

The two Android templates have a **Rust interop** section (the gallery's All page, the app's last card): values computed by an
inline `rust:` block and by functions of `rust/helpers.rs`, a Rust file of the project that Craw imports
(`from rust.helpers import fib`).

### Choosing the target

The tool bar's **Run target** box (see [Android apps](../ccl/guides/android.markdown)) picks where F9 runs a
Craw project: *This Computer (native window)*, *This Computer (Skia window)*, or a detected Android device
or emulator. The Android entries are on in a project with an `android/AndroidManifest.xml` and
`build-android.ps1`/`.sh` (the two templates write them); the Skia window starts the program with
`CCL_WIDGETSET=skia` on a CCL library built with the Skia widgetset (the IDE builds one for a project whose
forms use Material controls, or that has a `ccl-widgetset` file holding `skia`).

Without the IDE:

```text
craw run --widgetset=skia main.craw                                  # a Skia window on this computer
craw build --target android --run --serial emulator-5554 main.craw   # a device or emulator
```

`craw build --target android [--abi x86_64|arm64-v8a] [--serial S] [--run] [--runtime DIR] [--no-build]`
writes a Cargo project under `.craw/android/` (the program as a `cdylib` with a `ccl_app_main` entry, the
project's forms compiled in, a manifest, `build-android.ps1`/`.sh`) and runs the script: cargo-ndk, aapt2,
zipalign, apksigner, no Gradle. The options of the scripts are those of the Rust Android projects (`-Abis`,
`-Serial`, `-Abi`, `-Run`; `--abis`, `--serial`, `--abi`, `--run`) plus `-Runtime`, the folder with
`<abi>/libccl.so` (or `CRAW_ANDROID_RUNTIME`). CCL's C library is the app's activity and loads the Craw
program (`libapp.so`).

### Limits

- The Craw interpreter (`craw repl`) cannot run on a phone: Android runs the compiled program, so
  `Run Without Compiling` is a desktop feature.
- Android needs cargo: `craw build` compiles with `rustc`, the Android project is a Cargo project built with
  cargo-ndk. The first build of a program that uses `ui` takes minutes.
- `libccl.so` for Android (cargo features `skia,material`) is built from CCL's `bindings/capi` with
  cargo-ndk and is not yet shipped by the installer: build it once and point `-Runtime` at it.
- `MdTextField`'s text cannot be read from Craw yet; CCL's collection properties (`Stepper.Steps`...) are not
  exposed.

### For the Run target feature

`lang::craw_android` has the pure function `craw_run_command(dir, craw, entry, target)` for the target ids
`windows`, `skia` and `android:<serial>`; the Run-target feature calls it for a Craw project (a Craw project
has a `craw.toml`, no `Cargo.toml`, so `supports_skia(root)` has to answer true for it).

## Learn Craw

*Help > Language Tours > Open a Language Tour...* and choose Craw: 20
lessons through values and strings, collections, control flow, functions
and lambdas, pattern matching, data classes, components, templates and
macros, modules, generators, pipes, optional values and errors, arrays, the
interpreter against the compiler, Rust interop, forms and a Snake game. F9
runs the lesson in the interpreter (lessons that use Rust interop run in the
compiler), and *Check Lesson* (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>K</kbd>)
runs it and reads its `[OK]`, `[SKIPPED]` and `[FAILED]` lines. See
[Learning a language with the tours](language-tours.markdown).

### Craw reference

- [Command line](craw-cli.markdown): installing `craw`, its commands, runtime errors
- [Language reference](craw-language.markdown): types, control flow, functions, classes, modules, Rust interop, templates, macros, operators
- [Grammar](craw-grammar.markdown): the formal grammar in EBNF
- [Diagnostic codes](craw-diagnostics.markdown): what each code the editor reports means
- [The ui library](craw-ui-library.markdown): native windows and controls

> The Craw tools and tour are still growing. This page describes what the and tour are still growing. This page describes what the
> IDE does today; the language itself is documented in the Craw reference above.
