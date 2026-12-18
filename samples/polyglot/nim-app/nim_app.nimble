# Package

version       = "0.1.0"
author        = "Final Forge"
description   = "A Nim program with a CCL form that calls a Rust library (rustkit)"
license       = "MIT"
srcDir        = "src"
binDir        = "bin"
bin           = @["nim_app"]

# Dependencies

requires "nim >= 2.0.0"

# The Rust library first: cargo builds ../rustkit (its shared library and
# its header) before nim compiles the program.
before build:
  exec "cargo build --release --manifest-path \"" & thisDir() & "/../rustkit/Cargo.toml\""

task selftest, "Builds the program and runs it headless (its checks)":
  exec "nimble build"
  # (Windows: rustkit.dll is found beside the program, or on the path.)
  putEnv("CCL_TEST_WIDGETSET", "nogui")
  when defined(windows):
    putEnv("PATH", thisDir() & "/../rustkit/target/release;" & getEnv("PATH"))
  withDir "bin":
    when defined(windows):
      exec ".\\nim_app.exe"
    else:
      exec "./nim_app"
