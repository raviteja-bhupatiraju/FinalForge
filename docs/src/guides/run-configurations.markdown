# Run configurations, tasks and Clippy

F9 builds and runs your project. A **run configuration** says *how*:
which program, with which arguments, environment and working folder,
built with which configuration, features and target. **Tasks** run the
other things a project does (cargo aliases, `xtask`, nimble tasks, `zig
build` steps, your own commands), and **Clippy** checks your Rust code
with its results in Problems.

> **Trust:** run configurations, tasks and F9 come from the project's own files,
> so they are refused in a folder you have not trusted. Choose **Trust Folder &
> Continue** in the banner; see [Workspace trust](settings.markdown#workspace-trust-and-restricted-mode).

## Picking what F9 runs

The box in the status bar, beside the build configuration (Debug /
Release), lists the project's run configurations:

- **Default run**: F9 runs the project as it is.
- Your configurations (Run > Edit Configurations).
- For Rust projects, one per extra binary (`bin: tool`) and example
  (`example: demo`), found in the sources: pick one to run it.

**Run > Select Run Configuration...** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F10</kbd>)
picks one from a list without the mouse. Choosing a configuration that
names a build configuration selects it in the status bar too.

With a configuration active, **F9** (and **Run > Run Active
Configuration**) builds the project with the configuration's settings,
then runs its program in the Output pane (<kbd>Ctrl</kbd>+<kbd>F2</kbd>
stops it) or in a terminal tab, where it can read what you type.

## Editing configurations

**Run > Edit Configurations...** (or the box's last item) opens the
list. **New** starts an empty one, **Copy** duplicates the selected one.
For each:

| Setting | What it does |
| --- | --- |
| Name | What the status bar's box shows. |
| Program | Empty: the program the build makes. Or a path (relative to the project) to run instead, for example a tool the build does not make. |
| Arguments | The program's command line; quote arguments with spaces. |
| Working folder | Relative to the project; empty: the project folder. |
| Environment | One `NAME=value` per line (`RUST_LOG=debug`). |
| Build configuration | Debug, Release or a custom profile; empty: the status bar's. |
| Binary or example | Which binary target or example cargo builds and runs (`--bin`, `--example`). |
| Features | Cargo features to turn on, and **No default features**. |
| Target triple | Cross-compile for this target (`rustup target add` it first). |
| Before launch: build | Off: run the program as it was last built (or the Program named). |
| Run in | The Output pane, or a terminal. |
| Before launch | Steps that run first, in order, comma separated: `task:<name>` and `config:<name>` (see below). |
| Compound of | Names of configurations this one starts together, comma separated; empty: an ordinary configuration. |
| Active | F9 runs this configuration. |

The configurations are saved in the project's `.rust-studio/run.toml`,
so they travel with it (commit it to share them). Nim and Zig projects
have run configurations too: their build runs, then their program with
the configuration's arguments, environment and folder.

The debugger starts the active configuration's program the same way.

### Before-launch steps and compound configurations

A configuration can list steps that must succeed before its program starts, and
a compound starts several configurations together. In `run.toml`:

```toml
[[configuration]]
name = "server"
bin = "server"
before = ["task:fmt", "config:codegen"]

[[configuration]]
name = "client"
bin = "client"

[[configuration]]
name = "both"
compound = ["server", "client"]
```

- `task:<name>` runs a task (the label in Run > Run Task; `task:fmt` finds
  `cargo fmt`) and waits for it.
- `config:<name>` builds that configuration, after its own steps, and waits;
  it launches nothing.
- A compound runs its own steps, then each member's steps, builds and
  launches the member. A step shared by several members runs once. Output
  of members in the Output pane carries a `[name]` prefix; a member that runs
  in a terminal gets its own terminal tab.
- <kbd>Ctrl</kbd>+<kbd>F2</kbd> (or **Run: Stop All Launched Configurations** in
  the command palette) ends every program a compound started.
- A step that fails (a task with a failing exit code, a build error) stops the
  launch: Messages and the status line name the step ("Before-launch step
  task:fmt of server failed ...; the program was not started"). Programs a
  compound had already started are stopped.
- A loop (`a` needs `config:b`, `b` needs `config:a`), an unknown name or a
  compound inside a compound is reported instead of run. **Run: Show Launch Steps
  of the Active Configuration** (command palette) lists the steps in order.
- The whole chain is refused in a folder you have not trusted, like any run.

In the dialog, **Before launch** and **Compound of** take the names separated by
commas, in the order they run.

## Tasks

**Run > Run Task...** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>B</kbd>)
lists what the project can run, found in its files:

- Rust: `cargo check`, `clippy`, `test`, `fmt`, `doc`, `update`,
  `clean`, `bench`; the aliases in `.cargo/config.toml`; an `xtask`
  crate; `[package.metadata.scripts]`; `Makefile.toml` (cargo-make).
- Nim: `nimble build`, `nimble test` and the `task`s of the `.nimble`
  file.
- Zig: `zig build`, `zig build test` and every `b.step(...)` of
  `build.zig`.
- A `justfile`'s recipes.
- Your own tasks.

The task's output goes to the **Messages** pane; the compiler errors and
warnings it prints (rustc's, Zig's, Nim's, GCC's shapes) go to
**Problems**, where a double-click opens the place. **Run > Rerun Last
Task** runs it again.

**Run > Configure Tasks...** opens `.rust-studio/tasks.toml` (made with
an example the first time):

```toml
[[task]]
name = "doc (no deps)"
command = "cargo doc --no-deps"
description = "Build the documentation"
# cwd = "crates/core"          # relative to the project
# env = { RUSTDOCFLAGS = "-D warnings" }
# shell = true                 # through cmd /C or sh -c: pipes, &&
# matcher = "none"             # do not read compiler messages
```

A task of yours with the same name as a found one replaces it.

## Clippy

**Project > Run Clippy** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>C</kbd>)
runs `cargo clippy --all-targets`. Its warnings appear in **Problems**;
right-click one and choose **Explain the Error Code or Lint** to open the
lint's page.

- **Project > Apply Clippy Fixes in File** (also in the editor's context
  menu) applies the machine-applicable suggestions of the last run to the
  active file, as one step <kbd>Ctrl</kbd>+<kbd>Z</kbd> undoes.
- **Project > Fix All with cargo clippy --fix...** applies them to every
  file on disk.
- **Tools > Options... > Rust**: **Check with Clippy on save** makes
  rust-analyzer check with Clippy instead of `cargo check`, so its
  warnings appear as you save. **Clippy lint arguments** (for example
  `-W clippy::pedantic`) go to Run Clippy and to the check on save.

Nim projects run `nim check` and Zig projects `zig build check` (or `zig
build`) for Run Clippy, with their messages in Problems too.

## Documentation

- **Help > Documentation for Symbol** (<kbd>Shift</kbd>+<kbd>F1</kbd>,
  also in the editor's context menu) opens the docs of the name at the
  caret: rust-analyzer's link when it is running, else docs.rs for a
  crate's item (from the file's `use` lines) or the standard library's.
  - **Nim**: nimlangserver says where the name is declared. A standard
    library name opens its module's page at the exact overload
    (`strutils.html#split,string,char,int`); a name of your project
    opens its `nim doc` page when **Project Documentation** built one,
    else the declaration itself. Without the server: Nim's index.
  - **Zig**: a `std` path at the caret (`std.mem.eql`, or `mem.eql` after
    `const mem = std.mem;`) opens the standard library docs of the Zig
    you use (`ziglang.org/documentation/0.17.0/std/#std.mem.eql`;
    `master` for a development build) at once; any other name asks zls
    where it is declared (a `std` file gives its qualified name, your
    own code or a package opens the declaration), else the docs' search.
- **Help > Project Documentation** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F1</kbd>)
  builds and opens your project's docs (`cargo doc --open`; `nim doc`;
  `zig std` for Zig).
- **Help > Standard Library Documentation** opens the standard library's
  docs installed with Rust (`rustup doc --std`, works offline), Nim's or
  Zig's.

See also [Dependencies](dependencies.markdown) and
[Building and running](building-running.markdown).
