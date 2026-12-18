# Builds the shared library (dist\mathlib.dll and its import library mathlib.dll.lib) and copies them next to the examples.
#   scripts\build.ps1 [-Profile release|debug]      (release is the default)
# Final Forge runs the same script for Build; set $env:CRAW to the craw executable if it is not on the PATH.
#
# craw has no library build, so this does in two steps what `craw build` does for a program:
#   1. `craw build` writes src\.craw\mathlib.rs (the Rust of the project, with src\rust\c_api.rs as a module)
#      and compiles it as a program: that checks the whole project, and caches the Craw runtime (an rlib,
#      craw_rt) in craw's cache folder;
#   2. rustc compiles the same file again as a cdylib against that runtime: the #[no_mangle] extern "C"
#      functions of c_api.rs become the DLL's exports. The program's own `main` is unused.
param([ValidateSet('release', 'debug')][string]$Profile = 'release')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)

$craw = if ($env:CRAW) { $env:CRAW } else { 'craw' }
if ($Profile -eq 'debug') { $crawFlags = @('--debug'); $rustcFlags = @('-C', 'opt-level=0', '-C', 'debuginfo=1') }
else { $crawFlags = @(); $rustcFlags = @('-C', 'opt-level=3', '-C', 'codegen-units=16') }

& $craw build @crawFlags 'src\mathlib.craw'
if ($LASTEXITCODE -ne 0) { throw 'craw build failed' }

$cache = if ($env:CRAW_CACHE) { $env:CRAW_CACHE } elseif ($env:LOCALAPPDATA) { Join-Path $env:LOCALAPPDATA 'Craw\cache' } else { Join-Path $HOME '.cache\craw' }
$runtime = Get-ChildItem (Join-Path $cache "rt-$Profile-*\libcraw_rt.rlib") -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $runtime) { throw "the Craw runtime (rt-$Profile-*\libcraw_rt.rlib) is not in $cache" }

New-Item -ItemType Directory -Force dist | Out-Null
& rustc 'src\.craw\mathlib.rs' --crate-type cdylib --crate-name mathlib --edition=2024 `
    --extern "craw_rt=$($runtime.FullName)" @rustcFlags --cap-lints allow --out-dir dist
if ($LASTEXITCODE -ne 0) { throw 'rustc failed' }

foreach ($folder in 'examples\c', 'examples\python') {
    Copy-Item dist\mathlib.dll, dist\mathlib.dll.lib $folder -Force
}
Get-Item dist\mathlib.dll | ForEach-Object { "$($_.FullName)  $($_.Length) bytes" }
