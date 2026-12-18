# Builds the library, copies it next to the examples and runs the C and Python examples.
# The C example needs the MSVC compiler (run from a Developer PowerShell); without `cl` it is skipped.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

cargo build --release
if ($LASTEXITCODE) { throw 'cargo build failed' }
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$out = Join-Path $targetDir 'release'
Copy-Item (Join-Path $out '$ID.dll'), (Join-Path $out '$ID.dll.lib') examples

if (Get-Command cl -ErrorAction SilentlyContinue) {
    cl /nologo /I include examples\c\main.c /Fo:examples\main.obj /Fe:examples\main.exe examples\$ID.dll.lib
    if ($LASTEXITCODE) { throw 'cl failed' }
    & examples\main.exe
    if ($LASTEXITCODE) { throw 'the C example failed' }
} else {
    Write-Warning 'cl (MSVC) not found: the C example was not built.'
}
if (Get-Command python -ErrorAction SilentlyContinue) { python examples\python\use.py }
