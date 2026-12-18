#!/usr/bin/env bash
# Builds the library, copies it next to the examples and runs the C example.
set -euo pipefail
cd "$(dirname "$0")"

zig build -Doptimize=ReleaseSafe
cp zig-out/lib/libshared_zig.so examples/c/
cp zig-out/lib/libshared_zig.so examples/python/
gcc -Iinclude examples/c/main.c -Lexamples/c -lshared_zig -Wl,-rpath,'$ORIGIN' -o examples/c/demo
examples/c/demo
echo "Python: python3 examples/python/use.py"
