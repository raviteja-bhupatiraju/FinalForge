# Keyboard shortcuts

Final Forge speaks the keyboards of five IDEs.  **Tools > Options... >
Keyboard** picks a *key profile* for each of two layers:

| Layer | What it covers | Default |
|---|---|---|
| **IDE** | the menus' commands: files, build, run, debug, the form designer, tool windows | **Delphi** |
| **Editor** | editing and code navigation: comments, line moves, completion, find, go to definition, rename, quick fix | **Eclipse** |

The built-in profiles are **Delphi**, **Eclipse**, **IntelliJ IDEA**,
**VS Code** and **Visual Studio**, each with both layers (their Windows
default keys, for every command Final Forge has), so you can take one for
both or mix them (IDE: Delphi, editor: Eclipse).  A command a profile does
not name keeps Final Forge's own key (listed below).

**In a code editor the editor layer's keys win**: with the defaults Ctrl+1
is Eclipse's Quick Fix in the editor and View > Focus > Editor anywhere
else.  Outside the editor a navigation command's key still works when no
IDE command has it (Shift+Ctrl+R opens a file from anywhere); the editing
actions (Delete Line, Move Line, Toggle Comment...) only work in the
editor.  A menu item whose key only the editor takes shows it after its
caption without binding it.

### Chords

Keys can be chords of two strokes, as in VS Code and Visual Studio:
**Ctrl+K Ctrl+D** (Visual Studio: format the document), **Ctrl+K S**
(VS Code: save all), **Shift+Ctrl+K E** (Delphi: fold).  After the first
stroke the status bar says it waits for the second; Esc cancels.  A chord's
second key is never typed into the editor.

### Your own profiles

On the Keyboard page:

* **Search** filters the command list by name or key; **Key** takes the key
  you press (press a second one at once for a chord), **Assign** sets it,
  **Clear** removes it and **Reset** goes back to the profile's key.  Rows
  marked *editor* are the editor layer's.  Conflicts within a layer are
  shown under the list.
* Editing a key of a built-in profile makes a profile of your own,
  **Custom**, from both layers as they are, and uses it for both.
* **Save As** copies the current keys into a new profile; **Rename** and
  **Delete** work on your profiles (the built-in ones stay as they are);
  **Import** and **Export** read and write a profile file.

Your profiles live in `%APPDATA%\Final Forge\keymaps\*.keys`, plain text:

```text
@name = My Keys
@ide-base = Delphi
@editor-base = VS Code

[ide]
RunApp = F9
Debug.Start =

[editor]
Editor.DeleteLine = Ctrl+Y
FormatDocument = Ctrl+K Ctrl+D
```

One `Command = Key` per line (an empty key is none); the bases give every
key not listed.  The command names are the ones the command palette's
commands have in the settings (`Save`, `Debug.StepOver`,
`Editor.ToggleComment`); exporting a profile is the easiest way to see
them.  Keys set in older versions of Final Forge became the profile
**Custom** on the first start.

The menus, the command palette, the tool bar's hints, the editor's context
menu and **Help > Keyboard Shortcuts** (a page of your current keys:
filter it, print it) always show the current keys; **Help > Key Assist**
(Eclipse: Shift+Ctrl+L) lists the commands that have a key and runs the
one you pick.

Three keys find everything else: **F1** (help on whatever has the focus),
**Ctrl+P** (the command bar over the project's files; `>` commands, `@`
symbols, `:` a line, `%` text) and **Shift+Ctrl+P** (the same bar with
commands). Ctrl+Q opens it too. Profiles that use these keys for
something else keep their own (IntelliJ: Shift+Ctrl+N and Shift+Ctrl+A).
See [The command bar](command-bar.markdown).

### Some keys of each profile

| Command | Delphi | Eclipse | IntelliJ IDEA | VS Code | Visual Studio |
|---|---|---|---|---|---|
| Run | F9 | Ctrl+F11 | Shift+F10 | Ctrl+F5 | Ctrl+F5 |
| Start debugging | Shift+F9 | F11 | Shift+F9 | F5 | F5 |
| Step over / into | F8 / F7 | F6 / F5 | F8 / F7 | F10 / F11 | F10 / F11 |
| Toggle breakpoint | F5 | Shift+Ctrl+B | Ctrl+F8 | F9 | F9 |
| Compile / build | Ctrl+F9 | Ctrl+B | Ctrl+F9 | Shift+Ctrl+B | Shift+Ctrl+B |
| Delete line | Ctrl+Y | Ctrl+D | Ctrl+Y | Shift+Ctrl+K | Shift+Ctrl+L |
| Toggle comment | Ctrl+/ | Ctrl+/ | Ctrl+/ | Ctrl+/ | Ctrl+K Ctrl+/ |
| Format | Ctrl+D | Shift+Ctrl+F | Ctrl+Alt+L | Shift+Alt+F | Ctrl+K Ctrl+D |
| Expand / shrink selection | Shift+Alt+Right / Left | Shift+Alt+Up / Down | Ctrl+W / Shift+Ctrl+W | Shift+Alt+Right / Left | Shift+Alt+Right / Left |
| Join lines | - | Ctrl+Alt+J | Shift+Ctrl+J | - | - |
| Toggle case | - | - | Shift+Ctrl+U | - | - |
| Auto-indent lines | - | Ctrl+I | Ctrl+Alt+I | - | - |
| Cycle expand word (back: Shift+Alt+/ in IntelliJ IDEA) | Alt+/ | Alt+/ | Alt+/ | Alt+/ | Alt+/ |
| Overwrite mode | Ins | Ins | Ins | Ins | Ins |
| Go to definition | Alt+Up | F3 | Ctrl+B | F12 | F12 |
| Find references | Shift+Ctrl+Enter | Shift+Ctrl+G | Alt+F7 | Shift+F12 | Shift+F12 |
| Rename | Shift+Ctrl+E | Shift+Alt+R | Shift+F6 | F2 | Ctrl+R Ctrl+R |
| Quick fix | Ctrl+. | Ctrl+1 | Alt+Enter | Ctrl+. | Ctrl+. |
| Organize imports | Shift+Ctrl+Alt+O | Shift+Ctrl+O | Ctrl+Alt+O | Shift+Ctrl+Alt+O | Shift+Ctrl+Alt+O |
| Extract variable / method | none | Shift+Alt+L / Shift+Alt+M | Ctrl+Alt+V / Ctrl+Alt+M | none | none |
| Extract constant / inline | none | none | Ctrl+Alt+C / Ctrl+Alt+N | none | none |
| Surround with statement | none | none | Ctrl+Alt+T | none | none |
| Complete current statement | none | none | Shift+Ctrl+Enter | none | none |
| Go to file | Ctrl+F12 | Shift+Ctrl+R | Shift+Ctrl+N | Ctrl+P | Shift+Ctrl+T |
| Go to line | Alt+G | Ctrl+L | Ctrl+G | Ctrl+G | Ctrl+G |
| Toggle bookmark | Ctrl+Alt+F2 | Ctrl+Alt+F2 | Ctrl+Alt+F2 | Ctrl+Alt+F2 | Ctrl+Alt+F2 |
| Next / previous bookmark | Alt+F2 / Shift+Alt+F2 | Alt+F2 / Shift+Alt+F2 | Alt+F2 / Shift+Alt+F2 | Alt+F2 / Shift+Alt+F2 | Ctrl+K Ctrl+N / Ctrl+K Ctrl+P |
| Bookmark list | Shift+Ctrl+F2 | Shift+Ctrl+F2 | Shift+Ctrl+F2 | Shift+Ctrl+F2 | Shift+Ctrl+F2 |
| Recent locations | Shift+Ctrl+E (not in the editor) | Shift+Ctrl+E | Shift+Ctrl+E | Ctrl+Alt+J | Shift+Ctrl+E |
| Recent files | Ctrl+E | Ctrl+E | Ctrl+E | Ctrl+E | none |
| Last edit location | Shift+Ctrl+Backspace | Shift+Ctrl+Backspace | Shift+Ctrl+Backspace | Shift+Ctrl+Backspace | Shift+Ctrl+Backspace |
| Next / previous member | none | Shift+Ctrl+Down / Up | Alt+Down / Up | none | none |
| Quick documentation | none | F2 | none | none | none |
| Type hierarchy | none | Ctrl+T | Ctrl+H | none | none |
| Select in Projects | none | Shift+Alt+W | Alt+F1 | none | none |
| Clipboard history | Shift+Ctrl+Alt+Y | Shift+Ctrl+Alt+Y | Shift+Ctrl+Alt+Y | Shift+Ctrl+Alt+Y | Shift+Ctrl+Alt+Y |
| Notifications | Shift+Ctrl+Alt+N | Shift+Ctrl+Alt+N | Shift+Ctrl+Alt+N | Shift+Ctrl+Alt+N | Shift+Ctrl+Alt+N |
| New scratch file | Shift+Ctrl+Alt+Ins | Shift+Ctrl+Alt+Ins | Shift+Ctrl+Alt+Ins | Shift+Ctrl+Alt+Ins | Shift+Ctrl+Alt+Ins |

Newer commands that have no default key in any profile (find them in the
command palette and bind them on the Keyboard page): Fix All Problems, Organize Imports on Save and Fix All on Save, Go to Related Test or
command palette and bind them on the Keyboard page): Next / Previous Usage
in File, Link with Editor (see
[Editor features](editor-features.markdown)), Go to Related Test or
Source, the Hotkey Macros commands, Background Tasks, Settings export and
import, Git: Stage Selected Lines, Problems: Analyze Whole Project and Large
File Mode. Stop All Launched Configurations shares Program Reset's
<kbd>Ctrl</kbd>+<kbd>F2</kbd>.

The profiles themselves are in Final Forge's source,
`crates/final-forge/assets/keymaps/*.keys`, one file each.

## The ribbon

| Key | What it does |
|---|---|
| Alt | shows the key tips on the ribbon (the ribbon is off by default; turn it on with **View > Appearance > Ribbon**) |
| Alt, then a tab's letter, then a button's letter | opens the tab, then runs the button; Esc steps back one level |
| Alt, then F, H, P, E, C, D, A, T, V or L | opens File, Home, Project, Design, Code, Debug, Data, Tools, View or Help |
| Alt+F | opens the File tab |
| Ctrl+F1 | collapses the ribbon to its tab strip, or expands it |

Each button of a tab has a key tip of its own, and so does a group folded
into a drop-down button. A tip is a letter of the button's name where one is
free; otherwise it is another free letter or a digit. Only a tab with more
than 36 buttons showing (a wide window with a long All commands group) leaves
some of them without a tip.

Every other key of this page works the same with the ribbon on or off: the
menu bar is hidden while the ribbon shows, but its shortcuts stay.

## Menu commands

Final Forge's own keys of the menu commands (what a command has when the
profiles do not name it):

<!-- gen:shortcuts -->

## In the form designer

| Key | Does |
|---|---|
| arrows | select the neighboring component |
| <kbd>Ctrl</kbd>+arrows | move the selection by one pixel |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+arrows | move by a grid step |
| <kbd>Shift</kbd>+arrows | resize |
| <kbd>Tab</kbd> | select the next component |
| <kbd>Escape</kbd> | select the parent |
| <kbd>Del</kbd> | delete the selection |
| <kbd>Ctrl</kbd>+drag | rubber-band selection inside a container |
| <kbd>Alt</kbd>+drag | move without guides or grid |
| <kbd>Escape</kbd> while dragging from the palette | cancel the drag |

## In the code editor

Besides the editor profile's keys, these always work (in every profile, as
in every one of the five IDEs):

| Key | Does |
|---|---|
| arrows, <kbd>Home</kbd>, <kbd>End</kbd>, <kbd>PgUp</kbd>, <kbd>PgDn</kbd> (<kbd>Shift</kbd>: select) | move the caret |
| <kbd>Ctrl</kbd>+<kbd>Left</kbd> / <kbd>Right</kbd> | by words |
| <kbd>Ctrl</kbd>+<kbd>Home</kbd> / <kbd>End</kbd> | to the start / end |
| <kbd>Ctrl</kbd>+<kbd>Up</kbd> / <kbd>Down</kbd> | scroll a line |
| <kbd>Ctrl</kbd>+<kbd>BkSp</kbd> / <kbd>Del</kbd> | delete a word |
| <kbd>Tab</kbd> / <kbd>Shift</kbd>+<kbd>Tab</kbd> | indent / outdent (snippet fields); after `items.for` or a snippet's prefix, expand it |
| <kbd>Alt</kbd>+click | add a cursor |
| <kbd>Shift</kbd>+<kbd>Alt</kbd>+drag | column selection |
| <kbd>Ctrl</kbd>+click | go to definition |
| middle click on a tab | close it |

## On the terminal

In the [terminal IDE](terminal-ide.markdown) a terminal cannot send some keys, so
these stand in for them. Menus, the footer and the command palette show the
stand-in instead of the original.

| Key | Does |
|---|---|
| <kbd>Alt</kbd>+<kbd>K</kbd>, then a key | the same as <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+that key (<kbd>Alt</kbd>+<kbd>K</kbd> <kbd>P</kbd> is the command palette); <kbd>Esc</kbd> cancels |
| <kbd>Alt</kbd>+<kbd>PageDown</kbd> / <kbd>Alt</kbd>+<kbd>PageUp</kbd> | <kbd>Ctrl</kbd>+<kbd>Tab</kbd> / <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Tab</kbd>: next / previous tab |
| <kbd>Shift</kbd>+<kbd>F10</kbd>, the menu key | the context menu (a right click) |
| <kbd>F10</kbd>, <kbd>Alt</kbd>+menu letter | the menu bar, a menu |

A terminal with the kitty keyboard protocol sends Ctrl+Shift keys itself.

## In the TODO window

| Key | Does |
|---|---|
| <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>K</kbd> | show the TODO window |
| <kbd>Alt</kbd>+<kbd>F6</kbd> / <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F6</kbd> | next / previous TODO in the file, then the project |
| <kbd>Enter</kbd>, double click | open the TODO (on a group: fold it) |
| <kbd>Ctrl</kbd>+<kbd>Enter</kbd> | open it beside the current editor |
| <kbd>Left</kbd> / <kbd>Right</kbd> | fold / unfold the group |
| <kbd>Delete</kbd> | ignore the TODO |

See [TODO comments](todo-comments.markdown).

## In a class diagram

| Key | Does |
|---|---|
| <kbd>+</kbd> / <kbd>-</kbd>, <kbd>Ctrl</kbd>+wheel | zoom |
| <kbd>Home</kbd> | fit the diagram |
| arrows | select the next box in that direction (the first box when nothing is selected) |
| <kbd>Alt</kbd>+arrows (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>: one pixel) | move the selected box |
| <kbd>Esc</kbd> | close the legend, then clear the selection |
| <kbd>Enter</kbd>, double-click | go to the code |
| <kbd>Ins</kbd> | add a field, variant or method (a type when nothing is selected) |
| <kbd>F2</kbd> | rename |
| <kbd>Del</kbd> | hide from the diagram |
