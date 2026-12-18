# Go to related test or source

**Navigate: Go to Related Test or Source** (command palette: <kbd>F1</kbd>, type "related") jumps
from a source file to its tests, and from a test back to the source. It works from the file
names and, in Rust, the `mod tests` block, so no test run or index is needed. The command has no
default key; bind one in **Tools > Options > Keymap**.

| Language | Source | Tests |
|---|---|---|
| Rust | the function under the caret | the `mod tests` block of the same file: `test_<fn>` or `<fn>_...`, else the block itself |
| Rust | `src/parser.rs` | `tests/parser.rs`, `parser_test.rs`, `parser_tests.rs`, `test_parser.rs` |
| Go | `foo.go` | `foo_test.go` |
| Python | `models.py` | `test_models.py`, `models_test.py` (also in `tests/`) |
| JavaScript, TypeScript | `util.ts` | `util.test.ts`, `util.spec.ts` |
| Haskell | `Parser.hs` | `ParserSpec.hs` |
| OCaml | `sched.ml` | `test_sched.ml`, `sched_test.ml` |
| C, C++ | `foo.c` | `foo_test.c`, `foo_test.cpp` |

From a test the jump goes the other way: the function a Rust test is named after (`parse_reads_numbers`
finds `parse`), or the source file of the same name.

- One match opens it, with the caret on the function or block for the in-file jumps.
- Several matches show a list: type to filter, <kbd>Up</kbd> and <kbd>Down</kbd> to choose,
  <kbd>Enter</kbd> to open, <kbd>Esc</kbd> to close.
- No match says so in the status line; nothing opens and no dialog interrupts you.

The search covers the project folder (or the file's folder for a lone file), up to ten levels
deep, skipping `target`, `node_modules`, `.git`, `dist`, `build` and the like. A file counts as a
test when its name says so (`_test`, `test_`, `.spec`, `Spec`) or it sits in a `tests`, `test`,
`__tests__` or `spec` folder.
