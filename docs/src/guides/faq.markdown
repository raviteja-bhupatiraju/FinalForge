# Frequently asked questions

## General

**What is Final Forge?** An IDE for native programs in Rust, Nim and Zig,
with a Delphi/Lazarus-style visual form designer for CCL, the component
library it is built from, plus a code editor, debugger, test runner, source
control, database tools and an AI assistant. Python and Craw projects are
supported with their tools. See [A tour of the IDE](ide-tour.markdown).

**Do I need Rust installed?** For Rust, and for forms in any language
(CCL is written in Rust). If `cargo` is missing, Compile and Run offer to install the
latest stable Rust with rustup, after asking. **Help > Check Environment**
shows what is installed.

**Which systems does it run on?** Windows 10 and 11, and Linux with GTK 3.
The Windows installer is built from a Linux build server.

**Where are my settings?** `%APPDATA%\Final Forge\settings.txt` on Windows,
`~/.config/final-forge/settings.txt` on Linux. See [Settings](settings.markdown).

**Can I use it in a terminal, over ssh?** Yes: `final-forge --widgetset=tui`
(or `final-forge-tui`) runs the IDE in a terminal window. See
[The terminal IDE](terminal-ide.markdown).

## Getting started

**Where do I begin?** The Start page's *Get started* list, then the
[product tour](first-run.markdown) (*Help > Product Tour*). To learn a
language, *Help > Language Tours > Open a Language Tour...* (Rust, Nim, Zig,
Craw). To learn the database tools, *Help > Sample Database Walkthrough*.

**How do I play the tour again? Where did the Start page go?** *Help >
Product Tour*, and *View > Start Page* or *Help > Getting Started
Checklist*.

**Can I use my favorite keys?** Yes: *Tools > Options > Keyboard* has Delphi,
Eclipse, IntelliJ, Visual Studio and VS Code profiles, per-command keys, and
import/export of profiles. *Help > Print Keyboard Shortcuts* prints the
sheet for the keys you have chosen.

**Can I use VS Code and Final Forge together?** Yes: design here, edit
there, with changes shown at once. See
[Working with VS Code side by side](vscode.markdown).

## Help

**How do I get help on one thing?** Press **F1** with the focus on it: a
property, a component, a word in the code, a tool window. **Help > Search
Help** searches every page. **Ctrl+Q** finds commands, files, symbols,
settings and help topics.

**Is the help online?** No: it is a static site that ships with the IDE and
opens from disk in your browser.

## Languages

**Can I make forms in Nim and Zig?** Yes. The same designer writes the
form, and the handlers are in your language. See [Nim and Zig](nim-zig.markdown).

**Python has no form designer?** Right: Python projects are supported with uv
or Pixi, a language server and pytest, and Python can be embedded in CCL
programs. See [Python with uv and Pixi](python.markdown).

**What is Craw?** A Python-like language that is translated to Rust; see
[Craw](craw.markdown).

## Databases

**Which databases?** SQLite, PostgreSQL, MySQL/MariaDB and ODBC. No
JDBC driver is needed. See [Databases in the IDE](sql-database.markdown).

**Does the database code end up in my program?** No: the Database Explorer,
SQL editor and Query Editor are part of the IDE, not of CCL.
Programs that use data components link the data engines you choose; see
[Data access](data-access.markdown).

**Where is the sample database?** *Database: Add Sample Database
(Harbor Foods)...* makes it in your data folder.

## Building and running

**Why does a new project from the Start page live in a temporary folder?**
So that trying a template leaves nothing behind. *File > Save* puts it where
you choose.

**Can I build for another system?** A project can be built in WSL
([Building in WSL](wsl.markdown)); installers and packages are described in
[Distributing your app](distributing.markdown).

**Can I use Final Forge in a terminal?** Yes, see
[The terminal IDE](terminal-ide.markdown). Dialogs fit the terminal's size;
see [Dialogs on the terminal](troubleshooting.markdown#dialogs-on-the-terminal).

## Still stuck?

[Troubleshooting](troubleshooting.markdown) lists the usual problems and
their fixes, and **Help > Report an Issue** prepares a report.
