# Package

version       = "0.1.0"
author        = "Your Name"
description   = "A shared library with a C ABI, written in Nim"
license       = "MIT"
srcDir        = "src"

# `nimble build` makes the library beside this file: lib$ID.so on Linux,
# $ID.dll on Windows (src/$ID.nims makes it a library, not a program).
namedBin["$ID"] = when defined(windows): "$ID.dll" else: "lib$ID.so"

# Dependencies

requires "nim >= 2.0.0"

# `nimble test` runs the unit tests in tests/ (test_*.nim).  tests/abi_test.py
# checks the built library's symbols from outside: python3 tests/abi_test.py
