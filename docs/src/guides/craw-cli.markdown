# Craw command line

The `craw` program is the Craw compiler, interpreter, language server and
debug adapter in one executable. This page covers installing it, its command
line and the messages it prints. Final Forge finds and runs it as described in
[Craw in Final Forge](craw.markdown).

## Prerequisites

- [Rust](https://www.rust-lang.org/tools/install), stable channel (edition
  2024, so a recent toolchain: run `rustup update` if the build complains
  about the edition).
- `rustc` on your `PATH` — the `craw build`/`craw run` commands shell out to it
  to compile the transpiled Rust output


## Install the craw CLI

```sh
cargo install --path .
```

This installs `craw` to `~/.cargo/bin` (make sure that directory is on your
`PATH`). Verify with:

```sh
craw --version
```


## Usage

```sh
craw new <name>              # create a new project
craw run <file.craw>         # build and run a Craw file
craw run <file.craw> --release
craw build <file.craw>       # build without running
craw transpile <file.craw>   # transpile to Rust source

craw repl <file.craw>        # run a file in the interpreter
craw repl                    # interactive REPL
craw lsp                     # language server on stdio
craw dap                     # debug adapter on stdio
```


## One executable

Craw ships a single executable, `craw`, with four modes: the command line
(`craw run`, `craw build`, ...), `craw repl` (the interpreter, formerly
`crawler`), `craw lsp` (the language server, formerly `craw-lsp`) and
`craw dap` (the debug adapter, formerly `craw-dap`). The old names still work
when the executable is copied or linked under them: a file named `crawler`,
`craw-lsp` or `craw-dap` (any case, with or without `.exe`) behaves as that
tool and takes the same arguments as before.

The tools find CCL's C library in the installed runtime folder
(`ccl-runtime/<os>-<arch>/lib/dll/`, next to the folder holding `craw`), so no
second copy of it is needed beside them. This holds for programs built by
`craw build` too, when `CRAW_TOOLS_DIR` / `CRAW_HOME` point at the installed
`craw` folder. A copy beside the executable still wins when there is one.
Programs compiled before this change carry the old search and keep needing a
copy beside them.

A first argument of `repl`, `lsp` or `dap` selects a mode, so a script
literally named like one needs a way around it: compile it with
`craw run repl`, or interpret it with `craw repl repl` or `craw repl ./repl`.

`craw build`/`craw run` write the transpiled `.rs` and the compiled binary
into a `.craw/` directory next to the source file, keyed by build profile, so
switching between `craw run x.craw` and `craw run --release x.craw` always
rebuilds instead of silently reusing the wrong profile's binary.

Syntax errors are reported as `file:line:col: error: message` by both `craw`
and `craw repl`.


## Runtime errors

A runtime error (a type error, an index out of range, a missing key or
attribute, an undefined name, division by zero, a failed `?`, too deep a
recursion, ...) is reported the same way, with the source line, a caret under
the failing operator or name, and the call stack, innermost call first. The
process then exits with status 1 (`exit(n)` still exits with `n`):

```text
src/main.craw:7:13: error: IndexError: list index out of range (index 5, length 3)
7 |     return xs[5]
  |              ^
  at third (src/main.craw:7:13)
  at outer (src/main.craw:5:9)
  at <module> (src/main.craw:10:5)
```

* The path is the real file the code is in, also for an imported module
  (`pkg/shapes.craw`), written relative to the working directory like compile
  errors. Methods read `Class.method`, module functions `module.function`;
  lambdas are `<lambda>`, the code of a template or macro expansion is a frame
  named `<template name>` / `<macro name>`.
* A stack of more than 17 frames is cut to the 12 innermost and 4 outermost
  frames with a `... N more frames` line between them. The interpreter stops
  a runaway recursion with a `RecursionError` after 6000 nested calls.
* `craw repl` reports with the full stack. A program built by `craw build` reports
  the same thing when built with `--debug` (`craw run`'s default); a
  `--release` build keeps only the failing statement's position (its
  location marker costs one store per statement; the call stack costs a push
  and pop per call, which release builds leave out). Inside a *typed* (native
  Rust) function a release build reports the position of the call into it.
* A name or construct the Craw front end accepts but `rustc` rejects in the
  generated Rust is reported against the Craw source too: an undefined name
  as `file:line:col: error: NameError: ...`, anything else as `error:
  internal compiler error: rustc rejected the generated Rust: ... [.craw/x.rs:L:C]`
  at the Craw statement it came from.
* `craw dap` stops on an uncaught error as a DAP `exception` stop
  (`exceptionInfo` gives the message and the stack) with the stack frames
  carrying file, line and column and the locals of each frame.
* Integer `/` by zero is a `ZeroDivisionError` (it used to give `inf`);
  `÷` and `%` by zero are one too. Float division keeps IEEE semantics.


## Windows and forms (`import ui`)

`import ui` opens real native windows: a `Form`, `Button`, `Edit`, `Label`,
`ListBox`, menus, dialogs and the rest, each a `component` class with
`published` properties and events, backed by CCL (the Common Component Library
of Final Forge; GTK on Linux, Win32 on Windows). A `.crawform` file designed in
the IDE runs as a window, from `craw repl` and from a compiled program:

```python
import ui

def hello(sender):
    ui.message("Hello!")

form = ui.load_form("main.crawform")      # or build the tree in code
ui.run(form)
```

CCL is loaded at run time (`ccl.dll` / `libccl.so`), so nothing is
linked and programs that never open a window do not pay for it. See
[The ui library](craw-ui-library.markdown) for the components, the conventions
the designer relies on, how the library is found, and tests without a display
(`CRAW_UI_WIDGETSET=nogui`). The Craw tour (Help > Language Tours) has a forms lesson, and
the *Craw: Login Form (sample)* project is a ready-made login window.


## Android and Skia

`craw build --target android [--abi A] [--serial S] [--run] app.craw` builds an Android APK of a
program that uses `import ui` (Material controls included), and `craw run --widgetset=skia` runs it in a
Skia window. For the IDE side, see [Craw in Final Forge](craw.markdown#android-and-skia).

---
