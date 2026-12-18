# Your first run

The first time Final Forge starts without a project it shows the **Start
page**. This chapter is about what is on it, the guided tours you can
replay, the environment check and how to find help without leaving the IDE.

## The Start page and Get started

The Start page lists your recent projects, templates and samples, a tip of
the day, links into the help and the toolchains it found. At the top of
its right column is **Get started**: a short checklist whose circles turn
into check marks as you do things.

| Step | What ticks it |
| --- | --- |
| Create or open a project | any project or folder opening |
| Take the product tour | playing the tour to its last step |
| Check your environment | opening *Help > Check Environment* |
| Set up your toolchains | opening *Tools > Set Up Languages* |
| Open a sample or a language tour | opening a folder that is a language tour |
| Choose your keyboard layout | opening *Tools > Options* at *Key Mappings* |
| Build and run a program | a build that succeeds |
| Explore the sample database | playing the sample database walkthrough |
| Press F1 for help | pressing F1 (*Help > Context Help*) |

Clicking a step does it (or starts it); the Start page counts the steps
done (`3 of 9 done`). The ticks are kept in your settings file
(`onboarding.done`), so they survive restarts. *Help > Getting Started
Checklist* brings the page back. *View > Start Page* does too, and the
check box at the bottom of the page turns off showing it at startup.

The **keyboard layout** step opens *Tools > Options > Key Mappings*, where
the built-in profiles are Delphi, Eclipse, IntelliJ, Visual Studio and VS
Code, and a profile can be imported from a `.keys` file. See
[Working with VS Code side by side](vscode.markdown) for using the VS Code
profile.

![The Start page with the Get started checklist](../images/first-run-start-page.png)

## The product tour

*Help > Product Tour* walks through the window in about a minute. A small
tour window moves from one part of the IDE to the next, a frame marks the
part it is talking about, and three icon buttons (with tooltips) control
it:

- **Back** goes to the previous step,
- **Next** goes on (the last step's button is **Finish**),
- **Stop** ends the tour at any time. Closing the window stops it too.

The steps are, in order: the menus, the tool bar, the Tool Palette, the
form designer, the Structure tree, the Object Inspector, the code editor,
the Database Explorer, the Messages and tool tabs, **Run**, **Stop**, and
finally how to find help. Play it again from *Help > Product Tour* at any
time.

![A tour step: the Database Explorer is framed and the tour window explains it](../images/first-run-tour.png)

![The Run step](../images/first-run-tour-run.png)

## The sample database walkthrough

*Help > Sample Database Walkthrough* is a tour of the Harbor Foods sample: it
adds the sample database (*Database: Add Sample Database (Harbor Foods)*) and
its connection to the Database Explorer, then shows how to browse the
schema, draw the diagram, ask a question in SQL, ask it by drawing in the
Query Editor, and bind a table to a form with a data module. The
chapter [Databases in the IDE](sql-database.markdown) does each of those in
detail.

## Check Environment

*Help > Check Environment* looks for the programs Final Forge works with
and tells you which are missing and what to do:

| Tool | What the IDE uses it for |
| --- | --- |
| rustc, Cargo | building Rust programs and Final Forge's own forms |
| rust-analyzer | Rust completion, diagnostics, go to definition, refactoring |
| Nim | Nim programs (and a C compiler, which Nim itself needs) |
| Zig | Zig programs |
| Python | Python programs and tools |
| Craw | Craw programs |
| Git | Source Control |
| Docker | containers and database servers (optional) |
| ssh | remote development and a database connection's SSH tunnel (optional) |

Each row shows a check mark and the version, or a cross and what to do. The
programs the IDE needs for Rust and for Git are *problems* when missing;
Nim, Zig, Python, Craw, Docker and ssh are optional, and missing ones are
shown dimmed as notes. The summary at the top says how many tools need
fixing.

A **wrench** button appears at the end of every row that can be fixed:

- for a tool with an install recipe (Rust, rust-analyzer, Nim, the C
  compiler Nim needs, Zig, Craw), it shows the exact commands and where
  they install, and runs them only after you agree, with the output in the
  Output pane. This is the same machinery as *Tools > Set Up Languages*;
- for the others (Python, Git, Docker) it opens the download page;
- for ssh it only tells you what to do (on Windows, the *OpenSSH Client*
  optional feature).

The icon bar at the top of the dialog has **Check Again** (after you
installed something), **Copy Report** (the result as plain text, to paste
in an issue), **Set Up Languages** and **Help**.

Rust-analyzer is checked by running it, because rustup installs a
`rust-analyzer` stand-in even when the component is not installed; a row
that says *found but does not work* means exactly that. The fix is
`rustup component add rust-analyzer`. See
[Troubleshooting](troubleshooting.markdown) for the rest.

![Check Environment: found tools, missing ones and the wrench buttons](../images/first-run-check-environment.png)

## Finding help from inside the IDE

- **F1** opens the help for whatever has the focus: the selected property
  or event in the Object Inspector, the selected component on the form or
  in the Structure tree, the class selected on the palette, the word at the
  caret in a code editor (its reference page when it is a CCL class, else
  a search for it), and a guide for the tool windows: the Database
  Explorer and the SQL editor open [Databases in the IDE](sql-database.markdown),
  the debugger's pages open [Debugging](debugging.markdown), the Terminal,
  Test Explorer, Source Control, Coverage and Profiler theirs. F1 in a
  dialog opens the dialog's guide.
- **Help > Search Help** (it starts with the word at the caret) searches the
  full text of every page of the help and lists the pages best first;
  Enter or a double-click opens the page in your browser. All the words
  you type must appear on the page, and a word matches the words that start
  with it. Without a built help it falls back to asking for the words and
  using the browser's search page.
- **Ctrl+Q** (Search Everywhere) finds commands, files, symbols, settings
  and help topics; `?` at the start lists its prefixes.
- **Help > Keyboard Shortcuts** shows every command with its key as you
  have mapped them, with a filter box. **Help > Print Keyboard Shortcuts**
  opens the same page with the print dialog, laid out to print on paper
  (or save as a PDF); the page also has a **Print** button. The page is
  made from your current key mappings each time, so it is never out of
  date.

![Help > Search Help listing the pages that contain the words typed](../images/first-run-search-help.png)
