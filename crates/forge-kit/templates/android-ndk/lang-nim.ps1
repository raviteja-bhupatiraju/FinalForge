    $cpu = @{ 'x86_64' = 'amd64'; 'arm64-v8a' = 'arm64' }[$abi]
    # --noMain:on: the program's top-level code must run when android_shim.c calls NimMain, not while the library loads.
    nim c -d:release --noMain:on --skipProjCfg --skipUserCfg --os:android --cpu:$cpu --app:lib --cc:clang "--clang.exe:$clang$cmd" "--clang.linkerexe:$clang$cmd" "--path:$Ccl\bindings\nim" "-d:cclLibDir:$cclLib" "--compile:$PSScriptRoot\src\android_shim.c" "--nimcache:$out\nimcache\$abi" "-o:$libapp" "$PSScriptRoot\src\@MAIN@.nim"
    if ($LASTEXITCODE) { throw "nim failed for $abi" }
