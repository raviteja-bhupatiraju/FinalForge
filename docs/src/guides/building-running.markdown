# Building and running

A Final Forge project is an ordinary Cargo project, so Final Forge builds
it with `cargo` and you can build it from a terminal too.

## Run, compile, stop

| Command | Key | Does |
|---|---|---|
| **Run > Run** | <kbd>F9</kbd> | saves everything, adds a stub for any event handler the form names but the code lacks, builds, and runs the program |
| **Run > Compile** | <kbd>Ctrl</kbd>+<kbd>F9</kbd> | the same, without running |
| **Run > Program Reset** | <kbd>Ctrl</kbd>+<kbd>F2</kbd> | stops the running program, or the build |
| **Run > Parameters...** | | the program's command-line arguments |
| **Run > Preview Form** | <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F9</kbd> | shows the form as a window, without building |

The build runs in the background; the IDE stays usable.

## Run targets: this computer or an Android device

The drop-down on the tool bar, just left of the Run button, says **where F9
runs the project**. It works like Android Studio's device list, the Flutter
device picker in VS Code and Visual Studio's debug target:

| Group | Entries |
|---|---|
| **This computer** | *Windows (native)*, the program as before; then one entry per CCL widgetset to compile for: *Skia window*, *Windows (Win32)*, *GTK 3 window*, *Qt 6 window* and *Terminal (TUI)*. The program is run with `--widgetset=NAME`, and for a Rust project the build adds the widgetset's feature itself (`cargo build --features ccl/tui`), so there is nothing to change in `Cargo.toml`. Win32 is only for Windows; GTK and Qt need their libraries installed. *Terminal (TUI)* draws the program in a terminal with mouse support: it opens in a terminal window of its own (Windows Terminal when there is one, else a console window; a desktop terminal on Linux and macOS), because the Output panel is not a terminal. **To quit the program: Ctrl+Q** (also Alt+F4, and Ctrl+C when nothing else uses it: a text box keeps it for Copy), or click the **[x]** at the right end of the title bar. Each is the same as closing a window, so `OnCloseQuery` can still ask first; in a dialog it closes the dialog. The title bar reads *^Q Quit*. |
| **Android devices** | every device `adb devices -l` lists, emulator or USB, as `Pixel 3a API 34 (emulator-5554)`. A phone that has not allowed USB debugging yet reads `- unauthorized`. |
| **Emulators (not running)** | the virtual devices `emulator -list-avds` names. Picking one and pressing F9 starts it (`emulator -avd NAME`), waits until Android has booted, then runs there. |
| **Devices** | *Refresh devices* looks again; *Manage devices...* explains how to create a virtual device (Android Studio's Device Manager, or `avdmanager`) and offers to open the SDK folder. |

Final Forge finds the Android SDK from `ANDROID_SDK_ROOT`, `ANDROID_HOME`, or
`%LOCALAPPDATA%\Android\Sdk`. Without one the list shows a single disabled row,
*Android SDK not found (set ANDROID_SDK_ROOT)*. Devices are looked for in the
background when the IDE starts, when a project opens, when you choose Refresh
devices, and every twenty seconds while an Android project is open, so the
window never waits for `adb`.

**The choice is remembered for each project** and shown in the status bar
(*Run: Pixel 3a API 34 (emulator-5554)*; click it to pick another). The same
choices are in the **Run** menu: *Select Run Target...* (a list, also in the
command palette), *Run Target* (the desktop entries, Refresh and Manage) and
*Run on Android Emulator*, which picks a running emulator, or starts the first
virtual device, and runs.

The Android entries are available only in an **Android project**: one with
`android/AndroidManifest.xml` and `build-android.ps1` or `build-android.sh`
(File > New > *Android App (CCL, Skia)* makes one). In any other project they are
disabled; picking one says *Not an Android project: add Android support*.

With an Android target **F9**:

1. runs the project's build script with the device (`build-android.ps1 -Run
   -Serial emulator-5554`, or `build-android.sh --run --serial ...`). The script
   reads the device's CPU (`adb shell getprop ro.product.cpu.abi`) and builds
   only that ABI, signs the APK, installs it and starts the activity;
2. shows the build in **Messages**, with compiler errors as clickable
   messages (they reach **Problems** like cargo's);
3. streams `adb logcat` for the app (by process id) into **Output**.

**Program Reset** (<kbd>Ctrl</kbd>+<kbd>F2</kbd>) stops the log and ends the app
on the device (`adb shell am force-stop`). While an emulator is starting it
stops the waiting instead; the emulator itself keeps starting.

## Following the build: Messages, Problems, Output

- **Messages** follows the build line by line: `Compiling ...`, errors as
  `[rustc Error] unit1.rs(12,5): E0425 ...`, then `Success.` or `Failed.`
  with the time it took. **Double-click a message** to open its line.
  The label names the project's build tool: `rustc` for Rust (cargo,
  rustup and Android builds too), and for the other languages the tool
  Final Forge runs for them, such as `[nimble Error]`, `[go Warning]`,
  `[zig Error]` or `[dune Error]`. A Haskell build is labeled `ghc` (see
  [Haskell](haskell.markdown)).
- When a build fails, the status bar says *<project> did not build: N
  error(s).* If it stopped before the compiler reported anything (a
  mistake in the manifest, a missing dependency, a toolchain problem), it
  says *<project> did not build.* followed by the last `error` line
  from Messages. **Open Messages** in the notice shows the whole output.
- **Problems** lists rust-analyzer's errors and warnings (`cargo check`
  runs on every save).
- **Output** shows what your program prints (`println!`, `eprintln!`).
  Programs started by the IDE run with `RUST_BACKTRACE=1`, so a panic
  prints a backtrace there.

Right-click a pane for **Copy**, **Copy All** and **Clear**.

## Debug and Release

The **Debug / Release** box at the right of the status bar picks what
Compile and Run build:

- **Debug** (Cargo's `dev` profile): fast to build, slower to run.
- **Release**: optimized for speed (`opt-level = 3`, link-time
  optimization, one code-generation unit) and stripped of symbols, so the
  program is small and fast. Use it for what you ship.

The choice is remembered. **Run > Build Configurations...** edits the
profiles (pages **Code Generation**, **Linking** and **Debugging**:
optimization level, LTO, strip, panic strategy, debug information,
overflow checks...) and adds your own (`[profile.NAME]` in
`Cargo.toml`); only values that differ from the defaults are written.

## Faster builds

Most of a build is not the linker. After the first build of a project,
changing one line of your program and running again takes under a second
(about 0.2 to 0.4 s of that is the link). What costs time is elsewhere:

| What | Time |
|---|---|
| First build of a project (CCL compiles into the project's own `target`) | 25 to 50 s |
| Debug rebuild after an edit | 0.4 to 0.7 s |
| Release rebuild after an edit (link-time optimization) | 9 to 18 s for a small program |
| Final Forge itself, release, after an edit | about 11 minutes |

(Measured on a 56-core Linux server and a 32-thread Windows PC.) To keep
builds fast:

- **Dependencies carry no debug information.** New projects get
  `[profile.dev.package."*"] debug = false`: your own code still has full
  debug information for the debugger and its Locals, CCL and the other
  crates have none. A program with a code editor and SQLite went from a
  116 MB executable and 2.4 GB of `target` to 16.7 MB and 628 MB. An older
  project gets the section the next time Final Forge saves it, unless it
  has one of its own.
- **A quick release profile.** New and older projects get
  `[profile.release-fast]`: no link-time optimization, 16 code-generation
  units, incremental. A small program's release rebuild after an edit goes
  from 18 s to 0.2 s. Pick it in **Run > Build Configurations...** while
  you iterate, and use **Release** for what you ship.
- **The linker.** Rust on Linux already links with `lld`. A slower linker
  (GNU `ld`) makes the same links 10 times slower. On Windows, `link.exe`
  and `rust-lld` took the same time for a small program, so nothing needs
  changing.
- **Windows Defender** scans every `.exe`, `.pdb` and `.rlib` that a build
  writes. If links feel slow, exclude your project folders' `target`
  and `%USERPROFILE%\.cargo` and `%USERPROFILE%\.rustup` (Windows Security >
  Virus & threat protection > Exclusions).
- **sccache** (`cargo install sccache`, then set `RUSTC_WRAPPER=sccache`)
  caches compiled crates across projects: the first build of a second
  project in another folder takes seconds.

To build Final Forge itself faster while you work on it, use the profile
in the root `Cargo.toml`: `cargo build --profile fastrel` is an optimized
build without link-time optimization (about 45 s after an edit, against
680 s for `--release`). The installer build keeps `--release`.

## Small programs

Projects link only what their forms use: the unit registers the classes
of the form's components, so the rest of CCL is left out, and the
designer and IDE are never in your program. A form with a button builds to
about 1 MB in release mode; one with a CSV dataset, a grid, a navigator
and bound edits to about 1.4 MB. Programs are windowed: no console window
opens with them.

## The project file

`src/main.rs` is the project file (Delphi's `.dpr`). Final Forge keeps
the units' modules, their registration and the forms created at start-up
between its `// rust-studio:` comment lines; the rest of the file is
yours:

```rust
// rust-studio: modules
mod main_form;
// rust-studio: end of modules
...
    // rust-studio: units
    main_form::register_classes(&mut app.classes);
    main_form::register(&mut app.methods);
    // rust-studio: forms (created at start-up; the first form is the main form)
    if main_form::MainForm::create(&mut app).is_none() {
        return;
    }
    // rust-studio: end
    app.run();
```

`Cargo.toml` depends on CCL with only the features the forms need; Final
Forge updates it when you save or build.

## GTK

Programs use native Win32 controls on Windows and GTK 3 on Linux.
**Project > Use GTK Widgetset** makes a project use GTK on Windows too
(it then offers to fetch the GTK runtime: about 300 MB to download, 60 MB
kept, nothing installed). **Project > Fetch GTK Runtime** fetches it
later. See [Distributing your app](distributing.markdown) for shipping a
GTK program.

## Where CCL comes from

A project takes CCL from the folder the `CCL_PATH` environment variable
names (the folder with CCL's own `Cargo.toml`, the Final Forge source
tree). When `CCL_PATH` is not set, Final Forge looks in this order and
uses the first CCL it finds:

1. the `ccl` folder the installer puts beside the program (on Linux also
   in `../lib/final-forge` or `../share/final-forge` next to it);
2. the folder Final Forge was built from, when that folder is on this
   computer;
3. a Final Forge source tree up to five folders above the program (a
   build copied into `dist/` of a checkout);
4. the folder Final Forge was built from, even if it is not there.

It then sets `CCL_PATH` to that folder for everything it starts (cargo,
rust-analyzer, the terminals), so inside the IDE there is nothing to set.

Cargo does not read environment variables in `Cargo.toml`, so the
manifest still holds a path:

```toml
[dependencies]
# CCL's folder: Final Forge sets this path to CCL_PATH when it saves or builds.
ccl = { path = "C:/code/FinalForge", default-features = false }
```

Final Forge keeps that path at `CCL_PATH`: when it opens, saves or
builds a project whose `ccl` path is another absolute folder (a project
made on another machine, or before CCL moved), it rewrites it, along
with every other dependency inside the old CCL folder (such as
Python4Rust's `packages/python`). A relative path (`../..`) is your
choice and stays as it is. So a project copied to a machine where CCL
lives elsewhere builds there as it is, once `CCL_PATH` points at that
machine's CCL.

To build from the command line, set `CCL_PATH` once for your account:
**Tools > Options > Environment** shows the CCL in use and, on Windows,
has **Set CCL_PATH** (it runs `setx`; new command prompts see it). By
hand:

```text
setx CCL_PATH C:\code\FinalForge             (Windows)
export CCL_PATH=$HOME/src/FinalForge         (Linux, in your shell profile)
```

### An installed Final Forge

The installer puts a copy of CCL's source in a `ccl` folder next to
`final-forge.exe`. When `CCL_PATH` is not set and Final Forge was not
started from a source tree, it uses that copy, so projects build without
the Final Forge source. The first build of a project needs network access
(cargo fetches CCL's dependencies from crates.io). Set `CCL_PATH` to use
another CCL.

## Building outside the IDE

```text
cargo build --release
```

in the project folder builds the same program; the `.exe` is in
`target\release`. If the project was last saved on another machine (or
CCL has moved since), first bring its `ccl` path to `CCL_PATH`, by
opening it in Final Forge or with

```text
final-forge --sync-ccl C:\path\to\project
```

## Building the Windows installer on a Linux server

The installer can also be built on a Linux machine with many cores and a lot
of memory, and fetched back. From a shell in the repository (WSL, Linux or
macOS):

```text
scripts/build-windows-on-dn1.sh [host] [--check] [--no-help] [--fresh]
                              [--fallback-gnu] [--chm-back] [--out dir]
                              [--fast] [--on-server]
```

`host` is any `ssh` host name (default `dn1`). The script sends the source
without build output (it prints how much first), builds there, and brings
back only the installer, into `dist/installer-dn1`; nothing under
`dist/installer` is touched. `--check` only compiles for Windows, which is a
quick way to find Windows-only errors from Linux.

How it builds, so that the program is the same as one built on Windows:

- **Final Forge and the data package** (`ccl_data.dll`) are cross-compiled
  for `x86_64-pc-windows-msvc` with
  [cargo-xwin](https://github.com/rust-cross/cargo-xwin): clang-cl and
  lld-link against the Microsoft C runtime and Windows SDK, which `xwin`
  downloads once into `~/.cache/xwin` (about 1.7 GB). Fetching them means
  accepting Microsoft's license; the script sets `XWIN_ACCEPT_LICENSE=1` for
  you, so read the license first (https://go.microsoft.com/fwlink/?LinkId=2086102).
- The window icon is found through `INCLUDE`.
- **The help** is generated with `docs/gen` and compiled to a `.chm` with
  Free Pascal's `chmcmd`.
- **CCL's source** is staged the way `scripts/build-installer.ps1` stages
  it (keep the two in step).
- **Inno Setup 6** runs under Wine (`ISCC.exe`, installed once into
  `~/tools/wine-inno`, the download checked against a pinned checksum). Its
  64 MB compression dictionary does not fit Wine's 32-bit address space, so
  the script passes `/DCompressionLevel=lzma2/ultra`. The installer from the
  server was 39.7 MB against 36.5 MB built on Windows, mostly because the
  clang-cl build of `ccl_data.dll` is larger (63 MB against 45 MB).

### A fast installer for test installs

`--fast` builds the same installer (same files, same features) in a fraction
of the time, for trying a change on a Windows PC. It uses the `release-fast`
Cargo profile (`opt-level = 1`, no link-time optimization, 32 code-generation
units, no symbols, panic unwinding as in release) in its own target folders
(`~/code/targets/winbuild-fast-x86_64-msvc` and `-data`, `-net`, `-capi`), so
the release build's cache stays valid, and builds the IDE, the data package,
the Net design library, the C library, the Craw tools and the help at the
same time, with the jobs sized from free memory and idle cores. The help is
rebuilt only when `docs/` changed, and Inno compresses with `lzma2/fast`. The
installer is named `FinalForge-Setup-<version>-fast.exe` so that it cannot be
mistaken for a release. At the end the script prints each phase's seconds, the
wall time, the average number of cores busy, and the sizes next to the last
release build's. The fast IDE is larger and slower: never ship it.
The profile is incremental, so a rebuild after editing one file takes about
a minute in all (the IDE itself 15 s); `FAST_INCR=false` turns that off (a
smaller build folder and a quicker cold build), `FAST_OPT=2` raises the
optimization level.

`--on-server` runs the whole script on the build server itself (nothing is
uploaded or fetched; the installer stays under `dist/installer-out` or
`dist/installer-out-fast` in the tree that was built, `--remote-src` picks
another tree). `scripts/build-installer.ps1`, the Windows-side twin, has no
fast mode.

`scripts/build-windows-on-dn1.sh <host> --setup` installs what the server needs
(`clang lld llvm fp-utils wine wine32:i386` through `sudo apt`, the Rust
target, `cargo-xwin`); everything else stays in your home folder.
`--fallback-gnu` builds with mingw-w64 (`x86_64-pc-windows-gnu`) instead; that
route has not been exercised. Build times (56 cores, a shared server): about
a few minutes for the data package, a few minutes
for the IDE, and about 90 seconds for a repeat run with nothing changed
(the compile cache keeps the objects).

## When Rust is missing

If `cargo` is not found (on the PATH or in `%USERPROFILE%\.cargo\bin`),
Compile and Run offer to install the latest stable Rust for you (with
rustup, Rust's official installer), and build when it is done. Compile
and Run in a Nim, Zig, Python or JavaScript project offer that
language's build tool the same way.

## Setting up the languages

Final Forge can install each language's build tool and language server
for you, always after asking. The question shows every command it will
run and the folder each program goes to; what the commands print shows
in the Output pane; when they are done the programs are looked for again
(the folders installers add to `PATH` included, without restarting the
IDE) and the language servers start for the files you have open.

| Language | Build tool | Language server |
|---|---|---|
| Rust | rustup's latest stable Rust | `rustup component add rust-analyzer` |
| Nim | `winget install --id nim.nim` (Linux, macOS: choosenim) | `nimble install -y nimlangserver` |
| Zig | `winget install --id zig.zig` (macOS: Homebrew) | `winget install --id zigtools.zls` (macOS: Homebrew) |
| Python | `winget install --id astral-sh.uv` (Linux, macOS: uv's installer) | `uv tool install basedpyright` |
| HTML, CSS, JavaScript, JSON | `winget install --id OpenJS.NodeJS.LTS` (macOS: Homebrew) | `npm install --global` of the servers (see [Web development](web.markdown)) |

A server that needs another program first gets it first (zls needs Zig,
nimlangserver Nim, the web servers Node.js). Where there is no installer
to run (Zig, zls and Node.js on Linux, where the distribution's package
needs `sudo`; Windows without winget), the program's download page opens
instead.

The offers:

- **Opening a file** whose language server is missing shows a bar over
  the editor: **Install** it, **Don't Ask Again** (for that language), or
  close the bar. It shows once a session per language.
- **Compile and Run** offer a missing build tool.
- **Tools > Options > Languages** and **Python** have an **Install...**
  button beside each program that is missing; its line under the box
  follows the installation.
- **Tools > Set Up Languages...** lists every language's programs, found
  or missing, and installs the ones you tick.
