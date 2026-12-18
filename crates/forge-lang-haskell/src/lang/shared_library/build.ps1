# Builds the $NAME shared library ($ID.dll), copies it next to the examples and
# runs the ABI test and the C example (needs gcc from MinGW-w64 on PATH for them).
# Run: powershell -NoProfile -ExecutionPolicy Bypass -File build.ps1
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$Lib = '$ID.dll'
New-Item -ItemType Directory -Force build | Out-Null
cabal build "$NAME:flib:$ID"
if ($LASTEXITCODE) { throw 'cabal build failed' }
$Found = Get-ChildItem -Recurse dist-newstyle -Filter $Lib | Select-Object -First 1
if (-not $Found) { throw "cabal built no $Lib" }
Copy-Item $Found.FullName "build\$Lib" -Force
Copy-Item "build\$Lib" examples\c\ -Force
Copy-Item "build\$Lib" examples\python\ -Force

if (Get-Command dumpbin -ErrorAction SilentlyContinue) {
    dumpbin /exports "build\$Lib" | Select-String '$ID_'
}

if (Get-Command gcc -ErrorAction SilentlyContinue) {
    gcc -Wall -Wextra -Iinclude tests/abi_test.c "examples/c/$Lib" -o tests/abi_test.exe
    if ($LASTEXITCODE) { throw 'compiling the ABI test failed' }
    .\tests\abi_test.exe
    if ($LASTEXITCODE) { throw 'the ABI test failed' }
    gcc -Wall -Wextra -Iinclude examples/c/main.c "examples/c/$Lib" -o examples/c/main.exe
    if ($LASTEXITCODE) { throw 'compiling the C example failed' }
    .\examples\c\main.exe
} else {
    Write-Host 'gcc (MinGW-w64) not found: skipped the C example and the ABI test.'
}

$Py = Get-Command python -ErrorAction SilentlyContinue
if ($Py) { python examples\python\use.py }
