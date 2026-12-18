# The addon is a shared library Node loads (node_nim.node), not a program.
switch("app", "lib")

when defined(windows):
  # Node-API's functions are in node.exe, and Windows resolves every symbol when the
  # addon is linked.  Unless -d:nodeLib=<node.lib> names Node's own import library, an
  # import library for node.exe is made (by MinGW's dlltool, which comes with gcc) from
  # the functions src/napi.nim declares.
  import std/[os, strutils]
  if not defined(nodeLib):
    var def = "LIBRARY node.exe\nEXPORTS\n"
    for line in readFile(thisDir() / "src" / "napi.nim").splitLines:
      if line.startsWith("proc napi_"):
        def.add line["proc ".len ..< line.find('*')] & "\n"
    let cache = thisDir() / "nimcache"
    let defFile = cache / "node.def"
    let libFile = cache / "node.lib"
    if not fileExists(libFile) or not fileExists(defFile) or readFile(defFile) != def:
      mkDir(cache)
      writeFile(defFile, def)
      var tool = findExe("dlltool")
      for dir in [getCurrentCompilerExe().parentDir / ".." / "dist" / "mingw64" / "bin", findExe("gcc").parentDir]:
        if tool.len == 0 and fileExists(dir / "dlltool.exe"):
          tool = dir / "dlltool.exe"
      if tool.len == 0:
        quit "dlltool (MinGW's, with gcc) was not found: pass -d:nodeLib=<node.lib> instead"
      exec quoteShell(tool) & " -m i386:x86-64 -d " & quoteShell(defFile) & " -l " & quoteShell(libFile)
    switch("passL", quoteShell(libFile))
