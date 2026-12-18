<#
.SYNOPSIS
  Generates THIRD-PARTY-NOTICES.txt at the repository root (REL-02) on Windows, with no WSL and no bash.

.DESCRIPTION
  Same result as scripts/third-party-notices.sh: the licenses of everything Final Forge links (cargo-about with about.toml
  and about.hbs, for the IDE, the data package and the C API) plus the parts cargo does not list.  Needs network access to
  crates.io.  Installs cargo-about (and cargo-deny, for the license policy check in deny.toml) with --locked when they
  are missing.  build-installer.ps1 runs this script itself when the file is missing.  Re-run it whenever a Cargo.lock
  changes and check the result in.

.PARAMETER Force        Make the file again even if it exists.
.PARAMETER NoPolicy     Skip the cargo-deny license check.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\third-party-notices.ps1 -Force
#>
param(
    [switch]$Force,
    [switch]$NoPolicy
)

# Keep the window open at the end: this script runs itself once more inside this wrapper, then says Done or FAILED and
# waits for a key press (so a double-click launch does not close the window before the result can be read).
# Skipped when FF_NO_PAUSE is set, when called from another of these scripts, or when input is redirected (CI).
if (-not $env:FF_PAUSE_INNER -and -not $env:FF_NO_PAUSE) {
    $env:FF_PAUSE_INNER = "1"
    $global:LASTEXITCODE = 0
    $ffCode = 0
    try {
        & $PSCommandPath @PSBoundParameters
        if (-not $?) { $ffCode = if ($LASTEXITCODE) { $LASTEXITCODE } else { 1 } }
    } catch {
        Write-Host ""
        Write-Host "FAILED: $($_.Exception.Message)" -ForegroundColor Red
        $ffCode = 1
    } finally {
        Remove-Item Env:FF_PAUSE_INNER -ErrorAction SilentlyContinue
    }
    Write-Host ""
    if ($ffCode -eq 0) { Write-Host "DONE. Nothing failed." -ForegroundColor Green } else { Write-Host "FAILED (exit code $ffCode). Read the messages above." -ForegroundColor Red }
    if (-not [Console]::IsInputRedirected) {
        Write-Host "Press any key to close this window..."
        try { [void][Console]::ReadKey($true) } catch { Read-Host "Press Enter to close" | Out-Null }
    }
    exit $ffCode
}

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
$Out  = Join-Path $Root "THIRD-PARTY-NOTICES.txt"
if ((Test-Path $Out) -and -not $Force) { Write-Host "THIRD-PARTY-NOTICES.txt exists (use -Force to make it again)."; exit 0 }

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw "cargo is not on the PATH (install Rust from https://rustup.rs)" }

# A cargo command; its progress on stderr is not an error.
function Invoke-Cargo([string[]]$CargoArgs) {
    $eap = $ErrorActionPreference; $ErrorActionPreference = "Continue"
    try { & cargo @CargoArgs 2>&1 | ForEach-Object { Write-Host "$_" } } finally { $ErrorActionPreference = $eap }
    if ($LASTEXITCODE) { throw "cargo $($CargoArgs -join ' ') failed (exit $LASTEXITCODE)" }
}
function Test-CargoTool([string]$name) {
    $eap = $ErrorActionPreference; $ErrorActionPreference = "Continue"
    try { & cargo $name --version 2>&1 | Out-Null; return ($LASTEXITCODE -eq 0) } finally { $ErrorActionPreference = $eap }
}

if (-not (Test-CargoTool "about")) {
    Write-Host "Installing cargo-about (a few minutes, once)..." -ForegroundColor Cyan
    Invoke-Cargo @("install", "cargo-about", "--locked", "--features", "cli")
}
if (-not $NoPolicy -and -not (Test-CargoTool "deny")) {
    Write-Host "Installing cargo-deny (a few minutes, once; -NoPolicy skips it)..." -ForegroundColor Cyan
    Invoke-Cargo @("install", "cargo-deny", "--locked")
}

Push-Location $Root
$tmp = Join-Path ([IO.Path]::GetTempPath()) ("ff-notices-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    $manifests = @("crates/final-forge/Cargo.toml", "packages/data/Cargo.toml", "bindings/capi/Cargo.toml")
    if (-not $NoPolicy) {
        foreach ($m in $manifests) { Write-Host "License policy: $m" -ForegroundColor Cyan; Invoke-Cargo @("deny", "--manifest-path", $m, "check", "licenses") }
    }
    # The root workspace with the IDE's features, the data package and the C API each have their own Cargo.lock.
    $parts = @{}
    foreach ($p in @(@("ide", $manifests[0]), @("data", $manifests[1]), @("capi", $manifests[2]))) {
        $file = Join-Path $tmp "$($p[0]).txt"
        Write-Host "Licenses: $($p[1])" -ForegroundColor Cyan
        Invoke-Cargo @("about", "generate", "-c", "about.toml", "--manifest-path", $p[1], "--output-file", $file, "about.hbs")
        $parts[$p[0]] = [IO.File]::ReadAllText($file, [Text.Encoding]::UTF8).TrimEnd()
    }
    function Read-Text([string]$rel) { [IO.File]::ReadAllText((Join-Path $Root $rel), [Text.Encoding]::UTF8).TrimEnd() }
    $version = (Select-String -Path "crates\final-forge\Cargo.toml" -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    $hash = "#" * 80
    $dash = "-" * 80
    $t = New-Object System.Collections.Generic.List[string]
    $t.Add("Final Forge ${version}: third-party notices"); $t.Add("")
    $t.Add("Final Forge itself is licensed under the MIT license (LICENSE-MIT).")
    $t.Add("It contains and is built from the software listed below.  Where a license requires that the source of a component")
    $t.Add("be available, it is part of the CCL folder installed beside Final Forge (ccl/) or is named with the component.")
    $t.Add("")
    foreach ($sec in @(
        @("# Part 1: the IDE (final-forge) and its Rust dependencies", $parts["ide"]),
        @("# Part 2: the data package (ccl_data.dll / libccl_data.so)", $parts["data"]),
        @("# Part 3: the C API (ccl, shipped with the prebuilt CCL runtime and the Craw tools)", $parts["capi"]))) {
        $t.Add($hash); $t.Add($sec[0]); $t.Add($hash); $t.Add($sec[1]); $t.Add("")
    }
    $t.Add($hash); $t.Add("# Part 4: components cargo does not list"); $t.Add($hash); $t.Add("")
    $t.Add("Lucide icons (about 1,900 icons compiled into the IDE and CCL; crates/ccl/src/icons/lucide.rs)"); $t.Add($dash)
    $t.Add((Read-Text "crates\ccl\assets\icons\lucide\LICENSE")); $t.Add("")
    $t.Add("tree-sitter-nim (vendored grammar, crates/tree-sitter-nim; MPL-2.0)"); $t.Add($dash)
    $t.Add("Its source is part of the CCL folder installed beside Final Forge (ccl/crates/tree-sitter-nim) and is available")
    $t.Add("from the project's source repository.  License files: LICENSE-MIT.txt and LICENSE-MPL-2.0.txt in that folder."); $t.Add("")
    $t.Add((Read-Text "crates\tree-sitter-nim\LICENSE-MPL-2.0.txt")); $t.Add("")
    $t.Add("SQLite (bundled by libsqlite3-sys in the data package and the IDE)"); $t.Add($dash)
    $t.Add("SQLite is in the public domain (https://www.sqlite.org/copyright.html)."); $t.Add("")
    $t.Add("Tree-sitter grammars and zstd (C sources compiled by their -sys crates)"); $t.Add($dash)
    $t.Add("The C parts of the tree-sitter grammar crates and of zstd-sys are covered by the license of the crate that")
    $t.Add("contains them, listed above.")
    [IO.File]::WriteAllText($Out, (($t -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
    Write-Host ("wrote {0} ({1:N0} bytes)" -f $Out, (Get-Item $Out).Length) -ForegroundColor Green
} finally {
    Pop-Location
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
