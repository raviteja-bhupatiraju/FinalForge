# Package

version       = "0.1.0"
author        = "Your Name"
description   = "A Python module written in Nim (nimpy)"
license       = "MIT"
srcDir        = "src"
# `nimble build` puts the module here, named as Python imports it
# (src/config.nims makes it a shared library, not a program).
binDir        = "."
when defined(windows):
  namedBin["python_nim"] = "python_nim.pyd"
else:
  namedBin["python_nim"] = "python_nim.so"

# Dependencies

requires "nim >= 2.0.0"
requires "nimpy >= 0.2.0"

# `nimble test`: builds the module, then runs the pytest tests on it.
task test, "Build the module and run its pytest tests":
  exec "nimble build -d:release"
  exec (when defined(windows): "python" else: "python3") & " -m pytest tests"
