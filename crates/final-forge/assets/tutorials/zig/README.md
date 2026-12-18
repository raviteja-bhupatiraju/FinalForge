# Zig Tour

A hands-on tour of the Zig programming language in 25 small programs, for
programmers who already know another language. Each lesson is one Zig file
that teaches through prose comments and runnable examples, has tests, and ends
with exercises for you to solve.

**Written for Zig 0.17.0.** Zig has not reached 1.0 yet, and every release
changes the language and (even more) the standard library. Code written for
older versions often does not compile with 0.17. Some examples: `main` can take
`std.process.Init`, all I/O goes through `std.Io`, `@cImport` is gone, the
`**` operator is gone, and `@typeInfo` has a new layout. Every file here was
compiled, run and tested with 0.17.0.

## Lessons

| #  | File | Topic |
|----|------|-------|
| 01 | `lessons/lesson01_hello.zig` | Hello, Zig: main, printing and the build |
| 02 | `lessons/lesson02_values.zig` | Values: const, var, undefined and literals |
| 03 | `lessons/lesson03_numbers.zig` | Integers of any width, floats and overflow |
| 04 | `lessons/lesson04_control_flow.zig` | Control flow: if, while, for, switch and labeled blocks |
| 05 | `lessons/lesson05_functions.zig` | Functions |
| 06 | `lessons/lesson06_arrays_slices.zig` | Arrays, slices and sentinel-terminated data |
| 07 | `lessons/lesson07_pointers.zig` | Pointers: single, many-item and C pointers |
| 08 | `lessons/lesson08_strings.zig` | Strings, std.mem and formatting |
| 09 | `lessons/lesson09_structs.zig` | Structs, methods and anonymous structs |
| 10 | `lessons/lesson10_enums_unions.zig` | Enums, unions and tagged unions |
| 11 | `lessons/lesson11_optionals.zig` | Optionals |
| 12 | `lessons/lesson12_errors.zig` | Errors: error sets, error unions, try and catch |
| 13 | `lessons/lesson13_defer.zig` | defer and errdefer |
| 14 | `lessons/lesson14_comptime.zig` | comptime: types as values, generics and reflection |
| 15 | `lessons/lesson15_allocators.zig` | Allocators and memory ownership |
| 16 | `lessons/lesson16_containers.zig` | Containers: ArrayList, HashMap and sorting |
| 17 | `lessons/lesson17_packed_extern.zig` | Packed and extern structs, layout and bits |
| 18 | `lessons/lesson18_builtins.zig` | A tour of the builtins |
| 19 | `lessons/lesson19_vectors.zig` | SIMD vectors |
| 20 | `lessons/lesson20_c_interop.zig` | C interop: extern, export and translate-c |
| 21 | `lessons/lesson21_threads.zig` | Threads, mutexes and atomics |
| 22 | `lessons/lesson22_io_async.zig` | std.Io: files, writers and async |
| 23 | `lessons/lesson23_testing.zig` | Testing |
| 24 | `lessons/lesson24_build_system.zig` | The build system: build.zig |
| 25 | `lessons/lesson25_capstone.zig` | Capstone: a word-frequency tool |

Other files:

* `build.zig`: builds every lesson and declares one step per lesson (lesson 24 explains it).
* `build.zig.zon`: the package manifest.
* `c/greet.h`, `c/greet.c`: a small C library used by lesson 20.
* `lessons/builtins_data.txt`: a small data file that lesson 18 embeds with `@embedFile`.
* `tour.toml`: the lesson list that Final Forge reads.

## What is where

```text
lessons/     the 25 numbered lessons (start here); builtins_data.txt is data lesson 18 reads
c/           a small C library used by lesson 20
build.zig    gives every lesson its own build step (zig build lesson01_hello)
tour.toml    the lesson list Final Forge reads
zig-out/     the programs that zig build makes (created on first run)
```

## Using the tour in Final Forge

* **Help > Language Tours > Open a Language Tour...** (also on the Start page and
  in File > New Items, Samples page) copies the tour into a folder (by default
  `Documents\Final Forge\Tutorials\Zig`) and opens lesson 01.
* **F9** runs the lesson in the active editor: the IDE runs
  `zig build <lesson>` and then starts `zig-out/bin/<lesson>`. The output appears
  in the Output pane.
* **Ctrl+Alt+PgDn / Ctrl+Alt+PgUp**: next / previous lesson.
  **Shift+Ctrl+Alt+L**: the lesson list, with a mark on finished lessons.
* **Ctrl+Alt+K** (Help > Language Tours > Check Lesson) runs the active lesson's
  tests with its exercises (`zig build test-<lesson> --summary all`). When all
  tests pass and none is skipped, the lesson is marked done.
* The **Test Explorer** runs every test of every lesson (`zig build test --summary all`).

Zig must be installed (version 0.17.0) and known to Final Forge.

## Using the tour from the command line

From the tour folder:

```sh
zig build                                  # build every lesson into zig-out/bin
zig build lesson05_functions               # build one lesson
zig-out/bin/lesson05_functions             # ... and run it
zig build run-lesson05_functions           # build and run in one step
zig build test-lesson05_functions --summary all   # one lesson's tests
zig build test --summary all               # all tests
zig build test -Dtest-filter=exercise      # only tests whose name contains "exercise"
zig test lessons/lesson05_functions.zig    # one file, without build.zig
zig run lessons/lesson05_functions.zig     # run one file, without build.zig
zig build --help                           # list every step and option
```

`zig test` / `zig run` on a single file works for every lesson except lesson 20,
which needs the C files and the translated header that `build.zig` provides.

## Exercises

Every lesson ends with 1 to 4 exercises. Each one is a function with a `TODO`
comment that says exactly what to do, a hint, and a stub body that returns
`error.Todo`:

```zig
pub fn sumSquares(xs: []const i64) error{Todo}!i64 {
    _ = xs;
    return error.Todo;
}
```

The exercise's test turns `error.Todo` into `error.SkipZigTest`:

```zig
test "exercise: sumSquares" {
    const got = sumSquares(&.{ 1, 2, 3 }) catch |e| switch (e) {
        error.Todo => return error.SkipZigTest,
    };
    try std.testing.expectEqual(14, got);
}
```

So an unsolved exercise shows up as *skipped* and the project stays green.
Once you replace the stub with real code, the test checks your answer. A lesson
is done when `zig build test-<lesson> --summary all` passes with 0 skipped. You
may keep the `error{Todo}!` in the return type after solving the exercise, or
change it; the tests work either way.
