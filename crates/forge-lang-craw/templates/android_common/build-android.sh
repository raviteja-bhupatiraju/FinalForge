#!/usr/bin/env bash
# Builds this Craw app into a debug-signed APK, and installs and starts it with --run.
#   ./build-android.sh [--run] [--abis "x86_64 arm64-v8a"] [--serial emulator-5554] [--abi auto|x86_64|arm64-v8a] [--runtime DIR]
# The work is `craw build --target android` (see ANDROID.md of the Craw repository).
set -euo pipefail
cd "$(dirname "$0")"
ENTRY=main.craw
[ -f craw.toml ] && E=$(sed -n 's/^[[:space:]]*entry[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' craw.toml | head -1) && [ -n "$E" ] && ENTRY="$E"
CRAW=craw; [ -n "${CRAW_BIN_DIR:-}" ] && [ -x "$CRAW_BIN_DIR/craw" ] && CRAW="$CRAW_BIN_DIR/craw"
A=(build --target android); SERIAL=""; ABI=""
while [ $# -gt 0 ]; do case "$1" in
  --run) A+=(--run);;
  --abis) for x in $2; do A+=(--abi "$x"); done; ABI="set"; shift;;
  --abi) [ "$2" = auto ] || { A+=(--abi "$2"); ABI="set"; }; shift;;
  --serial) A+=(--serial "$2"); shift;;
  --runtime) A+=(--runtime "$2"); shift;;
esac; shift; done
"$CRAW" "${A[@]}" "$ENTRY"
