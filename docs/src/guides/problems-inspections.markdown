# Problems: suppressing and project analysis

The **Problems** tab lists the diagnostics of the language server, of builds and, on request, of
a checker run over the whole project. Two features keep that list useful: hiding the problems
you have decided to live with, and analyzing everything instead of only the open files.
Each row of the list starts with the icon of its file's kind (see
[Icons](ide-tour.markdown#icons)).

## Suppressing a problem

A suppressed problem leaves the list and the error and warning counters (tab caption and status
bar). Three ways:

- **An inline comment.** Put `forge-ignore` in a comment (any comment style) on the line of the
  problem, or `forge-ignore-next-line` on the line above it.
  `forge-ignore: E0425, clippy::needless_return` hides only the codes named.

  ```rust
  let a = x; // forge-ignore: E0425
  // forge-ignore-next-line
  odd();
  ```

- **The project's ignore list**, `.forge/problems.json` in the project folder (commit it to
  share it). Right-click a problem, or select it and use the palette:
  - **Ignore All of This Code** hides the code everywhere in the project.
  - **Ignore This Code in This File** hides it in that file only.
  - **Ignore This Line** hides everything on that line of the file (a problem without a
    code can only be ignored this way). Line rules follow line numbers, so editing above the
    line makes the rule miss.

  ```json
  { "version": 1, "ignore": [ { "code": "E0425" }, { "code": "W1", "path": "src/a.rs" },
                              { "path": "src/b.rs", "line": 12 } ] }
  ```

The note under the list says how many problems are suppressed. **Problems: Show Suppressed
Problems** (also in the context menu) lists them under a collapsed **Suppressed** node; select
one and choose **Restore Suppressed Problem** to take its rule off the list. A problem hidden by
a comment has no rule: delete the comment. **Problems: Clear the Ignore List** removes every rule.
With nothing suppressed the window looks as it always did.

## Analyzing the whole project

**Problems: Analyze Whole Project** (command palette) runs the project's checker on a worker
thread and adds what it finds to Problems (source column shows the checker, for example
`[cargo check]`).

| Project has | Checker |
|---|---|
| `Cargo.toml` | `cargo check --workspace --all-targets` |
| `tsconfig.json` | `tsc --noEmit` (the project's `node_modules/.bin/tsc` first) |
| `go.mod` | `go vet ./...` |
| `pyproject.toml`, `ruff.toml`, `setup.py` or `requirements.txt` | `ruff check` |

The checker must be installed; if it is not, the status bar says so. The setting
`problems.analyzeCommand` replaces the choice with your own command line (for example
`mypy --show-column-numbers .`); its output is read in the common `path:line:col: error: text`
shapes.

The run is listed in [Background Tasks](background-tasks.markdown) with a **Cancel**;
**Problems: Cancel Project Analysis** does the same. A canceled run keeps the earlier results.
**Problems: Clear Project Analysis Results** removes them; the results also go when another
project opens. Suppression applies to them like to any other problem.

A checker runs project code (build scripts, plug-ins), so in Restricted Mode the command is
refused until you trust the folder (the banner over the editor offers it).
