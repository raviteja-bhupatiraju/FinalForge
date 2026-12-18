# How src/shared_nim.nim is compiled: a shared library with no `main` (C and
# Python load it; see the note on NimMain in the source), reference counting
# without a cycle collector (--mm:arc), no stack traces across the boundary.
# useMalloc: allocShared is C's malloc, so memory works without NimMain
# (Nim's own allocator is initialized by it).
switch("app", "lib")
switch("noMain", "on")
switch("mm", "arc")
switch("define", "useMalloc")
switch("stackTrace", "off")
switch("lineTrace", "off")
when defined(windows):
  # The import library C programs link against.
  switch("passL", "-Wl,--out-implib,libshared_nim.dll.a")
