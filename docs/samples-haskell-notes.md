# Haskell toolchain on dn1: notes for sample authors

Installed with ghcup into `~/.ghcup` (do not delete). A shell:

```sh
export PATH=$HOME/.ghcup/bin:$HOME/.cabal/bin:$PATH
export LIBRARY_PATH=$HOME/.local/gmp-shim      # dn1 only, see below
```

* GHC 9.6.7, cabal 3.16.1.0, haskell-language-server 2.14.0.0 (wrapper `haskell-language-server-wrapper`;
  it has builds for GHC 9.6.7, 9.8.4, 9.10.3, 9.12.2, 9.12.4, 9.14.1; only 9.6.7 is installed).
* No Stack installed (`BOOTSTRAP_HASKELL_INSTALL_NO_STACK=1`).
* **dn1 gotcha:** the machine has `libgmp.so.10` but no `libgmp-dev`, so GHC cannot link
  (`cannot find -lgmp`). `~/.local/gmp-shim/libgmp.so` is a symlink to the runtime library;
  `LIBRARY_PATH=$HOME/.local/gmp-shim` makes linking work. A real user installs libgmp-dev
  (Tools > Check Dependencies does).
* `cabal update` was done on 2026-10-27; the package index is in `~/.cabal/packages`, the store in
  `~/.cabal/store/ghc-9.6.7` (cabal 3.16 may use `~/.local/state/cabal`). `~/hs-work/warm/` is a package
  that depends on the typical set (containers, text, bytestring, mtl, transformers, parsec,
  megaparsec, QuickCheck, tasty, tasty-hunit, tasty-quickcheck, hspec, HUnit, aeson, stm, async,
  vector, random, time, directory, filepath, process, unordered-containers, hashable, split);
  `cabal build --only-dependencies` there compiled them into the store (see `warm.log`), so a sample
  using them builds without downloads (`--offline` works).
* Build samples outside the repository tree to keep it clean:
  `cabal build all --builddir=/tmp/hs-b-<name>`, then `cabal run --builddir=... <exe>`,
  `cabal test --builddir=... --test-show-details=direct`.
* HLS probe: `python3 ~/hs-work/lspprobe.py <project dir> <file relative> <line> <col>` starts the wrapper,
  opens the file and prints capabilities, hover, code lenses, symbols, format, completion, actions.
  HLS needs `"plugin": {"semanticTokens": {"globalOn": true}}` for semantic tokens (off by default).
* Samples live in `samples/haskell/<name>/` (cabal package, `README.md`, `sample.toml`) and are listed in
  `ide/src/lang/haskell_samples.rs` (`SAMPLES`: one `sample!(...)` entry; the files are embedded with `include_str!`).
  Keep each sample base-only unless it needs a library from the warm set; every sample has a `test-suite`
  that prints `name: OK` / `name: FAIL` lines (the Test Explorer reads them) and exits non-zero on failure.
* The 21 functional-feature samples were each built, run and tested with the toolchain above
  (`cabal build all`, `cabal run`, `cabal test`, one `--builddir` per sample). Beyond the warm set they needed
  only `parallel` (downloaded into the user cabal store; also `tagged` 0.9 for tasty when not `--offline`).
  The IDE test `every_sample_builds_and_passes_its_tests_when_the_toolchain_is_present` does the same from the
  embedded copies and skips when there is no cabal/ghc, when a package cannot be fetched, or when
  `RS_SKIP_HASKELL_BUILDS` is set. It takes about two minutes on dn1.
* **Forms (CCL through the C ABI).** A sample with a window (`samples/haskell/form-counter`, `form-todo`) has
  `src/unit1.rfm`, `src/Main.hs` (with the `-- rust-studio:` lists), `src/Unit1.hs` (the handlers) and a cabal file
  with `-- rust-studio: modules` / `end of modules` lines; creating it runs `HaskellUnits.ensure_project_files`, which
  writes `Unit1Form.hs`, `Unit1Wire.hs`, `cabal.project` (the `ccl-ffi` package of the CCL runtime) and fills the
  `other-modules`. Keep the logic in a pure library (`lib/`) with a plain `test-suite`; the executable depends on
  `ccl-ffi` and is built with `-threaded`. State between events lives in one top-level `IORef`
  (`{-# NOINLINE #-}` + `unsafePerformIO`), changed only by a `dispatch` function; say so in the README. Build by hand
  from a shell with `LIBRARY_PATH=$HOME/.local/gmp-shim`, after the IDE (F9, or the IDE test
  `a_haskell_application_is_built_and_run`) has built the runtime once: a project's `cabal.project` names it. The
  library tests (`cabal test form-counter-test`) need no runtime. Form samples are not part of the
  every-sample cabal test (that test cannot find `ccl-ffi`).
* Samples with a `-threaded` executable (STM, Parallel Strategies) set `-with-rtsopts`; on a 56-core machine
  `-N` without `-A64m` made `parMap` slower than sequential because of GC synchronization.
* **Control Gallery** (`samples/haskell/control-gallery`): the Rust gallery's counterpart, one form of eleven pages (standard controls, edits and pickers, lists and trees, grids, layout, menus/actions/timer, dialogs, a paint box, dashboard, bindings, web view) with 65 handlers in `src/Unit1.hs` and pure helpers in `lib/Gallery.hs`. Only classes of `bindings/capi/classes.txt` are used (the form is checked against it, and loads headless in a test). Built and run once against a cached runtime; `the_control_gallery_builds_and_its_tests_pass_when_the_runtime_is_cached` repeats the build when a matching runtime is in the cache.
