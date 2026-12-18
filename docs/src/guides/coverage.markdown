# Code coverage

**Test > Run Tests with Coverage** (<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>U</kbd>)
runs the project's tests and records which lines they ran. The editor then
shows covered lines with a green bar and a light green background, and the
lines no test ran in red (also marked on the scroll bar). The **Coverage**
page lists every file with its coverage, the least covered first.

## How it measures

| Language | Tool | To install |
|---|---|---|
| Rust | `cargo llvm-cov`, when it is installed | `cargo install cargo-llvm-cov` |
| Rust | otherwise Final Forge itself: the tests are built with `-C instrument-coverage` (in `.rust-studio/coverage/target`, so your normal build is not touched), run, and read with `llvm-profdata` and `llvm-cov` | rustup's `llvm-tools` component: `rustup component add llvm-tools` (Final Forge offers to add it) |
| Rust in WSL | `cargo llvm-cov` inside the distribution | `cargo install cargo-llvm-cov` there |
| Zig, Nim | `kcov`, on Linux or in a WSL target ([Building in WSL](wsl.markdown)) | Arch: `yay -S kcov` (AUR); Ubuntu: `sudo apt install kcov` |

The tool's output goes to **Messages** as it runs. Failing tests still
give coverage (the run goes on).

## The Coverage page

**View > Tool Windows > Coverage** shows it. The first row is the total;
each file row has its line coverage, a bar, and (when the tool reports it)
the functions covered. Double-click a file (or press <kbd>Enter</kbd>) to
open it at its first uncovered line.

The buttons run the tests with coverage again, stop a run, and clear the
results. **Show in editor** (also **Test > Show Coverage in Editor**)
turns the editor marks off and on without running again.

## Notes

- Only the project's own files are listed: std and dependencies are left
  out.
- Rust doc tests are not measured (that needs a nightly toolchain).
- A line counts as covered when any of its code ran.
