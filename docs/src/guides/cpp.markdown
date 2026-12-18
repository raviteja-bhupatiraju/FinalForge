# C and C++

Final Forge edits, builds, runs and debugs C and C++ projects with the
language server people use for them, **clangd**: completion with
documentation, hover, go to definition, references, rename, signature help,
inlay hints (parameter names, deduced types), semantic highlighting, call and
type hierarchy, clang-tidy diagnostics with quick fixes, the include cleaner
(unused and missing `#include`), and formatting by `.clang-format`. The
newest standards are the default: **C23** and **C++23**.

## What you need

| Tool | What it is for | How it is found |
| --- | --- | --- |
| `clangd` 17 or newer | IntelliSense | the path set in *Tools > Options > Languages*, then the `PATH` (also `clangd-19`), `C:\Program Files\LLVM\bin`, Visual Studio's `VC\Tools\Llvm`, MSYS2, scoop, Homebrew and Xcode, `/usr/lib/llvm-*/bin`, `~/tools/clangd`, `%LOCALAPPDATA%\clangd` |
| a compiler | builds without CMake, header paths | `clang++`, `g++` or `c++` (also `$CXX`), the same folders |
| `cmake`, `ninja` | CMake projects | the `PATH`, `C:\Program Files\CMake\bin`, Visual Studio's CMake |
| `lldb-dap`, CodeLLDB or `gdb` | debugging | *Tools > Options > Debugger* |

A clangd older than 17 is used (down to 14) but reported once: C++23, C23 and
the include cleaner need 17 or newer. *Tools > Set Up Languages* (or the
**Install** button on the Languages page, or *Tools > C++ > Install or
Update clangd*) shows the exact commands and installs clangd **in your
account**, never with `sudo`: on Linux it unpacks the release of
[clangd/clangd](https://github.com/clangd/clangd/releases) into
`~/tools/clangd`; on Windows into `%LOCALAPPDATA%\clangd`; on macOS it runs
`brew install llvm`. A compiler comes from your package manager (the
commands are shown, not run):

```text
Windows   winget install BrechtSanders.WinLibs.POSIX.UCRT        (GCC)
          winget install LLVM.LLVM                                (clang, clangd; needs administrator rights)
          winget install Kitware.CMake
macOS     xcode-select --install       brew install cmake llvm
Debian    sudo apt install build-essential cmake gdb clangd
Fedora    sudo dnf install gcc-c++ cmake gdb clang-tools-extra
Arch      sudo pacman -S base-devel cmake gdb clang
```

## Projects

A folder is a C/C++ project when it holds a `CMakeLists.txt`, `meson.build`,
`Makefile`, `compile_commands.json`, `compile_flags.txt`, a `.sln` or
`.vcxproj`, or simply C/C++ sources. *File > New Items* has these templates,
Application, Button and Event Demo, Console Application and Library being the starting points every
language has:

- **C++: Application**: an empty main form, `Form1`, through CCL's C API (see
  [Forms through CCL's C API](#forms-through-ccls-c-api)).
- **C++: Button and Event Demo**: that form with `Button1` and `Label1` and the
  click handler in `src/unit1.cpp`.
- **C++: CCL Direct (no Rust)**: a small script-like sample: `main.cpp` builds a window with a button and a label
  through the C API (see [CCL Direct](#ccl-direct-no-rust)).
- **C++: Console Application**: CMake, `src/main.cpp` using deducing this and
  `std::print`, `.clangd`, `.clang-format`, `.gitignore`.
- **C++: Library**: a library with a public header, a
  CTest test, `.clangd` and `.clang-format`.
- **C: Console Application (C23)**: CMake, `src/main.c` with `constexpr`, `nullptr`,
  `typeof` and `[[nodiscard]]`.

`.c` files are C, `.cc .cpp .cxx .c++ .cppm .ixx` and the headers `.hpp .hh
.hxx .ipp .inl .tpp` are C++, `.cu` and `.cuh` are CUDA. A `.h` file is C
when the C files beside it say so (or the project is `LANGUAGES C`), else
C++, which is clangd's own default.

### Forms through CCL's C API

The two form templates are CMake projects that load a form designed in Final
Forge with the C API (`ccl.h`, `ccl_classes.h`): `src/unit1.rfm` is the form,
`src/unit1.cpp` registers the classes the form uses (`ccl_register_Button`...),
binds the handlers by the names the `.rfm` uses (`ccl_register_method`), loads
the form and finds its components (`ccl_find`); `src/main.cpp` makes the
application (`ccl_app_new`) and runs it (`ccl_run`). CMake links the prebuilt
CCL static library (`libccl.a`, `ccl.lib`), the one Go, Nim and Zig projects link too: before
each build Final Forge builds it once for this CCL (cached under
`~/.cache/final-forge/ccl-runtime/` on Linux, `%LOCALAPPDATA%\FinalForge\ccl-runtime\`
on Windows, next to the other languages' runtime) and writes `ccl-runtime.cmake` in the
project with `CCL_INCLUDE_DIR`, `CCL_LIB` and `CCL_NATIVE_LIBS`. To build without
Final Forge pass those three to `cmake -B build` (the project's README has the line).
The designer edits the `.rfm`; the C++ side is written by hand (no stubs are
generated for C++).

No Rust and no cargo is involved in a C++ form project: the program is plain C++ that links the library CCL
ships prebuilt.

### CCL Direct (no Rust)

**C++: CCL Direct (no Rust)** has no form file at all. The precompiled CCL library comes into the project's
`lib/` folder with `ccl.h` and `ccl_classes.h`, and `main.cpp` creates the application, a form, a `Button` and a
`Label` with the C API; the click counter and an `OnCreate` that sets a property are already written. `build.cmd`
uses the MSVC, `clang++` or `g++` it finds, or CMake, and F9 builds it like the other C++ projects. Use it to
see the C API without a designer; use **C++: Application** to design forms.

### How clangd learns the flags

clangd needs the compiler flags of every file. In order:

1. **`compile_commands.json`**: the project's own, or the newest one in
   `build/`, `builddir/` (Meson), `out/build/*`, `cmake-build-*`. CMake
   projects are configured when their first C/C++ file opens (and by
   *Tools > C++ > CMake: Configure*) with
   `cmake -S . -B build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON`; clangd restarts
   and reads `build/compile_commands.json` (the generated `.clangd` points
   at it). For Make projects *Tools > C++ > Make: Generate
   compile_commands.json* runs `bear -- make` (or `compiledb make`).
2. **`compile_flags.txt`**, which you write.
3. A generated **`.clangd`** with `-std=c23` for C and `-std=c++23` for C++
   files, `-Wall -Wextra`, the project's include folders and defines.
   Final Forge writes it for projects without a database, and only when the
   file is its own (the first line says so); your own `.clangd` is never
   touched.

The `.clangd` also turns on the include cleaner, inlay hints, completion
from all scopes and a set of clang-tidy checks (`bugprone-*`,
`performance-*`, `modernize-use-nullptr`, ...) when the project has no
`.clang-tidy` of its own. clang-tidy findings are warnings in Problems, with
**Alt+Enter** / **Ctrl+1** quick fixes.

## Standards

*Project > C/C++ Project Settings* chooses the standard of one project: C99,
C11, C17, C23 or the GNU dialects (`gnu23`), and C++14, 17, 20, 23, 26
(`c++2c`) or `gnu++23`. It also sets the compiler, extra flags, include
folders (`include;third_party`), defines (`DEBUG;VERSION=2`) and an
AddressSanitizer/UBSan switch. The settings are saved in
`.rust-studio/cpp.json`. *Tools > Options > C/C++* sets the defaults for
new projects and projects that did not choose (C23 and C++23).

The standard follows the compiler: GCC 13 gets `-std=c2x`, GCC 11 gets
`-std=c++2b`, and a compiler that lacks a standard gets the newest it has.
A CMake or Meson project keeps the standard of its own files
(`CMAKE_CXX_STANDARD`) unless one was chosen in the dialog, which then goes
to CMake as `-DCMAKE_CXX_STANDARD=...` at the next configure.

## Build, run, debug, test

- **F9 / Ctrl+F9** builds (CMake: configure with the database, then
  `cmake --build build --config Debug`; Meson: `meson setup` and `meson
  compile`; Make: `make -j`; a plain folder: the compiler compiles every
  source into `build/<folder>`) and runs the program. gcc, clang and MSVC
  messages (`file:line:col: error:`, `file(line,col): error C2065:`, CMake's
  `CMake Error at CMakeLists.txt:12`, linker errors) are rows of Messages and
  Problems; click one to open the place.
- **Debug** uses lldb-dap, CodeLLDB or gdb, with breakpoints, locals,
  watches, the call stack and values in the editor.
- *Tools > C++ > CTest: Run Tests* runs `ctest --output-on-failure` in the
  build folder; *CMake: Clean* cleans it.

## Editing

| Key | Command |
| --- | --- |
| **Alt+O** | Switch Header/Source (clangd; F4 is Run to Cursor) |
| **Shift+Ctrl+F** | Format Document (`.clang-format`; *Tools > C++ > Create .clang-format* writes one) |
| **Shift+Alt+R** | Rename Symbol across files |
| **Ctrl+Click** | Go to definition |
| **Ctrl+J** | Snippets: `main`, `for`, `forr`, `class`, `struct`, `namespace`, `inc`, `once`, `guard`, `ifdef`, `switch`, `tmpl`, `uptr`, `lam` |

Code in an inactive `#if` branch is dimmed by clangd's semantic tokens.
Background indexing progress shows in the status bar.

## Tools > Options > C/C++

The default standards; clang-tidy on or off; background index; precompiled
headers in memory; header insertion (`iwyu` or never); completion style
(detailed or bundled); log level; jobs (`-j`, default three quarters of the
cores); query drivers (the compilers clangd may ask for their include
folders, default the usual GCC and Clang folders); extra clangd arguments;
the format style used without a `.clang-format`; configure CMake projects
when they open. Changes restart clangd.
