# Builds the Python extension module (dist\craw_ext.pyd; import craw_ext).
#   scripts\build.ps1 [-Profile release|debug]      (release is the default)
# Final Forge runs the same script for Build; set $env:CRAW to the craw executable if it is not on the PATH.
# python must be on the PATH (or set $env:PYO3_PYTHON): PyO3 reads its build settings from it, and the
# build links against its python3.lib (the stable ABI library).
#
# craw has no library build, so this does in two steps what `craw build` does for a program:
#   1. `craw build` fetches and builds pyo3 (craw.toml [dependencies]) into src\.craw\deps-<profile>\, writes
#      src\.craw\craw_ext.rs (the Rust of the project, with src\rust\*.rs as modules) and compiles it as a
#      program: that checks the whole project, and caches the Craw runtime (an rlib, craw_rt) in craw's cache folder;
#   2. rustc compiles the same file again as a cdylib against that runtime and those crates: the PyO3
#      `#[pymodule]` of src\rust\py_api.rs becomes the DLL's PyInit_craw_ext. The program's own `main` is unused.
param([ValidateSet('release', 'debug')][string]$Profile = 'release')
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)

$craw = if ($env:CRAW) { $env:CRAW } else { 'craw' }
if ($Profile -eq 'debug') { $crawFlags = @('--debug'); $rustcFlags = @('-C', 'opt-level=0', '-C', 'debuginfo=1') }
else { $crawFlags = @(); $rustcFlags = @('-C', 'opt-level=3', '-C', 'codegen-units=16') }

& $craw build @crawFlags 'src\craw_ext.craw'
if ($LASTEXITCODE -ne 0) { throw 'craw build failed' }

$cache = if ($env:CRAW_CACHE) { $env:CRAW_CACHE } elseif ($env:LOCALAPPDATA) { Join-Path $env:LOCALAPPDATA 'Craw\cache' } else { Join-Path $HOME '.cache\craw' }
$runtime = Get-ChildItem (Join-Path $cache "rt-$Profile-*\libcraw_rt.rlib") -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $runtime) { throw "the Craw runtime (rt-$Profile-*\libcraw_rt.rlib) is not in $cache" }
$deps = "src\.craw\deps-$Profile\target\$Profile\deps"
$pyo3 = Get-ChildItem "$deps\libpyo3-*.rlib" -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $pyo3) { throw "pyo3 was not built ($deps\libpyo3-*.rlib): see [dependencies] in craw.toml" }

# python3.lib (the import library of the stable ABI) is in the libs folder of the Python that PyO3 found.
$python = if ($env:PYO3_PYTHON) { $env:PYO3_PYTHON } else { 'python' }
$libs = Join-Path (& $python -c 'import sys; print(sys.base_prefix)') 'libs'

New-Item -ItemType Directory -Force dist | Out-Null
& rustc 'src\.craw\craw_ext.rs' --crate-type cdylib --crate-name craw_ext --edition=2024 `
    --extern "craw_rt=$($runtime.FullName)" --extern "pyo3=$($pyo3.FullName)" -L "dependency=$deps" -L "native=$libs" `
    @rustcFlags --cap-lints allow --out-dir dist
if ($LASTEXITCODE -ne 0) { throw 'rustc failed' }

# Python imports craw_ext.pyd: the DLL under another name (its import library and exports file are not needed).
Move-Item dist\craw_ext.dll dist\craw_ext.pyd -Force
Get-Item dist\craw_ext.pyd | ForEach-Object { "$($_.FullName)  $($_.Length) bytes" }
