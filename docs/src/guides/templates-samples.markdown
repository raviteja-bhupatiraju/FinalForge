# Templates and samples

**File > New Items...** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>N</kbd>)
is the gallery of everything Final Forge can create. A **Search** box at the top
searches every category, the tree at the left has **All languages**, one category for each
language that has templates (a template that uses two languages is under both) and
**Files**, the list shows the templates of the selected category and the pane at the right
describes the selected one. The sections below list what the Rust category holds. Pick
an item and click **OK** (or double-click it). New projects start in a
temporary folder; **File > Save** puts them where you choose.

![The New Items dialog](../images/new-items.png)

## The same starting points in every language

Every language's category in the left tree of New Items starts with the same
templates, in the same order, with the same names, and a separator below them;
the language's own templates follow. In **All languages** they are grouped by
type, so every language's *Application* is next to the others.

| Template | What you get |
|---|---|
| **Application** | the standard entry and an empty main form: `Form1`, 480 x 360, centered, with an empty paired unit |
| **Button and Event Demo** | that form with `Button1` (*Click me*) and `Label1` (*Ready*) whose `OnClick` handler is already written in the unit: it counts the clicks in the label (*Clicked 1 time*), so you can run it at once and see event handling work. Add components and handlers the same way (double-click an event in the Object Inspector) |
| **Console Application** | hello world, its first argument and an exit code |
| **Library** | a reusable library with one documented function and a test in the language's convention (`cargo test`, `go test`, `nimble test`, `zig build test`, `pytest`, CTest, `node --test`) |
| **Unit Test Project** | Go only: a module of table-driven tests, an example, a benchmark and a fuzz test |

Where a language cannot do a form, the closest honest analogue is offered under
the same name: **Web** has no CCL form, so its *Application* is an empty page and
its *Button and Event Demo* a page with a button, a label and a click handler;
**Python** cannot make CCL forms by itself, so its form templates are a Rust
program that Python scripts (Python4Rust: the handler is Python in
`src/handlers.py`), and *Python: CCL Direct (no Rust)* uses CCL's C library from
pure Python; **C++** uses CCL's C API (`ccl.h`) through CMake, linking the
prebuilt CCL C library (`libccl.a`, `ccl.lib`) (see [C and C++](cpp.markdown#forms-through-ccls-c-api)).
`docs/templates-consistency.md` in the repository has the full matrix.

Beyond those, **Nim** and **C++** have a **Skia / Material Gallery** template: a project whose form (`src/unit1.rfm`, open it in the
designer) shows the full control set in the Material look, with the handlers in the language, that runs in a Skia window and, with
`build-android.ps1`, as an Android app. See [Skia and Android from other languages](../ccl/guides/skia-languages.markdown) for what each
language supports and what was verified.

## Applications

Complete form programs, ready to run with <kbd>F9</kbd> and to change:

| Item | What you get |
|---|---|
| **Application** | a project with one empty form |
| **MDI Application** | a frame window with child document windows, File (New, Close, Exit) and Window (Cascade, Tile, Arrange Icons) menus |
| **Dynamic Package** | a crate of components with its `.rpk`, to install on the palette ([Component packages](component-packages.markdown)) |
| **Text Editor** | a Notepad: File, Edit and Format menus, a status bar, a prompt before losing changes |
| **CSV Editor (Spreadsheet)** | open, edit and save CSV in a grid; add and delete rows and columns, sort, sum and average |
| **File Explorer** | a folder tree beside a file list, an address bar and Up |
| **Web Browser** | a WebView with back, forward, reload, home and an address bar |
| **Address Book** | contacts with a searchable list and a card, saved to a file |
| **Chart Dashboard** | an editable grid of sales and costs with charts that follow it |
| **Setup Wizard** | wizard pages with Back / Next / Finish |
| **Calculator**, **Unit Converter**, **Stopwatch**, **Pomodoro Timer** | small utilities (buttons sharing handlers, convert as you type, timers, a tray icon) |
| **Paint** | drawing with the mouse on a paint box: colors, pen width, undo |
| **Game: Tic-Tac-Toe**, **Game: Snake** | games with a computer player, a timer and keyboard control |

## Templates

The page starts with the professional templates: a **Modern Main Window** project, and a **Splash Screen**, **About Box**, **Modern Wizard Dialog** and **Settings Dialog** for the open project ([Professional templates](professional-templates.markdown)).

Rust projects without forms, each with a README: a **Console
Application** (clap, anyhow), **Library**, **Dynamic Library (C
ABI)**, **C Library with Header (cbindgen)**, **Python Extension
(PyO3)**, **WebAssembly Library (wasm-bindgen)**, **Procedural Macro**,
**REST API Server (axum)**, **Command-Line Tool with Subcommands**, **TCP
Chat Server (tokio)**, **WebSocket Chat Server (axum)**, **HTTP Client
(reqwest)**, **Terminal UI (ratatui)**, **2D Game (macroquad)**, **Desktop
GUI with egui**, **SQLite Database Program**, **CSV Data Processing**,
**Cargo Workspace**, **Library with Benchmarks (criterion)**, **Node.js
Native Addon (napi-rs)**, **Lua Module (mlua)**, **Background Service (tokio + tracing)**,
**Scriptable Program (Rhai)**, **Plugin Host (libloading)**, **File
Watcher**, **Expression Calculator**, **Library with Error Types
(thiserror)**, **Serde Data Model**, **Async Library (tokio)**, **Parallel
Computing (rayon)**, **Library with Property Tests (proptest)**, **Image
Processing Tool**, **Static Site Generator (Markdown)**, and the previews
**Nim: Console Application** and **Zig: Console Application** (see
[Polyglot programming](polyglot.markdown)).

The other languages' templates are listed with their chapters. Beyond the four starting points:
**Go**: HTTP Server and Command-Line Tool; **C and C++**: CCL Direct (no Rust) and C Console Application (C23);
**Python**: CCL Direct (no Rust) and Console Application (Pixi); **Haskell**: Cabal Package with tasty Tests;
**OCaml**: dune Project with Alcotest; **Craw**: Components and Forms and Login Form (sample);
**Web**: Greeting Page (HTML, CSS, JavaScript). See [Go](go.markdown), [C and C++](cpp.markdown),
[Python](python.markdown), [Haskell](haskell.markdown), [OCaml](ocaml.markdown), [Craw](craw.markdown)
and [HTML, CSS and JavaScript](web.markdown).

Native modules for interpreted languages, written in Nim and Zig, each
with tests in the host language: **Nim: Python Extension (nimpy)**,
**Zig: Python Extension (C API)**, **Nim: Node.js Addon (N-API)**, **Zig:
Node.js Addon (N-API)**, **Nim: Lua Module (C API)** and **Zig: Lua
Module (C API)** (see [Extensions for interpreted
languages](polyglot.markdown#extensions-for-interpreted-languages)).

**Android**: **Android App (CCL, Skia)**, **Android List App (designed form)** and **Android Gallery (CCL, Skia, all
controls)**: CCL apps on the Skia widgetset whose screens are designed forms (`forms/MainForm.rfm` with its unit
`forms/MainForm.rs`), styled `Material Light` and made of the Material controls, which have their own Tool Palette page.
The project opens in the Form Designer; right-click the form > Preview as shows it as a phone or a tablet. The gallery
is a form per page (Material, Modern, Classic, Data, Dialogs, All controls) and a navigation shell that switches between
them (a bottom bar in portrait, a rail in landscape). Each project has `build-android.ps1`/`.sh`, a manifest and a
desktop `src/bin`; the Run target drop-down runs it on an emulator or a device. See
[Android apps](../ccl/guides/android.markdown) in the CCL documentation.

## Samples

![The Component Gallery sample (Windows11 Dark style): tabs from Basics to Packages, the Basics tab's Standard page with its toolbar, a menu bar and a status bar](../images/gallery-dark.png)

| Sample | Shows |
|---|---|
| **Sample: To Do App** | a check list of tasks kept in a file, with menus, a status bar and a tray icon with its own menu |
| **Sample: Python Lab** | Python inside a Rust program: a console, ten examples, Rust functions and variables shared with Python (needs Python 3.10 or newer installed) |
| **Sample: Component Gallery** | every CCL component by tab (Basics, Inputs, Lists and Grids, Layout, Rich Text and Code, Data, Charts, Services, Media and Web, Themes, Access and i18n, Packages): dialogs, printing, notifications, validators, a data grid, a web view, a code editor... Its Charts tab shows a note that charts are the Charts package ([Charts](charts.markdown)); `samples\charts` has the charts themselves |
| **Sample: Polyglot (Rust + Zig + Nim)** | a Rust form whose pixels a Zig library filters and whose text a Nim library analyzes, linked statically; Rust fallbacks when Zig or Nim are not installed (see [Polyglot programming](polyglot.markdown#rust-zig-and-nim-in-one-program)) |
| **Haskell samples** (27) and **OCaml samples** (23) | complete cabal and dune projects in each language's category (named *Sample: ...*), with READMEs, exercises and tests; three of each have windows (see [Haskell](haskell.markdown#samples) and [OCaml](ocaml.markdown#projects)) |
| **Tour: Learn Rust / Nim / Zig / Go / Craw** | tutorial projects of lessons that go through the whole language, with exercises and checks; they go in a folder you choose rather than the temporary one (see [Learning a language with the tours](language-tours.markdown)) |

![The To Do sample running](../images/app-todo.png)

The samples' sources are also in the `samples` folder of the Final Forge
sources (`samples\todo`, `samples\python_lab`, `samples\gallery`,
`samples\polyglot`, and `samples\charts`, a program that shows the [Charts](charts.markdown) package).

## Files

Added to the open project:

- **Form**: a new form, created when the program starts.
- **Inherited Form**: a form built on another one
  ([Visual form inheritance](form-inheritance.markdown)).
- **Data Module**: a container for non-visual components forms share.
- **Frame (User Component)**: a reusable piece of a form; you choose
  which properties and events it exposes, and it appears on the palette's
  Project page.
