# Go Tour

A hands-on tour of the Go programming language in 18 lessons, for programmers
who already know another language. Each lesson is a small program in a folder
of its own under `lessons/`: the comments of its `.go` file teach the topic,
`main` prints a walkthrough when you run it, a `_test.go` file next to it
checks the examples, and exercises (marked `TODO`) at the end let you practise.

**Written for Go 1.23 or later** (range over integers, the `min` and `max`
builtins, `slices` and `maps`, and per-iteration loop variables need it). The
tour only uses the standard library, so nothing is downloaded and no network is
needed (the HTTP lesson talks to a server on a loopback port).

## Lessons

| #  | File | Topic |
|----|------|-------|
| 01 | `lessons/lesson01_hello/lesson01_hello.go` | Hello, Go: packages, main, imports and printing |
| 02 | `lessons/lesson02_values/lesson02_values.go` | Variables, types and constants |
| 03 | `lessons/lesson03_control_flow/lesson03_control_flow.go` | Control flow: if, for, switch and range |
| 04 | `lessons/lesson04_functions/lesson04_functions.go` | Functions: multiple results, closures and defer |
| 05 | `lessons/lesson05_collections/lesson05_collections.go` | Arrays, slices and maps |
| 06 | `lessons/lesson06_strings/lesson06_strings.go` | Strings, runes and fmt |
| 07 | `lessons/lesson07_structs/lesson07_structs.go` | Structs and methods |
| 08 | `lessons/lesson08_interfaces/lesson08_interfaces.go` | Interfaces and embedding |
| 09 | `lessons/lesson09_errors/lesson09_errors.go` | Errors: wrapping, errors.Is and errors.As |
| 10 | `lessons/lesson10_pointers/lesson10_pointers.go` | Pointers |
| 11 | `lessons/lesson11_goroutines/lesson11_goroutines.go` | Goroutines, channels and select |
| 12 | `lessons/lesson12_sync_context/lesson12_sync_context.go` | sync, atomic and context |
| 13 | `lessons/lesson13_generics/lesson13_generics.go` | Generics: type parameters and constraints |
| 14 | `lessons/lesson14_testing/lesson14_testing.go` | Testing: go test, tables, examples and benchmarks |
| 15 | `lessons/lesson15_packages/lesson15_packages.go` | Modules and packages |
| 16 | `lessons/lesson16_files_json/lesson16_files_json.go` | Files and JSON: io, bufio and encoding/json |
| 17 | `lessons/lesson17_http/lesson17_http.go` | An HTTP mini-server with net/http and httptest |
| 18 | `lessons/lesson18_capstone/lesson18_capstone.go` | Capstone: a concurrent word-frequency service |

`lessons/lesson15_packages/` also holds two helper packages (`geometry` and
`internal/ids`): that lesson is about modules and packages.

## What is where

```text
lessons/     one folder (a Go package) per lesson, with its tests beside it (start here);
             Go needs a package per folder, so each lesson has its own
_solutions/  the finished version of every lesson; look here when stuck
expected/    the output of each finished program
internal/    the shared test helper tour.Exercise
go.mod       the module (gotour)
tour.toml    the lesson list Final Forge reads
```

## How a lesson works

* **Run** a lesson (F9 in Final Forge): `go build -o bin/<lesson> ./lessons/<lesson>`
  and then the program. From a terminal: `go run ./lessons/lesson01_hello`.
* **Check** a lesson (Ctrl+Alt+K): `go test -count=1 ./lessons/<lesson>/... -args -tryexercises`.
  The lesson passes when every test passes, the exercises' included.
* Each exercise is a function with a `TODO` comment and a placeholder body
  (it returns a zero value). Replace the body with your answer. Its test calls
  `tour.Exercise(t)` first (see `internal/tour`): a plain `go test` skips the
  exercise tests, so a fresh tour builds and tests green, and Check Lesson
  switches them on with the `-tryexercises` flag.
* `go test ./...` runs the examples' tests of every lesson at once; add
  `-args -tryexercises` to run the exercises as well.
* The walkthrough of a lesson ends with a section `== exercises ==` that prints
  what your exercises return, so F9 shows your progress.

## Solutions

`_solutions/lessonNN_topic/lessonNN_topic.go` holds the finished version of
every lesson (copy it over the lesson file to see the checks pass), and
`expected/lessonNN_topic.out` the output of the finished program. Go ignores
folders that start with an underscore, so they never get in the way of
`go build ./...`. Try the exercises first.

## Tips

* `gofmt` (Format Document in the editor) settles all layout questions.
* `go vet ./...` finds suspicious code; `go test` runs the important checks.
* gopls, the language server, gives completion with auto-import, hover,
  go to definition and rename: use them to read the standard library, too.
