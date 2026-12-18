#!/usr/bin/env bash
# Builds Final Forge's help on Linux (the build server): docs/out/html (the
# Final Forge help) and docs/out/html/ccl (the CCL documentation), offline HTML,
# with a CHM project for each in docs/out/chm.  The PDF and EPUB manuals are not built here: the IDE makes
# them on the user's machine (Help > Build PDF Manual / Build EPUB Manual).
# The same thing scripts/build-docs.ps1 does on Windows, and what
# scripts/build-windows-on-dn1.sh runs for the installer.
#
#   scripts/build-docs.sh [--test]     --test also runs the generator's unit tests and the
#                              search check (needs node)
set -euo pipefail
here="$(cd "$(dirname "$0")/../docs" && pwd)"
manifest="$here/gen/Cargo.toml"
if [ "${1:-}" = "--test" ]; then
  cargo test --quiet --manifest-path "$manifest"
fi
cargo run --quiet --manifest-path "$manifest" -- build
if [ "${1:-}" = "--test" ]; then
  if command -v node >/dev/null; then node "$here/tools/check-search.js"; else echo "warning: node not found: the search check was skipped" >&2; fi
fi
echo "Help: $here/out/html/index.html"
echo "CCL documentation: $here/out/html/ccl/index.html"
