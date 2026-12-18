# The program's build settings.  Final Forge adds the lines that say where
# CCL's runtime is (between `rust-studio:` lines) when it builds the
# project; outside it, CCL_RUNTIME names a runtime folder (lib/ with
# libccl.a, nim/ with the bindings), as Final Forge makes one.

import std/[os, strutils]

if existsEnv("CCL_RUNTIME"):
  switch("path", getEnv("CCL_RUNTIME") & "/nim")
  switch("define", "cclLibDir=" & getEnv("CCL_RUNTIME") & "/lib")
  if fileExists(getEnv("CCL_RUNTIME") & "/lib/native-libs.txt"):
    switch("define", "cclNativeLibs=" & readFile(getEnv("CCL_RUNTIME") & "/lib/native-libs.txt").strip)

when defined(windows):
  # The C compiler CCL's library is built with (MSVC: Nim's vccexe finds
  # Visual Studio itself), its C runtime (the DLL one, as Rust's), and a
  # windowed program.
  switch("cc", "vcc")
  switch("passC", "/MD")
  switch("app", "gui")

# rustkit, the Rust library, linked as a shared library: where cargo put
# it (CARGO_TARGET_DIR, or ../rustkit/target), found again at run time
# through the rpath.  On Windows, rustkit.dll goes beside the program.
let rustkitLib = getEnv("CARGO_TARGET_DIR", thisDir() & "/../rustkit/target") & "/release"
when defined(windows):
  switch("passL", quoteShell(rustkitLib & "/rustkit.dll.lib"))
else:
  switch("passL", "-L" & quoteShell(rustkitLib) & " -lrustkit -Wl,-rpath," & quoteShell(rustkitLib))
