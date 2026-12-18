# Building in WSL

On Windows, Final Forge can build, run, test, debug and profile a project
**inside a WSL distribution** (Windows Subsystem for Linux), while you edit
the files on Windows. Compiler messages come back with Windows paths, so
**Problems** and double-click in **Messages** open the right file.

On a PC without WSL (no `wsl.exe`, and always on Linux) the **WSL
Toolchains...** and **Select Target (Local or WSL)...** commands are
hidden.

## Choosing the target

1. Open the project (it can stay on a Windows drive: `C:\code\app` is
   `/mnt/c/code/app` inside WSL).
2. **Run > Select Target (Local or WSL)...** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>F9</kbd>)
   lists **Local** and every installed distribution, with the toolchains
   found in each. Pick one.
3. The active run configuration now builds and runs there. (If no
   configuration was active, a new one called `WSL: <distro>` is made and
   activated.) The status bar shows **Target: WSL: Arch**.

The target is part of the run configuration and is saved in the project's
`.rust-studio/run.toml`:

```toml
[[configuration]]
name = "WSL: Arch"
host = "wsl:Arch"
```

Pick **Local** again to build on Windows.

## What runs where

| You do | With a WSL target |
|---|---|
| <kbd>F9</kbd> / **Run > Run Active Configuration** | `cargo build` (or `nimble build`, `zig build`) inside the distribution, then the program runs there; its output is in **Output**, or in a terminal tab when the configuration says *in the terminal* |
| **Test** menu, **Test Explorer** | the test runner (`cargo test`, `zig build test`, `nimble test`) runs inside the distribution |
| **Debug > Start Debugging** | the build runs inside the distribution, then **GDB** (`gdb --interpreter=dap`, GDB 14 or later) debugs the program there; breakpoints and the call stack use your Windows paths |
| **Run > Profile** | the program is recorded with `perf` inside the distribution (see [Profiling](profiling.markdown)) |
| **Test > Run Tests with Coverage** | `cargo llvm-cov` (Rust) or `kcov` (Zig, Nim) inside the distribution (see [Code coverage](coverage.markdown)) |

Rust builds go to a target folder of their own in the distribution
(`~/.cache/final-forge/target/<project>`): Linux and Windows build files
never mix, and the Linux file system is much faster than `/mnt/c`.

Commands always run as `wsl.exe -d <distro> --exec bash -lc "..."`, so your
login shell (fish, zsh...) is never involved. Final Forge adds
`~/.cargo/bin`, `~/.nimble/bin` and `~/.local/bin` to `PATH` for them.

## Toolchains in WSL

**Tools > WSL Toolchains...** checks each distribution for `cargo`, `nim`,
`zig`, `gdb`, `perf`, `kcov`, `cargo-llvm-cov` and `samply` and says how to
install the missing ones (for example `sudo pacman -S gdb perf` on Arch,
`sudo apt install gdb` on Ubuntu). The **Start page** lists each
distribution's toolchains under *Languages and toolchains*, and **Tools >
Options > WSL** chooses the default distribution. **WSL: Refresh the
Toolchains** (command palette) checks again after you install something.

A terminal inside a distribution: **Terminal > New Terminal With Shell** and
pick *WSL: Arch*.

## Not yet

- **SSH remotes**, WSL as a whole workspace and dev containers are in
  [Remote and container development](remote-development.markdown):
  there the language servers, builds, terminal and debugger all run on the
  other side.
- With *Select Target* alone (this page) the language server (rust-analyzer)
  still runs on Windows: completion and navigation use the Windows
  toolchain. Open the folder as a remote workspace to move it into the
  distribution.
- Projects with CCL forms build for Windows only.
