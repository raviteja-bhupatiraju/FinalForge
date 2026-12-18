#!/usr/bin/env bash
# Builds the shared library (dist/libmathlib.so) and copies it next to the examples.
#   scripts/build.sh [release|debug]        (release is the default)
# Final Forge runs the same script for Build; set CRAW to the craw executable if it is not on the PATH.
#
# craw has no library build, so this does in two steps what `craw build` does for a program:
#   1. `craw build` writes src/.craw/mathlib.rs (the Rust of the project, with src/rust/c_api.rs
#      as a module) and compiles it as a program: that checks the whole project, and caches the Craw runtime
#      (an rlib, craw_rt) in craw's cache folder;
#   2. rustc compiles the same file again as a cdylib against that runtime: the #[no_mangle] extern "C"
#      functions of c_api.rs become the library's symbols. The program's own `main` is unused.
set -euo pipefail
cd "$(dirname "$0")/.."

profile="${1:-release}"
craw="${CRAW:-craw}"
case "$profile" in
  release) craw_flags=(); rustc_flags=(-C opt-level=3 -C codegen-units=16) ;;
  debug)   craw_flags=(--debug); rustc_flags=(-C opt-level=0 -C debuginfo=1) ;;
  *) echo "usage: scripts/build.sh [release|debug]" >&2; exit 2 ;;
esac

"$craw" build ${craw_flags[@]+"${craw_flags[@]}"} src/mathlib.craw

cache="${CRAW_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/craw}"
runtime=$(ls -t "$cache"/rt-"$profile"-*/libcraw_rt.rlib 2>/dev/null | head -n 1 || true)
[ -n "$runtime" ] || { echo "error: the Craw runtime (rt-$profile-*/libcraw_rt.rlib) is not in $cache" >&2; exit 1; }

mkdir -p dist
rustc src/.craw/mathlib.rs --crate-type cdylib --crate-name mathlib --edition=2024 \
  --extern craw_rt="$runtime" "${rustc_flags[@]}" --cap-lints allow --out-dir dist

cp dist/libmathlib.so examples/c/
cp dist/libmathlib.so examples/python/
ls -l dist/libmathlib.so
