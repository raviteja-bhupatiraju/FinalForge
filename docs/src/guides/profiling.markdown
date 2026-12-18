# Profiling

**Run > Profile** (<kbd>Alt</kbd>+<kbd>F9</kbd>) shows where a program spends
its time. Final Forge builds the project optimized (the release
configuration) but with line tables, runs it, and samples it every few
milliseconds until it ends. Then the **Profiler** page lists the hot
functions and the editor marks the hot lines.

Rust, Nim and Zig programs all work: the profiler reads the program's debug
information (PDB on Windows, DWARF on Linux).

## How it records

| Where | Recorder | To install |
|---|---|---|
| Windows | the built-in sampler: every 10 ms it pauses each busy thread, walks its stack with Windows' DbgHelp and resumes it | nothing |
| WSL target (**Run > Select Target**) | `perf record` inside the distribution | `perf` there (Arch: `sudo pacman -S perf`; Ubuntu: `sudo apt install linux-tools-generic`) |
| Linux | `perf record` | `perf` |
| anywhere, by choice | **Run > Profile with samply**: samply records and opens the Firefox Profiler in your browser | `cargo install --locked samply` (Final Forge offers to run it) |

For Rust the build keeps line tables without changing `Cargo.toml`
(`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only`). The active run
configuration's binary or example, arguments, working folder and
environment are used.

**Run > Stop Profiling** ends the program early; the samples so far are
shown.

## The Profiler page

**View > Tool Windows > Profiler** shows it.

- **Hot functions** (left): each function's *self* time (samples with it at
  the top of the stack) and *total* time (samples with it anywhere on the
  stack), the hottest first, with its file and line. Your project's
  functions are in bold; **Project code only** hides std, the runtime and
  dependencies. Double-click (or <kbd>Enter</kbd>) opens the line.
- **Call tree** (right): from the program's entry down, each call path
  with its share; the hot paths are expanded. Double-click opens a
  function.
- **Flame graph** (bottom): callers below, callees above, width = share of
  the samples. Click a box to select it (the status bar gives its share),
  double-click to open it.

## Hot lines in the editor

Lines that took at least 0.5% of the samples get a square in the gutter
(yellow to red with the heat) and a mark on the scroll bar; lines over 2%
show their share at the end of the line, and lines over 5% get a light
orange background. Hover a mark for the exact number. **Profiler: Clear
the Hot-Line Marks** (command palette) removes them; the next profile
replaces them.

## Tips

- Profile a run that does representative work and lasts at least a second
  or two (fewer samples, less precision).
- A profile of a debug build is misleading: Profile always builds optimized.
- Waiting time (sleeping, reading input) is not counted: the profiler
  measures CPU time.
