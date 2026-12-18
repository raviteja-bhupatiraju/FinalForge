# Builds the library and its test, copies the DLL and its import library next to the examples and runs the C
# and Python examples.  The C example uses MSVC (run from a Developer PowerShell) or else gcc (MinGW).
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

function Check($step) { if ($LASTEXITCODE) { throw "$step failed" } }

cmake -S . -B build; Check 'cmake configure'
cmake --build build --config Release; Check 'cmake build'
ctest --test-dir build -C Release --output-on-failure; Check 'ctest'

# Visual Studio puts the files in build\bin\Release or build\Release; Ninja and MinGW in build or build\bin.
$dll = Get-ChildItem build -Recurse -Filter '$ID.dll' | Select-Object -First 1
if (-not $dll) { throw 'the DLL was not built' }
Copy-Item $dll.FullName examples
$import = Get-ChildItem build -Recurse -Filter '$ID.lib' | Select-Object -First 1
if ($import) { Copy-Item $import.FullName examples }

if ((Get-Command cl -ErrorAction SilentlyContinue) -and $import) {
    cl /nologo /I include examples\c\main.c /Fo:examples\main.obj /Fe:examples\main.exe examples\$ID.lib
    Check 'cl'
} elseif (Get-Command gcc -ErrorAction SilentlyContinue) {
    gcc -Wall -Iinclude examples/c/main.c examples/$ID.dll -o examples/main.exe
    Check 'gcc'
} else {
    Write-Warning 'Neither cl (MSVC) nor gcc found: the C example was not built.'
}
if (Test-Path examples\main.exe) { & examples\main.exe; Check 'the C example' }
if (Get-Command python -ErrorAction SilentlyContinue) { python examples\python\use.py }
