# Finding your way

You never have to remember a command in Final Forge. Four things find it
for you: the **Start page**, **F1**, **command bar** and the
navigation windows (**Outline**, **References**, **Problems**). Every
menu item and tool bar hint also shows its key, so you pick the keys up
as you go.

## The Start page

![The Start page](../images/start-page.png)

Final Forge opens on the **Start** tab when it starts without a project
(**View > Start Page** opens it again; its close box, File > Close Tab
(<kbd>Ctrl</kbd>+<kbd>F4</kbd>) and Close All close it). It has:

- **Start**: New project from a template, Open a project, Open a folder,
  Open a file, each with its key.
- **Recent projects**: click one to open it; the line under it says its
  language and folder.
- **New from a template**: the four starting points every language has
  (Application, Button and Event Demo, Console Application, Library; Rust here),
  the polyglot sample (Rust, Zig and Nim in one program) and the Component
  Gallery sample. **The same starting points in Go, Nim, Zig, Python, C++,
  Web... and more** opens New Items.
- **Did you know?**: the tip of the day with the key of the command it is
  about. **Try it** runs that command; **Next tip** shows another.
- **Learn**: Getting started, the IDE tour, [What's new](whats-new.markdown),
  the keyboard reference, Search Everywhere, the component reference and
  polyglot programming.
- **Languages and toolchains**: for each language (Rust, Go, Nim, Zig, Python, C and C++, Haskell, OCaml, Craw, the web), whether the
  build tool was found (and its version) and whether its language server
  was, or how to install what is missing.
- **Show the Start page when Final Forge starts without a project**: clear
  it and the IDE opens straight to the designer.

## F1: help on whatever has the focus

Press <kbd>F1</kbd> anywhere:

| Where | F1 opens |
|---|---|
| a property or event in the Object Inspector | that property's entry on the component's reference page (`Button` > `Caption`) |
| a component on the form, or in the Structure tree | the component's reference page |
| a class on the Tool Palette | its reference page |
| a word in the code editor | its reference page when it is a CCL class (`Button`, `Timer`), else a help search for the word |
| Projects, Messages, Output | the guide for that window |
| the Database Explorer or the SQL page | [Databases in the IDE](sql-database.markdown) |
| a debugger page (Locals, Call Stack, Watches, Console...) | [Debugging](debugging.markdown) |
| Terminal, Test Explorer, Source Control, Coverage, Profiler, the assistant | the guide for that tool |
| a dialog | the guide of the dialog (Check Environment: [Troubleshooting](troubleshooting.markdown)) |
| anything else | the help's contents |

The **Help** menu has the rest: **Contents**, **Search Help...** (the full
text of every help page, listed best first: type words, Enter opens the
page), **Keyboard Shortcuts** (a page made from your current keys: filter
it) and **Print Keyboard Shortcuts** (the same page with the print dialog:
a cheat sheet on paper or as a PDF), **Component Reference**, **Getting
Started**, **Product Tour** and **Sample Database Walkthrough** (guided
tours you can play again), **Check Environment** (which tools are
installed, with a fix for each missing one), **Getting Started Checklist**,
**What's New**, **Report an Issue...** (a filled-in report with your
versions, opened in a tab and put on the clipboard) and **About**. The
first-run tools are described in [Your first run](first-run.markdown).

The help opens in your web browser. A release keeps it in the `help`
folder next to `final-forge.exe`; a build from the sources uses
`docs/out/html` and offers to build it (with `docs/gen`) the first time
it is missing.

## The command bar

<kbd>Ctrl</kbd>+<kbd>P</kbd> finds a file, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>
runs any command, and <kbd>Ctrl</kbd>+<kbd>Q</kbd> (**Search > Search
Everywhere...**, also <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>A</kbd>) opens the
same box. It is not a dialog: it opens over the top of the window, finds as
you type and gives the focus back when it closes. A first character picks
what it searches: `>` commands, `@` symbols of the file, `#` symbols of the
project, `:` a line, `%` text in the files, `!` recent projects, `~`
settings, `?` lists them. **Search Help...** searches the help's text.
[The command bar](command-bar.markdown) has the modes, the keys and the tips.

## Navigating code

These work for any language whose language server offers them
(rust-analyzer for Rust, zls for Zig, nimlangserver for Nim):

- **Outline** (**View > Tool Windows > Outline**, <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>O</kbd>):
  a tab beside Structure with the open file's modules, types, functions
  and fields as a tree. It follows the caret; click a symbol to go there;
  type in its box to filter. In Rust files it also lists the structs, enums
  and traits that `macro_rules!` macros and `bitflags!` declare, marked
  "declared by a macro" (see [Model views](model-views.markdown)).
- **Bookmarks** (**Search > More Search Tools > Bookmarks**,
  <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>F2</kbd> toggles one) and **Recent
  Locations** (**Search > More Search Tools > Recent Locations...**,
  <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>E</kbd>) bring you back to lines
  and places you chose or visited; see
  [More search tools](code-editor.markdown#more-search-tools).
- **Breadcrumbs**: the bar over each code editor shows the file's path
  and the symbols around the caret (`src › main.rs › impl Point › fn len`).
  Click a folder for the files beside it, or a symbol for its siblings.
  **View > Breadcrumbs** hides or shows the bar.
- **Find All References** (<kbd>Shift</kbd>+<kbd>F12</kbd>): the
  **References** window lists every use of the symbol at the caret,
  grouped by file, each with its line of code. Double-click (or Enter)
  opens one.
- **Peek Definition** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F12</kbd>,
  also on the editor's right-click menu): the definition's code appears
  right under the line, without leaving your place. Click one of its lines
  to go there; moving the caret closes it.
- **Go to Definition** (<kbd>F12</kbd>, <kbd>Ctrl</kbd>+click), **Go to
  Type Definition**, **Go to Declaration**, **Go to Implementation**
  (<kbd>Ctrl</kbd>+<kbd>F12</kbd>), **Go to Symbol in File**
  (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>O</kbd>) and **in Workspace**
  (<kbd>Ctrl</kbd>+<kbd>T</kbd>), **Go to Line** (<kbd>Ctrl</kbd>+<kbd>G</kbd>);
  **Back** and **Forward** (<kbd>Alt</kbd>+<kbd>Left</kbd>/<kbd>Right</kbd>)
  return to where you were.

## Problems

The **Problems** window (**View > Tool Windows > Problems**,
<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>M</kbd>) lists the errors and
warnings of the project as a tree, by file, files with errors first. They
come from the language server (as you save) and from the last build, so
Nim and Zig projects get them from their compilers too.

- The check boxes show or hide **errors**, **warnings**, **info** and
  **hints** (each with its count); **Current file only** narrows the list;
  the box filters by text, code or file name.
- Double-click (or Enter) goes to a problem; **Search > Next Problem**
  (<kbd>Alt</kbd>+<kbd>F8</kbd>) and **Previous Problem**
  (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F8</kbd>) step through them.
- Right-click a problem (or <kbd>Alt</kbd>+<kbd>Enter</kbd>) for its
  **Quick Fix...** (the language server's fixes for it), **Copy**, and
  **Explain the Error Code** (Rust's error index for `E0425` and the like).

## Keys

Menus and tool bar hints show each command's key, and
**Help > Keyboard Shortcuts** lists them all as you have mapped them.
**Tools > Options > Key Mappings** changes them. See also
[Keyboard shortcuts](keyboard-shortcuts.markdown).

### A manual to read away from the screen

**Help > Build Manuals (PDF, EPUB)...** asks for a folder and makes four books there, on your
machine, from the help that is installed: the *Final Forge Manual* and the *CCL Manual*
(the component library: its guides and the component reference), each as a PDF and an EPUB.
It opens the folder when it is done. The installer carries none of them: they are made when
you ask, where you say.

- The **EPUB** needs nothing else: open it in any e-book reader. The pictures
  and the links between pages are in it (about 2 MB each).
- The **PDF** is printed by Microsoft Edge (every Windows 10 and 11 has it),
  Google Chrome or Chromium, whichever is found first; set the environment
  variable `FINAL_FORGE_PDF_BROWSER` to the program's path to choose one. It
  has a title page, the contents, and every page starting on a new sheet. The Final Forge Manual is about 8 MB; the CCL Manual is about 30 MB (and takes half a minute to print) because of the component reference.
