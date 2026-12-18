# The command bar

One box finds files, runs any command, jumps to a symbol or a line and
searches the text of the project. Press <kbd>Ctrl</kbd>+<kbd>P</kbd> for
files or <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> for commands. It
opens over the top of the window and is not a dialog: nothing waits for it,
and <kbd>Esc</kbd> (or a click anywhere else) closes it and puts the cursor
back where it was, selection and all.

Files in the list (Go to File, recent files, search hits) start with the icon of
their kind, and recent projects have their own symbol (see
[Icons](ide-tour.markdown#icons)).

The command bar is the fastest way to do anything yourself, and it reaches
the same list of commands that an AI agent works with: every menu item is in
it, and the agent runs them exactly as you do (see
[The AI assistant and MCP](ai-assistant.markdown)). If you can find a command
here, you can also ask your agent to run it.

The same two keys work whatever has the focus: the code editor (also with a
completion list open), the form designer, the terminal, a docked window.

## Modes

The first character of the box picks what it searches. Type a prefix at
any time; the bar stays open and changes mode. Delete the prefix to go back
to files.

| Type | Searches | Example |
|---|---|---|
| (nothing) | Files of the project | `parser`, `src/ui/bar`, `*.rs foo` |
| `>` | Commands: everything the menus do, and more | `>close all`, `>theme dark` |
| `@` | Symbols of the active file | `@new` |
| `#` | Symbols of the whole project (the language server) | `#Widget` |
| `:` | A line of the active file | `:42`, `:42:7` |
| `%` | Text in the project's files (Find in Files, live) | `%TODO` |
| `!` or `/` | Recent projects (Open Recent) | `!demo` |
| `~` or `+` | Settings (Tools > Options pages) | `~font` |
| `?` | This list; Enter on a row puts its prefix in the box | `?` |

<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> is the same box with `>` already typed.
<kbd>Ctrl</kbd>+<kbd>P</kbd> while the bar is open switches it to files, and
<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd> to commands.

## Files

- The empty box lists what is open, then the files you visited lately,
  then the rest, with the folder under the name dimmed and a glyph for the
  file's language.
- Typing is fuzzy: letters in order, not next to each other. The name counts
  more than the folders, the start of a word counts (`mw` finds
  `main_window.rs`, `MainWindow.cs`), and a name that starts with what you
  typed leads. `ui/but` matches along the path.
- `*.rs foo` lists only Rust files that match `foo`; `*.md` alone lists
  every Markdown file.
- `main.rs:42` and `main.rs:42:7` open the file at that line (and column).
- The project's `.gitignore`, build output (`target`, `node_modules`,
  `dist`, `zig-cache`, `__pycache__`...) and version control folders are
  left out. A file you have open is always found. A source control change
  colors the name as the Projects tree does.
- A big project is indexed in the background while you use the IDE; the
  list says "Indexing..." until it is complete and fills in as it grows.

## Commands

Every command of the IDE is here, under the name the key mapping page uses
(`File: Save All`): menu items with their menu path, commands that have no
menu, the context menu's, and:

- **Open Recent: demo**, **Switch to main.rs**, **Color Theme: Monokai**,
  **New Project: Console Application** and **Go to Line...**, **Go to
  Symbol in File...**.
- Toggles show **on** or **off**; the right edge shows the command's
  current key, whatever key profile or custom mapping you use.
- A command that cannot run now (it needs a project, a file or a selection)
  is dimmed, says why and does not run.
- With an empty box the commands you ran lately lead.

## Keys

| Key | Does |
|---|---|
| <kbd>Up</kbd> / <kbd>Down</kbd>, <kbd>PgUp</kbd> / <kbd>PgDn</kbd>, <kbd>Home</kbd> / <kbd>End</kbd> | Move the selection |
| <kbd>Enter</kbd> | Open the file, run the command, go to the symbol |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | Open the file (or search hit) to the side, in a split |
| <kbd>Shift</kbd>+<kbd>Enter</kbd> | On a command: show where its key is set (Options > Key Mappings) |
| <kbd>Tab</kbd> | Complete what all the rows start with |
| <kbd>Esc</kbd> | Close; the focus goes back |
| click | Run the row; a click outside closes |

Other keys that open it: <kbd>Ctrl</kbd>+<kbd>Q</kbd> (Search Everywhere)
and <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>A</kbd> open it too, and the
Search and View menu items (Go to File..., Command Palette...) do.
<kbd>Ctrl</kbd>+<kbd>G</kbd> (Go to Line), <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd>
(Go to Symbol) and Go to Symbol in Workspace open it with `:`, `@` and `#`.

Key profiles: Ctrl+P and Ctrl+Shift+P are the default. The profiles that
use them for something else keep their own: IntelliJ's Go to File is
<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>N</kbd> and Find Action
<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>A</kbd>, Eclipse's Quick Access
<kbd>Ctrl</kbd>+<kbd>3</kbd>; the Command Bar commands are in the list
by name in every profile, and Options > Key Mappings changes any key.
(Eclipse's Go to Matching Bracket moved to <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>\\</kbd>,
VS Code's key, so that Ctrl+Shift+P opens the bar in the editor too.)

## Settings

**Tools > Options > Command Bar**:

- Show recent files and commands first.
- Preview a file in the italic preview tab as the arrow keys move over
  the list (off by default; Esc brings your tab back).
- Also leave out: globs such as `*.min.js`, `vendor` or `docs/generated`.
- Most results listed.

## Tips

- Forgot a key? `>` then the command's name shows its key at the right.
- `>theme` lists every theme (the VS Code themes too): Enter applies it.
- `%` is Find in Files without opening a window; for replacing and
  filtering use <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F</kbd>.
- Screen readers: the box is named for its mode, the list is a list of
  rows with the selected one announced, and "N results" is announced as
  you type.

For the rest of the ways to find things, see [Finding your way](finding-your-way.markdown);
all the keys are in [Keyboard shortcuts](keyboard-shortcuts.markdown).
