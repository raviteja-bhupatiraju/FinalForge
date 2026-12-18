# The terminal

Final Forge has a terminal built in: your shell, in the project folder,
in a tab of the bottom pane. Use it for `cargo add`, `zig fetch`,
`nimble install`, git, or to run a server, without leaving the IDE.

![A terminal in the bottom pane (dark theme)](../images/terminal.png)

## Opening a terminal

- **View > Tool Windows > Terminal** (<kbd>Ctrl</kbd>+<kbd>`</kbd>) shows
  the terminal and puts the keyboard in it (it opens one when there is
  none). Press it again to go back to the editor.
- **Terminal > New Terminal** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>`</kbd>),
  the **+ New** button above the terminals, or the terminal button on the
  tool bar opens another one. Each terminal is a tab; close it with its
  close box or **Terminal > Kill Terminal**.
- **Terminal > Split Terminal** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>5</kbd>)
  puts a second shell beside the first in the same tab.

Terminals start in the project folder (or the folder of the open file),
with the toolchains Final Forge builds with on their `PATH`: rustup's
`~/.cargo/bin`, and the Zig and Nim compilers set in **Tools >
Options... > Languages**. What builds in the IDE builds in the terminal.

## Choosing the shell

The list above the terminals picks the shell new terminals start; so do
**Terminal > Select Default Shell...** and **Tools > Options... >
Terminal**. **Terminal > New Terminal With Shell...** starts one other
shell once.

- Windows: PowerShell 7 (when installed), Windows PowerShell, Command
  Prompt, Git Bash (with Git for Windows) and every WSL distribution
  (`wsl -l`).
- Linux: your `$SHELL`, and bash, zsh, fish or sh when installed.

## Working in the terminal

- Colors (16, 256 and 24-bit), bold, italic and underlined text, and
  full-screen programs (vim, htop, less) work as in any terminal.
- **Scroll back** with the mouse wheel, the scroll bar or
  <kbd>Shift</kbd>+<kbd>PgUp</kbd> / <kbd>PgDn</kbd>; new output does not
  move what you are reading. **Terminal > Clear Terminal** clears the
  screen and the history.
- **Select** with the mouse (double click: a word, triple click: a line).
  <kbd>Ctrl</kbd>+<kbd>C</kbd> copies when there is a selection, and
  otherwise interrupts the program, as in VS Code;
  <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>C</kbd> always copies.
  <kbd>Ctrl</kbd>+<kbd>V</kbd>, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>V</kbd>
  and <kbd>Shift</kbd>+<kbd>Insert</kbd> paste (a shell that asks for it
  gets the text as one paste, not line by line). The right-click menu has
  Copy, Paste, Select All, Clear, Split and Kill. **Tools > Options... >
  Terminal** can copy what you select at once.
- **Links**: hold <kbd>Ctrl</kbd> and click a `file:line:column` in the
  output (the compiler's errors, `--> src/main.rs:12:5`, `main.zig:10:3`,
  `app.nim(7, 3)`, Python's tracebacks) to open the file there, or a web
  address to open it in the browser.
- The IDE's own keys still work while you type in a terminal: the command
  palette (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>P</kbd>), Go to File
  (<kbd>Ctrl</kbd>+<kbd>P</kbd>), Run (<kbd>F9</kbd>), Compile and the
  terminal's own keys. Every other key goes to the program.

## Running your program in a terminal

**Run > Run in Terminal** builds the project the way **Compile** does
(Messages shows the errors), then runs it in a terminal tab of its own
(`cargo run`, `zig build run`, `nimble run`, with **Run > Parameters...**).
Use it for console programs that read the keyboard. When the program ends,
the tab says so with its exit code; the next run reuses the tab.

**Terminal > Run Selected Text** (also in the editor's right-click menu)
types the editor's selection, or its line, into the terminal: handy for
commands kept in a README or a script.

## Options

**Tools > Options... > Terminal**: the shell for new terminals, how many
lines of history to keep (10,000 by default) and copy on select. The
terminal follows the editor's font and its light or dark colors.
