# Getting started

This page takes you from nothing to a running Windows program in about
five minutes: install, make a project, put a button on a form, write one
line of code, run it.

## What you need

- **Windows 10 or 11** (Final Forge also runs on Linux with GTK 3).
- **Rust** (`cargo`). If it is missing, Final Forge offers to install the
  latest stable Rust for you the first time you compile or run (it
  downloads `rustup` and runs it). You can also install it yourself from
  [rustup.rs](https://rustup.rs).
- **rust-analyzer** for completion, hover and go to definition:
  `rustup component add rust-analyzer`. Without it the editor still
  highlights and builds. If it is missing, Final Forge tells you and
  offers to install it (see *If rust-analyzer is missing* below).
- Optional: a **C/C++ compiler** (Visual Studio Build Tools), only for the
  data package's SQLite engine.

## Start Final Forge

From a copy of the Final Forge sources, run `scripts\final-forge.cmd` from the top
folder. It builds the data package and Final Forge itself (release build,
the first time takes a few minutes) and starts the IDE. Give it a project
folder to open one directly:

```text
scripts\final-forge.cmd C:\code\myapp
```

`cargo run` in the same folder starts a debug build of the IDE instead.

Final Forge opens on its **Start** page: your recent projects, New and
Open, templates (the same four starting points for every language), the tip of the day, and whether
each language's toolchain was found. Behind it, the designer has an empty
form, `Form1`. Your settings (recent projects, options, key mappings) are
kept in `%APPDATA%\Final Forge\settings.txt`.

Lost? Press **F1** on anything for its help, or **Ctrl+Q** (Search
Everywhere) and type what you want to do: it finds commands, files,
symbols, settings and help topics. See
[Finding your way](finding-your-way.markdown).

## Building an installer

`scripts\build-installer.ps1` builds Final Forge and packs it into a
setup program for testing or handing out. From a PowerShell prompt in the
top folder:

```text
powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1
```

It needs Rust and [Inno Setup 6](https://jrsoftware.org/isinfo.php) (pass
`-Iscc <path to ISCC.exe>` if Inno Setup is not on the path). The script
has four steps, each with a banner: `build-ide` (release build of Final
Forge), `build-data` (the data package, `ccl_data.dll`), `stage` (the
program, the data package, help and the `ccl` source folder), and
`installer`. The result is `dist\installer\FinalForge-Setup-<version>.exe`.

If a step fails it names the step and prints the command to continue. The
script can be started again at any time: a step whose output is newer than
its inputs is skipped.

| Option | Meaning |
|---|---|
| `-Force` | redo every step |
| `-From <step>` / `-To <step>` | start at, or stop after, a step |
| `-KillRunning` | close a Final Forge running from the target folder; without it the script refuses (Windows will not replace a running program) |
| `-Jobs <n>` | cargo jobs |
| `-Iscc <path>` | the Inno Setup compiler |

The setup installs for the current user by default (the first page also
offers all users), adds an optional desktop icon and an uninstaller, and
does not set `CCL_PATH`. The Start menu also gets *Final Forge (terminal)*,
which opens the IDE in a console window (or Windows Terminal, when that is
your default terminal); a desktop icon for it is an optional task, on by
default. The installer is not signed, so Windows
SmartScreen warns the first time it runs.

## Your first program in five minutes

### 1. Make a project

Choose **File > New Items...** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>N</kbd>),
pick **Application** (in **All languages**, or in the category of the language you want) and click **OK**.

![The New Items dialog: a Search box, the categories at the left (All languages, one for each language, Files), the templates of the selected category in the middle and the description of the selected one at the right](../images/new-items.png)

Type in the **Search** box at the top to find a wizard in any category; the dialog can
be resized and remembers its size. With no project open, the Projects pane offers
**Open Folder...**, **New Project...** and **Recent...**.

You get a Cargo project with one form: `src/main.rs` (the project file),
`src/unit1.rfm` (the form) and `src/unit1.rs` (its code). It starts in a
temporary folder (the next new project empties it): **File > Save** puts
it in a folder of your choice.

### 2. Place a button and a label

The **Tool Palette** is on the right. Click **Button** on the
**Standard** page, then click on the form: the button lands there at its
default size. Do the same with a **Label**. (You can also drag a
component from the palette onto the form, or double-click it on the
palette to add it at a default place.)

### 3. Set properties

With the button selected, find **Caption** in the **Object Inspector**
(left, lower half) and type `Say hello`. Type `Label1` into the
inspector's search box to find a property quickly. Values that differ from
the default show in **bold**.

### 4. Write the click handler

Double-click the button. Final Forge names the handler `Button1Click`,
adds a method to `unit1.rs`, and opens it with the cursor inside:

```rust
#[ccl::handlers]
impl Form1 {
    /// Handles `OnClick` (`Button1Click` in the form).
    fn button1_click(&mut self, sender: &mut Button) {
        self.Label1().set_caption("Hello from Rust!");
    }
}
```

Type the line in the middle. `self.` completes the names of the form's
components; `sender` is the button that was clicked.

### 5. Run it

Press **F9** (**Run > Run**). Final Forge saves everything, builds the
project with Cargo (the **Messages** pane follows the build) and starts
your program. Click the button. Close the program, or press
<kbd>Ctrl</kbd>+<kbd>F2</kbd> to stop it.

The first build compiles CCL and takes a minute; later builds take
seconds. Programs are real Windows programs: look in the project's
`target\debug` (or `target\release`) folder for the `.exe`.

## If rust-analyzer is missing, or your Rust is too old

**rust-analyzer is missing.** The Output pane says `error: Unknown binary
'rust-analyzer.exe' in official toolchain ...` (or *rust-analyzer stopped:
the server closed its output*), the status bar's rust-analyzer segment
reads *rust-analyzer missing - click to install*, and the Start page lists
it as not installed. rustup's `rust-analyzer.exe` is there, but the
component it starts was never installed for your toolchain. Final Forge
asks once whether to install it. To do it yourself, use any of:

- click **rust-analyzer missing - click to install** in the status bar;
- choose **Tools > Install rust-analyzer** (it adds rust-analyzer, rustfmt
  and clippy if they are missing, shows rustup's output in the Messages
  pane, and starts rust-analyzer again when it is done);
- or run this in a terminal and then choose **Run > Restart rust-analyzer**:

  ```
  rustup component add rust-analyzer
  ```

**Your Rust is older than the project needs.** A build that stops with
*requires rustc 1.98 or newer*, *feature `edition2024` is required* or a
similar message gets a plain explanation in the Messages pane: the Rust the
project needs, why (its `rust-version`, its edition, or CCL, which needs
1.98 or newer) and the Rust you have. Choose **Tools > Update Rust
Toolchain...** (it runs `rustup update stable`), or run that command in a
terminal, then build again. A Rust installed without rustup (a distribution
package, for example) is updated the way you installed it.

Both menu items change the Rust on the computer Final Forge runs on. For
a WSL distribution see **Tools > WSL Toolchains**.

**Nim says it cannot find a C compiler.** `nimble install nimlangserver`
or a Nim build fails with *invocation of external compiler program failed*
and *Requested command not found: 'gcc.exe'*: Nim from winget has no gcc.
Choose **Tools > Install C Compiler for Nim...** (or click the
*nimlangserver: needs a C compiler* message in the status bar), or run
`winget install --id BrechtSanders.WinLibs.POSIX.UCRT --exact` and start
Final Forge again. The [Nim and Zig](nim-zig.markdown) guide has the
details.

## Where to go next

- [A tour of the IDE](ide-tour.markdown): what every pane is for.
- [The form designer](form-designer.markdown): alignment guides,
  anchors, aligning and sizing several controls.
- [Templates and samples](templates-samples.markdown): open **Sample:
  To Do App** (File > New Items... > Samples) and run it.
- The [component reference](../components/index.html) lists every
  component with its properties and events.
