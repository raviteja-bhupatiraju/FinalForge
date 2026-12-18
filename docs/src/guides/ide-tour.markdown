# A tour of the IDE

Final Forge is one window laid out like Delphi: tools on the left and
right, your work in the middle, messages at the bottom.

![The Final Forge window](../images/ide-overview.png)

![The same window in the dark theme (View > Theme > Dark), with the code editor in front](../images/ide-dark.png)

## The panes

| Pane | Where | What it is for |
|---|---|---|
| **Ribbon and tool bar** | top | The ribbon is off by default (turn it on with **View > Appearance > Ribbon**): tabs (File, Home, Project, Design, Code, Debug, Data, Tools, View, Help) with the commands in captioned groups. See [The ribbon](#the-ribbon). The classic **menu bar** is what shows otherwise (and always in the terminal IDE, which has no ribbon). The tool bar stays under either. |
| **Menu bar and tool bar** | top, the default (ribbon off) | Every command, in the menus File, Edit, View, Search, Refactor, Run, Debug, Test, Project, Git, Model, Component, AI, Tools, Terminal, Window and Help. The tool bar has icon buttons for New, Open, Save, Save All, Undo/Redo, Cut/Copy/Paste/Delete, the align commands, grid/snap/guides/anchors switches, View Form as Text and Run. Hover a button for its name and key; buttons that do not fit are behind the chevron at the end of the bar. **View > Toolbar** hides the bar (see [Icons](#icons)). |
| **Structure** | top left | The designed form's components as a tree (parents and children, menus and their items). Click one to select it on the form. |
| **Object Inspector** | bottom left (a tool window: it can be docked elsewhere) | The selected component's **Properties** and **Events**, a search box and a description of the selected row. See [The Object Inspector](object-inspector.markdown). |
| **Editor area** | center | The **Start** page, the **Design** tab (the form), the form's `.rfm` text tab, code tabs (each with a breadcrumbs bar: the path and the symbols at the caret), diagrams. |
| **Messages / Output / Search Results / Problems / References / AI Assistant** | bottom | Build messages, your program's output, Find in Files results, the errors and warnings of the project as a tree by file (from the language server and the build), Find All References by file, and the AI chat. View > Bottom Pane shows or hides the pane; close a tab to hide it and **View > Tool Windows** (or the strip's &#9662; button) to bring it back. While debugging the pane shows the debugger's windows (see [Tool windows and layouts](window-layout.markdown)). |
| **Outline** | top left, a tab beside Structure | The open code file's symbols as a tree that follows the caret (**View > Tool Windows > Outline**). |
| **Projects** | top right | The project folder's files (honoring `.gitignore`), each with the icon of its kind (see [Icons](#icons)). Double-click to open. |
| **Tool Palette** | bottom right (a tool window: it can be docked elsewhere) | The components, in pages (Standard, Additional, Common Controls, ...), each with its icon. Type in its search box to filter; the two buttons expand or collapse all pages. |
| **Status bar** | bottom | Position and size of the selection (or line and column in code), the modified mark, the last message, rust-analyzer's state, and the **Debug / Release** box. |

## The ribbon

The ribbon is off by default: the graphical IDE opens with the classic menu bar. Turn the ribbon on with **View > Appearance > Ribbon**, the right-click menu of the menu bar, or `ribbon=on` in the settings file, and it replaces the menu bar. It is made from
the same list of commands the menus and the command bar use, so it never
disagrees with them: a button runs the command of its menu item, is gray when
that item is, and shows a check mark when the item has one.

* **Tabs:** each tab holds groups of large and small buttons. A large button
  is a tab's main command; small buttons stand three to a column. When the
  window is narrow the groups on the right shrink first: their buttons lose
  their names, then the group folds into one drop-down button. Design shows
  while a form is in front, Code while source text is in front.

  | Tab | Groups |
  |---|---|
  | File | New, Open, Save, Close, Workspace (Open, Add Folder, Save As), VS Code |
  | Home | Clipboard, Edit, Find, Go to, Commands (command bar, Search Everywhere, Show View, Recent Files) |
  | Project | Build and run, Packages, Project (forms, installer, GTK, Manage Dependencies), Quality (Clippy, Profile, cargo doc) |
  | Design | Align, Size, Order, Grid, Data |
  | Code | Navigate (definition, peek, references, implementation, declaration, type definition), Refactor (rename, quick fix, Fix All, format, Undo Last Refactoring), Explain (borrow error, symbol docs, Quick Documentation), Extract (extract and inline), Restructure (Change Signature, Move, Organize Imports) |
  | Debug | Run, Step, Breakpoints, Windows (also Threads), Setup (exceptions, inline values), Test (Run All Tests, Run Failed Tests, Test Explorer) |
  | Data | Database (Database Explorer, New Connection, the sample database and its tour), SQL (SQL editor, Run, Run Script, Visual Query), Form data (connect, refresh, live data, data modules) |
  | Tools | Settings (Options, the settings file, larger and smaller text), Assistant, Git (changes, commit, pull, push, branch, log, blame), Terminal (new, split, Run Selection) |
  | View | Window, Panes, Problems, Tool windows, Editor aids, Appearance (theme, Compact, Comfortable), Zoom |
  | Help | Help, Learn (tours, checklist, What's New), Keyboard, About (check the environment and system packages) |

* **All commands:** a command of the menus that no group places is in the **All
  commands** group of the tab of its menu, so every menu command is on the
  ribbon. This last group fills the width the others leave: as many of its
  commands as fit show as small buttons (a long name is cut with "...", the
  tooltip has the whole of it), and the rest are behind the narrow arrow button at
  its end. A one-word name also shows its submenu (**Theme: Light**, **Auto
  Save: Off**). Commands of the Test menu are on the Debug tab, and those of the
  Window menu on the View tab. The wider the window, the more of them are one click away; with no room
  left the group is one drop-down button. The list opens below the ribbon; when it is longer than the
  room there, it scrolls (the arrows at its ends, the mouse wheel or the arrow keys).
* **Keys:** every shortcut works as before, the ribbon on or off. Press
  <kbd>Alt</kbd> to show the **key tips** (a letter over each tab), then the
  letter of a tab and the letter of a button (each button of a tab has its own;
  when a name's letters are all taken, the tip is another free letter or a digit);
  <kbd>Alt</kbd>+<kbd>F</kbd> opens the File tab; <kbd>Esc</kbd> steps back. <kbd>Ctrl</kbd>+<kbd>F1</kbd> collapses
  the ribbon to its tab strip (a click on a tab shows its groups over the editor)
  and expands it again.
* **The switch:** **View > Appearance > Ribbon** (checked while the ribbon is on; also *Ribbon* in
  the command bar) switches between the menu bar and the ribbon, at once. The choice is
  kept in the setting `ribbon` (`ribbon=on` in the settings file, written only when on; the default is
  off, and an old `ribbon=off` line is read as off). The menu bar is hidden while the ribbon shows, not removed: its shortcuts
  and access keys keep working.
* **Right click:** a right click anywhere on the ribbon (the tab strip, a group,
  a button, the empty space) offers **Use Classic Menu Bar** and **Collapse the
  Ribbon** (**Expand the Ribbon** while it is collapsed). With the ribbon off, a
  right click on the menu bar offers **Use the Ribbon**. Both switch at once and
  save the choice like the View menu does. On Windows a right click on a menu
  title itself may be taken by the system's own menu loop; the empty part of the
  bar always works. (The GTK and Qt front ends keep their native bar and do not
  offer it there yet.)
* **The terminal IDE** has no ribbon: it keeps the menu bar and ignores the
  setting.

## Icons

Every list of files, symbols and commands in the IDE draws a small icon before
each row, so you can tell a form from its unit, a test folder from a build
folder, and a function from a struct at a glance. In the graphical IDE the icons
are tinted pictures; in the [terminal IDE](terminal-ide.markdown) each icon is
one character cell (a symbol), chosen to be as distinct as the grid allows.
Both come from the same tables, so a kind looks like the same thing in both.

- **Projects**: one icon per kind of file or folder, from the table below. The
  tree's root and the folders open and close with their own icons.
- **Editor tabs**: the icon of the tab's file, then the name, a dot while the file
  has unsaved changes, and the close box. The Design tab and the form's text tab
  have their own icons.
- **Structure**: the icon of each component's class, with their own icons for
  data bindings and data modules.
- **Outline**: an icon per symbol kind: function, method, struct, enum and its
  variants, trait, `impl`, module, constant, field, type, macro and local
  variable. Anything else gets a small dot.
- **Tool Palette**: every component has an icon before its name; the page names
  keep their own.
- **Database Explorer**: an icon for each kind of node (the database engines,
  the folders of tables, views, indexes, sequences, routines and triggers, tables,
  views, materialized views, indexes, sequences, routines, triggers and foreign
  keys), a glyph for each column's data type (integer, text, real, date and time,
  Boolean, blob, JSON, UUID), and a mark for its role: primary key, foreign key,
  unique, indexed, not null, nullable.
- **Problems, Search Results, Go to File** and the command bar's file list: the
  icon of the file in each row, so a long list reads by kind.
- **Status bar**: a panel can have an icon in place of the symbol its text starts
  with, such as the bell of the notifications panel.
- **Completion list**: an icon (one character in the terminal) for each kind of
  item: method, function, field, variable, class, keyword, snippet, and so on.
- **Tool bar**: see [below](#the-tool-bar).

### File and folder kinds

The kind comes from the name, in any case: the whole name first (`Cargo.toml`,
`Makefile`, `README`), then the extension. A name that starts with a dot and
matches nothing else is a *dotfile*; a name nothing matches is a plain *file*.
A symbolic link has its own icon and is not followed, so a link to a folder
shows as a link. In the Projects pane, a `.rs` file whose folder holds an `.rfm`
of the same name is shown as the form's unit (the file <kbd>F12</kbd> reaches from the
form); everywhere else it is a Rust file.

| Kind | Matches | Terminal |
|---|---|---|
| File | any other file | `◊` |
| Folder | a folder | `▬` |
| Open folder | a folder shown expanded | `▀` |
| Source folder | `src`, `source`, `lib` | `▌` |
| Tests folder | `tests`, `test`, `spec` | `√` |
| Build output folder | `target`, `build`, `dist`, `out`, `node_modules` | `▒` |
| Git folder | `.git`, `.github` | `╠` |
| Docs folder | `docs`, `doc` | `≡` |
| Assets folder | `assets`, `resources`, `images`, `static` | `▄` |
| Examples folder | `examples`, `example`, `samples` | `☼` |
| Symlink | a symbolic link (of a file or a folder; the link itself, not what it points to) | `∞` |
| Rust | `.rs` | `®` |
| Form | `.rfm`, `.lfm` | `□` |
| Form unit | a `.rs` file that has an `.rfm` form of the same name (the form's unit; Projects pane only) | `©` |
| Project | `.ffproj`, `.forge`, `.sln`, `.csproj`, `.vcxproj`, `.fsproj`, `.cabal` | `♦` |
| Cargo | `Cargo.toml` | `Ç` |
| Lock | `Cargo.lock`, `package-lock.json`, `yarn.lock`, `pnpm-lock.yaml`, `poetry.lock`, `go.sum`, any `.lock` | `⌐` |
| Markdown | `.md`, `.markdown`, `.mdx` | `M` |
| TOML | `.toml` | `§` |
| JSON | `.json`, `.jsonc`, `.json5` | `{` |
| YAML | `.yaml`, `.yml` | `≈` |
| XML | `.xml`, `.xaml`, `.xsd`, `.xsl`, `.plist`, `.svgz` | `<` |
| HTML | `.html`, `.htm`, `.xhtml` | `‹` |
| CSS | `.css`, `.scss`, `.sass`, `.less` | `#` |
| JavaScript | `.js`, `.mjs`, `.cjs`, `.jsx` | `J` |
| TypeScript | `.ts`, `.mts`, `.cts` | `T` |
| TSX | `.tsx` | `X` |
| Python | `.py`, `.pyi`, `.pyw` | `P` |
| Nim | `.nim`, `.nims`, `.nimble` | `N` |
| Zig | `.zig` | `Z` |
| Go | `.go`, `go.mod` | `G` |
| OCaml | `.ml`, `.mli`, `.mll`, `.mly` | `O` |
| Haskell | `.hs`, `.lhs` | `λ` |
| C | `.c` | `C` |
| C++ | `.cpp`, `.cc`, `.cxx`, `.c++` | `+` |
| Header | `.h`, `.hpp`, `.hh`, `.hxx` | `h` |
| C# | `.cs` | `¤` |
| Java | `.java` | `j` |
| Kotlin | `.kt`, `.kts` | `K` |
| Shell | `.sh`, `.bash`, `.zsh`, `.fish` | `$` |
| PowerShell | `.ps1`, `.psm1`, `.psd1` | `»` |
| Batch | `.bat`, `.cmd` | `!` |
| SQL | `.sql` | `Q` |
| Database | `.db`, `.sqlite`, `.sqlite3`, `.mdb`, `.accdb` | `▦` |
| Image | `.png`, `.jpg`, `.jpeg`, `.gif`, `.svg`, `.ico`, `.bmp`, `.webp`, `.tif`, `.tiff` | `▓` |
| Font | `.ttf`, `.otf`, `.woff`, `.woff2`, `.fon` | `A` |
| Audio | `.mp3`, `.wav`, `.flac`, `.ogg`, `.m4a`, `.aac` | `♪` |
| Video | `.mp4`, `.mkv`, `.avi`, `.mov`, `.webm`, `.wmv` | `►` |
| Archive | `.zip`, `.tar`, `.gz`, `.tgz`, `.7z`, `.rar`, `.xz`, `.bz2`, `.zst` | `■` |
| PDF | `.pdf` | `Þ` |
| Office document | `.doc`, `.docx`, `.odt`, `.rtf`, `.xls`, `.xlsx`, `.ppt`, `.pptx` | `¶` |
| Text | `.txt`, `.text`, `.csv` | `─` |
| Log | `.log` | `…` |
| License | `LICENSE*`, `COPYING*` | `©` |
| Readme | `README*` | `i` |
| Git files | `.gitignore`, `.gitattributes`, `.gitmodules` | `∙` |
| Dotfile | any other name that starts with a dot | `·` |
| Environment | `.env`, `.env.*` | `%` |
| Build | `Makefile`, `GNUmakefile`, `CMakeLists.txt`, `build.rs`, `justfile`, `build.zig`, `meson.build` | `¥` |
| Docker | `Dockerfile`, `docker-compose.yml`, `docker-compose.yaml`, `.dockerignore` | `╤` |
| Config | `.ini`, `.cfg`, `.conf`, `.properties`, `.editorconfig` | `§` |
| Executable | `.exe`, `.msi`, `.com`, `.appimage` | `▲` |
| Library | `.dll`, `.so`, `.dylib`, `.lib`, `.a`, `.rlib`, `.o`, `.obj` | `╬` |
| Other code | other source languages: `.rb`, `.php`, `.swift`, `.lua`, `.dart`, `.scala`, `.ex`, `.exs`, `.erl`, `.clj`, `.pl`, `.r`, `.jl`, `.vue`, `.svelte`, `.v`, `.sv`, `.vhd`, `.asm`, `.s`, `.wasm`, `.wat`, `.gradle`, `.groovy`, `.tcl`, `.d`, `.fs` | `«` |
| Key or certificate | `.pem`, `.crt`, `.cer`, `.key`, `.pfx`, `.p12`, `.pub`, `.gpg`, `.asc` | `¢` |
| Diff | `.diff`, `.patch` | `±` |
| Craw | `.craw` | `Ψ` |
| Craw form | `.crawform` | `ψ` |

The icons are a fixed table: a file type that is not listed shows as a plain
file. A folder with one of the listed names shows its kind's icon, open or
closed; any other folder shows the folder icon, or the open-folder icon while it is
expanded.

### The tool bar

The tool bar is the row of icon buttons under the menu bar. **Hover** a button for
a tooltip with its name and key; the buttons have no captions, so the tooltip is
how you read them. When the window is too narrow for every button, the ones that
do not fit move behind a **chevron** (&#9662;) at the right end of the bar; click
it for a menu of those buttons by name, and pick one to run it. (In the terminal
IDE the buttons are one-cell symbols and the same chevron menu names them.)

**View > Toolbar** (also *Toolbar* in the command palette) shows or hides the bar. It is a
check item, checked while the bar is on screen. Hiding it gives its row back to
the editor; the choice is saved in the setting `appearance.toolbar` and comes back
at the next start. Zen mode and a maximized pane hide the bar while they last and restore it as it was.

## Design, text and code

The **Design** tab shows the form as it will look, with its menu bar and
window frame. Next to it, the form's `.rfm` tab shows the same form as
text (**View > View Form as Text**, <kbd>Alt</kbd>+<kbd>F12</kbd>): edit
the text and switch back to Design to apply it. If the text has an error,
the form is left as it was and the problem is marked.

![The form as text: the .rfm tab beside Design](../images/form-as-text.png)

**View > Toggle Form/Unit** (<kbd>F12</kbd>) switches between the form
and its code (`unit1.rfm` and `unit1.rs`).

## Finding commands

- The **Start** page opens when Final Forge starts without a project:
  recent projects, templates, the tip of the day and links into this help
  (**View > Start Page** opens it again).
- **F1** opens the help of whatever has the focus: the selected property
  in the Object Inspector, the component on the form, the class on the
  palette, the word at the caret in code.
- **Search > Search Everywhere...** (<kbd>Ctrl</kbd>+<kbd>Q</kbd>) finds
  commands, files, symbols, settings and help topics in one box; type `?`
  in it for its prefixes.
- **View > Command Palette...** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>P</kbd>)
  is the same box for commands only: every command with its category and
  key, recently used first.
- **Search > Go to File...** (<kbd>Ctrl</kbd>+<kbd>P</kbd>) opens a file by
  fuzzy name.
- **Help > Keyboard Shortcuts** lists every key as you have them mapped.
- **Help > Language Tours** opens a tutorial project that teaches Rust,
  Nim or Zig lesson by lesson: F9 runs the lesson in the editor and
  <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>K</kbd> checks its exercises (see
  [Learning a language with the tours](language-tours.markdown)).
- [Finding your way](finding-your-way.markdown) has all of it, with the
  Outline, References and Problems windows.
- **Tools > Options... > Key Mappings** changes any command's key.
- The IDE also runs in a terminal window: see
  [The terminal IDE](terminal-ide.markdown).
- Every menu is listed in the [menu reference](menu-reference.markdown),
  every key in [keyboard shortcuts](keyboard-shortcuts.markdown).

## Options

**Tools > Options...** has these pages:

- **Environment**: the external editor (F12 on a form can open its code
  there; empty means VS Code), where cargo and rust-analyzer were found,
  and where the settings file is.
- **Editor**: tab width, hover delay, line numbers, current-line
  highlight, indent guides, folding, minimap, inlay type hints, dark
  colors.
- **Form Designer**: grid size, show/snap to grid, alignment guides, show
  anchors, snap to text baselines, distances while dragging, control
  spacing, container padding, snap distance, guide colors.
- **Python**: the interpreter and language server for `.py` files, and
  uv and Pixi.
- **Languages**: each language's build tool and language server (empty
  boxes use the ones found). A program that is missing has an
  **Install...** button beside it (see
  [Setting up the languages](building-running.markdown#setting-up-the-languages)).

The dialog opens at once: what each box finds (some programs are asked
their version, WSL may need to start) is filled in as it is found
("Checking..." until then), and remembered for the next time.
- **AI Assistant**: provider, model, key and the MCP port (see
  [The AI assistant and MCP](ai-assistant.markdown)).
- **Key Mappings**: the key of every command; conflicts are shown.

## Opening and saving

- **File > Open Project...** (<kbd>Ctrl</kbd>+<kbd>F11</kbd>) opens a
  project folder: its form in the designer, its files in Projects,
  rust-analyzer on it. **File > Reopen** lists the last ten projects.
- **File > Open File...** (<kbd>Ctrl</kbd>+<kbd>O</kbd>) opens a form or
  any code file; **File > Open Folder...** shows any folder in Projects (every
  folder dialog takes a typed or pasted path, offers your favorites, the open
  roots and recent projects, and reopens on the last folder you chose for that
  command; in the terminal and Skia windows <kbd>Ctrl</kbd>+<kbd>L</kbd> is the
  path line, <kbd>Tab</kbd> completes it and <kbd>Ctrl</kbd>+<kbd>D</kbd> pins a folder);
  **File > Workspace > Add Folder to Workspace...** shows several at once
  ([Workspaces](workspaces.markdown)).
- **File > Save All** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>S</kbd>) saves
  the code tabs, the form, its unit and the project files.
- New, Open, Exit and closing the window ask before losing unsaved
  changes. Files changed on disk (by VS Code beside the IDE, say) are
  reloaded at once; a tab with unsaved changes gets a bar to reload, keep
  or compare (see [Working with VS Code side by side](vscode.markdown)).
- Undo is unlimited in the designer and the editor; undoing back to the
  saved state clears the modified mark.
