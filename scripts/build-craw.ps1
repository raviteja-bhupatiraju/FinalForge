<#
.SYNOPSIS
    Builds and tests Craw (the compiler Final Forge runs as craw.exe) natively on Windows, so the next installer or IDE
    run uses the latest Craw.

.DESCRIPTION
    Run it from a PowerShell prompt, or right-click > Run with PowerShell; no arguments are needed.

    1. Finds the Craw folder: $env:CRAW_SRC, else the sibling folder of this repository (C:\Code\Craw).
    2. Builds <Craw>\target\release\craw.exe the way scripts\build-installer.ps1 does (release, `--bin craw`, the Visual C++
       runtime linked statically), so the installer sees it as up to date and ships exactly this build.  rustc can crash
       on Craw (SIGSEGV, see its README): the build is retried up to 3 times.
    3. Runs Craw's tests (`cargo test`, debug profile, its own target folder state), unless -SkipTests.
       -Network adds the ignored tests that download crates from crates.io (the crate support of `craw build`).
    4. Sanity check: the built craw.exe answers `craw repl --capabilities`.
    5. -Install copies craw.exe into the installed Final Forge (<-Dest>, default
       %LOCALAPPDATA%\Programs\FinalForge\craw), so the IDE you already have uses it.  Close Final Forge first: a running
       craw.exe cannot be replaced.

    A log is written to <Craw>\craw-build.log (build) and <Craw>\craw-test.log (tests).

    The build for this is native; builds on dn1 (dn1-build release in the Craw folder) are quick Windows cross-builds for trying
    things, not the binary to ship.

.PARAMETER SkipTests
    Build only.
.PARAMETER Network
    Also run the ignored tests that need crates.io.
.PARAMETER Install
    Copy the built craw.exe into the installed Final Forge.
.PARAMETER Dest
    Where -Install copies to (default %LOCALAPPDATA%\Programs\FinalForge\craw).
.PARAMETER Jobs
    Cargo's job count (default: from the number of processors).
#>
[CmdletBinding()]
param(
    [switch]$SkipTests,
    [switch]$Network,
    [switch]$Install,
    [string]$Dest = "",
    [int]$Jobs = 0
)

$ErrorActionPreference = "Stop"
$Root    = Split-Path -Parent $PSScriptRoot
$CrawSrc = if ($env:CRAW_SRC) { $env:CRAW_SRC } else { Join-Path (Split-Path -Parent $Root) "Craw" }
$Exe     = Join-Path $CrawSrc "target\release\craw.exe"
$BuildLog = Join-Path $CrawSrc "craw-build.log"
$TestLog  = Join-Path $CrawSrc "craw-test.log"
if ($Jobs -le 0) { $Jobs = [Math]::Max(1, [Math]::Min([Environment]::ProcessorCount, 16)) }
if (-not $Dest) { $Dest = Join-Path $env:LOCALAPPDATA "Programs\FinalForge\craw" }

function Test-FromExplorer {
    try {
        $parent = (Get-CimInstance Win32_Process -Filter "ProcessId=$PID").ParentProcessId
        return ((Get-Process -Id $parent -ErrorAction Stop).ProcessName -eq "explorer")
    } catch { return $false }
}
function Finish([int]$Code) {
    if (Test-FromExplorer) { Write-Host ""; Read-Host "Press Enter to close" | Out-Null }
    exit $Code
}
function Fail([string]$Message) { Write-Host $Message -ForegroundColor Red; Finish 1 }

try {
    if (-not (Test-Path $CrawSrc -PathType Container)) { Fail "The Craw folder was not found ($CrawSrc): set CRAW_SRC." }
    Set-Location $CrawSrc

    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path $vswhere)) { Fail "Visual Studio Build Tools were not found: install the 'Desktop development with C++' workload." }
    if (-not (& $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)) {
        Fail "The MSVC C++ tools (x86/x64) are not installed: add them in the Visual Studio Installer."
    }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Fail "cargo is not on the PATH: install Rust with rustup (https://rustup.rs) and open a new window." }

    # 1. Release build (same flags as scripts\build-installer.ps1, so the installer treats it as up to date).
    Write-Host "Craw: building $Exe (log: $BuildLog)" -ForegroundColor Cyan
    $savedFlags = $env:RUSTFLAGS
    $env:RUSTFLAGS = ("$savedFlags -C target-feature=+crt-static").Trim()
    $built = $false
    try {
        foreach ($try in 1..3) {
            & cargo build --release --bin craw -j $Jobs *> $BuildLog
            if (-not $LASTEXITCODE) { $built = $true; break }
            if (-not (Select-String -Path $BuildLog -Pattern 'SIGSEGV|STATUS_ACCESS_VIOLATION|0xc0000005' -Quiet)) { break }
            Write-Host "  rustc crashed (try $try of 3), building again" -ForegroundColor Yellow
        }
    } finally { $env:RUSTFLAGS = $savedFlags }
    if (-not $built) { Get-Content $BuildLog -Tail 25; Fail "The Craw build failed (see $BuildLog)." }
    $size = "{0:N1} MB" -f ((Get-Item $Exe).Length / 1MB)
    Write-Host "  built: $Exe ($size)" -ForegroundColor Green

    # 2. Sanity check: the executable starts and answers.
    & $Exe repl --capabilities *> $null
    if ($LASTEXITCODE) { Fail "craw.exe was built but does not answer craw repl --capabilities (exit $LASTEXITCODE)." }
    Write-Host "  craw repl --capabilities: ok" -ForegroundColor Green

    # 3. Tests.
    if (-not $SkipTests) {
        $testArgs = @("test", "-j", $Jobs)
        if ($Network) { $testArgs += @("--", "--include-ignored") }
        Write-Host "Craw: testing (cargo $($testArgs -join ' '); log: $TestLog)" -ForegroundColor Cyan
        & cargo @testArgs *> $TestLog
        $testExit = $LASTEXITCODE
        Select-String -Path $TestLog -Pattern '^test result:|FAILED|failed' | Select-Object -Last 12 | ForEach-Object { Write-Host "  $($_.Line)" }
        if ($testExit) { Fail "Craw tests failed (see $TestLog)." }
        Write-Host "  tests: ok$(if ($Network) { ' (with the crates.io tests)' })" -ForegroundColor Green
    }

    # 4. Install into the Final Forge that is already installed.
    if ($Install) {
        if (-not (Test-Path $Dest -PathType Container)) { Fail "-Install: $Dest does not exist (install Final Forge first, or pass -Dest)." }
        try { Copy-Item $Exe (Join-Path $Dest "craw.exe") -Force }
        catch { Fail "Could not replace $Dest\craw.exe ($($_.Exception.Message)): close Final Forge and any running craw.exe, then run again." }
        Write-Host "Installed: $Dest\craw.exe" -ForegroundColor Green
    } else {
        Write-Host "Not installed: run with -Install to copy it into $Dest, or run scripts\build-installer.ps1 (its Craw step reuses this build)." -ForegroundColor DarkGray
    }
    Finish 0
} catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    Finish 1
}
