# Settings

Everything Final Forge remembers between runs is in one small text file,
and almost everything in it is set from **Tools > Options**.

## Where the settings are

| System | File |
| --- | --- |
| Windows | `%APPDATA%\Final Forge\settings.txt` |
| Linux | `~/.config/final-forge/settings.txt` |

It is plain text, one `key=value` per line: the recent projects, the build
configuration and run parameters, the options below, and the settings that
features keep (`feature.<name>=<value>`: the Getting Started ticks, the
help folder, whether the Start page shows at startup, the languages whose
install offer you turned off...). To start over, close the IDE and delete
the file. The file is written to a temporary file that then replaces it, so
a crash while saving leaves the old settings, not a half-written file. SQL scripts that have no file of their own are kept in the
`sql-scripts` folder beside it.

A few feature settings have no page in Tools > Options and are edited in the
file: `status.tint` = `off` keeps the status bar's color neutral during
debug and remote sessions (see [The code editor](code-editor.markdown)),
`files.preview_tabs` = `false` turns the preview tabs off, `ribbon` = `on` shows the
ribbon instead of the classic menu bar (off by default; **View > Appearance > Ribbon** sets it; it is written only when on, and the
terminal IDE ignores it), `ribbon_collapsed` = `on` starts the ribbon
collapsed to its tab strip (<kbd>Ctrl</kbd>+<kbd>F1</kbd> or **Collapse the Ribbon** on its right-click menu sets it; it is written only when on),
`appearance.density` = `Compact` (the default) or `Comfortable` sets how tall the
tool bars, tab strips, pane headers, tree rows and status bar are (**View >
Appearance > Density** and Tools > Options > Appearance set it; the change shows at once), `appearance.toolbar` =
`false` hides the tool bar (**View > Toolbar** sets it; any other value shows the bar), `help.dir`
names another folder of built help, and `editor.hot_exit` = `false` stops
the backup of unsaved changes (on by default; **File > Save Behavior > Tidy on Save > Back Up
Unsaved Changes** switches it, and `editor.hot_exit_delay_ms` sets the pause
before a copy, 2000 by default; see [Unsaved changes survive a crash](code-editor.markdown#unsaved-changes-survive-a-crash-hot-exit)).
The backups are in `recovery/` and the scratch files in `scratches/`, both
beside the settings file.

`editor.editorconfig` = `false` makes the IDE ignore `.editorconfig` files
(the checkbox **Use .editorconfig files** on the Editor page sets it; on by
default). EditorConfig overrides the IDE's defaults (the indentation found from
the text, the tab width, File > Save Behavior > Tidy on Save) but not what you chose for one
file in the status bar; see [The code editor](code-editor.markdown#editorconfig).

## Workspace trust and Restricted Mode

A folder can run programs when you build, run, debug or test it: its
`build.rs`, its proc macros, its run configurations, its tasks and its dev
container are all code someone else wrote. So Final Forge opens a folder it
does not know in **Restricted Mode**: you can read, edit, search and navigate
it, and nothing the project defines runs until you **trust** it.

**What Restricted Mode turns off:**

- F9, Compile and the release build, Run Configuration, Run Task and Rerun Task,
  Profile, Run in Terminal and Run Selected Text;
- debugging (Start, Attach, Restart, Debug at cursor) and test runs, test runs
  on save and test coverage;
- Clippy runs and Apply Clippy Fixes, `go generate`, the installer build;
- Reopen in Container, Rebuild and Reopen, remote and WSL builds and runs;
- rust-analyzer keeps running, but with **build scripts and proc macros turned
  off** (`cargo.buildScripts.enable` and `procMacro.enable` are `false`), because
  both execute project code. Completion and diagnostics are therefore a little
  poorer until you trust the folder; the language server restarts with them on
  at that moment.

A refused command never fails silently: the status line and Messages say, for
example, *Restricted Mode: Running a task is off until you trust this folder*,
and the banner appears.

**The banner** sits above the editor tabs when a folder holds something
executable (a run configuration, tasks, `.devcontainer`, `.vscode/tasks.json`,
`.cargo/config.toml`, `build.rs`, a `justfile` or `Makefile`, `package.json`) and
whenever a command was refused. Its buttons:

| Button | Does |
| --- | --- |
| Trust Folder & Continue | trusts this folder and everything in it |
| Trust Parent Folder | trusts the folder that holds the project, so its sibling projects are trusted too (never a drive or the file system root) |
| Stay in Restricted Mode | hides the banner; the next refusal shows it again |
| Learn more | opens this section |

A **Restricted Mode** item in the status bar shows while the open folder is not
trusted; clicking it brings the banner back. **File > Workspace Trust...** lists
the trusted folders and removes any of them. A folder with no executable
configuration (a folder of notes, one text file) is not announced with a
banner, but is just as restricted.

**Trusted without asking:** the scratch project, a project the IDE makes (New
Project, a template, a sample), and every folder inside a trusted folder.

**Remembered:** each decision is saved in the settings file as
`trust.folder.<hash>=<path>` (the hash of the normalized path, with `/`
separators and, on Windows, without regard to case), so it survives restarts and
however you type the path.

**Turning it off:** **Tools > Options > Security > Ask before running what a
folder defines** (the feature setting `security.workspace_trust.enabled` =
`false`) makes every folder count as trusted. Files of an untrusted folder are
edited normally; trust governs only what runs, never what opens.

**Not covered:** the assistant's tool calls and the MCP server act on what you
approve there; the terminal is your shell and is not restricted; language
servers other than rust-analyzer are not configured differently; only the active
root of a multi-root window is judged. In debug builds, tests and tools set
`FINAL_FORGE_TRUST_ALL=1` (`final_forge::open_ide` does so unless it is `0`).

## Exporting, importing and profiles

Everything that makes the IDE yours can move to another computer. In the
command palette (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>P</kbd>):

- **Settings: Export...** writes one `.ffsettings` file: the settings, your
  keymaps, snippets and themes. Machine-bound and secret settings are left out:
  recent folders and tool paths (anything that is a path on this computer), the
  trusted folders and the workspace trust switch, the window's place, and anything
  that holds a password, token or API key. Secrets of the AI assistant and the
  database tools are never in the file.
- **Settings: Import...** reads such a file and lists what would change (added,
  removed, changed settings, and the files written) before you confirm. Cancel
  changes nothing. A file that is cut off, edited or not a settings file is
  refused with a message, and your settings stay as they are. An import never
  turns workspace trust off or brings paths or secrets, whatever the file says,
  and it keeps this computer's own entries.
- **Settings: Save Profile As...**, **Switch Profile...** and **Delete Profile...**
  keep named bundles in the `profiles` folder beside the settings file. Switching
  first saves the current settings into the active profile, then applies the
  chosen one.

## Tools > Options

The dialog has a tree of pages; **F1** in it opens this chapter.

| Page | What it sets |
| --- | --- |
| Environment | the IDE's general behavior; sub-pages **Terminal** and **WSL** |
| Editor | the code editor; **Display** sets fonts, whitespace and the like |
| Keyboard (Key Mappings) | the key profile for the IDE and the one for the editor, and every command's key |
| Form Designer | the grid, snapping and the designer's behavior |
| Languages | the path of each language's tool (empty: the one that is found); sub-pages **Rust** and **Python** |
| Debugger | debugging; sub-page **Testing** |
| AI Assistant | the AI assistant; sub-page **Completions** |
| Security | workspace trust: whether an untrusted folder runs in Restricted Mode |

Features add pages of their own to the tree. *Search Everywhere*
(<kbd>Ctrl</kbd>+<kbd>Q</kbd>) lists the settings by name, so you rarely
need to look through the tree.

### Keys

Final Forge has five built-in key profiles: **Delphi**, **Eclipse**,
**IntelliJ IDEA**, **Visual Studio** and **VS Code**. They come in two
layers: the IDE's commands and the editor's. Pick a profile for each in
*Tools > Options > Keyboard*; change single keys there; *Save As* keeps your
own profile; *Import...* reads a profile from a `.keys` file and *Export*
writes one. In a code editor the editor layer's keys win. *Help >
Keyboard Shortcuts* shows the result for every command, and *Help > Print
Keyboard Shortcuts* prints it (see [Your first run](first-run.markdown)).

### Notifications

The setting `notifications.toasts` = `off` (a `feature.` line in the settings
file) stops the pop-up for errors; they still count on the bell and appear in
**View > Tool Windows > Notifications: Show** (see
[The window layout](window-layout.markdown#notifications)).

### Languages

The page lists, for each language, the build tool and the language server.
Leave a path empty to use the program that is found (on the `PATH`, in the
installers' usual folders, or where the IDE itself installed it). Next to
each missing program there is an **Install** button that shows the commands
first. Python is only on when an interpreter is set or uv or Pixi is found.

## Environment variables

| Variable | Effect |
| --- | --- |
| `FINAL_FORGE_THEME` | the theme to start with (the same choice as *View > Theme*) |
| `FINAL_FORGE_NO_BROWSER` | pages (help, download pages) are not opened in a browser |
| `FINAL_FORGE_NO_INSTALL` | the IDE does not run installers |
| `FINAL_FORGE_DAP_LOG` | a file that the debugger's messages with the adapter are appended to |
| `CRAW_BIN_DIR` | where the Craw tools are (see [Craw](craw.markdown)) |

## Where the help is

A release ships the help in a `help` folder next to the program. A
development build uses `docs/out/html` in the repository, built with the
help generator; if it is missing, F1 offers to build it. *Help: Rebuild the
Help* (command palette) builds it again. The feature setting `help.dir`
can point at another folder of built help.
