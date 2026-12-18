#!/usr/bin/env bash
# Generates THIRD-PARTY-NOTICES.txt at the repository root (REL-02).  Run it on the build server (or any machine with
# network access to crates.io) whenever a Cargo.lock changes, and check the result in:
#
#   scripts/third-party-notices.sh
#
# On Windows use scripts/third-party-notices.ps1 instead (no bash or WSL needed).
# Needs the cargo subcommand `about` (cargo-about, installed with `cargo install cargo-about --locked --features cli`) and, to check the
# policy, `deny` (cargo-deny, the same way).  The license of each crate comes from cargo-about with about.toml and
# about.hbs; the parts cargo cannot know (icons, vendored grammar, bundled C code) are written below.  Never run by the
# builds: the stage steps only copy the checked-in file and stop when it is missing.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
command -v cargo-about >/dev/null || { echo "cargo-about is missing (cargo install cargo-about --locked --features cli)" >&2; exit 1; }
OUT="$ROOT/THIRD-PARTY-NOTICES.txt"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

# The policy first: a license outside deny.toml's allow-list stops the run (skipped without cargo-deny).
if command -v cargo-deny >/dev/null; then
  for m in crates/final-forge/Cargo.toml packages/data/Cargo.toml bindings/capi/Cargo.toml; do
    cargo deny --manifest-path "$m" check licenses
  done
fi

# The root workspace with the IDE's features, the data package and the C API each have their own Cargo.lock.
cargo about generate -c about.toml --manifest-path crates/final-forge/Cargo.toml about.hbs > "$TMP/ide.txt"
cargo about generate -c about.toml --manifest-path packages/data/Cargo.toml about.hbs > "$TMP/data.txt"
cargo about generate -c about.toml --manifest-path bindings/capi/Cargo.toml about.hbs > "$TMP/capi.txt"

{
  echo "Final Forge $(sed -n 's/^version *= *"\([^"]*\)".*/\1/p' crates/final-forge/Cargo.toml | head -1): third-party notices"
  echo
  echo "Final Forge itself is licensed under the MIT license (LICENSE-MIT)."
  echo "It contains and is built from the software listed below.  Where a license requires that the source of a component"
  echo "be available, it is part of the CCL folder installed beside Final Forge (ccl/) or is named with the component."
  echo
  echo "################################################################################"
  echo "# Part 1: the IDE (final-forge) and its Rust dependencies"
  echo "################################################################################"
  cat "$TMP/ide.txt"
  echo
  echo "################################################################################"
  echo "# Part 2: the data package (ccl_data.dll / libccl_data.so)"
  echo "################################################################################"
  cat "$TMP/data.txt"
  echo
  echo "################################################################################"
  echo "# Part 3: the C API (ccl, shipped with the prebuilt CCL runtime and the Craw tools)"
  echo "################################################################################"
  cat "$TMP/capi.txt"
  echo
  echo "################################################################################"
  echo "# Part 4: components cargo does not list"
  echo "################################################################################"
  echo
  echo "Lucide icons (about 1,900 icons compiled into the IDE and CCL; crates/ccl/src/icons/lucide.rs)"
  echo "--------------------------------------------------------------------------------"
  cat crates/ccl/assets/icons/lucide/LICENSE
  echo
  echo "tree-sitter-nim (vendored grammar, crates/tree-sitter-nim; MPL-2.0)"
  echo "--------------------------------------------------------------------------------"
  echo "Its source is part of the CCL folder installed beside Final Forge (ccl/crates/tree-sitter-nim) and is available"
  echo "from the project's source repository.  License files: LICENSE-MIT.txt and LICENSE-MPL-2.0.txt in that folder."
  echo
  cat crates/tree-sitter-nim/LICENSE-MPL-2.0.txt
  echo
  echo "SQLite (bundled by libsqlite3-sys in the data package and the IDE)"
  echo "--------------------------------------------------------------------------------"
  echo "SQLite is in the public domain (https://www.sqlite.org/copyright.html)."
  echo
  echo "Tree-sitter grammars and zstd (C sources compiled by their -sys crates)"
  echo "--------------------------------------------------------------------------------"
  echo "The C parts of the tree-sitter grammar crates and of zstd-sys are covered by the license of the crate that"
  echo "contains them, listed above."
} > "$OUT"
echo "wrote $OUT ($(wc -c < "$OUT") bytes)"
