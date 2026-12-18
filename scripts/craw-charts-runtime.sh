#!/usr/bin/env bash
# Builds the CCL C library WITH the Charts package, for Craw programs that `import charts`
# (and for the Nim, Zig and C bindings the same way).  Final Forge does this for you (F9 on a
# project with a chart); this is the same recipe for a terminal.
#
#   scripts/craw-charts-runtime.sh [OUT_DIR]
#
# Builds in OUT_DIR (default ~/.cache/final-forge/craw-charts-runtime) with cargo's release-fast
# profile (a minute or two the first time), then prints the library:
#   export CRAW_CCL_LIB=<printed file>          or copy it beside your program as
#   libccl_charts.so (Linux) / ccl_charts.dll (Windows) / libccl_charts.dylib (macOS)
set -euo pipefail
here="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-${XDG_CACHE_HOME:-$HOME/.cache}/final-forge/craw-charts-runtime}"
crate="$out/crate"
rm -rf "$crate"
mkdir -p "$crate"
cp -r "$here/bindings/capi/Cargo.toml" "$here/bindings/capi/build.rs" "$here/bindings/capi/classes.txt" "$here/bindings/capi/include" "$here/bindings/capi/src" "$crate/"
# The crate sits outside the CCL tree: absolute paths, the package added and registered.
# (bindings/capi names CCL as `../../crates/ccl`, in [dependencies] and per target; what Final Forge's
# own recipe in forge-kit's capi.rs does with toml_edit.)
sed -i "s#path = \"\.\./\.\./crates/ccl\"#path = \"$here/crates/ccl\"#g" "$crate/Cargo.toml"
grep -qF "path = \"$here/crates/ccl\"" "$crate/Cargo.toml" || { echo "bindings/capi/Cargo.toml no longer names ../../crates/ccl" >&2; exit 1; }
sed -i "/^\[dependencies\]/a ccl-charts = { path = \"$here/packages/charts\" }" "$crate/Cargo.toml"
cat >> "$crate/Cargo.toml" <<TOML

[patch.crates-io]
ccl = { path = "$here/crates/ccl" }
TOML
cat >> "$crate/src/lib.rs" <<'RS'

// ---- Final Forge: the project's component packages ----

/// Registers the classes of the component packages compiled in.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ccl_register_packages(app: *mut CclApp) -> i32 {
    call(app, |c| {
        ccl_charts::register_classes(&mut c.app().classes);
        Ok(CCL_OK)
    })
}
RS
cd "$crate"
CARGO_TARGET_DIR="$out/target" cargo build --profile release-fast --lib
case "$(uname -s)" in
  Darwin) f=libccl.dylib ;;
  MINGW*|MSYS*|CYGWIN*) f=ccl.dll ;;
  *) f=libccl.so ;;
esac
echo
echo "The CCL runtime with the Charts package:"
echo "  $out/target/release-fast/$f"
