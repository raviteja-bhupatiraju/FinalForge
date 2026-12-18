# Builds the library, copies it next to the examples and runs the C example
# (with MSVC's cl when it is on the path, else with gcc).
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

zig build -Doptimize=ReleaseSafe
if ($LASTEXITCODE -ne 0) { throw 'zig build failed' }
foreach ($folder in 'examples\c', 'examples\python') {
    Copy-Item zig-out\bin\shared_zig.dll $folder
}
Copy-Item zig-out\lib\shared_zig.lib examples\c
if (Get-Command cl -ErrorAction SilentlyContinue) {
    cl /nologo /Iinclude examples\c\main.c /Fe:examples\c\demo.exe /Fo:examples\c\ /link examples\c\shared_zig.lib
} elseif (Get-Command gcc -ErrorAction SilentlyContinue) {
    gcc -Iinclude examples/c/main.c examples/c/shared_zig.dll -o examples/c/demo.exe
} else {
    throw 'Neither cl nor gcc is on the path: the library is built, only the C example is not.'
}
if ($LASTEXITCODE -ne 0) { throw 'compiling the C example failed' }
& examples\c\demo.exe
Write-Host 'Python: python examples\python\use.py'
