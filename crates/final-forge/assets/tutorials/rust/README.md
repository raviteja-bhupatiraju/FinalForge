# Rust Tour

A tour of the Rust language in 30 runnable lessons, from `println!` to
async, macros and FFI, ending with a capstone project. Each lesson is a
small, heavily commented program: read it top to bottom, run it, read its
output, then solve its exercises.

Written for **Rust 1.98, edition 2024**. It has no dependencies, so it
builds offline.

## Lessons

| #  | File                               | Topic |
|----|------------------------------------|-------|
| 01 | `lessons/lesson01_hello.rs`         | Hello, world: printing, comments and Cargo |
| 02 | `lessons/lesson02_variables.rs`     | Variables, mutability, shadowing and constants |
| 03 | `lessons/lesson03_types.rs`         | Scalar and compound types |
| 04 | `lessons/lesson04_functions.rs`     | Functions, statements and expressions |
| 05 | `lessons/lesson05_control_flow.rs`  | Control flow: if, loop, while, for |
| 06 | `lessons/lesson06_ownership.rs`     | Ownership, moves, copies and drop |
| 07 | `lessons/lesson07_borrowing.rs`     | References and borrowing |
| 08 | `lessons/lesson08_slices.rs`        | Slices |
| 09 | `lessons/lesson09_strings.rs`       | Strings, chars and UTF-8 |
| 10 | `lessons/lesson10_structs.rs`       | Structs and methods |
| 11 | `lessons/lesson11_enums.rs`         | Enums and match |
| 12 | `lessons/lesson12_patterns.rs`      | Patterns everywhere: let-else, if-let chains, every pattern form |
| 13 | `lessons/lesson13_option_result.rs` | Option, Result and the ? operator |
| 14 | `lessons/lesson14_errors.rs`        | Error handling: panics, custom errors, From |
| 15 | `lessons/lesson15_modules.rs`       | Modules, paths and visibility |
| 16 | `lessons/lesson16_collections.rs`   | Collections: Vec, String, HashMap, BTreeMap, VecDeque and more |
| 17 | `lessons/lesson17_closures.rs`      | Closures: Fn, FnMut, FnOnce |
| 18 | `lessons/lesson18_iterators.rs`     | Iterators |
| 19 | `lessons/lesson19_traits.rs`        | Traits: default methods, bounds, impl Trait, dyn Trait, associated items |
| 20 | `lessons/lesson20_operators.rs`     | Operator overloading, derive and the standard conversion traits |
| 21 | `lessons/lesson21_generics.rs`      | Generics and const generics |
| 22 | `lessons/lesson22_lifetimes.rs`     | Lifetimes |
| 23 | `lessons/lesson23_smart_pointers.rs`| Smart pointers and interior mutability: Box, Rc, Weak, RefCell, Cell |
| 24 | `lessons/lesson24_concurrency.rs`   | Concurrency: threads, channels, Mutex, Arc, scoped threads, atomics |
| 25 | `lessons/lesson25_async.rs`         | async/await and a tiny executor |
| 26 | `lessons/lesson26_macros.rs`        | Macros: macro_rules! and procedural macros |
| 27 | `lessons/lesson27_unsafe_ffi.rs`    | unsafe Rust and FFI |
| 28 | `lessons/lesson28_testing.rs`       | Testing: unit, integration and doc tests |
| 29 | `lessons/lesson29_cargo_editions.rs`| Cargo: features, profiles, workspaces; editions and Rust 2024 |
| 30 | `lessons/lesson30_capstone.rs`      | Capstone: a library inventory |

`tour.toml` holds the same list for Final Forge.

## Layout

```text
Cargo.toml        the package (rust-tour); lists every lesson as a [[bin]]; an empty
                  [workspace] keeps it standalone
tour.toml         the lesson list Final Forge reads
lessons/          the 30 numbered lessons, one program each (start here)
src/lib.rs        a small library crate, rust_tour, used by some lessons
src/geometry/     a module tree spread over files (lesson 15)
src/stats.rs      a module with documentation tests (lesson 28)
tests/            integration tests (lesson 28)
```

## Using the tour in Final Forge

* **Help > Language Tours > Open a Language Tour...** (also on the Start
  page and in File > New Items, Samples page) copies the tour into a folder
  (default `Documents\Final Forge\Tutorials\Rust`) and opens lesson 01.
* **F9** runs the lesson whose file is active in the editor
  (`cargo run --bin <lesson>`); its output appears in the Output pane.
* **Ctrl+Alt+PgDn / Ctrl+Alt+PgUp**: next / previous lesson.
  **Shift+Ctrl+Alt+L**: the lesson list, with done marks.
* **Ctrl+Alt+K** (Help > Language Tours > Check Lesson) runs the active
  lesson's tests *with* its exercises
  (`cargo test --bin <lesson> -- --include-ignored`). When everything passes
  and nothing is ignored, the lesson is marked done.
* The **Test Explorer** runs every test of the tour.

## Using the tour from the command line

From the folder that contains `Cargo.toml`:

```text
cargo run --bin lesson01_hello                        # run a lesson
cargo test --bin lesson01_hello                       # its example tests
cargo test --bin lesson01_hello -- --include-ignored  # plus its exercises
cargo test                                            # every test of the tour
```

## Exercises

Every lesson ends with 2-4 exercises in a `mod exercises`. Each is a
function (or a type) with a `TODO` comment that says exactly what to do, a
hint, and a stub body `todo!("...")`, which compiles and panics when run.
`main` never calls the exercises, so every lesson runs cleanly as shipped.

The exercise tests are marked
`#[ignore = "exercise: run with Check Lesson (Ctrl+Alt+K) or cargo test -- --include-ignored"]`,
so a plain `cargo test` skips them and the project stays green. Check Lesson
(or `--include-ignored`) runs them; replace the `todo!()` with your code
until they pass. The other tests of a lesson check its examples and always
run.
