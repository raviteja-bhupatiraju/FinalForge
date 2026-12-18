# Testing

The **Test Explorer** finds your project's tests, runs them, and shows
which passed and which failed, without a terminal. It works with each
language's own test runner: `cargo test` for Rust, `nimble test` and
`unittest` for Nim, and `zig build test` for Zig.

## Opening the Test Explorer

- **Test > Test Explorer**, or **View > Tool Windows > Test Explorer**.
- It is a tab in the bottom pane, beside Messages and Output. When tests
  fail, the tab shows how many: **Test Explorer (2)**.

![The Test Explorer after a run: one test failed; its line is tinted and the message shows at the end of it](../images/test-explorer.png)

When you open a project, its tests show at once: Final Forge reads them
from the source files (it does not need to build first). **Refresh**
asks the test runner for its exact list, which also finds Rust doc tests.
Refresh builds the tests, so it can take a moment.

If the project has no tests, the explorer shows how to write one.

## The tree

Tests are grouped by crate, target (`lib`, `bin`, `tests/it`,
`doc tests`) and module for Rust, and by file and `suite` for Nim and Zig.
Each test and group has a status icon:

| Icon | Meaning |
|---|---|
| gray ring | not run yet |
| blue | running |
| green tick | passed |
| amber dash | skipped (`#[ignore]`, `skip()`, `error.SkipZigTest`) |
| red cross | failed |

A group shows the worst status of its tests and how many of them failed.

- **Filter** narrows the tree to tests whose name or module contains the
  text.
- **Show** lists only failed, passed, skipped or not-run tests.
- Select a test to see its result on the right: the failure message, where
  it failed, and what it printed.
- **Double-click** (or <kbd>Enter</kbd>) goes to where a failed test
  failed, or to the test itself.
- Right-click a test for Run, Debug, Go to Test and Go to Failure.

## Running tests

| Command | Where | Key |
|---|---|---|
| Run All Tests | Test menu, explorer toolbar | <kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>T</kbd> |
| Run Failed Tests | Test menu, explorer toolbar | |
| Run Selected Tests | Test menu, explorer toolbar (<kbd>Ctrl</kbd>+click selects several) | |
| Run Tests in File | Test menu | |
| Run Test at Cursor | Test menu, editor context menu | <kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>F8</kbd> |
| Stop Test Run | Test menu, explorer toolbar | |

Selecting a group and choosing **Run Selected** runs every test in it.
Modified files are saved before a run, since the test runner reads them
from disk.

### In the editor

Every test has a **Run** glyph (a small triangle) in the gutter, colored
by its last result. Click it to run that test; right-click it for more.
When the debugger is installed, a click in that margin sets a breakpoint
instead, so run the test from the code lens or the context menu.

Above each test a code lens line reads **▶ Run Test | Debug**, with the
last result when there is one. Click it to choose Run Test, Debug Test or
Show in Test Explorer. Turn the lens off with **Test > Show Test Code
Lens** or in **Tools > Options > Testing**.

When a test fails, the line where it failed is tinted and the failure
message appears at the end of that line.

### Re-run on save

**Test > Re-run Tests on Save** (or the **Re-run on save** box in the
explorer) runs the last set of tests again each time you save a file.
It is off by default.

## Debugging a test

**Debug Test at Cursor**, **Debug Selected Test**, and Debug in the code
lens and context menus build the test program and start it in the
debugger with only that test. These commands need the debugger (the Debug
menu); without it they are grayed out.

For Rust, Final Forge runs `cargo test --no-run`, then starts the test
binary with `<test name> --exact --nocapture --test-threads=1`. Doc tests
run inside rustdoc and cannot be debugged; move the code into a `#[test]`
to debug it.

## Languages

### Rust

- Tests: `#[test]`, `#[tokio::test]` and other `…::test` attributes,
  `#[rstest]`; `#[ignore]` marks a test as skipped.
- Run all: `cargo test --no-fail-fast` (with `--workspace` in a
  workspace). Selected tests: `cargo test -p <package> --lib|--test <name>
  -- --exact <names>`; doc tests: `cargo test --doc -- <name>`.

### Nim

- Tests: `suite "name":` and `test "name":` blocks of the `unittest`
  module in any `.nim` file that imports it. A `tests/t*.nim` file without
  unittest counts as one test (testament style): it passes when it exits
  with 0.
- Run all: `nimble test`. Selected tests: `nim c -r <file> "suite::test"`.

### Zig

- Tests: `test "name" { … }` blocks (and `test name { … }` decltests).
- Run all: `zig build test --summary all` (your `build.zig` needs a test
  step; `zig init` makes one). Without `build.zig`, each file runs with
  `zig test`. Selected tests: `zig test <file> --test-filter <name>`.
- `zig build test` names only the failing tests; the others are shown as
  passed.

## Settings

**Tools > Options > Testing**:

- **Show "Run Test | Debug" above each test**: the code lens.
- **Run the tests again when a file is saved**.

The test runner is the language's toolchain set in **Tools > Options >
Languages**.
