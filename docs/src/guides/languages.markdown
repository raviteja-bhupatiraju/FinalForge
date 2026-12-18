# The languages

Final Forge designs forms and builds programs in several languages. Rust is
the language of the IDE and of CCL, the component library; Nim and Zig use
the same designer and link CCL through its C interface; Python, Go and Craw are
supported as projects with their tools. This chapter says what each needs,
how a project is recognized and what the IDE does with it.

| Language | A project is a folder with | Builds with | Language server | Forms |
| --- | --- | --- | --- | --- |
| Rust | `Cargo.toml` | `cargo` | rust-analyzer | yes |
| Nim | a `*.nimble` file | `nimble` / `nim` | nimlangserver | yes |
| Zig | `build.zig` | `zig build` | zls (of Zig's own version) | yes |
| Python | `pyproject.toml`, `uv.lock`, `pixi.toml` or `pixi.lock` | uv or Pixi (a loose `.py` runs with the interpreter set in Options) | basedpyright, pyright, pylsp or jedi-language-server | none of its own (Python4Rust embeds it in CCL programs) |
| Go | `go.mod` or `go.work` (a loose `.go` file also builds on its own) | `go build` | gopls | cgo-based forms of CCL (see the Go chapter) |
| Haskell | `*.cabal`, `cabal.project`, `stack.yaml` or an hpack `package.yaml` | `cabal build` / `stack build` / `ghc` | haskell-language-server | none yet (see the Haskell chapter) |
| Craw | `craw.toml` (a loose `.craw` file also runs on its own) | `craw build`, which writes Rust that `rustc` compiles; or the interpreter `craw repl` | `craw lsp` | `.crawform` files, checked by `craw lsp` but not drawn in the visual designer |

The Start page and *Help > Check Environment* show which of these tools
were found. *Tools > Set Up Languages* lists every language's build tool and
language server and installs the ticked ones (after showing the exact
commands and where they install). *Tools > Options > Languages* sets the
path of each tool by hand; an empty path means the one that is found.

## Rust

The default. A project is a Cargo project; the IDE builds with `cargo`,
completes and diagnoses with rust-analyzer, and the Run / Debug / Test
commands act on the project's binaries. If `cargo` is missing, Compile and
Run offer to install the latest stable Rust with rustup. If rust-analyzer
is missing the IDE says so (status bar, Output pane and the Start page)
and *Tools > Install rust-analyzer* installs the component; *Tools >
Update Rust Toolchain...* updates an old Rust. The tour is *Learn Rust*
(30 lessons). See [Getting started](getting-started.markdown),
[Building and running](building-running.markdown) and
[Debugging](debugging.markdown).

## Nim and Zig

Forms are designed in the same designer. For a form the IDE keeps two
files beside its `.rfm`: yours (`unit1.nim`, `unit1.zig`: the handlers)
and a generated one (`unit1_form.nim`, `unit1_form.zig`: the form's type,
a typed accessor for each component, and the registration of the CCL
classes the form uses). Double-clicking an event in the Object Inspector
adds a handler to yours. Nim needs a C compiler of its own; the IDE checks
for it and *Tools > Install C Compiler for Nim* installs one. Zig's zls
must be the same release as Zig. See [Nim and Zig](nim-zig.markdown).
The tours are *Learn Nim* (25 lessons) and *Learn Zig* (25 lessons).

## Python

Projects managed by uv or Pixi (made from the *Python* templates, built by
syncing their environment, run through their manager, tested with pytest).
No Python is bundled: the IDE uses an interpreter set in *Tools > Options >
Python*, or uv or Pixi when they are found. See
[Python with uv and Pixi](python.markdown).

## Haskell

A Haskell project is a cabal or Stack package. F9 builds it with cabal (or Stack, or `ghc` for a single file; never `runghc`) and runs the program. `haskell-language-server` gives types, completion, code lenses and refactorings; hspec and tasty tests run in the Test Explorer; ghcup installs the toolchain for your account. New Items has Haskell templates and three samples. See [Haskell](haskell.markdown).

## OCaml

An OCaml project is a dune project (a `dune-project` file). F9 runs `dune build` and the program, which `ocamlopt` compiled to native code. `ocamllsp` gives types on hover, completion, code lenses, inlay hints and refactorings such as Destruct and Construct; dune's tests run in the Test Explorer; opam installs the toolchain in your home folder. New Items has OCaml templates and samples. See [OCaml](ocaml.markdown).

## Go

A Go project is a module (`go.mod`) or a workspace (`go.work`). F9 builds
with `go build` into `bin/` and runs the program, gopls edits it, Delve
debugs it (goroutines show as threads), the Test Explorer runs `go test`, and
the settings page *Tools > Options > Go* sets `GOROOT`, `GOPATH`, `GOFLAGS`,
`GOPROXY`, cgo, build tags, linker flags and the output folder. The tour is
*Learn Go* (18 lessons). See [Go](go.markdown).

## C and C++

C and C++ projects (CMake, Meson, Make, a `compile_commands.json`, or a folder
of sources) are edited with clangd, built with the project's own tool, run and
debugged. C23 and C++23 are the default standards, set per project in *Project
> C/C++ Project Settings*. See [C and C++](cpp.markdown).

## Craw

Craw is a Python-like language that is translated to Rust. See
[Craw](craw.markdown).

## Polyglot programs

A Rust program can call Zig, Nim, C and Python through the C interface; the
*Polyglot* sample shows all of them in one program. See
[Polyglot programming](polyglot.markdown).

## Samples and tours: where to start in each language

| Language | Runnable starting points (New Items) | Tour (Help > Language Tours) |
| --- | --- | --- |
| Rust | the application, console and *Rust: Shared Library (C ABI)* templates and the *Component Gallery* sample (Start page, New Items); more in the repository's `samples` folder (`gallery`, `todo`, `python_lab`, `polyglot`) | Learn Rust |
| Nim | *Nim: Application*, *Nim: Button and Event Demo*, *Nim: Console Application*, *Nim: Library*, *Nim: Shared Library (C ABI)* | Learn Nim |
| Zig | *Zig: Application*, *Zig: Button and Event Demo*, *Zig: Console Application*, *Zig: Library*, *Zig: Shared Library (C ABI)* | Learn Zig |
| Python | *Python: Application*, *Python: Button and Event Demo*, *Python: Console Application*, *Python: Library*, the *python_lab* sample | (none yet) |
| Go | *Go: Application*, *Go: Button and Event Demo*, *Go: Console Application*, *Go: Library*, *Go: Unit Test Project*, *Go: HTTP Server*, *Go: Shared Library (C ABI)* | Learn Go |
| Craw | *Craw: Application*, *Craw: Button and Event Demo*, *Craw: Console Application*, *Craw: Library*, *Craw: Components and Forms*, *Craw: Shared Library (C ABI)*, *Craw: Python Extension (PyO3)*, *Craw: Rust Interop* | Learn Craw |
| C/C++ | *C++: Application*, *C++: Button and Event Demo*, *C++: Console Application*, *C++: Library*, *C++: Shared Library (C ABI)* | (none yet) |
| Web | *Web: Application*, *Web: Button and Event Demo*, *Web: Console Application* (Node.js), *Web: Library* | (none yet) |
| All three native | the *Polyglot* sample | |
