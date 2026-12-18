# What's new

Every feature below is on a menu (with its key, where it has one), in the
command palette (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>P</kbd>) and in
Search Everywhere (<kbd>Ctrl</kbd>+<kbd>Q</kbd>).

## December 2026: the component library is now CCL

- **A new name.** The component library is **CCL**, the Common Component Library: it
  serves every language Final Forge supports, not only Rust. Final Forge 0.1.0 named it RCL.
  The crate is `ccl`, the C library `ccl.dll` / `libccl.so`, its functions start with
  `ccl_`, its environment variables with `CCL_` (`CCL_PATH`, `CCL_WIDGETSET`), and style
  files end in `.ccls`.
- **Projects made with 0.1.0 are updated when you open them.** Final Forge asks once,
  lists the files it will change (the manifest, sources, forms, styles, settings and
  Android files) and copies each into `.forge/rcl-to-ccl-backup` in the project first.
  **No** changes nothing, but the project does not build until it is updated.

## December 2026: the ribbon

- **A ribbon, if you want one.** **View > Appearance > Ribbon** (or a right click on the
  menu bar, **Use the Ribbon**) replaces the menu bar with tabs of grouped commands; a
  right click on the ribbon (**Use Classic Menu Bar**) switches back. The classic menu bar
  is the default. Every shortcut works either way, <kbd>Alt</kbd> shows key tips and
  <kbd>Ctrl</kbd>+<kbd>F1</kbd> collapses the ribbon to its tabs.
- **No empty space on the ribbon.** Each tab ends with an **All commands** group that
  fills the free width with the menu commands the tab's own groups do not show; the rest
  are behind the arrow at its end. See [The ribbon](ide-tour.markdown#the-ribbon).
- **More on every tab, less empty space.** Thin tabs gained groups: Code has Explain,
  Extract and Restructure; Data has Database, SQL and Form data; Tools has Git and
  Terminal; Debug has Test; File has Workspace; View has Appearance (theme and
  density); Help has Keyboard. Small buttons stand three to a column and tiny groups
  were merged. A button whose letters are all taken by others still gets a key tip:
  another free letter or a digit.

## December 2026: safer files, forms and agents

- **Undo the Last Replace All.** **Search: Undo the Last Replace All** takes back a
  Replace All in the files not changed since, closed files too. Their old text is also
  in the local history. See [Find in Files](code-editor.markdown).
- **Forms are protected like code.** Unsaved forms come back after a crash, every save
  is in the local history, and saving a form that changed on disk asks first. Undo of a
  handler's rename or removal puts its code back, and a rename changes only that
  handler. See [Saving and recovering a form](form-designer.markdown#saving-and-recovering-a-form).
- **Files are never lost to a bad read.** A unit or form that cannot be read (locked,
  badly encoded) is reported and never overwritten by a new template.
- **Clearer build messages.** Messages are labeled with the build tool (`[nimble Error]`,
  `[ghc Error]`; Rust keeps `rustc`), and a build that fails before compiling says *did
  not build.* with cargo's last error. See [Building and running](building-running.markdown).
- **Borrow errors stay.** Errors found by `cargo check` no longer disappear from the
  editor and Problems, so the borrow explainer's `?` markers stay.
- **Agents and keys.** Agents cannot change the trusted folders, ask before evaluating
  more than a variable and before making files that run code, and web pages may connect
  to the MCP server only from the origins you list. An API key is not sent over plain
  HTTP to another computer unless you say so. See [MCP](mcp.markdown#trust).
- **Databases and the terminal.** Reserved names are quoted, edit conflicts are
  reported, a COMMIT that rolled back says so, and closing a script asks about its open
  transaction. The terminal rewraps long lines when it is resized.

## November 2026: the terminal IDE, icons everywhere, View > Toolbar

- **The IDE in a terminal.** The same IDE runs in a terminal window, drawing on a
  grid of character cells instead of pixels. Start it with `final-forge --widgetset=tui`, or
  the new `final-forge-tui` launcher and the Start Menu entry *Final Forge (terminal)*; <kbd>Alt</kbd>+<kbd>K</kbd>
  and <kbd>Alt</kbd>+<kbd>PageDown</kbd> stand in for the keys a terminal cannot send. See
  [The terminal IDE](terminal-ide.markdown).
- **Icons everywhere.** The Projects pane shows an icon for each of 66 kinds of
  file and folder (by name and extension, special folders such as `src` and
  `tests`, symbolic links, and the `.rs` unit of an `.rfm` form). Editor tabs, Problems,
  Search Results, Go to File, the Structure tree, the Outline (one icon per symbol
  kind), the Database Explorer, the Tool Palette (an icon for every component),
  status bar panels and the completion list have icons too, and the gutter marks
  (breakpoints, the execution line, test run, bookmarks, change bars, the quick
  fix light bulb) are the same in both modes. In the terminal every icon is one
  character cell. See [Icons](ide-tour.markdown#icons) and
  [Marks in the gutter](code-editor.markdown#marks-in-the-gutter).
- **View > Toolbar** shows or hides the tool bar (setting `appearance.toolbar`);
  hiding it gives the row back to the editor. Buttons that do not fit are reached
  through a chevron menu, and icon-only buttons show their name and key as a tooltip.
  See [Tool windows and layouts](window-layout.markdown#showing-and-hiding).
- **Form designer fixes.** In the terminal designer a plain click no longer nudges a
  control or marks the form modified, the rubber band and the arrow-key steps are whole
  cells, and the Object Inspector refreshes after a drop from the Tool Palette; in the
  graphical designer the anchor pins no longer fail while painting on Linux (GTK).
  See [The form designer](form-designer.markdown).

## Forms and components

- **Craw form designer**: `.crawform` files open in the visual designer (Design and
  text pages, <kbd>Alt</kbd>+<kbd>F12</kbd>; <kbd>F12</kbd> goes to the paired
  `.craw`). Palette, Object Inspector, Structure view, undo and the rest are the
  Rust designer's. See [Craw](craw.markdown#designing-forms-in-craw).
- **Use Data Module**: **File > Use Data Module...** (<kbd>Alt</kbd>+<kbd>F11</kbd>)
  makes a form use the project's data modules, like Delphi's File > Use Unit; the
  Object Inspector then offers `Module.Component` for the data properties, and a
  data control dropped on the form binds to the one data source it uses. See
  [Data access](data-access.markdown) and [The form designer](form-designer.markdown).
- **The Net package** (palette page **Net**): `RestClient` fills a dataset from a web
  API with no code, plus `Scheduler`, `MailSender`, `AuthProvider`, sockets,
  `WebSocketClient` and `MessageQueue`. See [Net](net.markdown).
- **Charts are a package**: `Chart` and `ChartToolset` moved out of the CCL core into
  the default **Charts** package; forms saved before load unchanged. See
  [Charts](charts.markdown).
- **Document views**: `MarkdownView` and the new `RichView` show Markdown and RTF
  read-only, with links, selection and copy; `RichEdit` reads RTF better. See
  [Document views](document-views.markdown).
- **SQL tools**: the completion list has an icon per kind of row and a column for
  types, <kbd>Ctrl</kbd>+<kbd>Enter</kbd> runs the statement, the query plan window
  guesses shares when the database gives no figures, and the data diagram keeps names
  when zoomed out. See [Data access](data-access.markdown).

## Languages and tasks

- **Class and module diagrams read in the project's language**: Module Dependencies
  works for projects whose files sit in `src/`, `lib/` or `app/` and shows a crate's
  root, with calmer red marks for modules that import each other (and a check box to
  turn them off) and folders standing for modules when there are more than 60; types
  are written in Haskell's, OCaml's, Python's, Go's, Zig's, Nim's, TypeScript's and
  C++'s own notation, "hide noise" is each language's own, a typeclass or interface
  names its outside supertypes, several relations between two boxes are one line, a
  self-reference is a loop, a long thin diagram is wrapped to the window (**Compact
  layout**), the layout survives a refresh, and a diagram that does not fit says so and
  gets an overview. See [Model views](model-views.markdown).
- **Craw: Rust Interop demo**: *File > New > Craw: Rust Interop* is a small app whose
  buttons run inline Rust and a Rust file of the project, with further buttons that
  show Craw's own features (data classes with match, pipes, generators, templates
  and macros, Ok/Err, components, matrices). See [Craw](craw.markdown#rust-inside-craw).
- **OCaml** is a language of its own: dune projects built to native code, ocamllsp,
  dune's tests in the Test Explorer, lldb and gdb, forms, 23 samples, and an opam
  install from **Tools > Set Up Languages** (on Windows through winget, with opam's root
  in `%LOCALAPPDATA%\opam`). See [OCaml](ocaml.markdown).
- **Tasks**: the Tasks window keeps a to-do list for the project and remembers the open
  files of each task. See [Tasks](tasks.markdown).
- **Go**: the language tour of 18 lessons, and Go forms link on Windows with MinGW or
  `zig cc` (the program carries `ccl.dll`). See [Go](go.markdown).
- **C++ and Python without Rust**: *C++: CCL Direct (no Rust)* and *Python: CCL Direct
  (no Rust)* build a window through CCL's C library; the C++ form templates link the
  prebuilt library as well. See [C and C++](cpp.markdown) and [Python](python.markdown).
- **Haskell** has form projects and a Control Gallery sample, and **Zig** forms,
  the Nim and Zig libraries and the Node.js addon templates build on Windows. See
  [Haskell](haskell.markdown) and [Nim and Zig](nim-zig.markdown).

## The same starting points in every language

- **New Items starts every language with the same templates**: *Application*
  (an empty main form), *Button and Event Demo* (a button and a label whose
  click handler is written, so you can run it and see events work), *Console
  Application* and *Library* (and *Unit Test Project* in Go), with the same
  names in the same order, then a separator and the language's own templates.
  *All languages* groups them by type. C++ forms use CCL's C API; Python's use
  Python4Rust; the web has a page with a button, a label and a click handler.
  See [Templates and samples](templates-samples.markdown#the-same-starting-points-in-every-language).

## Remote and containers

- **Remote development**: open a folder on an SSH host, a WSL
  distribution or in a dev container (**Tools > Remote**, **Tools > Remote >
  Show Remote Hosts**). The editor stays here; the language servers,
  builds, programs, terminal and debugger run there. Hosts import from
  `~/.ssh/config`, unknown host keys are shown before you trust them, and a
  dropped connection reconnects by itself. **Reopen in Container** reads
  `.devcontainer/devcontainer.json`. See
  [Remote and container development](remote-development.markdown).

## Go

- **Go is a language of the IDE.** A folder with a `go.mod` or `go.work` is
  a Go project: F9 builds and runs it, gopls edits it, Delve debugs it, the
  Test Explorer runs `go test`, and *Tools > Options > Go* sets
  `GOROOT`, `GOPATH`, `GOFLAGS`, `GOPROXY`, cgo, build tags, linker flags and
  the output folder. See [Go](go.markdown).
- **Learn Go**: a language tour of 18 lessons, each a package of one module
  with its tests; F9 runs a lesson and Check Lesson runs `go test` with its
  exercises. See [Learning a language with the tours](language-tours.markdown).

## First run and help

- **Get started** on the Start page: a checklist that ticks as you create a
  project, take the tour, check your environment, set up toolchains, build
  and run, press F1... See [Your first run](first-run.markdown).
- **Help > Product Tour** and **Help > Sample Database Walkthrough**: guided
  tours that point at the tool bar, docks, designer, Database Explorer and
  Run / Stop, or at Harbor Foods in the database tools; replay them any time.
- **Help > Check Environment**: rustc, Cargo, rust-analyzer, Nim, Zig,
  Python, Craw, Git, Docker and ssh, found or missing, with a fix for each.
- **Help > Search Help** lists pages from the full text of the help;
  **F1** also opens guides for the Database Explorer, the SQL page and the
  debugger's pages; **Help > Print Keyboard Shortcuts** prints the cheat
  sheet made from your keys.
- New chapters: [Databases in the IDE](sql-database.markdown),
  [The languages](languages.markdown), [Craw](craw.markdown),
  [Settings](settings.markdown), [Troubleshooting](troubleshooting.markdown)
  and [Frequently asked questions](faq.markdown).

## Looks

- **Dark theme**: **View > Theme > Light / Dark / Follow System**, for the
  whole IDE (title bars, menus, editor, terminal, every tool window).
- **Styles for your programs**: **Project > Application Style...** picks
  Windows 11 or Adwaita, light or dark, or the desktop's; per control with
  **StyleName** and **StyleElements**; your own `.ccls` style files. See
  [Themes, styles and dark mode](styles.markdown).
- **Tool windows** close, reopen (**View > Tool Windows**), dock left,
  bottom or right (right-click a tab > **Dock To**), and a separate
  debugging layout comes and goes with the debugger. See
  [Tool windows and layouts](window-layout.markdown).
- **High DPI**: every program is sharp at any scale and follows its
  monitor. See [High DPI and scaling](dpi.markdown).
- **Form Preview**: **View > Tool Windows > Form Preview**
  (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>P</kbd>) shows the form being
  designed at 100, 150 and 200 %, light and dark, and at several window
  sizes at once, and points out clipped captions, overlaps and low
  contrast. See [The form designer](form-designer.markdown#previewing-other-dpis-themes-and-sizes).
- **Icons**: 1,900 Lucide icons for buttons, menus, tool bars, tabs and
  image lists, sharp at any DPI and light on a dark style: the **...**
  button of `IconName` opens the Icon Picker. A program carries only the
  icons it uses. See [Icons](icons.markdown).
- **Dashboard components**: `KpiCard`, `Sparkline`, `RadialGauge`,
  `LinearGauge`, `HeatMap` and `Gantt` on the palette's **Dashboard**
  page. See [Dashboard components](dashboards.markdown).

## Running, debugging, testing

- **Debugger** for Rust, Nim and Zig (**Debug** menu,
  <kbd>Shift</kbd>+<kbd>F9</kbd>; <kbd>F5</kbd> breakpoint,
  <kbd>F7</kbd>/<kbd>F8</kbd> step): inline values (format string
  arguments too), conditional and function breakpoints, data breakpoints
  the project keeps, instruction breakpoints in the Disassembly,
  logpoints, Set Next Statement (drag the yellow arrow), Disassembly,
  Memory (View Memory shows a `Vec`'s elements; Write changes bytes),
  Threads, Modules; CodeLLDB, lldb-dap and GDB. The **Data Visualizer**
  shows a paused variable as a table, plot, object graph or image, pages
  through large collections, and compares a captured snapshot with the
  current values. See [Debugging](debugging.markdown).
- **Compound run configurations and before-launch steps**: a configuration can
  run tasks and build other configurations first, and a compound starts several
  configurations together (<kbd>Ctrl</kbd>+<kbd>F2</kbd> stops them all). See
  [Run configurations](run-configurations.markdown#before-launch-steps-and-compound-configurations).
- **Debugger step filters**: Step Into skips library and std frames by default
  (**Tools > Options > Debugger**), and `skipFiles` in `.forge/debug.json` skips
  more. See [Debugging](debugging.markdown#skipping-library-code-when-stepping).
- **Problems: suppress and analyze the whole project**: hide a problem with a
  `forge-ignore` comment or the project's ignore list, and run **Problems: Analyze
  Whole Project** (cargo check, tsc, go vet or ruff). See
  [Problems](problems-inspections.markdown).
- **Stage selected lines**: **Git: Stage Selected Lines**, **Unstage Selected Lines**
  and **Revert Selected Lines** take less than a hunk. See
  [Source control](source-control.markdown#stage-unstage-or-revert-selected-lines).
- **Test Explorer** (**Test > Test Explorer**; **Run All Tests**
  <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>T</kbd>) with run glyphs and a
  code lens over every test. See [Testing](testing.markdown).
- **Code coverage** (**Test > Run Tests with Coverage**,
  <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>U</kbd>) and the **profiler**
  (**Run > Profile**, <kbd>Alt</kbd>+<kbd>F9</kbd>). See
  [Code coverage](coverage.markdown) and [Profiling](profiling.markdown).
- **WSL targets**: build, run, test, debug and profile inside a WSL
  distribution (**Run > Select Target**, <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F9</kbd>).
  See [Building in WSL](wsl.markdown).
- **Terminal** (**View > Tool Windows > Terminal**, <kbd>Ctrl</kbd>+<kbd>`</kbd>;
  **Terminal > New Terminal**, <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>`</kbd>).
  See [The terminal](terminal.markdown).
- **Source control** with Git (**Git > Source Control**,
  <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>G</kbd>): stage, commit, branches,
  diffs, change bars, blame and history. See [Source control](source-control.markdown).

## Writing code and forms

- **AI assistant** (**View > AI Assistant**, <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>I</kbd>;
  the **AI** menu) with inline completions; keys come from environment
  variables only. See [The AI assistant and MCP](ai-assistant.markdown).
- **Nim and Zig form projects** in the same designer, and polyglot
  programs that mix Rust, Nim and Zig. See [Nim and Zig](nim-zig.markdown)
  and [Polyglot programming](polyglot.markdown).
- **Accessibility**: accessible names and roles, and **Tools > Check Form
  Accessibility** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F11</kbd>). See
  [Accessibility](accessibility.markdown).
- **Localization**: **Tools > Localize Form...**, **Preview Form in
  Culture...** and **Extract Strings...**. See [Localization](localization.markdown).
- **Printing** with the **PrintDocument** component. See [Printing](printing.markdown).
- **Data binding, validation and commands** for forms that edit data.
  See [Data binding, validation and commands](binding-validation-commands.markdown).

## The editor, saving and history

- **EditorConfig and file drops**: `.editorconfig` files set each file's indentation,
  line ends, encoding, trimming, final newline and ruler (an **EditorConfig** item in
  the status bar lists them and opens the file; **Tools > Options > Editor** turns it
  off), and files or folders dragged onto the IDE window open. See
  [The code editor](code-editor.markdown#editorconfig).
- **Hot exit and scratch files**: modified tabs are backed up while you type
  and come back after a crash through **Restore Unsaved Changes** (never over a
  file that changed on disk without saying so); **File: New Scratch File...**
  (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Insert</kbd>) makes a
  throwaway file of any language outside the projects. See [The code
  editor](code-editor.markdown#unsaved-changes-survive-a-crash-hot-exit).
- **Large File Mode**: a file over 5 MB opens as a plain text editor (no
  highlighting, minimap, folding or language server) instead of asking; **Large
  file** in the status bar turns the features on for that tab, and a file over
  512 MB is still refused. See [Large files](large-files.markdown).
- **Hotkey Macros** (**Edit > Hotkey Macros**): record what you type in an editor,
  replay it once or many times (one undo step), and save macros by name. The
  commands have no default keys. See [Keyboard macros](keyboard-macros.markdown).
- **Go to Related Test or Source** (command palette): jumps from a source file to
  its tests and back, for Rust, Go, Python, JavaScript and TypeScript, Haskell,
  OCaml, C and C++. No default key. See [Go to related test or source](go-to-test.markdown).
- **Background tasks**: **Tasks (n)** in the status bar opens a list of long jobs
  with elapsed time, progress and **Cancel**. See [Background tasks](background-tasks.markdown).
- **Settings export, import and profiles**: **Settings: Export...** writes one
  `.ffsettings` file (without paths, trust and secrets), **Settings: Import...**
  shows what would change first, and **Save Profile As...** / **Switch Profile...**
  keep named bundles. See [Settings](settings.markdown#exporting-importing-and-profiles).
- **Files are kept as they are**: tab-indented files keep their tabs,
  UTF-16 and about twenty other encodings are saved back byte for byte,
  LF, CRLF and CR line ends and a BOM are kept. See [The code
  editor](code-editor.markdown).
- **Status bar** items for position, indentation, encoding, line end and
  language, all clickable. The bar takes a tint during debug and remote
  sessions (`status.tint` = `off` turns it off), and the message panel
  grows to its text.
- **Bookmarks**, **Recent Locations** and **Structural Search and Replace**
  (tree-sitter queries with a refactoring preview), all under **Search >
  More Search Tools**. See [More search tools](code-editor.markdown#more-search-tools).
- **Workspace trust**: a folder you have not trusted opens in **Restricted Mode**
  (a banner above the editor and a status bar item): editing works, but builds,
  run configurations, tasks, tests, debugging and dev containers are off, and
  rust-analyzer runs without build scripts and proc macros. **Trust Folder &
  Continue**, **Trust Parent Folder** and **File > Workspace Trust...** manage it;
  **Tools > Options > Security** turns it off. See
  [Workspace trust](settings.markdown#workspace-trust-and-restricted-mode).
- **Notification history**: the bell at the right of the status bar counts unread
  messages (a bell and the number, `3`); **View > Tool Windows > Notifications: Show**
  (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>N</kbd>) lists the last
  200 status, error and info messages with time, severity and source, and an
  action such as **Open Messages**. See [The window layout](window-layout.markdown#notifications).
- **Clipboard history** (**Edit > Clipboard > Clipboard History...**,
  <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Y</kbd>) and whole-line
  copy, cut and paste.
- **Menus regrouped**: **Edit > Text Selection** and **Edit > Clipboard**,
  **Search > More Search Tools**, and **Debug > Code and Data Views** and
  **Debug > Debug Adapters** hold commands that used to share a long list.
- **Editor**: Haskell indentation on <kbd>Enter</kbd>, brackets and quotes
  typed in strings and comments stay literal, and **Duplicate Selection or
  Line**.
- **Types from macros**: the class diagram and the Outline show types
  declared by the project's `macro_rules!` macros and by `bitflags!` and
  `cfg_if!` (not procedural macros, derive output or other dependencies'
  macros). See [Model views](model-views.markdown).
- **Safer files**: replace in files skips a file that changed on disk
  since the search, a file over 32 MB asks before it opens (over 512 MB it
  does not open), Export TODO to Markdown asks before replacing a
  hand-written `TODO.md`, a folder cannot be moved into itself, and the
  settings file is written through a temporary file.
- **Line and case commands**, folding by level, cursor undo, text drag,
  **Rulers**.
- **Find**: preserve case, find in selection, select all matches, search
  history. **Find in Files**: include and exclude globs and Replace All.
  **Quick Open**: recent files first and `name:line:col`.
- **Auto Save**, **Tidy on Save**, **Restore the Last Project on Start**
  and **Reopen Closed Editor** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>T</kbd>).
- **Local history** (fifty versions or thirty days per file) and compare
  with a version, the saved file, the clipboard or another file.
- **Faster builds**: dependencies without debug information and a
  `release-fast` profile. See [Building and running](building-running.markdown).
- **Keys that changed**: Peek Definition is <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F12</kbd>
  and Run Test at Cursor is <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F8</kbd>;
  <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F10</kbd> is only Set Next Statement.
- **Tidier windows**: the title bar says *Final Forge - project - file*
  (not *Form1*), the editor's right-click menu starts with navigation and
  the clipboard, and **Debug Windows** is a submenu of Tool Windows.

## Discoverability and navigation

- **Language tours**: tutorial projects that teach Rust (30 lessons), Nim
  and Zig (25 each) feature by feature, with examples F9 runs and
  exercises Check Lesson (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>K</kbd>)
  tests. **Help > Language Tours**. See
  [Learning a language with the tours](language-tours.markdown).
- **Start page**: recent projects, New and Open, Rust, Nim and Zig
  templates and the polyglot library, the tip of the day, links into the
  help, and each language's toolchain (found, or how to install it). It
  opens when Final Forge starts without a project; **View > Start Page**
  opens it again. See [Finding your way](finding-your-way.markdown).
- **F1 context help**: on a property or event in the Object Inspector,
  a component on the form, a class on the palette or a word in the code,
  F1 opens that topic of this help.
- **Help menu**: Contents, Search Help, Keyboard Shortcuts (made from your
  own key mappings), Component Reference, Getting Started, What's New and
  Report an Issue.
- **Search Everywhere** (<kbd>Ctrl</kbd>+<kbd>Q</kbd>): commands, files,
  symbols, settings and help topics in one box, recently used commands
  first, with prefixes (`>` commands, `/` files, `@` symbols, `#`
  workspace symbols, `:` line, `%` settings, `?` help). The command
  palette (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>P</kbd>) is the same box
  with `>`, and now shows every command's category and key.
- **Outline** window: the open file's symbols as a tree that follows the
  caret, with a filter.
- **Breadcrumbs** over the editor: the path and the symbols at the caret;
  click one for its siblings.
- **References** window: Find All References as a tree by file, with each
  line of code.
- **Peek Definition** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F12</kbd>):
  the definition's code under the line.
- **Go to Type Definition** and **Go to Declaration**.
- **Problems** as a tree by file with severity toggles and counts, a text
  filter, current-file-only, quick fixes on the right-click menu, Next /
  Previous Problem (<kbd>Alt</kbd>+<kbd>F8</kbd>), and the build's
  messages for every language.
