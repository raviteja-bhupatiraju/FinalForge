# Nim Tour

A hands-on introduction to the Nim programming language in 25 lessons, for
programmers who already know another language. Each lesson is one runnable
Nim file in `lessons/`: the comments teach the topic, the code demonstrates
it, a walkthrough prints when you run it, unit tests check the examples, and
exercises at the end let you practise.

Written for **Nim 2.2.12** (any Nim >= 2.2.0 should work).

## Lessons

| #  | File | Topic |
|----|------|-------|
| 01 | `lessons/lesson01_hello.nim` | Hello, Nim: echo, comments and indentation |
| 02 | `lessons/lesson02_variables.nim` | var, let, const and identifiers |
| 03 | `lessons/lesson03_basic_types.nim` | Basic types: integers, floats, bool, char |
| 04 | `lessons/lesson04_control_flow.nim` | Control flow: if, case, when, loops and blocks |
| 05 | `lessons/lesson05_procs.nim` | Procs and funcs: parameters, overloading, UFCS, varargs |
| 06 | `lessons/lesson06_ordinals.nim` | Ordinal types: enums, subranges and sets |
| 07 | `lessons/lesson07_arrays_seqs.nim` | Arrays, seqs, openArray and slices |
| 08 | `lessons/lesson08_strings.nim` | Strings, chars, strutils and strformat |
| 09 | `lessons/lesson09_tuples_objects.nim` | Tuples, objects, ref objects and distinct types |
| 10 | `lessons/lesson10_iterators_closures.nim` | Iterators, anonymous procs and closures |
| 11 | `lessons/lesson11_generics.nim` | Generics, type classes, static and concepts |
| 12 | `lessons/lesson12_object_variants.nim` | Object variants (case objects) |
| 13 | `lessons/lesson13_oop.nim` | Inheritance and methods |
| 14 | `lessons/lesson14_exceptions.nim` | Exceptions, defer and Defects |
| 15 | `lessons/lesson15_effects.nim` | The effect system: raises, func, noSideEffect, tags |
| 16 | `lessons/lesson16_memory.nim` | Memory: ARC/ORC, destructors, move, sink and lent |
| 17 | `lessons/lesson17_templates.nim` | Templates |
| 18 | `lessons/lesson18_macros.nim` | Macros and compile-time execution |
| 19 | `lessons/lesson19_modules.nim` | Modules, export and visibility |
| 20 | `lessons/lesson20_operators_converters.nim` | Operators, converters and borrowing for distinct types |
| 21 | `lessons/lesson21_pragmas_ffi.nim` | Pragmas and the C FFI |
| 22 | `lessons/lesson22_async.nim` | async/await with asyncdispatch |
| 23 | `lessons/lesson23_threads.nim` | Threads, channels, locks and atomics |
| 24 | `lessons/lesson24_testing.nim` | Testing with unittest |
| 25 | `lessons/lesson25_capstone.nim` | Capstone: a tiny expression language |

Helper files used by the lessons (not lessons themselves):
`lessons/shapes.nim`, `lessons/textutil.nim` and
`lessons/included_snippet.nim` (lesson 19), `lessons/cdemo.c` and
`lessons/cdemo.h` (lesson 21).

## What is where

```text
lessons/    the 25 numbered lessons (start here) and the helper files some of
            them use: shapes.nim, textutil.nim, included_snippet.nim, and the
            C file cdemo.c/cdemo.h (lessons 19 and 21)
tour.toml   the lesson list Final Forge reads
bin/        the programs F9 builds (created on first run)
```

## Using the tour in Final Forge

* **Help > Language Tours > Open a Language Tour...** (also on the Start
  page and in File > New Items, Samples page) copies the tour into a folder
  of your choice (default `Documents\Final Forge\Tutorials\Nim`) and opens
  lesson 01.
* **F9** runs the lesson in the active editor: the IDE runs
  `nim c --outdir:bin lessons/<lesson>.nim`, then `bin/<lesson>`. The
  Output pane shows the walkthrough followed by the test results.
* **Ctrl+Alt+PgDn / Ctrl+Alt+PgUp** go to the next / previous lesson;
  **Shift+Ctrl+Alt+L** shows the lesson list with done marks.
* **Ctrl+Alt+K** (Help > Language Tours > Check Lesson) runs the active
  lesson WITH its exercise tests:
  `nim c -r -d:tryExercises --outdir:bin lessons/<lesson>.nim`. When every
  test passes and none is skipped, the lesson is marked done.
* The **Test Explorer** runs `nimble test`, which builds and runs every
  lesson.

## Using the tour from the command line

```sh
nim c -r lessons/lesson01_hello.nim                     # walkthrough + tests
nim c -r -d:tryExercises lessons/lesson01_hello.nim     # also the exercises
nimble test                                             # every lesson
```

Add `--outdir:bin` to keep executables out of `lessons/`, and `--hints:off`
for quieter compiler output. The C compiler that Nim uses (gcc, on Windows
the MinGW-w64 gcc shipped with Nim) must be on your PATH.

## Exercises

Every lesson ends with an **Exercises** section of 2-4 procs (or other
definitions) marked `TODO`. Each has a stub body that compiles but returns a
default value, and a hint. Their tests are switched off by default, so the
project stays green while you read:

```nim
const tryExercises {.booldefine.} = false   # top of every lesson

test "exercise: farewell":
  when tryExercises:
    check farewell("Ann") == "Goodbye, Ann."
  else:
    skip()
```

Without `-d:tryExercises` the exercise tests show as `[SKIPPED]`. With it
(Check Lesson does this), they run and check your code. Replace the stub
bodies, run Check Lesson, and repeat until everything is `[OK]`.

## How a lesson is organized

1. A header comment that explains the topic, how it compares to other
   languages, and the usual pitfalls.
2. Examples grouped in sections, each explained by comments.
3. `runExamples()`, which prints a labeled walkthrough (`== Section ==`).
4. Exercises.
5. A `when isMainModule:` block that runs the walkthrough and then the
   `suite "lessonNN examples"` and `suite "lessonNN exercises"` tests.

Running a lesson never waits for input.
