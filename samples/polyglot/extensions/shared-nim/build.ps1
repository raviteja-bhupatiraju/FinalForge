# Builds the library, copies it next to the examples and runs the C example
# (with MSVC's cl when it is on the path, else with gcc).
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

nimble build -d:release -y
if ($LASTEXITCODE -ne 0) { throw 'nimble build failed' }
foreach ($folder in 'examples\c', 'examples\python') {
    Copy-Item shared_nim.dll $folder
}
if (Get-Command gcc -ErrorAction SilentlyContinue) {
    # gcc links the DLL itself.
    gcc -Iinclude examples/c/main.c examples/c/shared_nim.dll -o examples/c/demo.exe
} else {
    throw 'gcc (MinGW, the C compiler Nim uses on Windows) is not on the path: the library is built, only the C example is not.'
}
if ($LASTEXITCODE -ne 0) { throw 'compiling the C example failed' }
& examples\c\demo.exe
Write-Host 'Python: python examples\python\use.py'
