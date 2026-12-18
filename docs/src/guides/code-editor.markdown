# The code editor

Code opens in tabs beside the Design tab. The editor works like VS Code,
and for Rust it is backed by **rust-analyzer**, the same engine VS Code
uses.

The **Edit > Text Selection** submenu holds the commands that work on the
selection: **Format Selection**, **Expand Selection** and **Shrink Selection**
(<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>Right</kbd> / <kbd>Left</kbd>: the
selection grows or shrinks by syntax), **Duplicate Selection or Line** and
**Surround With...**.

**Edit > Text Selection > Duplicate Selection or Line** duplicates selected
text immediately after the selection and selects the new copy. With no
selection it duplicates
the current line. Multiple selections are duplicated together as one undo step;
when some cursors have selections, cursors without a selection keep their
positions relative to the surrounding text. The IntelliJ IDEA keyboard profile
binds this action to <kbd>Ctrl</kbd>+<kbd>D</kbd>. Other profiles can assign it
in **Tools > Options > Keyboard** or find it in the command palette.

Paired typing respects strings and comments: brackets typed there are literal,
and an escaped quote is inserted instead of skipping the quote already after
the caret. Explicitly surrounding a selection with a pair still works.

![The form's unit in the editor](../images/code-editor.png)

## Tabs and files

- Each tab starts with the icon of its file's kind (see [Icons](ide-tour.markdown#icons)).
  A dot on a tab marks unsaved changes. Close a tab with its close box, a
  middle click or <kbd>Ctrl</kbd>+<kbd>F4</kbd>; **File > Close All**
  closes them all; **File > Revert Changes** goes back to the file on disk.
- <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Tab</kbd>
  cycle the tabs.
- <kbd>F12</kbd> on a form opens its unit; in code, <kbd>F12</kbd> goes to
  the definition under the caret (to the form when there is none).
- **Large files.** Opening a file over 32 MB asks first (the IDE does not
  respond while it reads and lays out the file); a file over 512 MB is not
  opened in a tab.
- The **Projects** tree (right) lists the project's files. Moving a folder
  into itself (or into one of its own subfolders) is refused.
- <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>T</kbd> (**Reopen Closed Editor**)
  brings back the last tab you closed, up to twenty of them, with its
  caret.
- Right-click a tab for **Close Others**, **Close to the Right**, **Close
  Saved**, **Copy Path** and **Reveal in File Manager**. The editor
  surface keeps its own right-click menu: Go to Definition, Peek
  Definition, Find All References, Rename Symbol and Quick Fix, the
  clipboard, then submenus for **Go To**, **Source**, **Run and Debug**,
  **Fold**, **Transform**, **AI Assistant** and **Version Control**.
- **Tools > Options > Editor > Saving** sets auto save (off, after a delay,
  or when the editor loses the focus) and what a save tidies (trailing
  whitespace, the final newline); File > Save Behavior > Auto Save and File > Save Behavior > Tidy on Save
  are the same settings.
- **Restore the Last Project on Start** (**File > Save Behavior > Tidy on Save**) opens
  the last project and its tabs again when Final Forge starts.
- **Preview tabs.** A single click on a file in the Projects tree shows it in
  an *italic* preview tab. The next file you look at replaces it; an edit, a
  save, a double click or **Keep Editor Open** (<kbd>Ctrl</kbd>+<kbd>K</kbd>
  <kbd>Enter</kbd>) makes it a normal tab. Set `files.preview_tabs` to `false`
  in the settings file to open every file in a normal tab.
- **Pinned tabs.** **Pin** (tab menu, or <kbd>Ctrl</kbd>+<kbd>K</kbd>
  <kbd>Shift</kbd>+<kbd>Enter</kbd>) puts a tab at the front with a small
  mark; Close Others, Close to the Right and Close Saved leave it open, and
  it is pinned again when the project reopens. (The chords <kbd>Ctrl</kbd>+<kbd>K</kbd>
  <kbd>Enter</kbd> and <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Shift</kbd>+<kbd>Enter</kbd>
  are in the VS Code key profile; the tab menu and the command palette have
  the commands in every profile.)
- **Editor groups.** Up to four editor areas side by side or stacked, as in VS Code.
  - **View > Editor Groups > Split Editor Right** (<kbd>Ctrl</kbd>+<kbd>&#92;</kbd> with the
    VS Code key profile) and **Split Editor Down** (<kbd>Ctrl</kbd>+<kbd>K</kbd>
    <kbd>Ctrl</kbd>+<kbd>&#92;</kbd>) open the file of the active tab in a new group, as
    another tab of the same file. The two tabs share the text: an edit in one shows in the
    other, the modified mark and a save belong to the file, and each tab keeps its own caret
    and scrolling. Closing one of the tabs closes only that view; the last one asks about
    unsaved changes. The gutter marks and the squiggles follow the edit. Hover
    and parameter help return to the view that requested them; replies for an
    edited, closed or hidden view are discarded.
  - **Drag a tab** out of its strip: to the middle of a group moves it there; to a place in
    another strip puts it there (and reorders within its own); to the edge of a group
    (the outer quarter of the left, right, top or bottom) splits the group and puts the tab in the
    new one. An outline shows where it lands, and <kbd>Esc</kbd> cancels. A group's only tab
    does not split from its own group. Only code tabs move: the Design tab, the form's text and
    the diagrams stay in the first group.
  - **Move Editor to Next / Previous Group** (<kbd>Ctrl</kbd>+<kbd>K</kbd>
    <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Right</kbd>/<kbd>Left</kbd>) moves the tab (after the
    last group, to a new one on its right). **Focus Next / Previous Group**
    (<kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>Right</kbd>/<kbd>Left</kbd>), and in the
    VS Code profile <kbd>Ctrl</kbd>+<kbd>1</kbd> to <kbd>Ctrl</kbd>+<kbd>4</kbd> go to the
    groups by number. F6 visits each group in turn.
  - **Equal Group Sizes** shares the room evenly; **Join Groups** brings every tab into the first
    group; **Close Group** (<kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>W</kbd>) closes the group's tabs.
    A group goes when its last tab does. Drag the splitter between groups to resize.
  - The group that has the focus shows an accent bar on its active tab. Files you open go to
    that group. The layout, each group's tabs and the front tab of each come back when the
    project reopens.
- **View > Zen Mode** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>Z</kbd>; <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Z</kbd> with the VS Code key profile) hides the
  docks, the bottom pane, the tool bar and the status bar and maximizes the
  window; the same command brings the layout back exactly as it was.
- **Preferences: Open Settings File** opens the settings file in a tab, and
  **Preferences: Open Keyboard Shortcuts** (<kbd>Ctrl</kbd>+<kbd>K</kbd>
  <kbd>Ctrl</kbd>+<kbd>S</kbd> with the VS Code key profile) opens Tools >
  Options at the key mappings.

## Editing

- **Multiple cursors** (**Edit > Multiple Cursors**): <kbd>Alt</kbd>+click
  adds a cursor, <kbd>Ctrl</kbd>+<kbd>D</kbd> selects the word and then
  adds its next occurrence, <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>L</kbd>
  selects every occurrence, <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Up</kbd>/<kbd>Down</kbd>
  add a cursor above or below, <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>I</kbd>
  puts one at the end of every selected line. **Column (box) selection**:
  hold <kbd>Shift</kbd>+<kbd>Alt</kbd> and drag.
- Brackets and quotes close themselves (not inside strings and comments,
  where they are literal); new lines are indented. In Haskell, <kbd>Enter</kbd>
  also indents after a line that opens a layout block (`where`, `let`, `do`,
  `of`, `mdo`, `rec`, a lambda case, or a trailing `=` or `->`), lines up
  with the first declaration of a block that starts on the same line, ends
  a one-line `let` block at `in` or a closing bracket, and leaves comments,
  pragmas, strings and the file's own tabs alone.
- **Whole lines.** With no selection, <kbd>Ctrl</kbd>+<kbd>C</kbd> copies
  and <kbd>Ctrl</kbd>+<kbd>X</kbd> cuts the caret's line (the line of each
  cursor, when there are several). Pasting such a copy with no selection
  puts the line above the caret's line, wherever the caret is in it, and
  does so in any editor tab; one undo takes it back.
- **Clipboard history.** **Edit > Clipboard > Clipboard History...**
  (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Y</kbd> in every key
  profile) lists the last 20 things you copied or cut in the IDE's code
  editors, newest first, each marked *Selection* or *Whole lines* with its
  size and the start of its text. Type to filter, <kbd>Enter</kbd> pastes
  the entry into the editor you came from (as a normal paste: whole lines
  go above the caret's line, several cursors share the text out, one undo
  step) and <kbd>Esc</kbd> cancels. A paste from the list leaves the system
  clipboard as it was. The history is kept in memory only (it is gone when
  the IDE closes), a copy over 1 MiB is not kept, an entry copied again
  moves to the top, and **Clear Clipboard History** empties it. A read-only
  editor is not pasted into. Text copied elsewhere, in a terminal for
  example, is not in the list. <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>
  still pastes in a [terminal](terminal.markdown).
- <kbd>Ctrl</kbd>+<kbd>/</kbd> comments lines; <kbd>Alt</kbd>+<kbd>Up</kbd>/<kbd>Down</kbd>
  move lines; <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>I</kbd> /
  <kbd>U</kbd> indent and outdent a block.
- **Text editing extras** (the full list with the Eclipse and IntelliJ IDEA keys is in
  [Editor features](editor-features.markdown)): <kbd>Alt</kbd>+<kbd>/</kbd> completes the
  word from the file (again: the next one), <kbd>Ins</kbd> switches to overwrite mode,
  **Edit > Transform Case > Toggle Case**, **Edit > Text Selection > Auto-Indent Lines**,
  Expand Selection by syntax node (also without a language server), **Smart Paste**
  (a block pasted at the start of a line takes that line's indentation), **CamelHump Word
  Stops** (**View > Editor**, off by default) and <kbd>Tab</kbd> after `items.for`,
  `ready.not` or a snippet's prefix.
- **Folding** (**Edit > Folding**): click the chevrons in the gutter (the
  range shows while the mouse is over them), <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>[</kbd>
  / <kbd>]</kbd> fold and unfold, **Fold All** and **Unfold All**;
  **Go to Bracket** is <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>\\</kbd>.
  The levels have their own keys: <kbd>Ctrl</kbd>+<kbd>K</kbd>
  <kbd>Ctrl</kbd>+<kbd>1</kbd> to <kbd>7</kbd> fold everything at that
  depth, <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>L</kbd> toggles
  the fold at the caret, <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>[</kbd>
  / <kbd>]</kbd> fold and unfold recursively, and the same prefix with
  <kbd>8</kbd>, <kbd>/</kbd> and <kbd>-</kbd> folds all regions, all
  comments, or everything except the block at the caret.
- **Cursors and selection**: <kbd>Ctrl</kbd>+<kbd>U</kbd> undoes the last
  cursor move, <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>D</kbd>
  moves the last selection on to the next match, and **Select to
  Bracket** selects what a pair of brackets holds.
- **Edit > Sort and Join**: sort lines ascending or descending, delete
  duplicate lines, reverse, join and transpose lines, and **Trim Trailing
  Whitespace** (<kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>X</kbd>).
  <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>BkSp</kbd> and <kbd>Ctrl</kbd>+<kbd>K</kbd>
  <kbd>Ctrl</kbd>+<kbd>K</kbd> delete everything left and right of the
  caret on the line. Each works on every selection at once.
- **Edit > Transform Case**: upper, lower, title, snake_case, kebab-case,
  camelCase and PascalCase.
- **Drag selected text** to move it; hold <kbd>Ctrl</kbd> while dropping to
  copy it. A faint line shows where it will land.

![Sticky scroll, bracket pair colors, word wrap and the minimap](../images/code-editor-polish.png)

## What the editor shows

The **View** menu switches each of these, for every editor at once:

- **Word Wrap** (<kbd>Alt</kbd>+<kbd>Z</kbd>): long lines continue on the
  next rows, indented like the line; <kbd>Up</kbd> and <kbd>Down</kbd> move
  by rows.
- **Render Whitespace**: spaces as faint dots.
- **Minimap**: the whole file in miniature at the right, with problems,
  find matches and the caret's line marked; click or drag it to scroll.
- **Sticky Scroll**: the lines that open the function, `impl` or block
  you are in stay at the top while you scroll; click one to go there.
- **Bracket Pair Colors**: brackets colored by how deep they are nested;
  the bracket matching the one at the caret is boxed.
- **Code Lens**: for Rust, rust-analyzer's **Run** (on `main`) and the
  number of **references** and **implementations** above items; click one
  to run the program in a terminal or list the places. (Tests get **Run
  Test | Debug** from the Test Explorer.)
- **Rulers** (**View > Rulers...**): vertical lines at the columns you
  list (for example `80, 100`).
- **Zoom In / Zoom Out / Reset Zoom** (<kbd>Ctrl</kbd>+<kbd>=</kbd>,
  <kbd>Ctrl</kbd>+<kbd>-</kbd>, <kbd>Ctrl</kbd>+<kbd>0</kbd>, or
  <kbd>Ctrl</kbd>+mouse wheel) change the editors' text size.

Indent guides (with the caret's block highlighted), line numbers (the
caret's in bold), the current line and inlay type hints (**View > Inlay
Type Hints**) are in **Tools > Options... > Editor**, which also has dark
colors; **Tools > Options... > Editor Display** has the switches above.
The editor font defaults to Consolas on Windows and Monospace elsewhere;
choose another in **Tools > Options... > Editor**. Settings you saved
earlier are kept.

## Marks in the gutter

The margin left of the line numbers carries small marks, the same ones in the
graphical IDE and in the [terminal IDE](terminal-ide.markdown) (where each is one
character cell, shown in the last column):

| Mark | Meaning | Terminal |
|---|---|---|
| red dot | a breakpoint; click the margin to set or remove it (see [Breakpoints](debugging.markdown#breakpoints)) | `●` |
| hollow circle | a disabled breakpoint (red) or one the debugger could not place (gray) | `○` |
| diamond | a conditional breakpoint (red) or a logpoint (orange) | `◆` |
| yellow arrow | the line where the paused program is | `►` |
| triangle | **Run** for a test, colored by its last result (see [Testing](testing.markdown#in-the-editor)) | `▶` |
| blue diamond | a bookmark (see [Bookmarks](#bookmarks)) | `♦` |
| green or blue bar | a line added or changed since the last commit (see [Source control](source-control.markdown#change-bars-in-the-editor)) | `▎` |
| red wedge | lines deleted here since the last commit | `▁` |
| amber sun | a quick fix is available (see below) | `☼` |
| square | a hot line of a profile, yellow to red with the heat | `■` |
| dot | a line with a TODO comment, when the option is on | `●` |

Hover a mark for what it says. The same marks are in the other editors of
the IDE, such as the diff tabs of Source Control, which use `+` and `−` for the
lines added and removed.

## Tabs, encodings and line ends

The editor keeps your file as it is. Opening and saving never change
what you did not touch.

- **Tabs stay tabs.** A file indented with tabs (a Makefile, Go, TSV) is
  drawn with tab stops, and <kbd>Tab</kbd>, <kbd>Enter</kbd> and paste
  follow the file's own style. Final Forge used to turn tabs into spaces
  when you saved such a file; it no longer does.
- **Encoding.** UTF-8, UTF-8 with a BOM, UTF-16 and about twenty other
  encodings (Windows-1252, ISO-8859, Shift JIS, GBK, KOI8 and more) are
  read and written back byte for byte. A file that is not valid UTF-8 opens
  with a note and is shown in the encoding that fits. If characters look
  wrong, click the encoding in the status bar and **Reopen with
  Encoding**; **Save with Encoding** converts. A file that could not be
  read without loss warns you before you save it.
- **Line ends.** LF, CRLF and CR are kept. A file with mixed line ends is
  flagged; click the line-end item to make them all one kind.
- **Indentation.** Each file gets its own style and size, found from its
  content. The status bar shows it (**Spaces: 4**, **Tab Size: 4**); click
  it for **Indent Using Spaces / Tabs**, **Change Tab Display Size**,
  **Detect Indentation from Content**, and **Convert Indentation to Spaces
  / Tabs**.

Panels of the status bar can have an icon, such as the bell of the notifications
panel (in the terminal IDE, one character before the text).

The status bar items are all clickable: the position goes to a line, the
language item opens a picker (**Change Language Mode**), then the
indentation, encoding and line end items described above. The same
commands are in the command palette (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>P</kbd>)
as *File: Change End of Line Sequence...*, *File: Change File Encoding...*
and so on.

The message panel (**Ready.** at first) grows to fit its text when the bar has
room; a long message stops at a set width, a narrow bar shares the shortage
with the other panels, and the full text is in the panel's tooltip. The bar
also changes its color while something is going on: in the accent color
during a debug session and in teal while the Remote item names a remote
target (debugging wins when both apply). The text is always there. Set
the setting `status.tint` to `off` in the settings file to keep the bar
neutral.

## EditorConfig

Final Forge reads the `.editorconfig` files of your project
([editorconfig.org](https://editorconfig.org)), so a team's indentation, line
ends and encoding apply to everyone's editor. When a file opens, the
`.editorconfig` files from its folder upward are read, up to the one that says
`root = true` (or the top of the drive). The nearest file wins; inside one file
a later section wins; `unset` takes a property back to "not set".

| Property | What it does |
| --- | --- |
| `indent_style`, `indent_size`, `tab_width` | Tab or spaces, and the width: <kbd>Tab</kbd>, <kbd>Enter</kbd> and paste follow it. `indent_size = tab` uses `tab_width`; `indent_style = tab` alone means `indent_size = tab`; a number is the default `tab_width`. |
| `end_of_line` | `lf`, `crlf` or `cr`: the line end the file is saved with (the status bar's line-end item shows it). |
| `charset` | `utf-8`, `utf-8-bom`, `latin1`, `utf-16le`, `utf-16be`: how the file is read (when it has no byte order mark) and written. If some character does not fit the encoding, the encoding stays and a message says so. |
| `trim_trailing_whitespace` | On save, blanks at the end of lines are removed (`false` keeps them, even when Tidy on Save would trim). |
| `insert_final_newline` | `true` adds a final line break on save, `false` removes it. An empty file stays empty. |
| `max_line_length` | A number puts a ruler at that column; `off` shows no ruler for the file. |

Sections use EditorConfig's globs: `*` (not across `/`), `**`, `?`, `[a-z]`,
`[!abc]`, `{a,b}` (they nest), `{1..5}` (a number range) and `\` to escape. A
pattern without a `/` matches in every folder below the `.editorconfig`; one with
a `/` starts at its folder. `/**/` also matches a single `/`. Patterns are case
sensitive on every system; property names and the values of the known
properties are not. A line that cannot be read is skipped, and a section with a
malformed header is skipped as a whole; a byte order mark or CRLF line ends in
the `.editorconfig` itself are fine.

**What wins.** EditorConfig overrides the IDE's defaults: the indentation found
from the text, the tab width of Tools > Options, the tidying of File > Tidy on
Save. It does not override what you chose for that one file in this session
(the status bar's indentation, line-end and encoding items, Reopen/Save with
Encoding). Save on the `.editorconfig` itself, or edit it elsewhere: open files
take the change at once (when saved here) or within a second (while their tab is
in front), and before every save.

**In the status bar.** An **EditorConfig** item appears for files that have
properties. Its tooltip lists them (*EditorConfig: 4 spaces, LF, utf-8*); a click
opens the `.editorconfig` that governs the file (also *File: Open the
.editorconfig of the Active File* in the command palette). Trimming and the
final newline are one undo step, and a read-only editor is not tidied. Text with a
NUL character is treated as binary and left alone.

**Off switch.** **Tools > Options > Editor > Use .editorconfig files** (the
setting `editor.editorconfig`, on by default). Switching it off puts the open files
back to what the text and the options say.

## Dropping files and folders

Drag files or folders from the file manager onto the IDE window to open them:

- A **file** opens in an editor tab, in the editor group under the pointer
  when you drop it over one. Several files all open; more than 20 ask first.
- A **folder** asks, when a project is open, whether to **open it as the project**
  (Yes; unsaved work of the open project is asked about first) or **add it to the
  workspace** (No) as another folder; with no project open it just opens
  (as a project when it holds one of a language Final Forge knows, else as a folder).
  Folders dropped together with the first one are added to the workspace.
- A `.code-workspace` file opens as the workspace.

Dropping works on Linux (GTK: files offered as a `text/uri-list`, with
percent-escapes and `file://` decoded; only copy and link drops are accepted,
so the source never deletes what you drop) and on Windows (the shell's file
drop). It is not offered on the form designer: that surface has no file
target. There is no drop hint overlay; the window shows the usual drop cursor.

## Saving

- **File > Save Behavior > Auto Save**: **Off**, **After Delay** (a second after you stop
  typing) or **On Focus Change**.
- **File > Save Behavior > Tidy on Save**: **Trim Trailing Whitespace**, **Insert Final
  Newline** and **Trim Final Newlines**, applied when a file is saved.
- **Format on save**, below, still applies.
- The same switches are in **Tools > Options... > Editor**. The menu and the
  page set the same settings.

## Unsaved changes survive a crash (hot exit)

While you work, every modified tab is copied to a recovery file a moment after
you stop typing (and at least every 15 seconds while you keep typing). The
copy is made by a background thread, written to a temporary file and renamed,
so typing never waits for the disk and a crash never leaves half a backup.
The files are in `recovery/<project>/` beside the settings file (see
[Settings](settings.markdown)) and keep the text, the caret and selection, the
encoding, the line ends and what the file on disk looked like.

A backup is removed when the tab saves, when you close it without saving, and
when the IDE exits normally. If the IDE is killed or crashes, the next start
(and every time a project opens) shows **Restore Unsaved Changes** with one
row per file, its folder, how old the copy is and its size:

- **Restore Selected** (the default; <kbd>Enter</kbd>) restores the checked
  files and discards the unchecked ones.
- **Restore All** restores every file; **Discard All** throws the copies away.
- **Decide Later** (<kbd>Esc</kbd>) keeps them and asks again next time.

A restored tab is modified, with the caret where it was; the file on disk is
not written until you save. If the file changed on disk after the backup, the
row says **FILE CHANGED ON DISK** and the tab shows the bar with **Reload**,
**Keep Mine** and **Compare** (the diff), so nothing is overwritten without
your say. A buffer that has no file, or whose file is gone, comes back as a
scratch file named `recovered-<name>`. **File > Restore Unsaved Changes...**
(in the command palette) runs the offer again.

Rules and limits:

- A buffer over 5 MB is not backed up (the status bar says so once); at most
  200 files per project.
- Two windows never restore each other's live buffers: each running IDE owns
  a lock file, and only the backups of IDEs that are gone are offered. On
  systems without `/proc` a window counts as gone 30 seconds after its last
  sign of life.
- A damaged recovery file is ignored and removed, with a message. The text of
  a buffer is never written to a log or a message.
- If the recovery folder cannot be written, the status bar says so once and
  typing goes on.
- Backups hold your text in plain form, readable by your account like the
  files you edit; they are removed when the work is saved or discarded.
- **File > Save Behavior > Tidy on Save > Back Up Unsaved Changes** (setting `editor.hot_exit`,
  on by default; `false` turns it off and removes the copies) switches it.
  `editor.hot_exit_delay_ms` (default 2000) sets the pause before a copy.

## Scratch files

A scratch file is a throwaway file outside every project: **File: New Scratch File...**
(command palette, <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Insert</kbd>
in every key profile) asks for a language, makes `scratch-<n>.<ext>` in the
`scratches` folder beside the settings file and opens it with that language's
highlighting. It is saved like any file and stays after the IDE closes.

- No language server runs for a scratch file; project search, the Projects
  tree and source control never see it.
- **File: Open Scratch File...** lists them, newest first, with each file's
  first line. **File: Rename Scratch File...** and **File: Delete Scratch
  File...** (command palette) act on the active scratch tab or ask which one.
- A modified scratch tab is protected by hot exit like any other file.
- It is not the scratch *project*: **New Application** starts in a temporary
  project folder; a scratch file has no project at all.

## Local history and comparing

Every save keeps a copy of the file: fifty versions or thirty days,
whichever is fewer. Files over 4 MB are not kept. The copies are in the
settings folder, not in your project.

- *File: Local History: Compare with a Version...* shows a version
  next to the file; *File: Local History: Restore a Version...* puts one
  back (undoable).
- Forms are kept too: with a form's **Design** tab active, the same two
  commands compare a version with the form and restore one into the
  designer (see [Saving and recovering a form](form-designer.markdown#saving-and-recovering-a-form)).
- *File: Compare Active File with Saved*, *with Clipboard* and *with...*
  (another file) open the same side-by-side comparison.

## The Timeline

**View > Tool Windows > Timeline** lists the active file's history in one
place, newest first: its local history versions (the ones above) and, when the
project is in a Git repository, the commits that changed it (the last fifty).
Double-click a row, or press **Compare**, to see that version next to the
editor; **Restore** puts it into the editor (**Undo** takes it back). The list
follows the file you work on and refreshes when you save.

In the Projects tree, **Select for Compare** on one file and **Compare with
Selected** on another show the two side by side.

## Quick fix light bulb and format on paste

When the caret rests on a line the language server can fix or refactor, an
amber sun mark (&#9788;) appears in the gutter; click it (or press
<kbd>Ctrl</kbd>+<kbd>.</kbd>) for the list. **View > Editor > Quick Fix Light Bulb**
turns it off.

A rename that reaches more than one file lists the files and how many places
change in each, and asks before it applies; the changed files open unsaved, so
**Undo** takes it back.

**View > Editor > Format on Paste** (off by default) formats just the pasted text
through the language server's range formatter, when the server has one.

## Format on type

**View > Editor > Format on Type** (on by default) lets the language server fix
the text as you type the characters it names, such as rust-analyzer's `=`, `.`,
`>`, `{` and `(`. A server that names none (zls today) does nothing here. The
edits are applied quietly, and only if you have not typed on in the meantime.

**View > Editor > Inlay Hints: Types**, **Inlay Hints: Parameters** and
**Semantic Colors** turn those three on and off one by one; **View > Inlay Type
Hints** stays the master switch for the hints.

## Borrow errors and ownership

Rust's borrow checker says a value was moved or a borrow conflicts; the editor
can show you why, in the text.

**The borrow error explainer** (on by default) puts a `?` marker in the gutter
of each line with a borrow-checker error (E0373, E0382, E0499, E0502, E0503,
E0505, E0506, E0507, E0596, E0597). Click it, or use **View > Borrow
Checker > Explain Error at Caret**, to see the story: the borrow is underlined from where it
starts to its last use, the places the compiler points to are marked with its
own labels, the conflicting use is marked, and the rows above the line explain the
error with a tip, wrapped to the width of the editor. Each "-> line ..." part
jumps to its place. The story
appears once the compiler has checked the file (normally when you save) and
goes away when you edit; it comes back with the next check.

**The ownership view** (off by default) marks the variable under the caret in
its function: where it is live, where it is borrowed (shared or mutably), where
it is moved, and where a use may conflict with a borrow or a move. Rest the
caret on a variable and the marks appear; hover them for what each one means.
It is **approximate**: it reads the code's structure and the types
rust-analyzer already knows, not the borrow checker. A mark that says
"possible" is a guess the compiler has not confirmed; when the compiler reports
an error at the same place, the mark says so and is drawn as a wavy line.

Turn either one on or off with **View > Borrow Checker > Error Explainer** and
**View > Borrow Checker > Ownership View (Approximate)**, or their toolbar buttons. Three settings tune
the ownership view: `borrow.ownership.max_fn_lines` (300: longer functions are
skipped), `borrow.ownership.max_file_kb` (512: larger files are skipped) and
`borrow.ownership.delay_ms` (400: how long the caret rests before the analysis
runs). When something is skipped, the status bar says so.

## Format on save

**Edit > Format on Save** formats files of the current file's language
each time they are saved, with the language server's formatter (rustfmt
through rust-analyzer, zig fmt through zls, ...). It is set per language:
**Tools > Options... > Editor Display** lists them all. When the server is
not running, or does not answer within a moment and a half, the file is
saved as it is and the status bar says why.

## Quick fixes, source actions and statements

**Quick Fix** (<kbd>Ctrl</kbd>+<kbd>1</kbd> Eclipse, <kbd>Alt</kbd>+<kbd>Enter</kbd>
IntelliJ, or a click on the light bulb) collects the fixes of the language
server and those Final Forge knows without one (for example an outdated
dependency version). Exactly one suggestion is applied at once; several open
a list. With no server and nothing of Final Forge's own, nothing is offered:
no action is made up.

**Refactor > Fix All Problems** runs the server's `source.fixAll` over the file.
**Source: Organize Imports on Save** and **Source: Fix All on Save** (command
palette; per language, off by default, like Format on Save) run `source.organizeImports` and
`source.fixAll` before the file is written, then Format on Save runs. A server
that lacks the kind, is still loading or does not answer in time is skipped
and the status bar says why. An action that would change other files is not
applied on save.

**Refactor > Extract Constant** takes the server's constant extraction for the
selection. **Editor: Complete Current Statement** (command palette) closes the open brackets of
the line, adds the terminator (`;` in Rust, C, C++, Zig, JavaScript and
TypeScript; `:` after a Python or Nim header) and moves on, opening a block
for `if`, `fn`, `for` and the like. **Edit > Text Selection > Surround with
Statement** wraps the selected lines in if, if/else, while, for, try, region
and so on, as the language has them.

## Completion tint

While the language server is still working out a completion list, the caret's
line gets a faint blue tint, so you can tell the editor is waiting and not
ignoring you. It shows only after about a fifth of a second, so quick answers
never flash, and it goes away as soon as the list appears, the server answers
with nothing or fails, you press <kbd>Esc</kbd>, move to another line or leave
the editor. **Tools > Options... > Editor Display > Tint the caret's line while
completions load** (on by default) turns it off. The text terminal version
shows the same tint as a dark-blue background on the line.

## Snippets

Your own snippets join the completion list (<kbd>Ctrl</kbd>+<kbd>Space</kbd>)
as you type their prefix; **Edit > Insert Snippet...** (<kbd>Ctrl</kbd>+<kbd>J</kbd>)
lists them alone. **Tools > User Snippets...** opens (and first creates,
with an example) the snippet file of the current file's language,
`snippets/<language>.json` beside the settings (`rust.json`, `zig.json`,
`nim.json`, ...; `global.json` is for every language). A project can add
its own in `.forge/snippets/`. The format is VS Code's:

```json
{
  "Test function": {
    "prefix": "tfn",
    "body": ["#[test]", "fn ${1:name}() {", "    $0", "}"],
    "description": "A #[test] function"
  }
}
```

A snippet body may use the file and time variables: `$TM_FILENAME`,
`$TM_FILENAME_BASE`, `$TM_DIRECTORY`, `$TM_FILEPATH`, `$CURRENT_YEAR`,
`$CURRENT_YEAR_SHORT`, `$CURRENT_MONTH`, `$CURRENT_DATE`, `$CURRENT_HOUR`,
`$CURRENT_MINUTE` and `$CURRENT_SECOND` (also as `${NAME}`). **Edit > Text
Selection > Surround With...** puts a pair (brackets, quotes, a comment, an element such as
`<div class="box">`) around the selected text.

After inserting one, <kbd>Tab</kbd> goes to the next placeholder (`$1`,
`$2`, `${1:default}`) and `$0` is where the caret ends.

## Find and replace

- <kbd>Ctrl</kbd>+<kbd>F</kbd> finds, <kbd>Ctrl</kbd>+<kbd>H</kbd>
  replaces, <kbd>F3</kbd> / <kbd>Shift</kbd>+<kbd>F3</kbd> find the next
  and previous match; regular expressions are supported. The bar shows
  *N of M* and has buttons for match case, whole word and regular
  expression, plus:
  - **Preserve Case**: replacing `foo` with `bar` turns `Foo` into `Bar`
    and `FOO` into `BAR`;
  - **Find in Selection**: matches only inside what is selected;
  - <kbd>Alt</kbd>+<kbd>Enter</kbd> selects every match, so you can edit
    them all at once;
  - <kbd>Up</kbd> and <kbd>Down</kbd> in the find box walk through earlier
    searches.
- **Search > Find in Files...** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F</kbd>)
  goes to the **Search Results** pane, which is a search view of its own:

  ![The search view: the boxes, the toggles, and a tree of files and matches with the replacement shown](../images/search-view.png)

  - **The boxes.** Type in the *Search* box (the selected text of the
    editor is put there first) and the project is searched as you type, on
    a worker thread, so the first matches show while a big project is still
    being read; <kbd>Enter</kbd> searches at once, <kbd>Esc</kbd> stops a
    running search, <kbd>Up</kbd> and <kbd>Down</kbd> walk through earlier
    searches. The buttons beside the box are *Match Case* (`Aa`), *Whole
    Word* (`ab`) and *Regular Expression* (`.*`); *Preserve Case* (`AB`)
    is beside the *Replace* box. The `...` button shows *files to include*
    and *files to exclude* (comma-separated globs: `*.rs, src/**`; a name
    without a slash matches anywhere in the project and a folder name
    stands for what is inside it) and a switch for the `.gitignore` files.
    Folders are skipped by name in every search (`target`, `.git`,
    `node_modules`; more in the setting `search.exclude_folders`, comma
    separated).
  - **The results** are a tree: a row for each file with its number of
    matches, and under it the matches, each with its line number and its
    line with the match highlighted. The header says *N results in M
    files* (a search stops at 10,000 matches and says so). Open files are
    searched as they are in the editor, other files in their own
    encoding.
  - **Replacing.** With text in the *Replace* box every match shows the
    old text struck out and the new text after it (with `$1` and
    `\n` expanded in regular expression mode, in the case of the old text
    with *Preserve Case*). The context menu **Replace** replaces the
    selected match, or all the matches of the selected file; **Replace
    All** (the button) replaces every match left in the tree, after asking.
    Open files change in their editors, as one undo step each; the others
    are written to disk, unless the file changed on disk since the search
    (or is no longer valid in its encoding): that file is left alone and
    the results say to search again. Before a closed file is written, its
    old text goes to the [local history](#local-history-and-comparing).
    **Search: Undo the Last Replace All** (command bar) takes the last
    Replace All back: an open file by one undo step, a closed file by
    writing its old text again. A file changed since the Replace All is
    left as it is, and the status bar names it. Only the last Replace All
    of the session can be undone this way. **Preview the Replacement in the File** opens a
    diff of the file with and without the replacement and changes nothing.
    <kbd>Delete</kbd> (**Dismiss**) takes a match, or all of a file's
    matches, out of the results so that Replace All leaves them alone.
  - **Moving through the results.** <kbd>Enter</kbd> or a double click
    opens the match; **Search > Next Search Result** and **Previous Search
    Result** (<kbd>F4</kbd> / <kbd>Shift</kbd>+<kbd>F4</kbd> with the VS
    Code keys, <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F3</kbd> otherwise) step
    through them from the editor. The buttons at the right of the header
    refresh, clear, collapse, expand and open the results in an editor.
  - **Open Results in an Editor** (also **Search > More Search Tools > Open
    Search Results in Editor**) makes a text document of the results
    (the query and its flags, each file with its numbered lines, the
    totals). It is kept as a `.search` file beside the settings; a
    double click or <kbd>Enter</kbd> on a result line opens the file at that
    line (the command **Search Editor: Open the Result at the Caret** does it
    from the palette).
  - Find All References and the other lists from the language server show
    in the same tree (without the replace parts).
- **Search > Go to Line...** (<kbd>Ctrl</kbd>+<kbd>G</kbd>), **Go to
  File...** (<kbd>Ctrl</kbd>+<kbd>P</kbd>). Go to File lists the files you
  opened last first, and takes `name:line:column` to open the file at a
  position (`main.rs:40:8`).

## More search tools

The newer search commands share the **Search > More Search Tools** submenu.

### Bookmarks

**Search > More Search Tools > Bookmarks** marks lines you want to come back
to. A marked line has a blue diamond (&#9830;) in the gutter.

| Command | Key |
|---|---|
| **Toggle Bookmark** (marks the caret's line, or removes the mark) | <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F2</kbd> |
| **Next Bookmark** | <kbd>Alt</kbd>+<kbd>F2</kbd> (Visual Studio profile: <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>N</kbd>) |
| **Previous Bookmark** | <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F2</kbd> (Visual Studio profile: <kbd>Ctrl</kbd>+<kbd>K</kbd> <kbd>Ctrl</kbd>+<kbd>P</kbd>) |
| **Bookmarks...** (a list of every bookmark) | <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F2</kbd> |
| **Remove Bookmark...** (pick one from the list) | |
| **Clear All Bookmarks** | |

Next and Previous go through the project's bookmarks, across files, and wrap
around; a file that no longer exists is skipped. **Bookmarks...** lists
each one with its file, line and the text of the line: type to filter,
<kbd>Enter</kbd> opens it (a closed file is opened again) and <kbd>Esc</kbd>
leaves everything as it was. The marks follow your edits; deleting a line
moves its mark to where the line was, and Undo puts it back exactly. A file
that is closed keeps its saved lines, and a line past the end of a file that
got shorter goes to its last line. Bookmarks need a code file of the open
project (the status bar says when there is none).

Bookmarks are kept with the project, in `.forge/bookmarks.json` (the file
relative to the project folder, and the line), and come back when the
project opens. With no project open they last until the IDE closes. Rename
(<kbd>F2</kbd>) and Program Reset (<kbd>Ctrl</kbd>+<kbd>F2</kbd>) keep
their keys.

### Recent locations

**Search > More Search Tools > Recent Locations...**
(<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd>; <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>J</kbd>
in the VS Code key profile) lists the places the caret has been in the
project, newest first, up to 100: each with the file, line and column and
the current text of the line (unsaved changes included). Several positions
in one file are separate entries; the place you are at is left out. Type to
filter and press <kbd>Enter</kbd> to go there (**Back**,
<kbd>Alt</kbd>+<kbd>Left</kbd>, returns to where you were); <kbd>Esc</kbd>
closes the list and gives the focus back. If a file has been deleted, it
drops out of the list and you can pick another place. The list starts again
when you open another project. In the Delphi key profile
<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>E</kbd> is Rename Symbol inside a code
editor, so use the menu, the command palette or a key of your own there.

### Structural search and replace

**Search > More Search Tools > Structural Search and Replace...** finds code
by its syntax tree instead of its text, in the file you are editing (the
unsaved text of the active editor is searched), and can rewrite what it
finds. It opens the **Structural Search** page in the bottom pane:

- **Query** is a tree-sitter query. Exactly one capture must be named
  `@match`: its range is what is found and what a replacement replaces. For
  Rust the box starts with a query for function calls,
  `(call_expression function: (identifier) @name arguments: (arguments) @args) @match`;
  `(identifier) @match` finds every identifier. Other languages use the
  node names of their own grammars. Java is not supported.
- **Replace** is a template. `${name}` inserts the source text captured by
  `@name`, `$$` is a literal dollar sign, and an empty template deletes each
  match. A capture the query does not have, or a malformed template, is
  reported.
- **Search** lists the matches with line, column and the line's text;
  <kbd>Enter</kbd> or a double click selects the match in the editor.
  **Cancel** stops a running search.
- **Preview Replace** opens the replacement on the **Refactor Preview**
  page, like the other refactorings: every change can be accepted or
  rejected, and **Apply** makes them in the editor as one undo step. It
  fails if the editor changed after the search, or is read-only.

Limits: the file must be under 2 MiB and 100,000 lines; the query and the
template under 8 KiB; a search stops after 2 seconds, and shows at most 500
matches (a truncated list cannot be replaced: narrow the query). When
matches nest, only the outermost is replaced and the page says how many
inner or duplicate ones were skipped. Replacements that would overlap are
refused. It searches only the current file; there is no project-wide
structural search.

## Rust intelligence (rust-analyzer)

rust-analyzer starts for the project's `Cargo.toml` (found on the PATH or
through rustup; install it with `rustup component add rust-analyzer`).
The status bar shows its state. It gives:

- **completion** as you type, with snippets and automatic imports;
- **hover** information and **signature help**;
- **go to definition** (<kbd>F12</kbd> or <kbd>Ctrl</kbd>+click),
  **find all references** (<kbd>Shift</kbd>+<kbd>F12</kbd>), **go to
  implementation** (<kbd>Ctrl</kbd>+<kbd>F12</kbd>);
- **rename** (<kbd>F2</kbd>), **format document**
  (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F</kbd>), **quick fixes**
  (<kbd>Alt</kbd>+<kbd>Enter</kbd>);
- **symbols**: in the file (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>O</kbd>)
  and in the workspace (<kbd>Ctrl</kbd>+<kbd>T</kbd>);
- errors and warnings underlined as you type, and listed in the
  **Problems** pane (`cargo check` runs on every save);
- **Back / Forward** (<kbd>Alt</kbd>+<kbd>Left</kbd> / <kbd>Alt</kbd>+<kbd>Right</kbd>)
  after jumps.

If it misbehaves, **Run > Restart rust-analyzer**.

## Cargo.toml

In `Cargo.toml`, typing a dependency's name completes it from crates.io
(with its latest version: `serde = "1.0.229"`), and inside a version's
quotes the crate's versions are offered, newest first.
Other manifests (`package.json`, `pyproject.toml`, `go.mod`, `vcpkg.json`,
Conan files) complete the same way and show newer-version hints; see
[Packages](packages.markdown).

## Other languages

Besides Rust, files in about 36 languages are highlighted (C, C++, C#,
Java, JavaScript/TypeScript, Python, Go, Pascal, Zig, SQL, HTML, CSS,
JSON, TOML, YAML, Markdown and more). Python gets a language server when
one is installed (Tools > Options... > Python); Nim and Zig are covered
in [Polyglot programming](polyglot.markdown).

## A CodeEdit in your own program

Each language's grammar is a Cargo feature of CCL of its own
(`code-editor-rust`, `code-editor-python`, `code-editor-typescript`,
...), on top of `code-editor-core`, the editor itself. When a form has a
`CodeEdit`, Final Forge's `Cargo.toml` asks for `code-editor-core` plus
the grammar of each `CodeEdit`'s **Language** (Rust for one with no
language set, and any language the code names, as in
`CodeLanguage::Python`). The grammars are large (from 0.1 to 5 MiB of
parse tables each; all of them together are about 40 MiB), so a program
with one Rust editor stays about 40 MiB smaller than one with every
language. A language whose grammar is not compiled in shows as plain
text. `code-editor` still means the editor with every grammar (but
Nim's, `code-editor-nim`), so older projects build unchanged.

## Restricted Mode

A folder you have not trusted opens for editing, but nothing it defines runs
(builds, run configurations, tasks, tests, debugging, dev containers), and
rust-analyzer works without build scripts and proc macros. The banner above the
tabs trusts the folder or its parent. See
[Workspace trust](settings.markdown#workspace-trust-and-restricted-mode).

## Working in VS Code too

**File > VS Code > Open File in VS Code** (Shift+Alt+V) opens the active
file at the caret in VS Code, **Open Project in VS Code**
(Shift+Ctrl+Alt+V) the project folder; what VS Code saves shows up here
at once. See [Working with VS Code side by side](vscode.markdown).
