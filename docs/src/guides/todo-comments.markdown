# TODO comments

The **TODO** window (**View > Tool Windows > TODO Tracker**, or the command
**TODO: Show TODO Window**, <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>K</kbd>)
lists every `TODO`, `FIXME`, `HACK`... comment of the project in one table.
Click a row to see where it is, press <kbd>Enter</kbd> (or double-click) to
open the file at that line.

Only **comments** count: the scanner uses the language's own grammar (the one
the editor colors with), so a `"// TODO"` inside a string is not a TODO.
Rust, Go, Nim, Zig, C and C++, Python, Craw, JavaScript, TypeScript, HTML,
CSS, SQL, shell scripts, TOML, YAML, Markdown (`<!-- -->`) and Haskell are
scanned by grammar; OCaml, Lua, INI and a few more use a smaller lexer that
knows their comment and string syntax. Build output and version-control
folders (`target`, `node_modules`, `.git`, `dist`...) are skipped, like in
Quick Open, `.gitignore` is honored, binary files and files over 2 MB are
left alone.

## The table

| Column | Shows |
|---|---|
| Tag | a colored icon and the tag word (`FIXME` red, `TODO` accent, `HACK` yellow, `NOTE` blue, `XXX` gray) |
| Message | the text after the tag, plus the continuation lines of the same comment; `!` marks and the author in `TODO(name)` come before it |
| File | the path relative to the project, the folder dimmed |
| Line | the line of the tag |

The first row of the pane is the **scope**: *Current File*, *Open Files*,
*Project* or *Workspace* (every root of a multi-root workspace). Below it, a
toggle per tag shows how many there are; click one to hide that tag. The
**group** box groups by file, tag, folder or author (from `git blame`, read
in the background, only when Git is installed and the project is in a
repository); **sort** orders by tag (FIXME first), file, line, message or
priority. Groups fold with a click, <kbd>Left</kbd>/<kbd>Right</kbd>, or the
expand and collapse buttons.

The **filter** box understands words and a few terms:

| Term | Keeps |
|---|---|
| `crash` | rows whose message, file, tag or author contains it |
| `tag:fixme,hack` | those tags |
| `file:src/ui` | files whose path contains it |
| `author:ann` | that author (the comment's `TODO(ann)` or Git's) |
| `prio:high` | `!!!` (`medium`: `!!`, `low`: any `!`) |

The count shows on the tab (`TODO 12`) and in the status bar; click the
status bar item to open the window. Turn the item off, or hide it when there
is nothing, under **Tools > Options > Editor > TODO tags**.

## How a comment is read

```rust
// TODO(ann)!: handle the empty case
//   and the one with a trailing slash
```

is one row: tag `TODO`, author `ann`, priority 1, message *handle the empty
case and the one with a trailing slash*. A continuation line is a comment-only
line right below (or the next line of the same block comment); a blank
comment line, code, or another tag ends it.

## Keeping it up to date

The first scan runs on the background threads: the pane shows
*Scanning 1,234 files...* and the rows as they are found; typing is never
blocked. The result is saved in a small index in the settings folder
(`todo-cache`), keyed by each file's size and modification time, so opening
the project again shows the list at once and reads only the files that
changed since. While you work:

- files changed by other programs (the file watcher) or saved here are
  scanned again;
- the files open in editors are scanned from the **editor's text** a moment
  after you stop typing, so unsaved comments are in the list.

**Rescan** in the pane's tool bar (or *TODO: Rescan the Project*) starts over.

## Context menu

| Item | Does |
|---|---|
| Open, Open to the Side | opens the file at the line (<kbd>Ctrl</kbd>+<kbd>Enter</kbd>: beside the current editor) |
| Copy, Copy as Markdown | the row as text, or as a `- [ ]` task item |
| Mark as Done | changes the tag word to `DONE` in the editor, as one edit: <kbd>Ctrl</kbd>+<kbd>Z</kbd> undoes it |
| Ignore This One (<kbd>Delete</kbd>) | hides it; kept per project in `.rust-studio/todo-ignore.txt` |
| Restore Ignored TODOs | brings them all back |

## In the editor

- The tag words are painted as **chips** (bold on a tinted background, in the
  tag's color) inside comments. Turn it off with *Highlight TODO comments*.
- *Mark lines with a TODO in the gutter* (off by default) puts a dot in the
  gutter.
- **TODO: Insert TODO Comment** writes `TODO(name): ` at the caret in the
  language's comment syntax (`//`, `#`, `<!-- -->`...). The name is Git's
  `user.name` (its first word), else your user name.
- **TODO: Next TODO** (<kbd>Alt</kbd>+<kbd>F6</kbd>) and **Previous TODO**
  (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F6</kbd>) jump through the TODOs of
  the current file, then on to the next file.
- **TODO: Export to Markdown** writes `TODO.md` in the project folder (and
  copies it): a checklist grouped by file. If the project already has a
  `TODO.md` that this export did not write (one that does not start with
  `# TODO`), it asks before replacing it; say **Cancel** and the list is
  only copied, and your file is kept.

## Tools > Options > Editor > TODO tags

- The **tags**, one per line: *name*, *color*, *icon*. The color is `accent`,
  `error`, `warning`, `info`, `success`, `hint` (they follow the theme) or
  `#RRGGBB`; the icon is a Lucide name. The order is the priority when
  sorting. The defaults are FIXME, BUG, TODO, HACK, XXX, OPTIMIZE, REVIEW and
  NOTE.
- *Tags are case sensitive*: on by default, because prose says "todo" all the
  time.
- *Markdown task items*: `- [ ] text` lines of `.md` files are TODOs.
- A **regular expression** replaces the tag words: for example
  `TODO\(([^)]*)\):` finds only `TODO(name):` comments, and the first group
  is the author. A group named `tag` picks the tag; `author` the author.

## For agents

The MCP tool `list_todos` (read-only) answers with the same list as JSON:
`scope` (`file`, `open`, `project`, `workspace`), `tags` (`TODO,FIXME`) and
`file` (part of a path) narrow it. See [Driving Final Forge from an AI
agent](mcp.markdown).
