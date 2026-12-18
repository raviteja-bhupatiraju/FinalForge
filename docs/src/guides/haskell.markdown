# Haskell

Final Forge treats Haskell as a language of its own, next to Rust, Go, Nim and Zig:
it builds and runs cabal and Stack packages (and single files) with GHC, edits them
with `haskell-language-server`, reads GHC's messages into Problems, runs hspec and
tasty tests in the Test Explorer, and installs the whole toolchain for your account
with ghcup. Haskell is compiled: F9 builds native code with GHC and runs it. Final
Forge never uses `runghc` to run a program.

## What you need

GHC and cabal, from [ghcup](https://www.haskell.org/ghcup/), the official installer.
*Tools > Check Dependencies* (or *Tools > Haskell > Install the Haskell Toolchain*)
runs the same script ghcup's home page shows, non-interactively, into `~/.ghcup`
(Windows: `C:\ghcup`), after you agree to the exact command. It needs no
administrator rights, but GHC links with a few system libraries on Linux: the
*Libraries ghcup's GHC links with* row of Check Dependencies installs them
(`libgmp-dev`, `libffi-dev`, `libncurses-dev`, `zlib1g-dev`; the package names for
Fedora, Arch, openSUSE, Alpine and Homebrew are in the table). The download is a
few GB and takes 10 to 30 minutes.

| Tool | What it is for | How it is found |
| --- | --- | --- |
| `ghc` | the compiler | the path set in *Tools > Options > Languages*, then the `PATH`, `~/.ghcup/bin`, `~/.cabal/bin`, `~/.local/bin` (Windows: `C:\ghcup\bin`, `%APPDATA%\ghcup\bin`, `%APPDATA%\cabal\bin`, `%APPDATA%\local\bin`) |
| `cabal`, `stack` | build tools | the same folders; a folder with `stack.yaml` builds with Stack |
| `haskell-language-server-wrapper` | the language server | the same folders. The wrapper starts the HLS that fits the project's GHC |
| `hlint`, `ormolu`, `fourmolu`, `stylish-haskell`, `hoogle`, `haskell-debug-adapter` | optional | the same folders; *Tools > Set Up Languages* builds hlint, ormolu, hoogle and the debug adapter with `cabal install` |

If HLS has no build for the project's GHC, the status bar says so and the message
tells you what to do (`ghcup install hls`, or a GHC that HLS supports).

## Projects

A Haskell project is a folder with a `*.cabal` file, `cabal.project`, `stack.yaml` or an
hpack `package.yaml`. *File > New Items > Haskell* has:

- **Haskell: Application** and **Haskell: Button and Event Demo**: a program with a window,
  designed in the form designer (see [Forms](#forms)).
- **Haskell: Console Application**: a package with a library module of pure
  functions, an executable and a test suite (nothing to download).
- **Haskell: Library**: documented functions (Haddock) and a test suite.
- **Haskell: Unit Test Project** (hspec) and **Haskell: Cabal Package with tasty
  Tests**: tests with the two common frameworks (cabal downloads them the first time).
- **Samples**: complete small programs that show what is different about Haskell;
  see [Samples](#samples).

The common types come first in the list, in the same order as every language: Application,
Button and Event Demo, Console Application, Library, Unit Test Project.

## Forms

Haskell programs can have windows. The form is an `.rfm` file designed in Final Forge's
form designer, exactly as for Rust, Go, Nim, Zig and OCaml; the program talks to CCL through
its C ABI with the foreign function interface (`foreign import ccall`), and needs nothing
but `base`. *File > New Items > Haskell > Application* makes a cabal package with an empty
`Form1`; *Button and Event Demo* has a button and a label whose click handler counts.

A form is three modules in `src/`, beside `unit1.rfm`:

| File | Who writes it | What is in it |
| --- | --- | --- |
| `Unit1.hs` | you | the handlers: top-level functions named after the form's methods, `button1Click :: Form1 -> Button -> IO ()`. Double-click an event in the designer and a stub appears; renaming the method in the Object Inspector renames the function |
| `Unit1Form.hs` | Final Forge | `data Form1`, a record with the form (`thisForm`) and a typed field per component (`button1 form`, `label1 form`), `registerClasses`, `fromForm` and the text of the `.rfm` |
| `Unit1Wire.hs` | Final Forge | `create`: registers every method the form names that `Unit1` defines (by name), loads the form and returns the record. It is a module of its own because `Unit1` imports `Unit1Form` and `Unit1Wire` imports `Unit1` |

`src/Main.hs` lists the units between its `-- rust-studio:` lines (the rest is yours); the
`other-modules` of the executable between theirs in the `.cabal` file; `cabal.project`
(rewritten before each build, not for version control) names the `ccl-ffi` package.

A handler takes the form, then, if it wants them, the sender (a typed class such as `Button`,
or `Component`) and the event's arguments (`KeyArgs`, `PaintArgs`..., or the plain `Event`).
All four shapes work (`Ccl.Handles`), and the stub Final Forge writes follows the event:

```haskell
import qualified Ccl.Label as Label

button1Click :: Form1 -> Button -> IO ()
button1Click form _sender =
  Label.setCaption (label1 form) "Hello"
```

### The bindings

`ccl-bindgen classes haskell` writes a module per class from CCL's reflection (`Ccl.Button`,
`Ccl.Label`...), plus `Ccl.Args` (a type per event argument type), `Ccl.Canvas` (the canvas
of paint events) and `Ccl.Enums`. Use them qualified, as you would `Data.Map`:

* a `newtype Button` over `Component`; `Button.caption b :: IO String`, `Button.setCaption b "x"`,
  `Button.click b`; one getter and setter per property, one function per method;
* enumerations are data types (`Ccl.Enums.Align`, `AlClient`) with `Enum` and `Bounded`;
  `Label.alignment l :: IO Alignment`;
* events: `Button.onClick b (putStrLn "hi")`, `Edit.onKeyDown e (\args -> keyKey args >>= print)`;
* errors are `CclError` exceptions; an exception that escapes a handler is printed on stderr and
  never unwinds into Rust (`exitWith` in a handler ends the message loop and is rethrown by `run`).

The generated modules for CCL's classes are checked in (`bindings/haskell/Ccl`), and a test
checks that they are what the generator writes now. Only the classes a form uses are linked into
the program.

### Threads

CCL belongs to the OS thread that made the app and runs the message loop. GHC runs `main` in a
bound thread on the process's main OS thread, with or without `-threaded`, so call `withApp` and
`run` from `main` and never from `forkIO`. Every call that can run a handler (`run`, `click`, a
property set that fires `OnChange`...) is a *safe* foreign call, so the callbacks into Haskell
work. The templates build with `-threaded`: with the non-threaded runtime the whole program waits
inside `run` (other Haskell threads cannot run), with `-threaded` they run, and they reach the
interface with `Ccl.post sender action` (or `runBackground`, which forks a thread and runs a
continuation in the interface thread). Handlers have no state of their own: keep it in an `IORef`
(see the Elm-style samples) or in the controls.

### How it is linked

Final Forge builds CCL's C library once per CCL version (`cargo`, cached under
`~/.cache/final-forge/ccl-runtime/`, as for Nim, Zig and OCaml) and writes the `ccl-ffi` cabal
package there (`Ccl.hs`, the generated modules, a cabal file and a folder with the static library
alone). The program links it **statically at link time** (`extra-libraries: ccl`), not with
`dlopen`: GHC checks every foreign import, only the registered classes end up in the program,
the executable is self-contained, and `base` has no portable `dlopen` anyway. The first build
compiles about ninety small modules (a few seconds at `-O0`). On Linux the machine needs GTK 3
at run time as for every CCL program; a machine whose `libgmp-dev` is missing needs it for GHC itself
(Check Dependencies).

Not supported in forms: inherited forms and frames (the generated record sees a frame as a plain component).

## Building and running

F9 runs `cabal build exe:<name>` (`stack build` for Stack projects), copies the
program to `bin/` and starts it. A lone `.hs` file outside a package is compiled
with `ghc` into `.forge/ghc/` and run. *Tools > Haskell* has Build All, Run
Tests, Run Benchmarks, `cabal update`, GHCi (`cabal repl` in a terminal) and the rest.
GHC's messages (`src/Main.hs:7:5: error: [GHC-88464]` and the explanation below
it) become Messages and Problems rows that jump to the place; the full text with
the code excerpt is the row's detail. Warnings keep their flag (`-Wunused-imports`).
In Messages every row of a Haskell build is labeled `ghc`, also cabal's own
lines: `[ghc Error] Shapes.hs(64,10): Couldn't match type ...` and `[ghc Error]
[Cabal-7125]` for the package that failed.

The first build on a machine without the Hackage index may warn: *The package
list for 'hackage.haskell.org' does not exist. Run 'cabal update' to download
it.* A project that needs only `base` and CCL's bindings builds anyway. For
packages from Hackage, run **Haskell: Update the Package List (cabal update)** once (*Tools > Haskell*). Final Forge
does not download the index by itself.

## The language server

HLS gives completion with documentation and automatic imports, types on hover
(with Haddock), signature help, go to definition, type definition, implementation
and references, document and workspace symbols, highlights, rename (across
modules), call hierarchy, folding and selection ranges, inlay hints, semantic
tokens, formatting (ormolu, fourmolu or stylish-haskell: *Tools > Options >
Haskell*), and code actions: add missing imports and pragmas, fill typed holes,
add a type signature, apply an hlint hint, explicit record fields, add missing
class methods and organize imports.

**Code lenses** appear above the code. HLS' type signature lens ("add the
signature") and the *evaluate* lens do the work when clicked: write a Haddock
example such as

```haskell
-- >>> safeDiv 10 2
```

and click *Evaluate* to have HLS write the answer below it. `.cabal` files get
diagnostics and completion too (HLS' cabal plugin). Changes to the `.cabal` file
and `hie.yaml` make HLS reload the project. The status bar panel shows HLS'
progress (Setting up, Indexing, Typechecking). *Tools > Haskell > Show HLS Log*
opens the server's log, and *Restart Language Server* starts it again.

## Tests

The Test Explorer runs `cabal test --test-show-details=direct` and reads hspec's
and tasty's trees (and the `name: OK` lines the templates print). Selected tests run
with hspec's `--match` or tasty's `-p`. Tests are found in the sources by their calls:
`describe`/`it`/`prop` and `testGroup`/`testCase`/`testProperty`.

## Debugging

GHC's native code can only be debugged with gdb at the machine level, which says
little about Haskell. Debugging with variables and breakpoints at the source level
uses GHCi, which is interpreted: install `haskell-debug-adapter`
(*Tools > Set Up Languages*) and use `cabal repl`. Final Forge does not start
the Haskell debug adapter yet: debugging is limited today.

## Samples

*File > New Items > Haskell > Samples* lists complete cabal projects. They ship in the
program (nothing extra to install) and live in the repository under
`samples/haskell/<name>/`: each has a `README.md` and a one-line pitch in
`sample.toml`.

| Sample | What it shows |
| --- | --- |
| Hello Functional | algebraic data types, pattern matching, type classes, `Maybe`, folds |
| Expression Evaluator | parser combinators built from `Functor`/`Applicative`/`Monad`/`Alternative`, an expression tree, errors as values |
| Pure State | a State monad written by hand, a stack machine, pure random numbers |
| JSON Pretty Printer | one algebraic data type for JSON, pattern matching for printing and querying, a hand-written parser |
| Type Class Zoo | your own `Functor`/`Foldable`/`Traversable`/`Monoid` instances, a `Shape` class with a mixed list, deriving |
| Order Validation | `Maybe` lookups, `Either` pipelines in do-notation, an `Applicative` that collects every error |
| Lazy Lists | infinite lists (primes, Fibonacci, Hamming, Pascal), knot-tying (`repMin`, a self-referencing spreadsheet) |
| Reader and Writer from Scratch | the Reader and Writer monads written by hand, with `local`, `tell` and `Sum` |
| Word Frequency | text processing with `Data.Map`: counting, ranking, bigrams, anagram families, a histogram |
| Dynamic Programming with Lazy Arrays | memoization by self-referencing arrays: edit distance, LCS, knapsack, coin change |
| Game of Life | Conway's rules as one pure function on a `Set`, gliders, the R-pentomino, Gosper's gun |
| Sudoku Solver | backtracking as the list monad, most-constrained-cell-first, lazy search for all solutions |
| Tiny Language, Two Parsers | one grammar parsed by hand and with megaparsec, plus an interpreter |
| Typed Expressions (GADTs) | a GADT evaluator that cannot fail, a checker from untyped trees to typed ones (`:~:`, `Refl`) |
| Sized Vectors | `DataKinds`, GADTs and a type family: `head` of an empty vector is a compile error |
| Transformer Stack Interpreter | one interpreter against `mtl` classes, run on three `ReaderT`/`StateT`/`ExceptT`/`Writer` stacks |
| Free Monad Shop | programs as data with a free monad, interpreted purely, in IO and as a dry run |
| Lenses by Hand | van Laarhoven lenses and traversals in 100 lines, composed with `(.)`, plus a small prism |
| Tiny Type Checker | Hindley-Milner inference: unification, occurs check, let-polymorphism, with parser and evaluator |
| QuickCheck Lab | properties, generators, shrinking, and a model test that catches a planted bug |
| STM: Bank and Philosophers | transactions with `retry` and `orElse`, deadlock-free dining philosophers, `-threaded` |
| Parallel Strategies | `parMap`/`parListChunk` and `async`: the same answer on all cores |
| Records and JSON (aeson) | derived and hand-written `FromJSON`/`ToJSON`, defaults, errors that name the field |
| Command-Line Tool (optparse) | subcommands, options, validation and `--help` as an `Applicative`; a pure parser tested on argument lists |

The samples that use packages beyond GHC's own (megaparsec, aeson, optparse-applicative, QuickCheck,
tasty, hspec, stm, async, parallel) download them with cabal the first time they are built;
each README and pitch says so. Each sample's README has *Run it*, *How to read it* and
*Try this* (exercises) sections, and every one has a test suite for the Test Explorer.

Three samples have a window. Two are written in functional style, an *Elm-style* loop (immutable model,
update function, view) driving CCL controls: **Form Counter** (messages, undo from a history) and
**Form To-Do List** (a `ListBox` as a cache of the view). Their pure parts are libraries with tests
that need no window; the form is the one impure part, with state in a single `IORef` and
the README says so plainly. The third, **Control Gallery**, shows every kind of CCL control on one form, page
by page, with its handlers in `Unit1.hs` and pure helpers tested without a window. Form samples need Rust once: the
CCL C library is built the first time (see [How it is linked](#how-it-is-linked)).

To add a sample, see `crates/final-forge/src/lang/haskell_samples.rs`: one entry in `SAMPLES`.

## What is not here

- Forms of inherited forms and frames, and a typed record for components of component packages
  beyond the generic `Component`, are not done.
- Source-level debugging (see Debugging) and coverage with `hpc`.
- Windows and macOS are written but have not been run: the ghcup bootstrap on
  Windows, and the folders listed above.
