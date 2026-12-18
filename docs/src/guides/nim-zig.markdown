# Nim and Zig

Final Forge designs, builds, runs, tests and debugs Nim and Zig programs
the way it does Rust ones. A form you design is the same `.rfm` file in
every language; what differs is the unit the IDE keeps beside it and how
the program reaches CCL: Nim and Zig programs link CCL statically through
its C ABI (`ccl-capi`), built once per project as its *CCL runtime*.

## Starting a project

**File > New Items...** (<kbd>Shift</kbd>+<kbd>Ctrl</kbd>+<kbd>N</kbd>), or
the Start page, has for each language:

| Template | What you get |
|---|---|
| **Nim: Application** / **Zig: Application** | a program with one empty form (`Form1`, 480 x 360, centered): the handlers in `unit1.nim` / `unit1.zig` (yours), the form's typed components in `unit1_form.nim` / `unit1_form.zig` (kept in step with the designer) |
| **Nim: Button and Event Demo** / **Zig: Button and Event Demo** | that form with `Button1` and `Label1`; the click handler is written in `unit1.nim` / `unit1.zig` |
| **Nim: Console Application** / **Zig: Console Application** | a nimble package / a `build.zig` project without forms (first argument, exit code) |
| **Nim: Library** / **Zig: Library** | a nimble package / a `build.zig` static library with a test (`nimble test`, `zig build test`). F9 only compiles a Nim library (`nimble c --compileOnly`), since it has no program to run |
| Python, Node.js and Lua modules | see [Polyglot programming](polyglot.markdown) |

<kbd>F9</kbd> builds and runs. The first build of a project with forms
builds its CCL runtime (a few minutes, once per CCL version and set of
component packages; later builds reuse it). The runtime is built from the
CCL that `CCL_PATH` names (see
[Where CCL comes from](building-running.markdown#where-ccl-comes-from)),
so the project's `config.nims` / `build.zig` carries no CCL folder of its
own and builds on any machine with Final Forge.

## Forms

Everything the designer does for Rust works for Nim and Zig units:
double-click an event to add its handler, rename or remove handlers, add
forms and data modules (**File > New Items**), and:

- **Inherited forms** (**File > New Items > Inherited Form**): the
  descendant's unit builds on its ancestor's. In Nim its type is `object
  of Form1`, so the ancestor's components and handlers are its own; in Zig
  its `Handlers` has an `ancestor` field holding the ancestor's handlers,
  which run unless a function of the same name in the descendant replaces
  one. The program loads the ancestor's `.rfm` and the descendant's
  (`ccl_load_form_chain`). See [Visual form inheritance](form-inheritance.markdown).
- **Frames** (**File > New Items > Frame**): a frame's unit registers it
  as a class the forms can hold, with its own handlers (`self` / `form` is
  the frame instance the event happened in). A form holding a frame types
  it: `self.Frame11.Button1` (Nim), `form.Frame11().Button1()` (Zig).
- **Component packages**: a form using a package's components gets typed
  accessors for them too (`self.Gauge1.progress`): the project's runtime
  compiles the packages in and generates their classes' bindings.

### Background work and progress

Long work goes to another thread; the form stays responsive:

```nim
proc button1Click(self: Form1; sender: Button) =
  var p = newProgress(self, proc (v: int; t: string) = self.Label1.caption = t)
  runInBackground(self, proc () {.gcsafe.} =
    for i in 1 .. 100: p.report(i, $i & "%")
  , proc () = self.Label1.caption = "Done")
```

```zig
// Progress.init(owner, ctx, handler); runInBackground(owner, ctx, work, done)
try ccl.runInBackground(form.base, &state, State.work, State.finish);
```

The handler of a `Progress` runs on the UI thread with the latest report
(at most once per message cycle). `setTaskbarProgress` shows progress on
the task bar button on Windows.

## Code, tests, debugging

| | Nim | Zig |
|---|---|---|
| Completion, go to definition, hover | nimlangserver (`nimble install nimlangserver`) | zls of the same version as Zig (Final Forge refuses another) |
| Problems | `nimble build` messages with file and line | `zig build` messages with file and line |
| Test Explorer | `unittest` `suite`/`test` blocks, `tests/t*.nim` files; `nimble test`, one test with `nim c -r file "suite::test"` | `test "name"` blocks; `zig build test`, one test with `--test-filter` |
| Debugging | `nimble build --debugger:native` (forms projects too), GDB first | `zig build` (Debug), lldb-dap or GDB |
| Shift+F1 | the standard library's page and anchor (`strutils.html#split,string,char,int`) | `ziglang.org/documentation/<version>/std/#std.mem.Allocator` |
| Dependencies | Nimble's package list, `requires` lines, tag updates | **Add by URL** (`zig fetch --save`), pinned hashes, tag updates |

Locals shows Nim variables under the names you wrote (not the mangled
`x_123` names), because the debug build uses `-g3`. For Zig, new Debug
projects build with the LLVM back end (`.use_llvm = true`), which is the
one lldb-dap, GDB and CodeLLDB read; a project made earlier can add that
line to its executable in `build.zig`.

## Nim code completion

nimlangserver (nimsuggest) completes members and names as you type: `.` after a record, string, seq or
table (including the procs Nim lets you call that way, `p.norm2`), enum values, procs of the unit, signature
help, hover, go to definition, and the errors Nim reports when you save. The list for module names is the
IDE's own, because nimsuggest has none: after `import `, `from `, `include ` and `export `, and after the
`/` of `std/`, you get the standard library's modules, your project's other `.nim` files and the installed
nimble packages. A `/` anywhere else (a division) asks for nothing.

The first seconds after opening a Nim project, nimsuggest is starting for it and ignores what you type; when it
says it is up, Final Forge sends it the open files as they are, so completion works on the text in front of you.

## If Nim cannot find a C compiler

Nim turns a program into C and has a C compiler build it; the compiler is
not part of Nim. On Windows the winget install of Nim brings none, and
`nimble install nimlangserver` (which Final Forge runs to install the
language server) stops with

```text
Error: invocation of external compiler program failed. The system cannot
find the file specified.
Additional info: Requested command not found: 'gcc.exe -c -w ...'
```

Final Forge recognizes this, in a build or in the installation of
nimlangserver. The Output pane (and the Messages pane after a build) says
that Nim has no C compiler, the status bar's language server segment reads
*nimlangserver: needs a C compiler - click to fix*, the Start page's Nim
row says *no C compiler*, and Final Forge asks once whether to install one.
To do it yourself, use any of:

- click the **nimlangserver: needs a C compiler** message in the status bar;
- choose **Tools > Install C Compiler for Nim...** (on Windows it installs
  MinGW-w64's gcc, WinLibs, with winget, puts it on the `PATH` of Final
  Forge and of the programs it starts, then builds again or installs
  nimlangserver, whichever had failed);
- or run this in a terminal and start Final Forge again:

  ```text
  winget install --id BrechtSanders.WinLibs.POSIX.UCRT --exact
  ```

  (macOS: `xcode-select --install`; Linux: `sudo apt install
  build-essential`, `sudo dnf install gcc` or `sudo pacman -S gcc`, which
  need administrator rights, so Final Forge shows the command instead of
  running it.)

A compiler Nim finds without help is enough: `gcc` on the `PATH`, Nim's
own `dist\mingw64\bin`, a WinLibs or MSYS2 install, or whatever a
`nim.cfg` chooses with `cc =`. Projects with forms on Windows build with
Visual Studio's compiler (see below) and do not need gcc; nimble packages
and console programs do.

## Windows

Nim programs with forms use the MSVC toolchain on Windows (CCL's
library is built with Rust's MSVC target); Zig programs link CCL's DLL. Install:

| What | winget | scoop |
|---|---|---|
| Rust (MSVC) | `winget install Rustlang.Rustup` | `scoop install rustup-msvc` |
| Visual Studio Build Tools with **Desktop development with C++** | `winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"` | (use winget) |
| Nim | `winget install -e --id nim.nim` (or `NimLang.ChooseNim`, then `choosenim stable`) | `scoop install nim` |
| nimlangserver | `nimble install nimlangserver` | `nimble install nimlangserver` |
| Zig | `winget install zig.zig` | `scoop install zig` |
| zls (Zig's version) | download the matching release from github.com/zigtools/zls | `scoop install zls` |
| A debugger | `winget install LLVM.LLVM` (lldb-dap), or CodeLLDB in VS Code | `scoop install llvm` |

Notes:

- **Nim** compiles a forms project with `--cc:vcc` and `/MD` (Final
  Forge's lines in `config.nims`); Nim's `vccexe` finds Visual Studio by
  itself, so no Developer Command Prompt is needed. Console programs use
  whatever C compiler Nim is set up with (MinGW by default).
- **Zig** builds a forms project for MinGW's ABI (`build.zig` asks for
  `.abi = .gnu`) and links `ccl.dll`, CCL's C library as a DLL,
  which is copied beside the program (`zig-out\bin`). Zig brings its own
  C library, so the Windows SDK is not needed for it. (CCL's static
  library is built for Microsoft's C runtime, which MinGW's ABI does not
  have.)
- Projects made before this change are migrated to the MinGW build on their next build.
- **Debugging**: MSVC builds have PDB debug information, which CodeLLDB
  and lldb-dap read; Final Forge tries them before GDB on Windows. GDB
  (MSYS2) is for MinGW-built console programs.
- Paths with spaces (your user folder, `Program Files`) are fine: the
  runtime lives in `%LOCALAPPDATA%\FinalForge\ccl-runtime`, and messages
  with such paths open the right file.
- **Tools > Options > Languages** shows what was found and where; set a
  program's path there when it is not on `PATH`, or press **Install...**
  beside a missing one. Opening a Nim or Zig file without its language
  server offers it too (see
  [Setting up the languages](building-running.markdown#setting-up-the-languages)).
