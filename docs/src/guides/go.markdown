# Go

Final Forge treats Go as a language of its own, next to Rust, Nim, Zig,
Python and Craw: it builds and runs Go modules, edits them with `gopls`,
debugs them with Delve, runs their tests in the Test Explorer, and comes with
a tour of 18 lessons.

## What you need

Go itself, from [go.dev/dl](https://go.dev/dl) (or your package manager, or
a user-space install such as an unpacked archive in your home folder). The
tour is written for Go 1.23 or later. Nothing else is required to build and
run programs; the other tools are optional:

| Tool | What it is for | How it is found |
| --- | --- | --- |
| `go` | build, run, test, `go mod` | the path set in *Tools > Options > Languages*, then `GOROOT`, the `PATH` and the usual install folders (`/usr/local/go/bin`, `C:\Program Files\Go\bin`, scoop, Homebrew, `~/sdk/go*/bin`) |
| `gopls` | the language server | beside `go`, in `GOBIN`, in `GOPATH/bin` and in `~/go/bin` |
| `dlv` (Delve) | the debugger | the same folders |
| `goimports`, `staticcheck` and other tools made by `go install` | used when you have them | the same folders |

Install the tools with `go install`, for example:

```text
go install golang.org/x/tools/gopls@latest
go install github.com/go-delve/delve/cmd/dlv@latest
```

*Help > Check Environment* shows what was found; *Tools > Set Up Languages*
lists Go's tools and installs the ticked ones after showing the commands.
When Go is missing, the first `.go` file you open says how to get it (once per
session).

## Projects, modules and workspaces

A Go project is a folder with a `go.mod` (a *module*) or a `go.work` (a
*workspace* of several modules). A loose `.go` file also builds on its own.
*File > New Items* has these Go templates:

The common starting points come first, as in every language
([Templates and samples](templates-samples.markdown#the-same-starting-points-in-every-language)):

- **Go: Application**: an empty main form designed in Final Forge, see
  [CCL from Go](#ccl-from-go) below.
- **Go: Button and Event Demo**: that form with `Button1` and `Label1` and the
  click handler written in `unit1.go`.
- **Go: Console Application**: a module with a `main` package (the `flag`
  package for its arguments), a test and a run configuration.
- **Go: Library**: a package other modules import, with a documented
  function, a table-driven test and an example.
- **Go: Unit Test Project**: subtests, an example, a benchmark and a fuzz test.

Then Go's own:

- **Go: HTTP Server**: a `net/http` server (standard library only) with a
  JSON endpoint, graceful shutdown and an `httptest` test.
- **Go: Command-Line Tool**: the `flag` package, a sub-command, exit codes.

The files `go.mod`, `go.sum` and `go.work` open with highlighting, and gopls
checks them. Typical module commands, run in the terminal or as tasks:

```text
go mod init example.com/hello     make a module
go get example.com/pkg@v1.4.0     add or change a dependency
go mod tidy                       add what the code imports, drop the rest
go work init ./app ./lib          develop several modules together
```

With a `go.work`, the IDE, gopls and the go command see the listed modules
as one workspace, so a change in `lib` is seen by `app` without a `replace`
line.

## Building and running

- **F9** builds the program (`go build -o <output>/<name> <main package>`;
  the output goes to `bin/` of the project unless the settings say otherwise)
  and runs it. **Ctrl+F9** builds only. A debug build uses
  `-gcflags=all=-N -l` and goes to `bin/debug/`.
- Compiler messages (`./main.go:7:2: undefined: x`) go to **Messages** and
  **Problems**; a double-click opens the place. `go vet` findings are read the
  same way. A panic of the running program is read from its error output, with
  a note for each frame of the trace.
- Release builds add `-ldflags "-s -w"` and whatever you put in the
  settings.
- Run configurations take arguments, an environment, a working folder and
  build tags (see [Run configurations](run-configurations.markdown)).

## Tests and coverage

`func TestXxx`, `BenchmarkXxx`, `FuzzXxx` and `ExampleXxx` in `*_test.go`
files appear in the **Test Explorer** (**Test > Test Explorer**), found by
scanning the files and run with `go test -json`: packages, tests and subtests
(a subtest shows below its test once it has run), with the output of a
failing test. A package that does not compile fails all of its tests with the
compiler's first message. **Debug Test** builds the package's test binary
with `-gcflags=all=-N -l` and runs just that test under Delve.

Coverage comes from `go test -coverprofile`; see
[Code coverage](coverage.markdown) for how the IDE shows it. From a terminal:

```text
go test -cover ./...
go test -coverprofile=c.out ./... && go tool cover -html=c.out
go test -race ./...
```

`-race` and `-count=1` can be made permanent in the settings (*Extra
arguments for go test*).

## Editing with gopls

gopls provides completion (with automatic imports, including packages you
have not imported yet), hover, signature help, go to definition and type
definition, find references and implementations, rename, document and
workspace symbols, call hierarchy, folding, inlay hints, semantic tokens,
code lenses, formatting (gofmt, or gofumpt when switched on) and code actions
such as **organize imports** and filling a struct (whatever gopls offers
appears in the quick-fix menu). Diagnostics from the compiler and from gopls's analyzers show as squiggles
and in Problems; `staticcheck` analyses can be turned on in the settings.

If gopls is missing, the editor still highlights and the build still works;
the status bar says what to install.

## Debugging with Delve

**Debug > Start Debugging** (F5) builds with optimization and inlining off and
starts Delve's DAP server (`dlv dap`) on a local port. Breakpoints
(conditional, with hit counts, or log points), stepping, the call stack,
variables, watches and evaluate work as for the other languages (see
[Debugging](debugging.markdown)), with Go's own twist: **goroutines are shown
as threads**, the Threads pane lists them (Go's system goroutines hidden) and
selecting one shows its stack. Break on panic stops at an unrecovered panic
or a fatal runtime error (Delve's `unrecovered-panic` and `runtime-fatal-throw`
filters), and attaching to a running process by its id is supported.

## The Go menu

**Tools > Go** has the module commands (Mod Tidy, Mod Download, Mod Vendor,
Mod Verify), Vet Packages and Generate (their output goes to Messages, vet's
findings are warnings in Problems), Organize Imports (`gopls imports -w` on the
active file), Environment (`go env`), Install or Update Tools (`go install` of
gopls, dlv, goimports and staticcheck, then gopls restarts) and Profile (opens a
`.pprof` file in `go tool pprof`'s browser view). F9 on a `.go` file outside a
module runs it with `go run`. Format on save is on for Go (Edit > Format on Save
turns it off per language). **F1** on a name opens its pkg.go.dev page (the
import of the file says which package), Shift+F1 opens the standard library.

## Settings: Tools > Options > Go

The paths of `go` and gopls are on the Languages page and Delve's is on the
Debugger page; everything else is on the **Go** page of Tools > Options.

| Setting | Meaning |
| --- | --- |
| Path to `go` | empty finds it as described above |
| `GOROOT`, `GOPATH` | override the environment for every go command the IDE starts |
| `GOFLAGS`, `GOPROXY`, `GOPRIVATE`, `GOTOOLCHAIN` | passed as environment variables to `go` and gopls |
| `CGO_ENABLED` | empty lets Go decide; `0` or `1` forces it |
| `CC` | the C compiler cgo uses (`gcc`, `clang`, `zig cc`, a MinGW path) |
| Build tags | comma separated (`integration,sqlite`); a run configuration can add more |
| Linker flags | `-ldflags` for release builds, added to `-s -w` |
| Output folder | where `go build -o` writes, relative to the project (default `bin`) |
| Extra arguments | for `go build` (`-race`, `-trimpath`) and for `go test` (`-race -count=1`) |
| gopls options | staticcheck analyses, gofumpt formatting, completion of unimported packages |

They apply to every go command the IDE starts (build, run, test, debug, the
tour) and to gopls, and are saved with your settings. The IDE also puts
`go`'s folder and the `go install` folder at the front of the `PATH` of those
commands, so `go generate` finds its tools.

## The Go tour

*Help > Language Tours > Open a Language Tour...* and choose Go: 18 lessons
through packages and printing, variables, types and constants, control flow,
functions with closures and defer, slices and maps, strings and runes,
structs and methods, interfaces and embedding, errors (wrapping,
`errors.Is` and `errors.As`), pointers, goroutines, channels and select, sync
and context, generics, testing, modules and packages, files and JSON, an HTTP
server tested with `httptest`, and a capstone that combines them.

The tour is one Go module (`go.mod` at its root). **A lesson is a package in a
folder of its own**: `lessons/lesson05_collections/` holds
`lesson05_collections.go` (the explanation in comments, a walkthrough that
`main` prints, and the exercises) and `lesson05_collections_test.go` (the
tests). The lessons use only the standard library, so no network is needed.

| You do | The IDE runs |
| --- | --- |
| **F9** on a lesson | `go build -o bin/<lesson> ./lessons/<lesson>`, then the program |
| **Check Lesson** (<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>K</kbd>) | `go test -count=1 ./lessons/<lesson>/... -args -tryexercises` |

Each exercise is a function with a `TODO` comment and a placeholder body that
returns a zero value. Its test starts with `tour.Exercise(t)` (the little
package `internal/tour`), which skips the test unless the `-tryexercises`
flag is given. So a fresh tour builds and a plain `go test ./...` passes,
while Check Lesson switches the exercises on: unsolved ones fail, and the
lesson is marked done when every test passes. Failures show in **Messages**
with their file and line.

Finished versions are in `_solutions/` (Go ignores folders that begin with an
underscore) and the output of each finished lesson in `expected/`. Try the
exercises first. See
[Learning a language with the tours](language-tours.markdown) for the common
workflow.

## CCL from Go

> Go forms were checked under Wine (the hello form and a generated form project, built with MinGW gcc and with
> `zig cc`) and on Linux; a real Windows machine has not been tried yet.

A Go form project is one `package main` folder. It uses CCL, the component
library, through its C interface and **cgo**, as the Nim and Zig form
projects use the same interface:

- `unit1.rfm` is the form you design in the visual designer.
- `unit1_form.go` is generated: a `Form1` type with a typed field for each
  component, and `RegisterForm1` / `CreateForm1`, which embed the `.rfm`.
- `unit1.go` is yours: a `Form1Handlers` type with a method per event handler.
  Double-clicking an event in the Object Inspector adds a method. Handlers
  are found by name when the form loads, so `OnClick = Button1Click` runs
  `(*Form1Handlers).Button1Click`.
- `go.mod` requires the `ccl` Go binding and points it at the CCL that Final
  Forge runs with.

A build first builds the CCL runtime as a static library (shared with Nim and
Zig), then runs `go build` with `CGO_ENABLED=1` and the include and library
paths set. This needs a **C compiler** (gcc, clang, or on Windows MinGW-w64 or
`zig cc`); the build says what to install when none is found.

### Go forms on Windows

cgo cannot use Visual Studio's compiler (`cl.exe`): it needs a GCC-style one.
Final Forge looks for, in this order, the `CC` setting or variable, a MinGW-w64
`gcc` on the `PATH`, then in the usual places (the MinGW that comes with Nim,
`<nim>\dist\mingw64\bin`; w64devkit; MSYS2's `ucrt64` and `mingw64`; scoop;
WinLibs), a MinGW `clang` (llvm-mingw), and last `zig cc`. If there is none the
build stops and says what to install: w64devkit (unzip it, nothing to run),
MSYS2 (`pacman -S mingw-w64-ucrt-x86_64-gcc`), WinLibs
(`winget install BrechtSanders.WinLibs.POSIX.UCRT`) or `scoop install mingw`.
It also says so when only `cl.exe` is present.

Final Forge builds CCL with the MSVC toolchain, whose static library the MinGW
linker cannot read (it fails with `cannot find /defaultlib:msvcrt`). Go
programs therefore use CCL **as a DLL**: the runtime build also produces
`ccl.dll` (kept alone in a folder of the runtime cache, `lib\dll`), the
build passes `CGO_LDFLAGS=-L<that folder>` (the binding names `-lccl`
once itself, so the library is on the link line once, not once for each cgo
package) and copies `ccl.dll` next to the program. Keep the DLL with the
program when you move it; Windows finds it in the program's folder. The system
libraries of the static library are not needed. The same DLL links with
`zig cc`, so both compilers work.

## Troubleshooting

- **"go not found".** Install Go and restart the IDE, or set the path in
  *Tools > Options > Languages*. *Help > Check Environment* shows the
  folders that were searched.
- **No completion or hover.** gopls is missing or still loading the module.
  Install it with `go install golang.org/x/tools/gopls@latest`; the first
  load of a big module can take a while.
- **"go: downloading ..." hangs or fails.** Dependencies come from
  `GOPROXY`; behind a firewall set it in the settings (`GOPROXY` and
  `GOPRIVATE`). The tour needs no downloads.
- **"cgo: C compiler not found".** Set `CC` in the settings or install a
  compiler, or turn cgo off with `CGO_ENABLED=0` if the program does not
  need it.
- **"go.mod requires go >= 1.xx".** Your Go is older than the module asks
  for. With `GOTOOLCHAIN=auto` Go downloads the right toolchain itself; with
  `local` it stops.
- **The debugger cannot start.** Install Delve (`dlv`); a program built
  without `-N -l` hides variables, so debug from Start Debugging rather than
  from a release build.
- **A test is not listed in the Test Explorer.** The file must end in
  `_test.go` and the function be named `TestXxx` with a capital letter after
  the word `Test`.
- **A tour lesson does not build after you edited it.** The compiler's
  message is in Problems; the lesson's folder must keep exactly one
  `package main`, and an unused variable or import is an error in Go.
