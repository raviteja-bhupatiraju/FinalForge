# CCL – the Common Component Library

CCL, the Common Component Library, is the component library behind **Final Forge** (*The IDE is dead. Long live the IDE.*), the IDE for native code, built for people and their agents.
It is written in Rust and used from every language Final Forge supports: Rust programs use the crate, and C, C++,
Python, Go, Nim, Zig, OCaml, Haskell and Craw programs use its C library (`ccl.dll`, `libccl.so`) through the bindings
in `bindings/`.

A component framework in the spirit of **Lazarus / LCL** and the **JEDI VCL**,
re-thought for Rust.  It keeps the vocabulary a Delphi or Lazarus developer
knows – components with owners, controls with parents, forms, published
properties, events, `.rfm` streaming, widgetsets, menus, actions, timers,
dialogs, grids, app storage, validators, form placement, and a form
designer – but adapts the object model to what Rust is good at (ownership,
traits, generics, enums, closures, threads with `Send`) and avoids what it
is bad at (class hierarchies, aliased mutable pointers, runtime type
information).

It builds with stable Rust.  The GUI core has no dependencies; the rest
is behind Cargo features, so an application compiles only what it uses:

| Feature | What it adds | Pulls in |
|---|---|---|
| (none) | the controls, forms, `.rfm` loading, the widgetsets | nothing |
| `skia` | the Skia widgetset: the same painted look on Windows, Linux, macOS and Android (see `docs/src/ccl/guides/skia.markdown`) | skia-safe (prebuilt binaries), winit and softbuffer; `android-activity` on Android |
| `tui` | the terminal widgetset: the same forms in a modern terminal (24-bit color, box drawing, mouse), Windows, Linux and macOS (see `docs/src/ccl/guides/tui.markdown`) | crossterm, unicode-width |
| `code-editor-core` | `CodeEdit` (editing, search, completion, hovers), every language as plain text | ropey, tree-sitter, regex, nucleo-matcher, pulldown-cmark |
| `code-editor-rust`, `code-editor-python`, ... | highlighting for one language (one feature per `CodeLanguage`, `CodeLanguage::cargo_feature` names it; `code-editor-nim` for Nim) | that language's tree-sitter grammar (0.1-5 MiB of parse tables each) |
| `code-editor` | `code-editor-core` with every grammar but Nim's: Rust and 36 other languages | all the grammars (about 40 MiB) |

Final Forge, the IDE (designer window, code tabs, language servers, builds),
is built on CCL.  The repository is one Cargo workspace of 23 members under
`crates/`, so `cargo run` at the root starts Final Forge (`crates/final-forge`,
the only binary; `packages/` holds component packages that are workspaces of
their own):

| Crates | Role |
|---|---|
| `ccl`, `ccl-macros`, `tree-sitter-nim` | the component library, its proc-macros (`#[ccl::handlers]`, `#[derive(Component)]`) and the Nim grammar for its code editor |
| `forge-l10n`, `forge-pkg`, `forge-vsctheme`, `forge-sql` | leaf libraries below the designer: translations, package registries, VS Code theme import, SQL tools |
| `forge-kit` | the project machinery: toolchains, builds, language servers, debugging clients, remote work |
| `forge-core`, `forge-shell` | the designer and IDE core; the IDE window, panes and features |
| `forge-feat-db`, `forge-feat-tools` | feature crates above the shell (database and tools features) |
| `forge-lang-cpp`, `-craw`, `-go`, `-haskell`, `-nim`, `-ocaml`, `-python`, `-rust`, `-web`, `-zig` | one crate per language, registered by the program at start |
| `final-forge` | the executable and the library (`final_forge`) that re-exports the paths above |

Applications never link the IDE: they take CCL, statically (an rlib, no DLL).  Projects
the IDE creates depend on `ccl = { path = ..., default-features = false }`
(adding `"code-editor-core"` and the grammar of each language its
`CodeEdit`s use, such as `"code-editor-rust"`, when a form has a `CodeEdit`;
a project that still asks for `code-editor` builds as before), and
the IDE brings an older project's `Cargo.toml` to that form when it saves
or builds it.  The path is CCL's folder as the `CCL_PATH` environment
variable names it (the IDE's own CCL when it is not set, which the IDE
then sets for the programs it starts): Cargo does not expand variables in
`Cargo.toml`, so the IDE rewrites an absolute `ccl` path that is not
`CCL_PATH` (a project from another machine, or CCL moved) when it opens,
saves or builds the project, and `final-forge --sync-ccl <folder>` does
the same for command-line builds.  Set `CCL_PATH` once for your account
(`setx CCL_PATH <your FinalForge checkout>\crates\ccl`, or Tools > Options > Environment >
Set CCL_PATH) and `cargo build` works in any project.  Nim and Zig
projects build their CCL runtime from `CCL_PATH` too.  Widgetsets ship
with it: a **Win32** backend (real windows, native common controls,
double-buffered GDI painting, native menus, scroll bars, tooltips and common
dialogs), **GTK 3**, **Qt 6**, **Skia** and a terminal one (`tui`) behind
Cargo features (see `docs/src/ccl/guides/platforms.markdown`), a headless one
for tests and services, and a character-grid one for the text demos.
**Final Forge**, the IDE, is a single window in the modern Delphi
layout, with a Win32 form designer that edits anchors visually and a
VS Code-style Rust editor backed by rust-analyzer.  It also runs in a terminal: `final-forge --widgetset=tui`
(or the `final-forge-tui` launcher, which the Windows installer puts in the Start Menu), with the form designer,
icons, menus and dialogs fitted to the character grid (`docs/src/ccl/guides/tui.markdown`, and
"Working on the terminal front end" in `CONTRIBUTING.md`).

```
cargo test                                   # CCL and Final Forge, headless
cargo test -p ccl                            # CCL alone
cargo test -p final-forge --test suite ide_rust_analyzer -- --ignored   # the IDE with a real rust-analyzer
cargo run -p ccl --example lsp_smoke                # the LSP client against rust-analyzer
cargo run                                    # Final Forge, the IDE (a Win32 window on Windows, text elsewhere)
cargo run -p final-forge --features tui -- --widgetset=tui   # the IDE in this terminal
scripts\final-forge.cmd                        # the same, release build
cargo run -- examples/main.rfm
cargo run -p ccl --example hello -- "type Ada" "key Enter"
cargo run -p ccl --example rfm_form -- "type Grace" "key Enter" quit
cargo run -p ccl --example extra_demo -- "type 42" "click Validate" "click Start" "wait 400" quit
cargo check --target x86_64-pc-windows-gnu   # the Win32 backend, from any host
```

Final Forge:

```text
+-- menu: File Edit View Search Run Help -----------------------------------------+
+-- tool bar: new open save save-all | undo redo | cut copy paste del | align | run
| Structure        |[Design][Form1.rfm][unit1.rs x][main.rs x]| Projects        |
| (tree + icons)   |  +-[ Form1 ]-----------+                 | v src           |
|==================|  | File  Edit          |                 |     main.rs     |
| Object Inspector |  | the designed form   |                 |     unit1.rs    |
| [Button1: TBut v]|  | (or a code tab:     |                 |=================|
| [search]         |  |  the Rust editor)   |                 | Tool Palette    |
| [Properties|Ev.] |  +---------------------+                 | [search  ][+][-]|
| Name     Button1 |[Messages][Problems][Output][Search Results]| v Standard      |
| Align   alNone v | [rustc Error] unit1.rs(12,5): E0425 ...  |   Button ...   |
+-- status bar: Ln/Col | size | modified | message | rust-analyzer: ready -----+
```

## How the object model was adapted

| Delphi / Lazarus / JVCL                         | CCL                                                                                   |
|-------------------------------------------------|---------------------------------------------------------------------------------------|
| class inheritance (`Button = class(TControl)`)  | a struct embedding a base struct (`ControlBase`) + traits whose *default methods* are the virtual methods |
| `TComponent` owner tree of raw pointers          | one arena, the `Registry`, addressed by generational `ComponentId`s / typed `Handle<T>` |
| `FreeNotification`, dangling pointers            | a stale id simply resolves to `None`; `Component::notification` still fires for logic, once per freed component, to every component outside the subtree being freed (one batched pass per `destroy`) |
| `published` + compiler RTTI                      | the `Reflect` trait generated by the `published!` macro; `Value` is the dynamic type   |
| `.rfm` streaming, `TReader`/`TWriter`, fix-ups   | `rfm::load_into` / `rfm::write`; references fixed up after load; defaults detected by comparing with a fresh instance |
| `procedure(Sender: TObject) of object`           | `Event<A>`: closures, multicast for free, bindable by name through a `MethodTable`    |
| global `Application`, `Screen`                   | an explicit `App` passed to every handler and hook                                     |
| `TControl` vs `TWinControl` (HWND or not)        | one `Control` trait; `native_kind()` tells a native widgetset what to create          |
| LCL: Win32 emulation (`HDC`, `HWND`) + `TWSxxx` classes | one push-based `Widgetset` trait; the Win32 layer is gone                         |
| `JvExControls`: the same 40 hooks pasted into every base class | default trait methods, written once                                        |
| `MainMenu`/`PopupMenu`/`MenuItem` with `MenuItem.Parent` | the same tree, nested by `set_parent_component`, rebuilt natively per form   |
| `TCustomGrid` → `TDrawGrid` → `StringGrid`      | one custom-drawn `StringGrid`                                                         |
| `OpenDialog.Execute` via `GetOpenFileName`      | `OpenDialog::execute` → `Widgetset::file_dialog` (Win32: `GetOpenFileNameW`)           |
| `TJvAppStorage` with RTTI `WritePersistent`      | `extra::AppStorage` over `Reflect`, back-ends behind `StorageBackend`                    |
| `TJvFormStorage` hooking the window procedure    | subscribes to the form's `OnShow`/`OnClose` (multicast events)                        |
| `TJvValidators` reading properties via `Variant` | `extra::Validators` reading `Value`s through `Reflect`                                     |
| `TJvThread` + `Synchronize`                      | `extra::ThreadComponent`; the worker's only road back to the UI is a `Send` closure      |
| the Lazarus IDE: floating designer, inspector, palette | one `designer::ide::Ide` form with docked panes and the form embedded in it     |
| integer messages with untyped `WParam`/`LParam`  | `enum Message` with typed payloads; `&mut` args give `var` parameter semantics        |

### The one rule to remember: the take-out rule

Rust forbids two mutable paths to the same object.  Delphi relies on exactly
that (a button's `OnClick` handler is a method of the form that also owns the
button).  CCL resolves it by *taking a component out of the registry* for the
duration of any call into it:

* every hook (`wnd_proc`, `click`, `resize`, `notification`, …) receives
  `&mut self` **and** `&mut App`;
* every event handler receives `(app, sender, args)`; the sender is the
  component firing the event, by exclusive reference;
* while it is out, `app.get(id)` for that component returns `None`.
  Everything else is reachable.  Destroying a taken component is deferred,
  and `App::defer_until_back` runs work once it is back.

That is the whole price.  In exchange there are no `RefCell` borrow panics,
no `Rc` cycles, no dangling pointers, and handlers can create and destroy
components freely.

### Deferred side effects

Setters such as `set_bounds`, `set_visible`, `set_caption` only record the
change and mark the control dirty.  `App::sync` (run after every message,
and by `App::pump` in tests) re-aligns parents, applies auto-size, pushes the
state to the widgetset and dispatches `Size`/`Move`/`ShowWindow`/… messages,
which run the hooks and fire the `OnResize`-style events.  This is where LCL's
`RequestAlign`/`AdjustSize` machinery converges anyway, and it keeps setters
free of borrow-checker entanglement.

## The Win32 widgetset

`widgetsets::win32::Win32Widgetset` (compiled on Windows only;
`widgetsets::default_widgetset` picks it automatically) maps:

* top-level forms → a registered `CCLForm` class, with `AdjustWindowRectEx`
  so that `Width`/`Height` are client sizes, `SetMenu` for the main menu,
  `WM_CLOSE` → `OnCloseQuery`/`OnClose`, `WM_SIZE`/`WM_MOVE` → bounds;
* `Button`, `CheckBox`, `RadioButton`, `Edit`, `Memo`, `ListBox`,
  `ComboBox`, `ProgressBar` → `BUTTON`, `EDIT`, `LISTBOX`, `COMBOBOX`,
  `msctls_progress32`, subclassed with `SetWindowSubclass` so that focus
  changes and navigation keys (Tab, Enter, Esc, shortcuts) reach the
  application while typing stays native; `WM_COMMAND` notifications become
  `NativeTextChanged`/`NativeSelectionChanged`/`Click` messages;
* everything else (`Panel`, `GroupBox`, `Label`, grids, trees, list views,
  tab controls, embedded forms, custom controls) → a `CCLCtrl` window
  painted through `Control::paint` into a memory bitmap and copied in one
  go (no flicker), with the cursor of the control under the mouse
  (`WM_SETCURSOR`), the wheel routed to the control under the mouse, and
  hover tracking (`TrackMouseEvent`);
* `NativeKind::ScrollBox` → native scroll bars (`SetScrollInfo`,
  `WM_HSCROLL`/`WM_VSCROLL`) with the children clipped to the client area;
* `NativeKind::Overlay` (the designer surface) → no covering window: native
  controls that are `csDesigning` hand the mouse to the application, and
  the overlay's marks (handles, anchors, guides) are small windows above
  everything – Delphi's grab-handle arrangement;
* high-DPI displays → the process is DPI aware; CCL keeps working in
  logical 96 DPI pixels (so `.rfm` files and layouts do not change) and the
  widgetset maps them to device pixels at the boundary: window rectangles,
  mouse positions, fonts created at the real DPI, and a canvas that snaps
  every edge to device pixels, so at 200 % text is sharp and lines are two
  pixels wide instead of a stretched bitmap (pixel-art glyphs are upscaled
  with Scale2x);
* the clipboard → `CF_UNICODETEXT` (`App::clipboard_text`,
  `App::set_clipboard_text`);
* hints → a tooltip popup after `HintPause`, following `ParentShowHint`;
* menus → `CreateMenu`/`AppendMenuW`/`TrackPopupMenu`; dialogs →
  `MessageBoxW`, `GetOpenFileNameW`/`GetSaveFileNameW`, `ChooseColorW`,
  `SHBrowseForFolderW`; modal forms → `EnableWindow` on the others; timers →
  the application's idle cycle with `MsgWaitForMultipleObjects` timeouts.

The bindings are hand-declared in `widgetsets/win32/ffi.rs` (no
dependencies).

## The GTK widgetset

`widgetsets::gtk::GtkWidgetset` (the `gtk` feature) runs CCL on GTK 3: on
Linux, and on Windows too.  GTK is loaded when the program starts
(`libloading`), so building needs neither GTK nor pkg-config, and nothing
is linked that the machine lacks.  It maps:

* top-level forms → a `GtkWindow` with the menu bar (`GtkMenuBar`, `&`
  mnemonics and shortcut labels) over a client `GtkFixed`;
* `Button`, `CheckBox`, `RadioButton`, `Edit`, `Memo`, `ListBox`,
  `ComboBox`, `ProgressBar` → `GtkButton`, `GtkCheckButton`,
  `GtkRadioButton`, `GtkEntry` (with `TextHint` as placeholder),
  `GtkTextView`, `GtkListBox`, `GtkComboBoxText`, `GtkProgressBar`; a style
  sheet removes the theme's minimum sizes, so they have the designer's;
* everything else → a `GtkFixed` with a window of its own, painted by the
  control on a cairo canvas with Pango text (`gtk::canvas::CairoCanvas`);
* mouse input from the form's client in its coordinates, hit-tested by the
  application (so the designer works as on Win32), keys seen first at the
  window (a native widget gets those its control wants), popup menus,
  message boxes, native file choosers, the color chooser, the clipboard,
  tray icons (`GtkStatusIcon`; balloons through the desktop's
  notifications), hints and drag images.

`widgetsets::default_widgetset` picks GTK on Linux (with the feature),
Win32 on Windows unless the program is built with `prefer-gtk`;
`CCL_WIDGETSET=gtk|win32|text` overrides either way (Final Forge itself
runs on GTK with `CCL_WIDGETSET=gtk`).  `CCL_GTK_TRACE=1` prints what GTK
reports.

On Windows the GTK runtime is a folder used where it is, never installed:
`CCL_GTK_RUNTIME`, a `gtk` folder beside the program (installers put it
there), the program's own folder, or the one Final Forge fetched
(Project > Fetch GTK Runtime: the newest gvsbuild GTK 3 bundle, MSVC
builds, downloaded once; the 60 MB a program needs kept in
`%LOCALAPPDATA%\FinalForge\gtk3-<version>`).

Projects choose with Project > Use GTK Widgetset (`[package.metadata.
final-forge] widgetset = "gtk"`, which turns on `prefer-gtk`); every
project's CCL uses GTK on Linux and the other Unix systems anyway (a
`[target.'cfg(not(windows))'.dependencies]` entry Final Forge keeps).

## The designer and Final Forge

`designer::ide::Ide` is one form laid out like Delphi 12: a menu bar and a
tool bar with icons; the structure tree and the object inspector on the
left; the tool palette on the right (search box, Expand All / Collapse All buttons, categories); splitters between the panes; Design
and `.rfm` text tabs in the center (edit the text and switch back to apply
it; text with an error stays in the tab and the form is left as it was); and a status bar with position, size and modified state.  The
designed form is *embedded* (`App::embed_form`) in a scrolling
`DesignHost` that draws window chrome around it (caption, buttons, and its
main menu bar), under a `DesignSurface`.  Everything is built from
ordinary CCL controls, so the IDE runs on every widgetset.

**Designer.**  Selection by click, Shift+click, rubber band (Ctrl+drag
inside a container); move with alignment guide lines to sibling edges and
centers and grid snapping; resize by handles, and the form itself by its
right/bottom edges; components placed from the palette by click (default
size), by dragging out their bounds, by double click, or by dragging the
class from the palette and dropping it into the container under the mouse (a tab sheet goes
on its page control, a tool button on its tool bar).  While a class is
dragged its icon follows the pointer on a translucent card, and the form
outlines the new control at its default size where it will land (red where
it cannot go); Escape cancels the drag; page control tabs
turn at design time; non-visual components as icon boxes that can be
dragged; Delphi keys (arrows select the neighbor, Ctrl+arrows move 1px,
Ctrl+Shift+arrows a grid step, Shift+arrows resize, Tab cycles, Escape
selects the parent, Del deletes); cut/copy/paste through the system
clipboard as `.rfm` text (pasted components get fresh names, and
references between them follow the renames); align lefts, tops,
rights, bottoms, centers, center in window, space equally, same / smallest
/ largest size; bring to front / send to back; a tab order dialog; and the
component verbs of Lazarus component editors in the context menu (Add /
Delete / Next page, New tool button / separator, Edit Items, Test dialog,
Menu Designer).  Unlimited undo/redo; each step is an `.rfm` snapshot, and
undoing back to the saved state clears the modified mark.  A file that
does not load leaves the designed form untouched.

**Unsaved work.**  New, Open, New Project, Exit and closing the window ask
to save a modified form; Save As asks before overwriting a file and
brings the form's handler file along; when the `.rfm` changes on disk
while the form has unsaved changes, the IDE asks before reloading.

**Visual anchors.**  The selected control shows its anchors as dashed
lines and four pins.  Click a pin to toggle that anchor; drag a pin onto a
sibling to glue the side to its nearest edge (`AnchorSide`, with the
`BorderSpacing` that keeps the control in place); circular glue is refused,
as in Lazarus' anchor editor.

**Object inspector.**  Properties / Events tabs, a component selector, a
search filter and a description pane; check boxes for booleans and set
members; every list-valued row shows its drop-down button, and one click
opens the list (an event's list opens from its button, so a double click
still creates the handler); drop-down lists for enumerations, references (filtered by
property: `Images` lists image lists), colors (with the color dialog) and
event names; nested objects and sets open into sub-rows; non-default values
in bold; double click cycles an enumeration; "Reset to Default"; editing
several selected components at once; "..." dialogs for string lists and a
Lazarus-style collection editor (items in a list, the selected item in an
inspector grid); a menu designer (the item tree with add / sub-menu /
separator / move / delete, the selected item in a grid).

**The code editor.**  Code opens in tabs beside Design and the form
text (a dot marks unsaved changes, the close box, a middle click or Ctrl+F4
closes, File > Close All closes them all, File > Revert Changes goes back to the
file on disk, Ctrl+Tab cycles); the Projects tree lists the project folder (honoring
`.gitignore`), File > Open Folder picks another.  The editor
(`extra::CodeEdit`) works like VS Code: tree-sitter highlighting with
rust-analyzer's semantic colors on top, multiple cursors (Alt+Click,
Ctrl+D, Ctrl+Alt+Up/Down), auto-closing brackets and quotes, smart indent,
Ctrl+Shift+I / U block indent, Ctrl+/ comments, Alt+Up/Down moving lines, folding, indent guides, a minimap,
inlay hints, error squiggles and a find/replace bar (Ctrl+F, Ctrl+H, F3,
regular expressions).  rust-analyzer (found on the PATH or through rustup)
starts for the project's `Cargo.toml` and gives completion as you type
(with snippets and auto-imports), hover, signature help, F12 / Ctrl+Click
go to definition, Shift+F12 references, Ctrl+F12 implementations, F2
rename, Shift+Alt+F format, Ctrl+. quick fixes, Shift+Ctrl+O and Ctrl+T
symbols, and a Problems pane that `cargo check` fills on every save.
Ctrl+P opens a file by fuzzy name, Shift+Ctrl+P runs any command,
Shift+Ctrl+F searches the project, Ctrl+G goes to a line, Alt+Left/Right
go back and forward.  View > Open in VS Code is still there.  Besides Rust,
other files are highlighted (no IntelliSense) through the published
tree-sitter grammars: C, C++, C#, Java, JavaScript/JSX, TypeScript/TSX,
Python, Go, Pascal/Delphi, PHP, Ruby, Lua, Swift, Zig, Haskell, Scala,
Dart, Elixir, R, SQL, Bash, PowerShell, Batch, HTML (with its scripts and
styles), CSS, XML, Markdown (with fenced code), JSON, TOML, YAML, INI,
Makefile, CMake, Protocol Buffers and diffs.

In `Cargo.toml`, typing a dependency's name completes it from crates.io
(the entry comes with the latest version: `serde = "1.0.229"`), and inside
a version's quotes the crate's versions are offered, newest first (from
the crates.io index; `curl` fetches them).  `.rfm` text (the form's text
tab and `.rfm` files) completes class names after `object Name:`, a
class's properties (and `Font.`'s), enumeration, set and boolean values
and handler names, and marks as you type what would not load: syntax
errors, unknown classes and properties, values a property cannot take,
duplicate names and a missing `end` (`designer::rfm_assist`).

**Handlers.**  Double-click an event (or a component): the IDE names the
handler Delphi-style (`Button1Click`, `FormCreate` for the form's own
events), adds a Rust stub and its registration to `unit1.rs` next to
`unit1.rfm` (`designer::codegen`) and opens it in a code tab with the
caret in the stub.  Unsaved edits in that tab are kept: the IDE saves
them first and the change it makes can be undone in the editor.  The
stub's argument type is the one the event really has (found by binding a
trial handler, so `TreeView.OnChange` gets `TreeNodeArgs`).  An event's
drop-down lists the form's handlers with the same arguments, so one
handler can serve several events.  Renaming a handler in the inspector
renames its function and registration; clearing it removes the stub only
if it is still empty – code you wrote is never deleted.  F12 (View >
Toggle Form/Unit) switches between the form and its unit (in code F12
goes to the definition under the caret, and to the form when there is
none); Alt+F12 shows the form as text, as in Delphi.  The IDE watches
the project folder and reloads files changed on disk at once, so VS Code
works beside it: File > VS Code > Open Project in VS Code
(Shift+Ctrl+Alt+V) and Open File in VS Code (Shift+Alt+V, at the caret)
hand over, and what VS Code saves shows up here (a tab with unsaved
changes gets a Reload / Keep Mine / Compare bar instead).

**Projects and running.**  File > Open Project… (Ctrl+F11) asks for the
project's folder and opens its form in the designer (a choice when it
has several), the folder in the Projects tree, rust-analyzer on it;
File > Reopen lists the last ten projects (`%APPDATA%\Final
Forge\settings.txt`); File > Open File… opens a form or any code file;
`scripts\final-forge.cmd <folder>` opens a project from the command line.
File > New Project… makes a Cargo project in a
folder you pick (`Cargo.toml` with CCL as a path dependency, `src/main.rs`
that registers the handlers and loads the form, `src/unit1.rfm`,
`src/unit1.rs`).  Run > Run (F9) saves everything, adds a stub for every
event the form uses that has none yet, and builds the project in the
background (`cargo build --message-format=json`, `designer::build`).  As
in Delphi, the Messages pane under the designer follows the build line by
line (`Compiling ...`, `[rustc Error] unit1.rs(12,5): E0425 ...`, then
`Failed.` or `Success.` with the elapsed time); double-click a message to
open its line.  A good build runs with its output in the Output pane.
The Debug / Release box at the right of the status bar switches Compile
and Run to optimized builds (remembered between runs); a project's
`Cargo.toml` gets a release profile that optimizes everything for speed
(`opt-level = 3`, fat LTO, one codegen unit) and strips symbols for size.
Run > Parameters… sets the program's command line.  The programs are windowed
(`#![windows_subsystem = "windows"]` in the generated `main.rs`): no
console window opens with them, inside the IDE or out.
Ctrl+F9 compiles without running, Ctrl+F2 (Program Reset) stops the
program or the build, and Run > Preview Form (Shift+Ctrl+F9) shows the
form inside the IDE without code.  File > Save All (Shift+Ctrl+S) saves
the code tabs, the form, its unit (a stub for every handler the form
names) and the project: `Cargo.toml` and `src/main.rs` are written when
missing, and a form not yet in a project is offered one, as Delphi asks
where to save the project the first time.

Edit > Lock Controls keeps the designer from moving or resizing controls,
and F11 goes to the Object Inspector and back, as in Delphi.

The IDE is also scriptable through text commands (`new Button 40 40`,
`select Button1`, `set Caption OK`, `move 8 0`, `anchor right`,
`anchor left Button1 right`, `align lefts`, `copy`, `paste`, `undo`,
`save form.rfm`, `run`, `handler OnClick`, `props`, `tree`, `rfm`), which is how the tests
drive it.

## A form in code

```rust
use ccl::prelude::*;

#[derive(Default)]
struct MainForm {
    form: FormBase,                 // composition instead of subclassing
    name: Option<Handle<Edit>>,
    counter: u32,
}
impl_component!(MainForm, class = "MainForm", form = form);
published! { impl MainForm { @base form; } }
impl Control for MainForm {}
impl FormControl for MainForm {}

impl Component for MainForm {
    fn after_construction(&mut self, app: &mut App) {   // the constructor body
        let me = self.id();
        let edit = app.create_control::<Edit>(Some(me), me);
        let button = app.create_control::<Button>(Some(me), me);
        app[button].set_caption("Greet");                  // typed accessors, Delphi style
        app[button].on_click.set(move |app, _sender, _| {
            let name = app[edit].text().to_string();
            let form = app.get_mut::<MainForm>(me).unwrap();
            form.counter += 1;
            println!("hello {name} #{}", form.counter);
        });
        self.name = Some(edit);
    }
}

fn main() {
    let mut app = App::new(ccl::widgetsets::default_widgetset(Vec::new()));
    app.create_form::<MainForm>();
    app.run();
}
```

### Event handlers

Each unit declares its form's components the way a Delphi form class
declares `Edit1: Edit`, and Final Forge keeps the list in step with the
designer.  Handlers are methods of the form, as in Delphi: `self` is the
form's view of the application, with an accessor per component, and the
sender is typed.  `#[ccl::handlers]` registers each method under the
name the `.rfm` uses (`button1_click` is `Button1Click`;
`#[handler("OKClick")]` names another):

```rust
ccl::form! {
    pub Form1 {
        Edit1: Edit,
        Button1: Button,
    }
}

#[ccl::handlers]
impl Form1 {
    /// Handles `OnClick` (`Button1Click` in the form).
    fn button1_click(&mut self, sender: &mut Button) {
        sender.set_caption("Clicked!");      // the button itself
        self.Edit1().set_text("Hello");      // another control: `self.` completes the names
        self.terminate();                    // still the App
    }

    /// An event with arguments takes them last.
    fn edit1_key_press(&mut self, sender: &mut Edit, args: &mut KeyPressArgs) {
        args.ch = args.ch.map(|c| c.to_ascii_uppercase());
    }
}
```

Everything is ordinary Rust that rust-analyzer sees through: the
methods, the accessors and `self.` completion.  `self.controls()` gives
the components as handles (`self.controls().Edit1`, for closures and
timers) and the form itself (`self.controls().form`).  Units Final Forge
wrote before (free functions registered with
`methods.register_form("Button1Click", button1_click)`) keep working,
and new handlers go where the unit's style says.

Without the struct, `ccl::find!(app, sender, Edit1: Edit)` finds a
control by name; a handler shared by components of different classes
keeps `sender: &mut dyn Component`.  For forms built in code, `ccl::on!`
sets a handler with a typed sender:

```rust
ccl::on!(app[button].on_click, |app, sender: Button| sender.set_caption("Clicked!"));
```

## Databases

The Data Access page has datasets for local data and database servers,
each a cargo feature so a program links only what its forms use (Final Forge turns on the
features a form's classes need):

| Component | Feature | Data | Changes |
|---|---|---|---|
| `CSVDataSet` | `db-csv` | a CSV file; `Separator` is `sepComma`, `sepTab` (TSV), `sepSemicolon` or `sepPipe` | rewrite the file |
| `ParquetDataSet` | `db-parquet` | a Parquet file | rewrite the file |
| `SQLiteConnection` + `SQLiteTable` / `SQLiteQuery` | `db-sqlite` | a table / a `SELECT` | by `rowid` / read-only |
| `PostgreSQLConnection` + `PostgreSQLTable` / `PostgreSQLQuery` | `db-postgres` | a PostgreSQL server (rust-postgres, pure Rust) | by primary key / read-only |
| `MySQLConnection` + `MySQLTable` / `MySQLQuery` | `db-mysql` | a MySQL or MariaDB server (the `mysql` crate, pure Rust) | by primary key / read-only |
| `ODBCConnection` + `ODBCTable` / `ODBCQuery` | `db-odbc` | any ODBC data source (`odbc-api`; the system driver manager) | by primary key / read-only |

Each engine's classes come with its feature: a program with `db-sqlite`
alone carries none of the PostgreSQL, MySQL, ODBC, CSV or Parquet
component code.  `db-classes` registers every engine's classes without the
engines, for tools that design programs (Final Forge and the docs
generator use it).

The server connections have `HostName`, `Port`, `DatabaseName`,
`UserName`, `Password` (never shown or logged) or `PasswordEnv` (an
environment variable holding it), `SslMode` (TLS with `db-postgres-tls` /
`db-mysql-tls`); ODBC has `DataSourceName` or `ConnectionString`.  Every
connection reads its database's schema (`ccl::db::schema::of_connection`:
tables and views, columns with type, nullability, default and
auto-increment, primary keys, foreign keys with the referenced table and
columns, indexes; `Schema::relationships()`).

A `DataSource` points at a dataset; the data-aware controls (`Edit`,
`Memo`, `Label`, `StaticText`, `CheckBox`, `ComboBox`, `ListBox`,
`SpinEdit`, `FloatSpinEdit`) get `DataSource` and `DataField` (the
inspector lists the dataset's fields).  Binding is two-way: the current
record's field shows in the control, typing edits the record, and moving
to another record posts it, as in Delphi.  `DBGrid` shows the records
(click a row to move there, edit a cell to edit the field, Insert adds a
record, Escape cancels), `DBNavigator` has First, Prior, Next, Last,
Insert, Delete, Edit, Post, Cancel and Refresh, each enabled only when it
can act.  A dataset with `Active = True` opens when the form loads, in the
designer too (the grid shows the data while you design).  Datasets have
`AfterOpen`, `AfterScroll`, `AfterPost` and `AfterDelete`.

```rust
let people = app.controls().People;        // a SQLiteTable
app.open_data_set(people)?;
ccl::db::apply(app, people.id(), DataOp::Next)?;
let name = ccl::db::data_set(app, people.id()).unwrap().field_by_name("name").unwrap().display();
app.Db().execute("create table log (at text, what text)")?;   // ExecuteDirect
```

**The data package.**  The components are the `db` feature's and hold
only properties; opening a dataset asks a storage *engine*
(`ccl::db::engine`: `sqlite`, `parquet`, `csv`, `postgres`,
`mysql`, `odbc`) for its records.
A program has the engines of its `db-*` features, linked in.  Final Forge
is built without them (SQLite and Arrow are over half of what it
would be otherwise): they are the data package, `packages/data` (crate
`ccl-data`, a `cdylib` of CCL with `db-all`, marked `kind = "data-engines"`
in `data.rpk`), which Final Forge loads at start-up by default.  It loads
`ccl_data.dll` from beside `final-forge.exe` (`final-forge.cmd` builds it
there), else the copy it built itself under its settings folder, which it
brings up to date in the background (the first build compiles SQLite:
some minutes).  The Data Access and Data Controls pages show once it is
loaded.  Component > Uninstall Package… removes it (forms with data
components still load, their datasets just do not open) and Component >
Install Package… with `packages/data/data.rpk` brings it back.  Only plain
data crosses between the two, through a small C interface
(`ccl::db::bridge`: fields, rows and values in a binary form, one call per
operation), so the library and the IDE need not be built alike.

A `DataModule` holds shared non-visual components; load its `.rfm`
first (`ccl::rfm::load`) and forms refer to them as `Data.ItemsSource`.
(Final Forge designs one form per project for now, so a data module is
written by hand or in code.)

## Projects, forms and wizards

A project is a Cargo crate.  Its `src/main.rs` is the project file
(Delphi's `.dpr`): Final Forge keeps the units' modules, their
registration and the forms created at start-up between its
`// rust-studio:` lines, and leaves the rest alone:

```rust
// rust-studio: modules
mod main_form;
mod child_form;
// rust-studio: end of modules
...
    // rust-studio: units
    main_form::register_classes(&mut app.classes);
    main_form::register(&mut app.methods);
    child_form::register_classes(&mut app.classes);
    child_form::register(&mut app.methods);
    // rust-studio: forms (created at start-up; the first form is the main form)
    if main_form::MainForm::create(&mut app).is_none() {
        return;
    }
    // rust-studio: end
    app.run();
```

Each unit names its form file (`ccl::form! { pub MainForm in
"main_form.rfm" { ... } }`, Delphi's `Unit1 in 'Unit1.pas'`), which gives it
`MainForm::create(app)`: a new instance of the form, compiled into the
program.  File > New Form (Ctrl+N), New Data Module and New Frame add a
unit to the open project; View > Forms and the Projects tree switch the
designer between them; Project > Remove from Project takes one out of
`main.rs` (its files stay).  Data modules are designed on a stand-in
surface and saved as `DataModule`s.

File > New Items… (Shift+Ctrl+N) is Delphi's gallery:

* **Application**: a project with one form.
* **MDI Application**: a frame window (`fsMDIForm`) with File (New, Close,
  Exit) and Window (Cascade, Tile, Arrange Icons; the open documents
  listed) menus, and a document form (`fsMDIChild`) that File > New
  creates.
* **Form**, **Data Module**, **Frame (User Component)**: new units.
* **Dynamic Package**: a crate of components with its `.rpk`, a sample
  component (`Badge`) and an offer to install it.
* **Sample: To Do App**: a copy of `samples/todo`, a check list of tasks
  kept in a file, with menus, a status bar and a tray icon with its own
  menu.

Forms are `.rfm` files and packages `.rpk` files; Lazarus `.lfm` forms
open and save as they are.

## MDI

`FormStyle = fsMDIForm` makes a form's client area (what its aligned bars
leave) hold child forms; showing a form with `fsMDIChild` puts it there,
in a frame CCL draws: caption, minimize / maximize / close, borders to
resize by.  The same on every widgetset.  `App::mdi_children`,
`active_mdi_child`, `cascade`, `tile`, `arrange_icons` and
`next_mdi_child` are Delphi's `MDIChildren`, `ActiveMDIChild`, `Cascade`,
`Tile`, `ArrangeIcons` and `Next`; `WindowMenu` lists the children;
Ctrl+F4 closes the active one and Ctrl+Tab moves on.  A child's default
close action is `caFree`.

## User components

A frame (`Frame`) is designed like a form; its `Exposed` property (the
"..." opens a list of its components' properties and events to tick and
name) says what the forms that use it see:

```text
object SearchBox: Frame
  Exposed.Strings = (
    'Text=Edit1.Text'
    'OnSearch=Button1.OnClick')
  object Edit1: Edit ... end
  object Button1: Button ... end
end
```

The project's frames are on the palette's Project page as classes of their
own (`SearchBox`).  On a form one is a `UserComponent`: its inside comes
from the frame, its outside is a control's properties and the exposed
ones, and the form streams only those.  The frame's unit
(`ccl::form! { pub SearchBox in "searchbox.rfm" as component { ... } }`)
registers the class and holds the frame's own handlers, which see the
frame's components whichever form holds it; the frame's handler names
carry its name (`SearchBoxEdit1Change`).  An exposed event's sender is the
inner component.  A package crate can hold frames too.

## Tray icons and context menus

`TrayIcon` (System page) puts an icon in the notification area: `Icon`
(a picture; the program's icon when empty), `Hint`, `Visible`,
`PopupMenu` (shown on a right click), `BalloonTitle` / `BalloonHint` /
`BalloonFlags` and `ShowBalloonHint`, `OnClick`, `OnDblClick`,
`OnBalloonClick`.  Win32: `Shell_NotifyIconW`, the icons put back when
Explorer restarts; GTK: `GtkStatusIcon`.  A context menu is a
`PopupMenu`, for controls, forms and tray icons alike; double-click it in
the designer for the Menu Designer.

## Design-time editors

The Object Inspector edits every property in place (text, numbers,
enumerations and references from a list, sets and sub-objects expanded,
events named by a double click) and opens an editor with "…" where one
helps:

| Property | Editor |
|---|---|
| string lists (`Items`, `Lines`, `SQL`) | String List Editor |
| collections (`Panels`, `Columns`) | Collection Editor |
| menus (`MainMenu`, `PopupMenu`) | Menu Designer |
| `Color` | color names, or the color dialog |
| `Font` | Font dialog (name, size, style, color, preview) |
| pictures (`Image.Picture`, `TrayIcon.Icon`, `Form.Icon`) | Picture Editor (PNG, BMP, ICO) |
| `ImageList` | ImageList Editor (add from files or strips, reorder, delete) |
| `FileName`, `DatabaseName`, `InitialDir` | file or folder dialog (relative to the project) |
| `Filter` | Filter Editor (names and masks) |
| `ShortCut` | the usual shortcuts, or type one |
| `DataField` | the dataset's fields |
| a frame's `Exposed` | Exposed editor |

Pictures are streamed as `.rfm` binary data (`Picture.Data = {...}`, CCL's
own format), so programs decode nothing and link no image codecs; the
editors are the designer's and never in a program.

## Installers

Project > Build Installer… builds the release and packages it:

* **Windows**: an Inno Setup installer (`target/installer/name-version-
  setup.exe`) from a script Final Forge writes (per-user or all-users
  install, Start menu and desktop shortcuts, a GTK program's runtime in a
  `gtk` folder beside it), compiled with Inno Setup 6's `ISCC.exe` where it
  is installed (Program Files or `%LOCALAPPDATA%\Programs`).
* **Linux**: a Debian package (`.deb`) and an RPM package (`.rpm`), made by
  Final Forge itself (no `dpkg-deb` or `rpmbuild`): the program in
  `/usr/bin`, a desktop entry, the icon when the project has an
  `icon.png`; both depend on GTK 3.

Name, version, description, authors, license and homepage come from
`Cargo.toml`.

## Small programs

Programs Final Forge makes link only what their form uses, as Delphi
programs link only the units they use: `App::lean` registers nothing but
`Form`, and the unit's `ccl::form!` registers the classes of the form's
components (`unit1::register_classes`), so the rest of the library is
left out.  The designer and the IDE are never in a program.  A form with
a button builds to about 1 MB, one with a CSV dataset, a grid, a
navigator and bound edits to about 1.4 MB (release, Windows).  `App::new`
still registers every class, for programs that load any `.rfm`.

## Component packages

A package is an ordinary crate of components with a `register_classes`
function, and a package file beside its `Cargo.toml`, `name.rpk` (Delphi's
`.dpk`); `packages/gauges` is a sample (`Gauge`, `Counter`).
File > New Items > Dynamic Package makes one:

```toml
# gauges.rpk
description = "A gauge and a counter."
palette = "Gauges"            # the palette page
```

```rust
pub fn register_classes(classes: &mut ccl::component::ClassRegistry) {
    classes.register::<Gauge>();
    classes.register::<Counter>();
}
```

Component > Install Package… picks its `.rpk` (or its `Cargo.toml`), in
this Final Forge or anyone's.  Final Forge is not built
again: it builds a small design-time library around the package (a
`cdylib` made of the package and `ccl::design_package!`), loads it, and
the package's classes join the palette.  In the designer a stand-in holds
each one: the position, size and font are the IDE's, the properties and
the painting the library's, through a narrow C interface (values as
`.rfm` text, painting as drawing commands the IDE replays), so a package
needs no particular compiler or CCL build to match Final Forge's.
Installed packages are loaded again at start-up; Component > Uninstall
Package… removes one.  A program whose form uses a package's classes gets
the package as a dependency, and links it like the rest of CCL: only
what the form uses.

Limits: a package's events get handler stubs taking `()` (custom argument
types are written by hand), and collection properties are not edited
in the designer.

## A form from an `.rfm`

```rust
app.methods.register::<()>("OkButtonClick", |app, sender, _| { /* ... */ });
app.methods.register::<CloseQueryArgs>("FormCloseQuery", |_, _, a| a.can_close = false);
let form = app.create_form::<Form>();
let report = ccl::rfm::load_into(&mut app, form, include_str!("main.rfm"))?;
for w in report.warnings { eprintln!("{w}"); }        // unknown props, unbound methods
let ok = app.find::<Button>(form.id(), "OkButton").unwrap();
println!("{}", ccl::rfm::write(&app, form));           // stream it back out
```

Supported in `.rfm` files: nested objects (controls, menu items inside
menus, actions inside action lists, validators inside a validator list),
strings `'it''s'#13#10`, sets `[akLeft, akTop]`, string lists
`Items.Strings = (...)`, collections `< item ... end >`, sub-object paths
`Font.Style`, `AnchorSideLeft.Control = Owner`, component references fixed
up after the tree exists, event bindings through the method table, and
binary blobs (skipped).

## Writing a component

```rust
use ccl::controls::Dirty;

#[derive(Debug)]
pub struct Gauge { ctl: ControlBase, value: i32, max: i32, pub on_full: Event<()> }
impl Default for Gauge { /* initial size, tab stop, colors */ }

impl_component!(Gauge, class = "Gauge", control = ctl);   // accessors, casts, Deref to ControlBase
impl Component for Gauge {}                                 // override Notification/Loaded if needed
impl Control for Gauge {
    fn preferred_size(&self, m: &dyn TextMetrics) -> Option<Size> { /* auto-size */ }
    fn paint(&self, c: &mut dyn Canvas, info: &PaintInfo) { /* custom drawn */ }
    fn click(&mut self, app: &mut App) { /* ... */ fire!(self.on_click, app, self, &mut ()); }
}
impl Gauge {
    ccl::property! {                                  // getter `max()`, setter `set_max(v)`
        /// `Max`: the value at which the gauge is full.
        max, set_max: i32 => Dirty::PAINT;            // the setter marks the control dirty
    }
    pub fn value(&self) -> i32 { self.value }         // or by hand, when the setter does more
    pub fn set_value(&mut self, v: i32) {
        let v = v.clamp(0, self.max);
        if v != self.value { self.value = v; self.mark_dirty(Dirty::PAINT); }
    }
}
published! {
    impl Gauge {
        @base ctl;                                   // Left, Top, Anchors, Font, OnClick, …
        Value: Int { get(s) s.value(); set(s, v) s.set_value(v); }
        Max: Int (max, set_max);
        OnFull: Event (on_full);
    }
}
app.classes.register::<Gauge>();                      // for .rfm loading and the palette
```

Property fields stay private: other code goes through the accessors
(`app[gauge].set_max(50)`), so a setter can always mark the control dirty
or keep invariants.

Everything in `ControlBase`'s behavior – alignment, anchors, `AnchorSide`,
`ChildSizing`, constraints, border spacing, parent color/font, hints, tab
order, focus, mouse and keyboard hooks, action links, popup menus – comes
for free, and the designer can place and edit the new control at once.

## Writing a widgetset

Implement `widgetset::Widgetset`: `init`, `poll_events` (deliver
`InputEvent`s: messages for a control, or top-level key/mouse/menu/focus
events that the application routes), `wait_event`,
`create_handle`/`destroy_handle` (also used to remake a window whose
style changed, `Dirty::RECREATE`), `sync_control(app, id, dirty)` (push
bounds/text/visibility/… to the native widget), `metrics`, and for a
custom-drawn backend `paint`; optionally `prompt_user`, `file_dialog`,
`color_dialog`, `show_popup_menu`, `begin_modal`/`end_modal`.  `NoGui`,
`TextWidgetset`, `Win32Widgetset` and `GtkWidgetset` are the reference
implementations.

## Module map

| module             | contents                                                                 |
|--------------------|--------------------------------------------------------------------------|
| `types`            | `Point`, `Rect`, `Color`, `Font`, enums (`Align`, `ModalResult`, …), `EnumSet`, `ShortCut` |
| `reflect`          | `Value`, `PropKind`, `Reflect`, `published!`                             |
| `event`            | `Event<A>`, `fire!`, `MethodTable`                                       |
| `component`        | `ComponentBase`, `Component`, `Registry`, `ComponentId`, `Handle<T>`, `ClassRegistry`, `impl_component!` |
| `controls`         | `ControlBase`, `Control`, `BorderSpacing`, `SizeConstraints`, `ChildSizing`, `AnchorSide`, `Dirty` |
| `layout`           | `AlignControls`, anchors, anchor sides, grid child sizing, auto-size     |
| `forms`            | `FormBase`, `FormControl`, `Form` (with `Menu`), `ScrollBox`             |
| `app`              | `App` (registry + widgetset + queue + focus + modal loop + embedded forms), `Screen`, `AppSender` |
| `messages`         | the `Message` enum and its argument structs                              |
| `graphics`         | `Canvas`, `TextMetrics`, `RecordingCanvas`, `fit_text`                   |
| `widgetset`        | the `Widgetset` trait, `InputEvent`, `FileDialogParams`, `NoGui`         |
| `widgetsets::text` | `TextWidgetset`, `CharCanvas`, `render_form`                             |
| `widgetsets::win32`| `Win32Widgetset`, `ffi`, `canvas::GdiCanvas` (Windows only)              |
| `widgetsets::gtk`  | `GtkWidgetset`, `ffi` (loaded at run time), `runtime`, `canvas::CairoCanvas` (feature `gtk`) |
| `mdi`              | `MdiClient`, `MdiFrame`, `TileMode`; `App::cascade`, `tile`, ...          |
| `frames`           | `Frame` (`Frame`), `UserComponent`, `register_user_component`           |
| `trayicon`         | `TrayIcon`, `BalloonFlags`                                               |
| `stdctrls`         | `Label`, `Button`, `Edit`, `Memo`, `CheckBox`, `RadioButton`, `ListBox`, `ComboBox`, `StaticText`, `ScrollBar`; `ListItems` (`items_mut()`: the selection follows inserted/deleted items) |
| `buttons`          | `SpeedButton`, `BitBtn`, `ToggleBox`                                     |
| `extctrls`         | `Panel`, `GroupBox`, `ProgressBar`, `Splitter`, `Timer`, `RadioGroup`, `CheckGroup`, `Bevel`, `Shape`, `ImageControl` (`Image`), `PaintBox`, `LabeledEdit` |
| `comctrls`         | `PageControl`/`TabSheet`, `TreeView`, `ToolBar`/`ToolButton`, `StatusBar`, `TrackBar`, `UpDown`, `TabControl`, `ListView` |
| `checklst`, `spin`, `editbtn` | `CheckListBox`; `SpinEdit`, `FloatSpinEdit`; `EditButton`, `FileNameEdit`, `DirectoryEdit` |
| `imglist`, `glyphs` | `ImageList`; built-in 16x16 icons for the classes and IDE commands     |
| `grids`            | `StringGrid`                                                             |
| `db`               | `DataSource`, `DataSet`/`DataSetCore`, `DBGrid`, `DBNavigator`, the datasets; `engine` (storage engines), `bridge` (the data package's C interface) |
| `menus`            | `MainMenu`, `PopupMenu`, `MenuItem`, `MenuEntry`                         |
| `dialogs`          | `OpenDialog`, `SaveDialog`, `SelectDirectoryDialog`, `ColorDialog`, `input_query`, `input_box` |
| `actnlist`         | `Action`, `ActionList`                                                   |
| `strings`, `collection` | `Strings` (`TStrings`), `Collection<T>`                             |
| `rfm`              | `.rfm` reader/writer                                                     |
| `designer`         | `Designer`, `DesignSurface`, `DesignHost`, `AlignCommand`, `Verb`, `bounds_in_root` |
| `designer::inspector` | inspector rows, text ↔ `Value` conversion, the structure tree         |
| `designer::propgrid` | `PropertyGrid`, the object inspector control                          |
| `designer::palette` | `ComponentPalette`, the tool palette                                    |
| `designer::codegen` | the `.rs` handler file next to an `.rfm`; opening VS Code               |
| `designer::project`, `designer::wizards` | `main.rs` as the project file; the New Items wizards |
| `designer::installer`, `designer::gtk_runtime` | Inno Setup, `.deb` and `.rpm`; the Windows GTK runtime |
| `designer::picture`, `designer::datamodule` | Picture and ImageList editors; the data module stand-in |
| `designer::build`  | streamed `cargo build` messages and the captured output of the program  |
| `designer::workspace` | project files, fuzzy matching, Find in Files                          |
| `designer::ide`    | the single-window `Ide`: code tabs, the find bar, the rust-analyzer session, its dialogs (tab order, collections, menus, quick pick) |
| `lsp`              | `LspClient`, a threaded language-server client (lsp-types, lsp-server)   |
| `extra::appstorage`   | `AppStorage`, `StorageBackend`, `MemoryStorage`, `IniStorage`            |
| `extra::formplacement`| `FormStorage` (placement + `StoredProps`; saves the normal bounds of a maximized form and pulls a window saved on a lost monitor onto `App::work_areas`), `fit_to_work_areas` |
| `extra::validators`   | `Validators`, `RequiredFieldValidator`, `RangeValidator`, `CompareValidator`, `ControlsCompareValidator`, `RegularExpressionValidator`, `CustomValidator`, `ValidationSummary` |
| `extra::errorindicator` | `ErrorIndicator` (a blinking icon by each invalid control)             |
| `extra::thread`       | `ThreadComponent`, `ThreadContext`                                       |
| `extra::codeedit`     | `CodeEdit` (a VS Code-style editor: tree-sitter highlighting for Rust and 36 other languages, `CodeLanguage::from_path`, multiple cursors, folding, find/replace, completion/hover/signature popups, diagnostics, inlay hints, minimap), `Highlighter`, `RfmHighlighter` |

## Known limits

* No Cocoa backend (GTK and Qt run on macOS in principle, untested).
* GTK: per-control fonts of native widgets follow the theme; balloons need
  the desktop's notifications (Linux).
* The data package (and programs with `db-sqlite`) need a
  C compiler for the bundled SQLite; Final Forge itself
  and other programs need only GTK on Linux.
* The `CodeEdit` control has no debugger of its own (the IDE's debugger is
  built around it); word wrap and column selection are there.
* Handler stubs guess the argument type from the event name; handlers are
  bound through `MethodTable`, so `register(&mut app.methods)` must run
  before an `.rfm` is loaded.
* Not yet included: drag & drop between controls.
* DPI awareness is per system, not per monitor: on a second monitor with a
  different scale Windows stretches the windows.
* The text widgetset renders the IDE only roughly.
* Runtime class inheritance is intentionally absent; composition
  (`MainForm { form: FormBase }`) is the way to extend a control.

## Reference material consulted

The design was checked against the Lazarus sources – the LCL (`controls.pp`,
`forms.pp` and `scrollingwincontrol.inc`, `stdctrls.pp`, `extctrls.pp`,
`comctrls.pp`, `buttons.pp`, `spin.pp`, `checklst.pas`, `editbtn.pas`, the
palette `Register` procedures, `widgetset/ws*.pp`) and the IDE (`designer/`:
`designer.pp`, `anchoreditor.pas`, `taborderdlg.pas`, `aligncompsdlg.pp`,
`menueditor.pp`; `components/ideintf/`: `objectinspector.pp`,
`propedits.pp`, `componenteditors.pas`, `collectionpropeditform.pas`) – and
the JVCL sources (`JvComponentBase`, `JvExControls`, `JvAppStorage`,
`JvFormPlacement`, `JvValidators`, `JvErrorIndicator`, `JvActionsEngine`,
`JvThread`, `JvTimer`, `JvDataProviderIntf`, the `design/Jv*Reg.pas`
palette registrations).

## Tests

`cargo test` runs the unit tests and one integration test binary per
crate (`tests/suite` for CCL, `crates/final-forge/tests/suite` for Final Forge, every
file a module of it, so a test run links a handful of executables
instead of one per file); debug builds keep line tables
only and link with rust-lld (`.cargo/config.toml`), which keeps the
memory a test run takes small.  The storage engines are tested too:
CCL is its own dev-dependency with `db-all`, so test builds have every
engine though the IDE's build has none (the data package's C interface
is tested in the same binary, which exports it as the package does).
`cargo test -p ccl` tests the library alone.  Slow or network tests are `#[ignore]`d:
`cargo test -p final-forge --lib -- --ignored` builds what the wizards make and packages
`samples/todo` (after `cargo build --release` there).

### Running the whole suite with nextest

`cargo nextest run --workspace` runs each test in its own process, across
all cores, and is how the suite is run on the build server (dn1).  Tests that
use the IDE's one shared scratch project folder (`$TMPDIR/FinalForge/project1`)
must not overlap, so `.config/nextest.toml` puts them (`ide_code::*scratch*`
and `ide_files::*`) in the `scratch-project` test group, which runs one at a
time; the rest keep the full parallelism.  `cargo test` does not need the file.

The native GTK tests are off unless asked for, because they need a real
display and the `xdotool` and `ffmpeg` programs (the scroll test skips itself
when they are missing):

```text
DISPLAY=:0 GDK_BACKEND=x11 CCL_GTK_NATIVE_INPUT_TESTS=1 CCL_GTK_MODAL_INPUT_TESTS=1 \
  cargo test -p ccl --features gtk,code-editor-rust --lib the_gtk_widgetset_on_a_real_display -- --test-threads=1
```

`CCL_GTK_NATIVE_INPUT_TESTS` checks that wheel input over nested scroll
boxes is forwarded once; `CCL_GTK_MODAL_INPUT_TESTS` checks that physical
typing returns to the editor after a modal dialog closes.  Use a display of
your own, never one that other work is using.

### The scripted debug adapter

`FINAL_FORGE_FAKE_DEBUGGER=1` makes Final Forge debug with a scripted adapter
instead of a real one, for tests, screenshots and demos of a debug session on
a machine with no debugger installed.  It is honored by debug builds, and by
release builds made with `--features fake-debugger`; a normal release ignores
it.  It is a developer tool and is not part of the user manual.

### Known issues for developers

* The GTK modal physical-focus workflow is not fully verified: the retained
  test passed in the last native run, but an earlier failure (typing after a
  modal dialog closed did not reach the editor) was never explained and
  could be intermittent.  See `.omo/evidence/gtk-modal-focus.md`.
* Native screenshots of the newest IDE features (bookmarks, recent
  locations, structural search, clipboard history, the debugger snapshot
  controls) have not been captured.

### Packaging

`installer/stage` is build output, not source.  `scripts/build-installer.ps1`
regenerates it and refuses to package a stage that is older than the sources
it was built from (rebuild with `-From build-ide`); `-Force` packages it
anyway.  Run the script again before packaging instead of copying files into
the stage by hand.
