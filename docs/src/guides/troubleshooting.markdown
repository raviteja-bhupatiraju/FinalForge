# Troubleshooting

Start with **Help > Check Environment**. It runs every tool the IDE works
with and says which are missing or broken; the wrench button at the end of a
row fixes it (after showing you the commands), and **Copy Report** puts the
result on the clipboard to paste in an issue. See
[Your first run](first-run.markdown).

For a bug report use **Help > Report an Issue**: it opens a filled-in
report in a tab (and copies it) with the IDE's version, rust-analyzer and the
project folder.

## The language server

**"rust-analyzer missing - click to install", or `Unknown binary
'rust-analyzer'` in Output.** rustup puts a `rust-analyzer` stand-in in
`~/.cargo/bin` even when the component is not installed. Click the status
bar message, choose **Tools > Install rust-analyzer**, or run
`rustup component add rust-analyzer` and then **Run > Restart
rust-analyzer**. Check Environment shows this as *found but does not work*.
Details: [Getting started](getting-started.markdown).

**Your Rust is too old for the project.** The message names both versions
(the one installed and the one the project's `rust-version`, edition or
CCL's minimum asks for). **Tools > Update Rust Toolchain...** updates it,
with the output in Messages.

**Zig files are only highlighted.** The message says *zls was not found* or
that it is not Zig's version: zls must be the same release as `zig`
(`major.minor`, and for development builds the same build). Install the zls
that matches, or set its path in *Tools > Options > Languages*.

**Nim cannot build: "Requested command not found: gcc".** Nim needs a C
compiler and does not bring one on Windows. Click *nimlangserver: needs a C
compiler* in the status bar or choose **Tools > Install C Compiler for
Nim...**. See [Nim and Zig](nim-zig.markdown).

**Python files have no completion.** Python is on only when an interpreter
is set in *Tools > Options > Python* or uv or Pixi is found; no Python is
bundled. Set one up, then see [Python with uv and Pixi](python.markdown).

**Craw files have no completion, or F9 says `craw` is missing.** Check
Environment shows whether the Craw tools are found; the IDE looks at the
path in Options, `CRAW_BIN_DIR`, the installer's `craw` folder, the `PATH`
and `~/.cargo/bin`. See [Craw](craw.markdown).

**The status bar says `Craw: starting...` for a long time.** The panel counts
the seconds. After 10 seconds it changes to `Craw: no answer (click to see the
log)`: click it and the Output pane shows what `craw lsp` wrote and the log file
(`final-forge/craw-*.log` in the temporary folder). `Craw: crashed (click to
restart)` and `Craw: could not start (click to try again)` start the server
again; `Craw: not found` says where the Craw tools are looked for.

## Installing tools

An install button shows the exact commands and where they install, and
runs them only after you agree. If **Install** is grayed or only opens a
download page, the IDE cannot install it on this system (a Linux package
that needs administrator rights is shown as a command to run yourself), or
`FINAL_FORGE_NO_INSTALL` is set. After you install something yourself, use
**Check Again** in Check Environment: the IDE refreshes its `PATH` from the
system's saved one, so it finds programs installed while it runs.

## Building and running

**Run builds but nothing starts / the build fails at once.** Read
**Messages** (build output; a click goes to the line) and **Problems**.
**Stop** ends the build or program with
everything it started. A project created from a Start-page template lives in
a temporary folder until you choose **File > Save**. See
[Building and running](building-running.markdown).

**A language tour's F9 does nothing useful.** F9 runs the lesson whose file
is active (else the last one shown) and needs that language's compiler;
check Environment. See [Learning a language with the tours](language-tours.markdown).

## The designer

**A component I need is not on the palette.** Component packages add
components; see [Component packages](component-packages.markdown). F1 on a
palette entry opens its reference page.

**The form looks different at run time.** Check the style and DPI settings:
[Themes, styles and dark mode](styles.markdown) and
[High DPI and scaling](dpi.markdown).

## Dialogs on the terminal

In the [terminal IDE](terminal-ide.markdown) a dialog never grows past the
screen: it is cut to the terminal's size less a cell on each side. When
its contents are then too tall, everything above the lowest row of buttons
goes into a scroll box, so the buttons stay in reach. Captions need more
room on a cell grid than in the pixel layout, so a control whose caption does
not fit grows to fit it (and the controls beside it move along); a caption
that still reaches past the dialog is cut or, for a label, wrapped onto up to
three rows. To see more at once, make
the terminal window larger.
<kbd>Enter</kbd> accepts a dialog and <kbd>Esc</kbd> cancels it (Options
keeps <kbd>Enter</kbd> for its category tree).

## Databases

**A connection fails.** Test it from the Database Explorer
(*Test Connection*). A file connection stores a rule such as
`$(AppData)/Final Forge/Samples/harborfoods.db`, not a path, so a moved file
is found again; a server connection names the environment variable that
holds its password, or the login prompt asks. A connection through an SSH
tunnel needs the operating system's own `ssh` to log in with a key or the
agent (it never asks for a password). A connection marked *read-only* or
*Production* refuses or asks before statements that change data.

**The SQL editor does not run a statement.** Choose the connection at the
left of the SQL page. *Cancel* stops a running statement (not for ODBC).
See [Databases in the IDE](sql-database.markdown).

**The sample database is gone or changed.** *Database: Reset Sample
Database* makes it again.

## Help

**F1 says the help has not been built.** A release ships a `help` folder
next to the program. A development build builds `docs/out/html` on demand
(F1 asks); *Help: Rebuild the Help* in the command palette builds it again.
If the help is somewhere else, set the feature setting `help.dir`.

**Help > Search Help asks for words in a box instead of listing pages.**
That is the fallback when there is no built help to read.

**Pages open in no browser.** The IDE opens help pages with the system's
default browser; `FINAL_FORGE_NO_BROWSER` turns that off.

## The terminal IDE

**Garbled symbols, flat colors, a mouse that does nothing, keys that do not
arrive.** See the troubleshooting part of
[The terminal IDE](terminal-ide.markdown#troubleshooting).

## Settings and layout

**Start over.** Close the IDE and delete the settings file
(see [Settings](settings.markdown)). *View > Reset Window Layout* resets the windows
(see [Tool windows and layouts](window-layout.markdown)).

**I closed a tool window.** *View > Tool Windows* lists them; Search
Everywhere finds any command by name.
