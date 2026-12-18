# Working with VS Code side by side

Final Forge is made to be used together with Visual Studio Code. Design
forms, set up the project, build, run and debug in Final Forge; write
code in whichever of the two you like. Both edit the same files, and
each picks up what the other saves, so you can switch at any moment.

## Jumping to VS Code

| Command | Default key | Opens |
|---|---|---|
| **File > VS Code > Open Project in VS Code** | <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> | the project folder |
| **File > VS Code > Open File in VS Code** | <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> | the active file, at the caret's line and column |
| **File > VS Code > Open Form Text in VS Code** | | the form's `.rfm` text |

The same keys work in every key profile (Delphi, Eclipse, IntelliJ IDEA,
VS Code, Visual Studio); **Tools > Options... > Key Mappings** changes
them. Open Project in VS Code is also on the tool bar (the page with an
arrow), and **Open in VS Code** is in the Projects tree's context menu
(the selected file, or the project for a folder).

- A file opens in the window of its project folder (`code <project> -g
  file:line:column`), so rust-analyzer in VS Code sees the whole
  workspace. A VS Code window that already shows the project comes
  forward instead of a new one opening.
- Unsaved code tabs and the form are saved first, so VS Code shows what
  Final Forge shows.
- The first time a project without a `.vscode` folder goes to VS Code,
  Final Forge offers to add one: the extensions to recommend
  (rust-analyzer, CodeLLDB, Even Better TOML for Rust; the language's own
  for Nim, Zig and Python) and, for Cargo projects, `tasks.json` (cargo
  build, run and test) and `launch.json` (debugging with CodeLLDB).
  Declining is remembered for that project. A project that has a
  `.vscode` folder is never touched.
- A new folder may open in VS Code's Restricted Mode, which turns
  rust-analyzer off: choose **Trust** (trusting the parent folder covers
  all your projects).

### Finding VS Code

Final Forge looks for VS Code's command line, in this order:

1. the command in **Tools > Options... > Environment > External editor**,
   when it is VS Code or an editor that takes its command line (VS Code
   Insiders, VSCodium, Cursor, Windsurf);
2. `code` on the `PATH`;
3. where the installers put it: on Windows
   `%LOCALAPPDATA%\Programs\Microsoft VS Code` (the user installer) and
   `Program Files\Microsoft VS Code` (the system installer); on macOS
   `/Applications/Visual Studio Code.app` and `~/Applications`; on Linux
   `/usr/bin`, `/usr/share/code`, snap and flatpak;
4. the same for VS Code Insiders, then VSCodium.

On Windows `code.cmd` is a batch file; Final Forge runs what it runs
(`Code.exe` with its `cli.js`) directly, so no console window flashes up.
When VS Code is not found, Final Forge says so and offers to open the
download page, <https://code.visualstudio.com/download>.

## Changes made in VS Code show up in Final Forge

Final Forge watches the project folder (with `ReadDirectoryChangesW` on
Windows and inotify on Linux; elsewhere it compares modification times
every half second). What VS Code saves arrives in Final Forge well under
half a second later:

- **A code tab without unsaved changes reloads at once.** Only the lines
  that changed are replaced, as one step that **Edit > Undo** takes back;
  the caret, selection, scroll position, folds and breakpoints stay
  where the lines around them did not change.
- **A code tab with unsaved changes** keeps them and shows a bar over the
  editor: *changed on disk, and has unsaved changes here*, with
  **Reload** (take the file; Undo brings your edits back), **Keep Mine**
  (keep your text; saving overwrites the file) and **Compare** (a diff tab
  of the file on disk against your text).
- **A file deleted on disk** keeps its tab, marked as unsaved so nothing
  is lost, with a bar offering **Close** or **Keep** (Save writes the
  file again). **A file renamed on disk** keeps its tab, which follows the
  new name.
- **New and removed files** appear in and disappear from the Projects
  tree.
- **The form open in the designer** reloads when its `.rfm` changes; if the
  designer has unsaved changes too, Final Forge asks first.
- **The form's code**: handler stubs and the component list Final Forge
  generates are read from the file whenever the designer needs them, so
  edits made in VS Code count at once. A handler renamed in VS Code (one
  the form's events use disappears and one no event uses appears) is
  renamed in the form's events too; save the form to keep that.
- **The language servers** hear of every change
  (`workspace/didChangeWatchedFiles`, and `didChange`/`didSave` for the
  open files), so the Problems pane and the squiggles follow.

What Final Forge writes itself (saving, handler stubs) is recognized and
not reloaded, so the two never echo each other's saves back and forth.
Bursts of changes (an editor saving through a temporary file, git
switching branches) are taken in as one. Build output and tool folders
are not watched: `target`, `.git`, `node_modules`, `__pycache__`, `.venv`,
`zig-cache`, `zig-out`, `nimcache` and `.rust-studio`.

## A typical session

1. **File > New Items** (or **File > Open Project**): the project and its
   form in Final Forge. Design the form; double-click a button for its
   click handler.
2. <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>V</kbd> in the handler: VS Code
   opens at that line. Write the code there; save.
3. Back in Final Forge the unit already shows your code. Add more
   controls; their fields and stubs are written to the unit, which VS
   Code in turn reloads.
4. <kbd>F9</kbd> builds and runs in Final Forge, or run the `cargo run`
   task in VS Code.
