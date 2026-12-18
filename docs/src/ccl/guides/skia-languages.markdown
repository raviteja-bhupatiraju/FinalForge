# Skia and Android from other languages

CCL's Skia widgetset and the Material controls are not only for Rust. Programs in Nim, Zig, Go, OCaml, Haskell, C and
C++ use CCL through its C ABI (`bindings/capi`, the crate `ccl-capi`, built as the library `ccl`), and that library can be built with the Skia
widgetset and the Material controls (`Md*`). This guide says how, what each language gets, and, exactly, what was checked
and what was not.

## What changed in the C ABI

* **Cargo features** of `bindings/capi`: `skia` (the Skia widgetset) and `material` (the `Md*` controls and the icons they
  use). They are off by default; Final Forge turns both on for a project whose run target is Skia (see below).
* **`ccl_app_new(0, "skia")`** makes an app on the Skia widgetset (as does `--widgetset=skia` or `CCL_WIDGETSET=skia` on the
  command line or in the environment when the name is empty). The Material look is installed (light) when the app is made;
  `ccl_material_dark(app, 1)` switches to dark and back. Every binding passes the widgetset name through its `newApp`
  (`app_new`, `Ccl.App.create ~widgetset`, `newAppWith`).
* **`ccl_app_new(0, "skia-headless")`** is a Skia screen in memory, driven by a script, for tests and screenshots:
  `CCL_SKIA_SIZE=411x740@1` (device pixels, scale; `CCL_WIDGETSET=skia-headless` also turns a program that asks for `"skia"` into this headless one) and `CCL_SKIA_SCRIPT="wait 300; shot out.png; click NAME; tap X Y; quit"`.
* **The Material classes** are in `classes.txt` (`feature=material`), so `ccl-bindgen` generates them: `MdButton`, `MdFab`,
  `MdSwitch`, `MdCheck`, `MdRadio`, `MdSlider`, `MdProgress`, `MdText`, `MdDivider`, `MdCard`, `MdTextField`, `MdListTile`,
  `MdAppBar`, `MdNavBar`, `MdSegmented`. The checked-in bindings (`bindings/nim`, `bindings/zig`, `bindings/go`,
  `bindings/generated`) were regenerated with the full class set, so they no longer drift from the generator; the OCaml and Haskell
  binding folders are generated into the runtime's cache by the IDE and were not regenerated in the repository.
* **On Android** the library is the activity: `android_main` is inside `libccl.so`. It loads `libapp.so`, the program's own
  library, and calls its exported `int ccl_app_main(void)` on the activity's thread; `ccl_app_new` then draws on the activity's
  window. One C ABI, any language that can make an NDK shared library.

## The CCL runtime with Skia

Final Forge builds the C ABI once per CCL (`<cache>/FinalForge/ccl-runtime/<os>-<arch>-<hash>`) before a Nim, Zig, Go, OCaml,
Haskell or C/C++ build. A project's runtime is built **with `skia` and `material`** (in its own `...-skia` folder, never from the
installer's prebuilt runtime) when `Runtime::for_project` finds that it wants Skia:

* the environment variable `FINAL_FORGE_WIDGETSET=skia` (what the Run target sets for "Windows (Skia window)"), or
* a file `ccl-widgetset` in the project holding `skia`, or
* an `android/AndroidManifest.xml` (an Android project), or
* a form that uses a Material control (`object Save: MdButton`).

Skia's own static libraries stay in cargo's build folders, so the runtime's `native-libs.txt` also carries the linker's search
folders (`/link /LIBPATH:...` for MSVC, `-L...` elsewhere) and the CMake include file sets `CCL_LINK_DIRS`.
`Runtime::run_env()` is `CCL_WIDGETSET=skia` for such a runtime.

## Support matrix

"Verified" means built and run on the author's Windows 11 machine (the Android emulator is Pixel 3a, Android 14, x86_64). "Not
run" means the code exists but was not run here.

| Language | Windows native widgetset | Skia desktop, Windows | Skia desktop, Linux / macOS | Android emulator (x86_64) | Android device (arm64) |
|---|---|---|---|---|---|
| Rust | verified (earlier) | verified (earlier) | not run | verified (earlier) | built, not run |
| **Nim** | as before | **verified**: a real window and headless screenshots; handlers fire | **Linux verified** (headless, Debug and Release, driven through the IDE by `gallery_nimcpp.rs`); macOS not run | **verified**: gallery from `build-android.ps1`-style build, tap handler | script builds arm64; not run |
| **C / C++** | as before | **verified** for the gcc build (DLL); CMake text tested, MSVC route not run | **Linux verified** (gcc and CMake, headless, Debug and Release, driven through the IDE by `gallery_nimcpp.rs`); macOS not run | **verified**: gallery APK from `build-android.ps1`, tap handler | script builds arm64; not run |
| **Zig** | as before | not run on Windows; the gallery template (`zig_skia_gallery`) is built through the IDE in Debug and Release on Linux and runs headless | **verified** (Linux): Debug and Release builds via F9 with the Skia run target; headless Skia, click handler changes the app bar | not implemented (see below) | no |
| Go | as before | template `go_skia_gallery` (see the tests in `gallery_go.rs`) | not run | not implemented (see below) | no |
| OCaml | as before | template `ocaml_skia_gallery` (OCaml 5.3, dune); not run on Windows | **verified** on Linux: Debug and Release builds through the IDE (`gallery_ocaml.rs`), headless Skia run, click handler fires; no window shown | not possible (below) | no |
| Haskell | as before | **verified** (Linux, GHC 9.6.7): `haskell_skia_gallery` built in Debug and Release through the IDE's build path, run headless (handlers fire); a real window not run | not run | not possible (below) | no |
| Python | as before | **verified** (Linux, Xvfb): `python_skia_gallery` (a CCL crate with Python4Rust) builds in Debug and Release through the IDE and its Skia window answers a click; Windows not run | not run | not possible (below) | no |
| Craw | see its own section | not run | headless: **verified** (Linux) | not run | not run |

### Craw

Template **Craw: Skia / Material Gallery** (`craw_skia_gallery`): the shared gallery form as `main.crawform`, handlers in
`main.craw` (`filled_button_click`, `dark_switch_change`, `nav_select`), `ccl-widgetset` = `skia`. Craw loads the C library at run
time (`CRAW_CCL_LIB`), so the IDE points the interpreted launcher and the compiled program at the project's Skia runtime.
Checked on Linux (dn1) through the IDE (`gallery_craw.rs`: New Items, Run target Skia window, Build): Debug interpreted, Debug
compiled (`craw build --debug`) and Release built, and each ran on headless Skia (`CCL_WIDGETSET=skia-headless`) with a click on
the Filled button changing the screenshot. Not run: a real Skia window, Windows, Android.

### Why Android is only Nim and C/C++ (so far)

An Android app needs the language's code as a shared library built for `x86_64-linux-android` and `aarch64-linux-android` with the
NDK, plus a way to start it. The start is solved (`ccl_app_main`, above). The code is the question:

* **C and C++**: the NDK's clang builds it directly. Done.
* **Nim**: `nim c --os:android --cpu:amd64|arm64 --app:lib --cc:clang` with the NDK's clang works. Two details matter and are in the
  generated script: `--noMain:on` (otherwise Nim runs the whole program inside the loader's constructor, which deadlocks the first
  time the library loads another library) and the entry shim that calls `NimMain` once. Done.
* **Zig**: `zig build-lib -target x86_64-linux-android -dynamic` needs a libc description for bionic (the NDK sysroot) passed with
  `--libc`; the Windows prebuilt static runtime path of the IDE is also unrelated. Feasible, not done.
* **Go**: `GOOS=android CGO_ENABLED=1 CC=<ndk clang> go build -buildmode=c-shared` makes the shared library, and the Go runtime
  starts from `ccl_app_main`. Feasible, not done or tried here.
* **OCaml**: no maintained Android cross-compilation toolchain (OCaml's `ocamlfind` cross setups for Android are
  unmaintained experiments).
* **Haskell**: GHC's Android cross compiler (`aarch64-linux-android-ghc`) must be built from source with the NDK; there is no
  prebuilt one, and it is not installed.
* **Python**: no supported way to ship a CPython interpreter in an NDK app without a packager (BeeWare, Chaquopy, python-for-android);
  not integrated.

## The Skia / Material Gallery templates

New Items > the language's category > **Skia / Material Gallery** makes a project with a **designed form**: `src/unit1.rfm` is the
file the designer opens, and the handlers are in the language. The form is the same in every language: a Material app bar and
navigation bar over a scrolling stage with the Material, Modern, Classic, Data and Dialogs sections of the Rust gallery
(`samples/android/gallery/forms`, combined by `scripts/skia-gallery/make_gallery.py` into
`crates/forge-core/templates/skia-gallery/Gallery.rfm`, about 1400 lines). Its handlers: `FilledButtonClick` counts in the app bar,
`DarkSwitchChange` switches the Material look, `NavSelect` shows the page name.

| Language | Template | Android target |
|---|---|---|
| Rust | `rust_skia_gallery` (cargo with `--features ccl/skia`; Run target: Skia window) | none (see `samples/android/gallery`) |
| Nim | `nim_skia_gallery` | `build-android.ps1`, `android/AndroidManifest.xml`, `src/android_shim.c` |
| Zig | `zig_skia_gallery` | none (Android for Zig is not implemented) |
| Go | `go_skia_gallery` | none (not implemented) |
| OCaml | `ocaml_skia_gallery` | none (see above) |
| Haskell | `haskell_skia_gallery` | none (not possible, below) |
| Python | `python_skia_gallery` (Rust crate, Python4Rust; handlers in `src/handlers.py`) | none |
| C++ | `cpp_skia_gallery` | `build-android.ps1`, `android/AndroidManifest.xml`, `src/android_entry.cpp` |

The form is the Rust gallery's own pages, with the control set those pages show (every class the C ABI registers except a few
container helpers); it is not a copy of the "All" page, which needs classes the C ABI does not export.

### Building for Android

```text
powershell -ExecutionPolicy Bypass -File build-android.ps1 -Run
powershell -ExecutionPolicy Bypass -File build-android.ps1 -Abis x86_64 -Serial emulator-5554 -Run
```

The options are the ones the Rust Android projects have: `-Abis` (default `x86_64` and `arm64-v8a`), `-Run` (install and start),
`-Serial` (which device `adb` uses). The script builds `libccl.so` with cargo-ndk (`-Ccl` or `CCL_PATH` says where CCL is;
found above the project when it lives inside CCL), then your library with the NDK, packs both into a debug-signed APK with
aapt2, zipalign and apksigner (no Gradle) and installs it. The first build compiles CCL with Skia for each ABI (minutes).

## Known limits

* Windows static linking of the Skia runtime needs the linker folders above; MSVC's `cl` rejects a string literal over 16380 bytes,
  so the Nim binding (`cclform.nim`) and the C++ template pass a long form as pieces (a form over about 8000 characters).
* A scrolled stage lays its sections out at their designed width (360); they do not stretch to a wide window.
* Nothing here was run on Linux or macOS, or on a physical Android device.
