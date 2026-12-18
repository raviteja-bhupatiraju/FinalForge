#!/usr/bin/env bash
# Builds the library and its test, checks its exports, copies it next to the examples and runs the C and
# Python examples.
set -euo pipefail
cd "$(dirname "$0")"

cmake -S . -B build -DCMAKE_BUILD_TYPE=Release
cmake --build build
ctest --test-dir build --output-on-failure
lib=build/lib$ID.so

exports=$(nm -D --defined-only "$lib" | grep -c ' T $ID_' || true)
[ "$exports" -eq 11 ] || { echo "expected 11 exported functions, found $exports" >&2; exit 1; }
echo "$exports exported functions:"
nm -D --defined-only "$lib" | grep ' T $ID_'

cp "$lib" examples/
cc -Wall -Iinclude examples/c/main.c -Lexamples -l$ID -Wl,-rpath,'$ORIGIN' -o examples/main
examples/main
if command -v python3 >/dev/null; then python3 examples/python/use.py; fi
