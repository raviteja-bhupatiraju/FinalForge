# Package

version       = "0.1.0"
author        = "Your Name"
description   = "A native Node.js module written in Nim (Node-API)"
license       = "MIT"
srcDir        = "src"
# `nimble build` makes the addon: src/node_nim.nim compiled as a shared
# library (config.nims) named node_nim.node, which index.js loads.
namedBin["node_nim"] = "node_nim.node"

# Dependencies

requires "nim >= 2.0.0"

task test, "Builds the addon, then runs its JavaScript tests (node --test)":
  exec "nimble build -d:release"
  exec "node --test tests/addon.test.mjs"
