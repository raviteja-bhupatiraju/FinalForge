#!/usr/bin/env bash
# Builds CCL's C-ABI static library (bindings/capi: libccl.a / ccl.lib) as small as it goes.
# Runs where cargo runs (the build server); see docs/reports/2026-11-12-ccl-size.txt for the numbers.
#
#   scripts/build-ccl-staticlib.sh [--features LIST] [--min] [--target TRIPLE] [--out DIR]
#
#   --features LIST  capi cargo features instead of the defaults (db,ext,richtext,code-editor)
#   --min            the smallest library: no default features (no db, ext, richtext, code-editor)
#   --target T       cross build (the target's strip tool is used when it is on the PATH)
#   --out DIR        where the stripped copy goes (default: dist/ccl-staticlib)
#
# What it does beyond `cargo build --release --lib`: the archive is one huge LTO object whose symbol table,
# relocation-bearing debug sections and .comment are dead weight to a program that links it (the linker never
# reads them; cargo's `strip` setting does not apply to a staticlib), so they are stripped from a COPY with
# `strip --strip-debug --strip-unneeded -R .comment`: about 20% smaller, the linked program identical.
# Link the program with `-Wl,--gc-sections` (Linux) or `/OPT:REF` (MSVC link.exe does it by default in release).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(dirname "$here")
feat=""; min=0; target=""; out="$root/dist/ccl-staticlib"
while [ $# -gt 0 ]; do
  case "$1" in
    --features) feat=$2; shift 2 ;;
    --min) min=1; shift ;;
    --target) target=$2; shift 2 ;;
    --out) out=$2; shift 2 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done
tdir=${CARGO_TARGET_DIR:-$root/bindings/capi/target}
args=(build --release --lib --manifest-path "$root/bindings/capi/Cargo.toml" --target-dir "$tdir")
if [ "$min" = 1 ] || [ -n "$feat" ]; then args+=(--no-default-features); fi
if [ -n "$feat" ]; then args+=(--features "$feat"); fi
if [ -n "$target" ]; then args+=(--target "$target"); fi
cargo "${args[@]}"
sub=release; [ -n "$target" ] && sub="$target/release"
lib=""
for f in "$tdir/$sub/libccl.a" "$tdir/$sub/ccl.lib"; do [ -f "$f" ] && lib=$f && break; done
[ -n "$lib" ] || { echo "no static library found under $tdir/$sub" >&2; exit 1; }
mkdir -p "$out"
cp "$lib" "$out/"
copy="$out/$(basename "$lib")"
strip_tool=strip
if [ -n "$target" ] && command -v "${target%%-*}-linux-gnu-strip" >/dev/null 2>&1; then strip_tool="${target%%-*}-linux-gnu-strip"; fi
if [ "${lib##*.}" = a ] && command -v "$strip_tool" >/dev/null 2>&1; then
  "$strip_tool" --strip-debug --strip-unneeded -R .comment "$copy" || echo "strip failed: keeping the unstripped copy" >&2
elif command -v llvm-strip >/dev/null 2>&1; then
  llvm-strip --strip-debug "$copy" || true
fi
printf '%s: %s bytes (cargo output %s bytes)\n' "$copy" "$(stat -c %s "$copy")" "$(stat -c %s "$lib")"
