# Learning a language with the tours

Final Forge comes with five **language tours**: tutorial projects that
teach Rust, Nim, Zig, Craw and Go one feature at a time. Each tour is an ordinary
project of numbered lessons. A lesson is one source file that explains
its topic in comments, runs small examples you can change, and ends with
exercises whose tests tell you when you have solved them. Together the
lessons go through the whole language, in an order where each builds on
the ones before.

| Tour | Lessons | Written for | Each lesson is |
|---|---|---|---|
| **Rust** | 30 | Rust 1.98, edition 2024 | a program of its own, `lessons/lessonNN_topic.rs` (a `[[bin]]` in `Cargo.toml`) |
| **Nim** | 25 | Nim 2.2 | a module, `lessons/lessonNN_topic.nim` |
| **Zig** | 25 | Zig 0.17.0 | a file with its own build step, `lessons/lessonNN_topic.zig` |
| **Go** | 18 | Go 1.23 | a package in a folder of its own, `lessons/lessonNN_topic/lessonNN_topic.go`, with its tests beside it |
| **Craw** | 20 | the Craw tools | a lesson file run by the interpreter (`F9`), checked by reading its `[OK]` / `[SKIPPED]` / `[FAILED]` lines |

The tours need only the language's compiler (no packages are
downloaded). The Start page lists which compilers Final Forge found;
see [Setting up the languages](building-running.markdown#setting-up-the-languages)
to install one.

## Starting a tour

Choose **Help > Language Tours > Open a Language Tour...** (also on the
Start page, under Learn, and in **File > New Items...** on the Samples
page), then the language. Final Forge copies the tour into
`Documents\Final Forge\Tutorials\<Language>` (or a folder you choose),
opens it as the project and shows its first lesson.

The copy is yours: change the examples, solve the exercises, break things
and see what the compiler says. Opening the same tour again continues it
at the first lesson you have not finished, keeping your work. To start
over, choose another folder.

## Working through a lesson

1. **Read** the lesson's comments from the top. They explain the concept,
   why the language has it, and what to watch out for.
2. **Run it** with <kbd>F9</kbd>. In a tour, F9 builds and runs the
   lesson whose file is in the editor (Rust: `cargo run --bin <lesson>`;
   Nim: `nim c lessons/<lesson>.nim`; Zig: `zig build <lesson>`;
   Go: `go build -o bin/<lesson> ./lessons/<lesson>`). Its
   output, labeled section by section, appears in the **Output** pane;
   compiler errors go to **Problems**, where a double-click opens the
   place. Change an example and press F9 again.
3. **Solve the exercises.** Each is a function marked `TODO` with what to
   do and a hint. Its body is a placeholder (`todo!()` in Rust, a default
   value in Nim, `return error.Todo` in Zig).
4. **Check the lesson** with **Help > Language Tours > Check Lesson's
   Exercises** (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>K</kbd>). It runs the
   lesson's tests *including* its exercises' in **Messages**. When all of
   them pass, the lesson is marked done; otherwise the failures show which
   exercise is not right yet.
5. **Go on** with **Next Lesson**
   (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>PgDn</kbd>); **Previous Lesson**
   is <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>PgUp</kbd>. **Lessons...**
   (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>L</kbd>) lists them all, the
   finished ones ticked, and opens the one you pick.

The status bar names the lesson you are on and how many there are.

### Why the project stays green

Until you check a lesson, its exercise tests are switched off, so a fresh
tour builds and all its tests pass:

| Tour | Exercise tests are | Check Lesson runs |
|---|---|---|
| Rust | `#[ignore]`d | `cargo test --bin <lesson> -- --include-ignored` |
| Nim | `skip()`ped unless `tryExercises` is defined | `nim c -r -d:tryExercises lessons/<lesson>.nim` |
| Zig | skipped while the exercise still returns `error.Todo` | `zig build test-<lesson> --summary all` (done when none is skipped) |
| Go | skipped unless the test binary gets the `-tryexercises` flag (`tour.Exercise(t)`) | `go test -count=1 ./lessons/<lesson>/... -args -tryexercises` |

The **Test Explorer** (**Test > Test Explorer**) runs every lesson's
tests at once (`cargo test`, `nimble test`, `zig build test`), with the
skipped exercises shown as skipped. Which lessons you finished is kept in
the tour's `.rust-studio/tour-done.txt`.

## The lessons

### Rust

1. Hello, world: printing, comments and Cargo
2. Variables, mutability, shadowing and constants
3. Scalar and compound types
4. Functions, statements and expressions
5. Control flow: if, loop, while, for
6. Ownership, moves, copies and drop
7. References and borrowing
8. Slices
9. Strings, chars and UTF-8
10. Structs and methods
11. Enums and match
12. Patterns everywhere: let-else, if-let chains, every pattern form
13. Option, Result and the `?` operator
14. Error handling: panics, custom errors, `From`
15. Modules, paths and visibility
16. Collections: Vec, String, HashMap, BTreeMap, VecDeque and more
17. Closures: Fn, FnMut, FnOnce
18. Iterators
19. Traits: default methods, bounds, impl Trait, dyn Trait, associated items
20. Operator overloading, derive and the standard conversion traits
21. Generics and const generics
22. Lifetimes
23. Smart pointers and interior mutability: Box, Rc, Weak, RefCell, Cell
24. Concurrency: threads, channels, Mutex, Arc, scoped threads, atomics
25. async/await and a tiny executor
26. Macros: `macro_rules!` and procedural macros
27. unsafe Rust and FFI
28. Testing: unit, integration and doc tests
29. Cargo: features, profiles, workspaces; editions and Rust 2024
30. Capstone: a library inventory

The tour's small library (`src/lib.rs`) holds the module tree of lesson
15 and the documented functions whose examples are the doc tests of
lesson 28.

### Nim

1. Hello, Nim: echo, comments and indentation
2. var, let, const and identifiers
3. Basic types: integers, floats, bool, char
4. Control flow: if, case, when, loops and blocks
5. Procs and funcs: parameters, overloading, UFCS, varargs
6. Ordinal types: enums, subranges and sets
7. Arrays, seqs, openArray and slices
8. Strings, chars, strutils and strformat
9. Tuples, objects, ref objects and distinct types
10. Iterators, anonymous procs and closures
11. Generics, type classes, static and concepts
12. Object variants (case objects)
13. Inheritance and methods
14. Exceptions, defer and Defects
15. The effect system: raises, func, noSideEffect, tags
16. Memory: ARC/ORC, destructors, move, sink and lent
17. Templates
18. Macros and compile-time execution
19. Modules, export and visibility
20. Operators, converters and borrowing for distinct types
21. Pragmas and the C FFI
22. async/await with asyncdispatch
23. Threads, channels, locks and atomics
24. Testing with unittest
25. Capstone: a tiny expression language

### Zig

1. Hello, Zig: main, printing and the build
2. Values: const, var, undefined and literals
3. Integers of any width, floats and overflow
4. Control flow: if, while, for, switch and labeled blocks
5. Functions
6. Arrays, slices and sentinel-terminated data
7. Pointers: single, many-item and C pointers
8. Strings, std.mem and formatting
9. Structs, methods and anonymous structs
10. Enums, unions and tagged unions
11. Optionals
12. Errors: error sets, error unions, try and catch
13. defer and errdefer
14. comptime: types as values, generics and reflection
15. Allocators and memory ownership
16. Containers: ArrayList, HashMap and sorting
17. Packed and extern structs, layout and bits
18. A tour of the builtins
19. SIMD vectors
20. C interop: extern, export and translate-c
21. Threads, mutexes and atomics
22. std.Io: files, writers and async
23. Testing
24. The build system: build.zig
25. Capstone: a word-frequency tool

Zig changes between versions; the Zig tour is written for 0.17.0, and an
older or newer Zig may reject some lessons. Lesson 24 explains the tour's
own `build.zig`: an executable, a build step (`zig build lessonNN_topic`)
and a test step (`zig build test-lessonNN_topic`) per lesson.

### Go

1. Hello, Go: packages, main, imports and printing
2. Variables, types and constants
3. Control flow: if, for, switch and range
4. Functions: multiple results, closures and defer
5. Arrays, slices and maps
6. Strings, runes and fmt
7. Structs and methods
8. Interfaces and embedding
9. Errors: wrapping, `errors.Is` and `errors.As`
10. Pointers
11. Goroutines, channels and select
12. sync, atomic and context
13. Generics: type parameters and constraints
14. Testing: `go test`, tables, examples and benchmarks
15. Modules and packages
16. Files and JSON: io, bufio and `encoding/json`
17. An HTTP mini-server with `net/http` and `httptest`
18. Capstone: a concurrent word-frequency service

The Go tour is one module; each lesson is a package with its `_test.go`
file, and it needs no network (the HTTP lesson talks to a server on a
loopback port). Finished lessons are in the tour's `_solutions/` folder.
See [Go](go.markdown).

## Without Final Forge

The tours are plain projects; each has a `README.md` with the commands.
For example, from the tour's folder:

```text
cargo run --bin lesson06_ownership
cargo test --bin lesson06_ownership -- --include-ignored

nim c -r lessons/lesson06_ordinals.nim
nim c -r -d:tryExercises lessons/lesson06_ordinals.nim

zig build lesson06_arrays_slices && zig-out\bin\lesson06_arrays_slices
zig build test-lesson06_arrays_slices --summary all

go run ./lessons/lesson06_strings
go test ./lessons/lesson06_strings -args -tryexercises
```

See also [Templates and samples](templates-samples.markdown),
[Nim and Zig](nim-zig.markdown) and [Testing](testing.markdown).
