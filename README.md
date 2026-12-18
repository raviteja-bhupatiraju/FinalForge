# Final Forge

A native IDE with a Delphi-style visual form designer, for Rust and nine other languages, written in Rust. It sits on
**CCL**, the Common Component Library, which brings the Delphi/Lazarus model (components, published properties, events,
forms saved as text) to Rust without `unsafe` tricks or runtime borrow panics, and through its C library to every other
language the IDE supports. It also ships **Craw**, a small language that compiles to Rust. The whole IDE, visual form designer included, also runs in a terminal.

**Documentation, online:** [Final Forge help](https://raviteja-bhupatiraju.github.io/FinalForge/) · [CCL documentation](https://raviteja-bhupatiraju.github.io/FinalForge/ccl/) · [Download](https://github.com/raviteja-bhupatiraju/FinalForge/releases/latest)

<img src="docs/src/images/readme/ide-overview.png" width="880" alt="Final Forge with the To Do sample open: Structure and Object Inspector on the left, the designed form in the center, projects and tools on the right">

## Why

Delphi and Lazarus made desktop programs quick to build: drop a button, double-click it, write the handler, run. Rust
has excellent GUI libraries, but none with that workflow: a visual designer, a component model with an inspector, and
forms you can edit as text and diff. The obstacle is that the classic model depends on what Rust forbids: class
hierarchies, components pointing at each other mutably, and compiler RTTI. CCL is an attempt to keep the workflow and
replace each of those mechanisms with one Rust accepts. Final Forge is the IDE built on it, and it is itself a CCL
program.

## What is technically interesting

**CCL, the component library** ([CCL.md](CCL.md) has the full design)

- *Ownership without `RefCell`.* All components live in one arena addressed by generational ids; a freed component's id
  resolves to `None` instead of dangling. One rule (the "take-out rule": a component is moved out of the arena while
  any call into it runs) lets an event handler change the form that owns the button that fired it, which is the core of
  Delphi-style code and which Rust otherwise rejects.
- *Reflection without compiler RTTI.* A `published!` macro generates the reflection that the designer, the `.rfm` form
  files, data binding and the Object Inspector use, for built-in and user components alike. About 250 classes today.
- *One form, several backends.* The same form runs as a native Win32 window, on GTK (loaded at run time, nothing GTK
  in the link line), painted by Skia (same look on Windows, Linux and Android), or in a terminal with mouse and
  24-bit color. The IDE runs in a terminal too, designer included.
- *A C ABI for every other language.* About 320 exported `ccl_*` functions in `ccl.dll` / `libccl.so`, plus generated
  typed bindings, give C/C++, Nim, Zig, Go, Haskell, OCaml, Python and Craw the same components and the same designed
  forms. A static link keeps only the classes a program registers; the full DLL is about 11.5 MB on Windows.

**Craw** ([repository](https://github.com/raviteja-bhupatiraju/Craw))

- A high-level language that transpiles to Rust and accepts inline Rust, for programs where Rust's strictness costs more
  than it returns. It has an interpreter for quick runs and compiles to native binaries that land between Rust and Go in
  size. Its `ui` library is CCL, so a form designed in Final Forge is a window plus a few handler lines; the same program
  builds for the desktop and Android. Experimental.

**In the IDE**

- *A visual form designer in a terminal.* The whole IDE also runs in a terminal (Windows console, any modern Unix
  terminal, over SSH): docks, editor, debugger and the form designer, where you drop and drag controls with the mouse on
  a character grid. As far as I know, no IDE has offered a form designer in text mode since Visual Basic for MS-DOS
  (1992). It is experimental, and it exists to dogfood CCL's terminal backend: the IDE is the largest CCL program, so
  running it in a terminal exercises every control the backend draws.
- *The same forms on Android.* A run-target list like Android Studio's (USB devices and emulators through `adb`; an
  emulator that is not running is booted for you) sits next to "this computer". F9 builds an APK and runs the designed
  form on the phone, painted by CCL's Skia backend, from Rust, C++, Nim or Craw (File > New > *Android App (CCL,
  Skia)*). Experimental.
- *Borrow-checker errors drawn in the code*: a marker on each borrow error shows the borrow from where it starts to its
  last use, the compiler's related locations and the conflicting use, with a tip. An optional ownership view marks where
  the variable under the caret is live, borrowed and moved. It is approximate (syntax plus rust-analyzer's types, not
  the borrow checker) and labels its guesses as such.
- *Native GUI programs with a scripting loop*: for Craw, Haskell and OCaml form programs, a Debug run uses an
  interpreter for rapid iteration, and a Release build compiles and links them statically into a native program. Craw
  has its own interpreter; Haskell reloads in a GHCi session kept
  alive (about 0.25 s from edit to window on Windows, against 1.7 s for a native rebuild); OCaml runs as bytecode. Python
  forms reload while the program runs and package with PyInstaller.
- *For agents*: an MCP server exposes the IDE (open, edit, build, run, test, debug) to AI agents; the built-in assistant
  proposes changes as reviews you accept or reject per hunk.
- *A database workbench*: schema designer and diagram, visual query builder, schema and data compare, import and export,
  and data binding into designed forms with live data shown at design time.

## Status

Early: version 0.1, one primary platform.

- **Windows** is where it is developed and tested most, natively and through a Windows installer build.
- **Linux** works with GTK or in a terminal; it is tested less.
- **macOS** has not been tested.
- The test suite has about 5,100 tests, most of them driving the IDE headless. A handful depend on the environment
  (a live rust-analyzer, a debugger, file watching) and are not all green on every machine.
- Some parts are explicitly experimental: the terminal IDE, Craw, the ownership view, and the Android targets.

## Try it

You need stable Rust (edition 2024).

```sh
cargo run                                                  # the IDE (a Win32 window on Windows, GTK or text elsewhere)
cargo run -p final-forge --features tui -- --widgetset=tui # the IDE in a terminal
cargo run -p ccl --example hello                           # a small CCL program
```

With Nix (Linux, flakes enabled): `nix run .` starts the IDE and `nix run .#tui` the terminal IDE; see
`docs/src/guides/nix.markdown`.

The first build takes a while (the workspace has 23 crates and tree-sitter grammars for 40 languages).

## A short tour

The form designer with the component gallery:

<img src="docs/src/images/readme/designer-gallery.png" width="838" alt="The Component Gallery sample in the designer">

UML class diagrams drawn from the code:

<img src="docs/src/images/readme/class-diagram.png" width="838" alt="A class diagram: structs with their fields and composition between them">

The Bindings Manager checks every binding against its data source: two are OK, and the red row points at a field the source doesn't have:

<img src="docs/src/images/readme/bindings-manager.png" width="880" alt="The Bindings Manager: bindings grouped by source, with mode, format and status">

The data diagram (ERD) of a database:

<img src="docs/src/images/readme/data-diagram.png" width="838" alt="The data diagram of the Harbor Foods demo database">

A Craw form in the designer:

<img src="docs/src/images/readme/craw-form-designer.png" width="880" alt="A Craw form in the designer: the sign-in sample with its Structure tree and Object Inspector">

The same IDE in a terminal, form designer included:

<img src="docs/src/images/readme/terminal-ide.png" width="880" alt="The terminal IDE at 110 by 40 cells: the form designer and the docks">

## More

- The user manual is in [docs/src](docs/src) and inside the IDE (Help); [A tour of the IDE](docs/src/guides/ide-tour.markdown)
  is a good start.
- [CCL.md](CCL.md): how the object model was adapted, the widgetsets, the crates and their Cargo features.
- License: MIT.
