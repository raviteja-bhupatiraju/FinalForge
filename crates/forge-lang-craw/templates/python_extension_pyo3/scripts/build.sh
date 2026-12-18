#!/usr/bin/env bash
# Builds the Python extension module (dist/craw_ext.so; import craw_ext).
#   scripts/build.sh [release|debug]        (release is the default)
# Final Forge runs the same script for Build; set CRAW to the craw executable if it is not on the PATH.
# python3 must be on the PATH (or set PYO3_PYTHON): PyO3 reads its build settings from it.
#
# craw has no library build, so this does in two steps what `craw build` does for a program:
#   1. `craw build` fetches and builds pyo3 (craw.toml [dependencies]) into src/.craw/deps-<profile>/, writes
#      src/.craw/craw_ext.rs (the Rust of the project, with src/rust/*.rs as modules) and compiles it as a
#      program: that checks the whole project, and caches the Craw runtime (an rlib, craw_rt) in craw's cache folder;
#   2. rustc compiles the same file again as a cdylib against that runtime and those crates: the PyO3
#      `#[pymodule]` of src/rust/py_api.rs becomes the library's PyInit_craw_ext. The program's own `main` is unused.
set -euo pipefail
cd "$(dirname "$0")/.."

profile="${1:-release}"
craw="${CRAW:-craw}"
case "$profile" in
  release) craw_flags=(); rustc_flags=(-C opt-level=3 -C codegen-units=16) ;;
  debug)   craw_flags=(--debug); rustc_flags=(-C opt-level=0 -C debuginfo=1) ;;
  *) echo "usage: scripts/build.sh [release|debug]" >&2; exit 2 ;;
esac

"$craw" build ${craw_flags[@]+"${craw_flags[@]}"} src/craw_ext.craw

cache="${CRAW_CACHE:-${XDG_CACHE_HOME:-$HOME/.cache}/craw}"
runtime=$(ls -t "$cache"/rt-"$profile"-*/libcraw_rt.rlib 2>/dev/null | head -n 1 || true)
[ -n "$runtime" ] || { echo "error: the Craw runtime (rt-$profile-*/libcraw_rt.rlib) is not in $cache" >&2; exit 1; }
deps="src/.craw/deps-$profile/target/$profile/deps"
pyo3=$(ls -t "$deps"/libpyo3-*.rlib 2>/dev/null | head -n 1 || true)
[ -n "$pyo3" ] || { echo "error: pyo3 was not built ($deps/libpyo3-*.rlib): see [dependencies] in craw.toml" >&2; exit 1; }

mkdir -p dist
rustc src/.craw/craw_ext.rs --crate-type cdylib --crate-name craw_ext --edition=2024 \
  --extern craw_rt="$runtime" --extern pyo3="$pyo3" -L dependency="$deps" \
  "${rustc_flags[@]}" --cap-lints allow --out-dir dist

# Python imports craw_ext.so, not libcraw_ext.so.
mv -f dist/libcraw_ext.so dist/craw_ext.so
ls -l dist/craw_ext.so
