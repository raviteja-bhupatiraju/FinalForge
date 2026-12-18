#!/usr/bin/env bash
# Builds the library, copies it next to the examples and runs the C example.
set -euo pipefail
cd "$(dirname "$0")"

nimble build -d:release -y
cp libshared_nim.so examples/c/
cp libshared_nim.so examples/python/
gcc -Iinclude examples/c/main.c -Lexamples/c -lshared_nim -Wl,-rpath,'$ORIGIN' -o examples/c/demo
examples/c/demo
echo "Python: python3 examples/python/use.py"
