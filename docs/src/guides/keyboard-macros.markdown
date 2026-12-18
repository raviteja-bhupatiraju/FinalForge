# Keyboard macros

Record what you type in an editor and play it back, once or many times. The commands are in
**Edit > Hotkey Macros** and in the command palette (<kbd>F1</kbd>, type "macro"). They have no
default keys; bind some in **Tools > Options > Keymap** if you use them a lot.

| Command | What it does |
|---|---|
| **Start Recording Macro** | Starts recording in the active editor. The status bar shows "Recording macro: N events". |
| **Stop Recording Macro** | Ends the recording; it becomes the last macro. |
| **Replay Last Macro** | Plays the last macro in the active editor, at the caret. |
| **Replay Macro Multiple Times...** | Asks how many times, then plays it that often. |
| **Save Macro As...** | Keeps the last macro under a name. |
| **Replay Saved Macro...** / **Delete Saved Macro...** | Pick a saved macro to play or delete. |
| **Clear Macro** | Forgets the last macro. |

## What is recorded

- Typed characters, including Unicode and Enter, with the editor's usual rules (matching
  brackets, indentation) applied again at replay.
- Caret and selection movement, Backspace, Delete, Tab, and the editor's own actions (delete
  line, move line, comment, change case, select line, and the like). A key and the Edit menu
  give the same recording, and nothing is recorded twice.
- A paste is recorded with the text it had when you pasted, so changing the clipboard later does
  not change the macro.

Only the editor you started in is recorded. Mouse clicks are not recorded; use the keys to move.

## What stops a recording

A macro cannot hold **Undo**, **Redo**, a completion request, choosing from the completion list or
an IDE command that is not an editor action. If you do one of them, recording stops, nothing is
kept, and the status line says which one. The last macro stays as it was.

A macro holds at most 2,000 events and 256 KB of text. Beyond that, recording stops with a
message and nothing is kept.

A recording also ends by itself when its editor closes, when you switch to another tab, or when
the project changes. What was recorded until then is kept as the last macro.

## Replaying

- The macro is shared by all tabs: record in one file, play in another. It plays where the caret is.
- One replay is one undo step, also **Multiple Times**: a single **Undo** takes it back, and the
  undo history before it is unchanged.
- A read-only editor is refused before anything changes, unless the macro only moves the caret.
- A replay never records itself, and you cannot replay while recording.
- At most 10,000 repeats, and 500,000 events in one replay.

## Saved macros

**Save Macro As...** stores the macro in your user settings (`macros.saved.<name>`), so it is there
in every project and after a restart; it is not written into the project. A name has 1 to 40
characters, at most 30 macros can be saved, and saving under an existing name replaces it. A saved
macro holds only editor input; it cannot run a program, so Restricted Mode does not limit it.
The last macro itself is kept in memory only and is gone when the IDE closes.
