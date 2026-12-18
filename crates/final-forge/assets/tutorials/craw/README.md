# Craw Tour

A hands-on introduction to the Craw programming language in 20 lessons, for
programmers who already know another language. Each lesson is one runnable
Craw file in `lessons/`: the comments teach the topic, the code demonstrates
it, a walkthrough prints when you run it, checks verify the examples, and
exercises at the end let you practise.

Written for **Craw 0.1.0**. Everything here was run against the real `craw repl`
(interpreter) and `craw` (compiler), and the lesson text records where the
two differ.

## Lessons

| #  | File | Topic |
|----|------|-------|
| 01 | `lessons/lesson01_hello.craw` | Hello, Craw: print, comments, values and variables |
| 02 | `lessons/lesson02_strings.craw` | Strings: literals, methods, slicing and f-strings |
| 03 | `lessons/lesson03_collections.craw` | Collections: lists, tuples, dicts, sets and multisets |
| 04 | `lessons/lesson04_control_flow.craw` | Control flow: if, loops, ranges and comprehensions |
| 05 | `lessons/lesson05_functions.craw` | Functions: def, parameters, closures and where |
| 06 | `lessons/lesson06_lambdas.craw` | Lambdas, higher-order functions and partial application |
| 07 | `lessons/lesson07_pattern_matching.craw` | Pattern matching with match and case |
| 08 | `lessons/lesson08_data_classes.craw` | Data classes |
| 09 | `lessons/lesson09_classes.craw` | Classes: fields, methods, inheritance and properties |
| 10 | `lessons/lesson10_components_events.craw` | Components, properties and events |
| 11 | `lessons/lesson11_templates_macros.craw` | Templates and macros |
| 12 | `lessons/lesson12_modules.craw` | Modules and packages |
| 13 | `lessons/lesson13_generators.craw` | Generators: gen, yield and lazy sequences |
| 14 | `lessons/lesson14_pipelines.craw` | Functional operators: pipes, composition and broadcasting |
| 15 | `lessons/lesson15_errors.craw` | Optional values and error handling |
| 16 | `lessons/lesson16_arrays.craw` | Matrices, indexing and numeric work |
| 17 | `lessons/lesson17_interpreter_vs_compiler.craw` | The interpreter versus the compiler |
| 18 | `lessons/lesson18_rust_interop.craw` | Rust interop: rust blocks, escapes and shell commands (compiled) |
| 19 | `lessons/lesson19_forms.craw` + `.crawform` | Forms and the designer (.crawform) |
| 20 | `lessons/lesson20_capstone_snake.craw` | Capstone: a text-mode Snake |

Helper files used by the lessons (not lessons themselves):
`lessons/lesson12_textutil.craw` and the package `lessons/geom/` (lesson 12).
`lessons/lesson19_forms.crawform` is the form of lesson 19.

## What is where

```text
lessons/     the 20 numbered lessons (start here), plus the helpers lesson 12 imports
             (lesson12_textutil.craw, geom/) and lesson 19's form file
solutions/   the finished version of every lesson, same names; look here when stuck
expected/    the exact output of each finished lesson
scripts/     verify.sh checks all solutions against expected/ (for tour maintainers)
tour.toml    the lesson list Final Forge reads
```

## How a lesson works

* **Run** a lesson (F9 in Final Forge): `craw repl lessons/lessonNN_topic.craw`.
  Lesson 18 is the one exception; it embeds Rust and runs with
  `craw run lessons/lesson18_rust_interop.craw` (`tour.toml` marks it with
  `run = "craw"`).
* The output is the walkthrough, then a line per check:

  ```
  [OK] exercise: shout
  [SKIPPED] exercise: palindrome       (still the TODO stub, returns None)
  [FAILED] exercise: initials - got AL but expected al
  lesson02: 6 passed, 0 failed, 2 skipped
  ```
* **Check** a lesson (Ctrl+Alt+K) is the same command: the lesson passes when
  it exits with status 0 and prints no `[FAILED]` and no `[SKIPPED]` line. A
  failing check makes the program `exit(1)`.
* Each exercise is a TODO comment with a stub that returns `None` (or a
  variable that is `None`). Replace it with your answer. The checks live in
  the lesson's `def test_exercises()`. (Craw's project model lists top-level
  `def test_*()` functions as tests.)
* `solutions/` has the finished version of every lesson, with identical
  names, so `solutions/lessonNN_topic.craw` can be compared with, or run
  instead of, the lesson. `expected/lessonNN_topic.out` is the exact stdout
  of each solution.

## Verifying the tour

`scripts/verify.sh` runs every solution (must print exactly `expected/`) and
every lesson (must run without `[FAILED]`, with its exercises `[SKIPPED]`):

```sh
CRAWLER="path/to/craw repl" CRAW=path/to/craw scripts/verify.sh [--compiled|--update]
```

`--compiled` additionally runs the portable solutions with `craw run` and
compares the output.

## Known limits (they are mentioned in the lessons that meet them)

Craw is an experimental language; the tour teaches what works today:

* no `elif`, `pass`, `int()`, `float()`, `max()`, `min()`, `sorted()`,
  `zip()`, `x += 1` on an indexed item (`xs[i] += 1`),
  `is not`, one-element tuples `(1,)` or chained comparisons;
* `1..n` (a name on the right of `..`) is the field-gather operator, not a range;
* the results of element-wise operators (`.+` ...) are arrays, not lists;
* two block-template invocations in a row are read as one call with a branch;
  assignments inside a template block do not reach the outer scope;
* the `?` operator, formulas,
  LINQ queries, `rust:` blocks and shell commands exist in compiled programs
  only; passing a generator to a generator or capturing one in a method works
  in the interpreter only, and so does calling a list method inside a template.
