<#
.SYNOPSIS
  Builds Final Forge's help (docs/out/html) and the CCL documentation (docs/out/html/ccl),
  two offline HTML sets, with a CHM project for each (docs/out/chm/FinalForge, docs/out/chm/CCL).  (The PDF and
  EPUB manuals are made by the IDE on the user's machine: Help > Build PDF Manual
  and Build EPUB Manual.)

.PARAMETER Test
  Also runs the generator's unit tests and the search check (needs node).

.PARAMETER Screenshots
  Takes the screenshots again first (docs/tools/capture-screenshots.ps1;
  needs the release build of Final Forge).

.PARAMETER Open
  Opens the help in the browser when done.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build-docs.ps1 -Test -Open
#>
param([switch]$Test, [switch]$Screenshots, [switch]$Open)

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
$Docs = Join-Path (Split-Path -Parent $PSScriptRoot) "docs"
$Manifest = Join-Path $Docs "gen\Cargo.toml"

if ($Screenshots) {
    & powershell -ExecutionPolicy Bypass -File (Join-Path $Docs "tools\capture-screenshots.ps1")
    if ($LASTEXITCODE) { throw "screenshots failed" }
}
if ($Test) {
    & cargo test --quiet --manifest-path $Manifest
    if ($LASTEXITCODE) { throw "the generator's tests failed" }
}

# The generator: reflection -> component reference, Markdown -> guides,
# search index, link check (exit code 1: broken links or
# missing pages).
& cargo run --quiet --manifest-path $Manifest -- build
if ($LASTEXITCODE) { throw "the help build failed (see the messages above)" }

if ($Test) {
    if (Get-Command node -ErrorAction SilentlyContinue) {
        & node (Join-Path $Docs "tools\check-search.js")
        if ($LASTEXITCODE) { throw "the search check failed" }
    } else {
        Write-Warning "node not found: the search check was skipped"
    }
}

$index = Join-Path $Docs "out\html\index.html"
Write-Host "Help: $index"
Write-Host "CCL documentation: $(Join-Path $Docs 'out\html\ccl\index.html')"
if ($Open) { Start-Process $index }
