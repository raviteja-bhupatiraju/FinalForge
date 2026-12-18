<#
.SYNOPSIS
    Release build of Final Forge for Windows (x86_64-pc-windows-msvc), natively, with the shipping settings.

.DESCRIPTION
    Right-click this file > Run with PowerShell, or run it from a PowerShell prompt: no arguments are needed.  The defaults are the ones to ship:
    fat LTO, one code generation unit, the Visual C++ runtime linked statically (as scripts\build-installer.ps1 does),
    the terminal front end (feature "tui") included, and the tiny launcher final-forge-tui.exe beside it, so that
    `final-forge-tui.exe` starts the terminal IDE in Windows Terminal (it is `final-forge.exe --widgetset=tui`).

    The build has its own target folder (target-win), so it never collides with the WSL or dn1 builds, and a log is
    written to target-win\release-build.log.  It is long (fat LTO is single-threaded at the end): expect tens of minutes.

    Output: target-win\x86_64-pc-windows-msvc\release\final-forge.exe and final-forge-tui.exe

.PARAMETER NoTui
    Leave the terminal front end and its launcher out.
.PARAMETER NativeCpu
    Opt-in: tune for this machine's CPU (target-cpu=native).  Not for a build you give to other machines.
.PARAMETER Jobs
    Cargo's job count (default: from the number of processors and the free memory).
#>
[CmdletBinding()]
param(
    [switch]$NoTui,
    [switch]$NativeCpu,
    [int]$Jobs = 0
)

$ErrorActionPreference = "Stop"
$Root   = Split-Path -Parent $PSScriptRoot
$Target = "x86_64-pc-windows-msvc"
$OutDir = Join-Path $Root "target-win"
$Log    = Join-Path $OutDir "release-build.log"
$Exe    = Join-Path $OutDir "$Target\release\final-forge.exe"
$Tui    = Join-Path $OutDir "$Target\release\final-forge-tui.exe"

# Started from Explorer (Run with PowerShell): the window closes when the script ends, so wait for Enter to let the result be read.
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
    Set-Location $Root

    # MSVC (the linker and the Windows SDK libraries): found with vswhere.
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (-not (Test-Path $vswhere)) { Fail "Visual Studio Build Tools were not found: install the 'Desktop development with C++' workload." }
    $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $vs) { Fail "The MSVC C++ tools (x86/x64) are not installed: add them in the Visual Studio Installer." }
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { Fail "cargo is not on the PATH: install Rust with rustup (https://rustup.rs) and open a new window." }

    # Cargo's jobs: each big LTO compile takes a few GB, so the free memory limits them.
    if ($Jobs -le 0) {
        $freeGB = (Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1MB
        $Jobs = [Math]::Max(2, [Math]::Min([Environment]::ProcessorCount, [int][Math]::Floor($freeGB / 2.5)))
    }

    New-Item -ItemType Directory -Force $OutDir | Out-Null

    # What was built, for About and --version: the commit (plus -dirty) and the UTC date; a folder without Git history
    # (a copied source tree) gets local-<date>, so About never says the build is unknown.
    if (-not $env:FINAL_FORGE_BUILD_ID) {
        $day = (Get-Date).ToUniversalTime().ToString('yyyyMMdd')
        $sha = $null; $dirty = ""
        # Only in a Git checkout, and never fatal: Windows PowerShell turns git's complaint into a stopping error.
        if ((Test-Path (Join-Path $Root '.git')) -and (Get-Command git -ErrorAction SilentlyContinue)) {
            $ErrorActionPreference = 'Continue'
            $sha = (& git -C $Root rev-parse --short=12 HEAD 2>$null | Select-Object -First 1)
            if ($sha -and (& git -C $Root status --porcelain 2>$null)) { $dirty = "-dirty" }
            $ErrorActionPreference = 'Stop'
            $global:LASTEXITCODE = 0
        }
        $env:FINAL_FORGE_BUILD_ID = if ($sha) { "$sha$dirty-$day" } else { "local-$day" }
    }

    # The shipping settings go in through the environment, so Cargo.toml keeps its own defaults.
    $env:CARGO_TARGET_DIR                = $OutDir
    $env:CARGO_PROFILE_RELEASE_LTO       = "fat"
    $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS = "1"
    $env:CARGO_PROFILE_RELEASE_INCREMENTAL   = "false"
    $flags = "-C target-feature=+crt-static"
    if ($NativeCpu) { $flags += " -C target-cpu=native" }
    $env:RUSTFLAGS = $flags

    $tuiPackage = if ($NoTui) { "" } else { "-p final-forge-tui" }
    $features = if ($NoTui) { "" } else { "--features final-forge/tui" }
    $cargoArgs = "build --release --locked --target $Target -p final-forge $tuiPackage $features -j $Jobs".Replace("  ", " ")

    Write-Host "Final Forge release build"                          -ForegroundColor Cyan
    Write-Host "  cargo $cargoArgs"
    Write-Host "  RUSTFLAGS=$flags   jobs=$Jobs   target folder: $OutDir"
    Write-Host "  log: $Log"
    Write-Host "This takes a while (fat LTO). Leave the window open." -ForegroundColor Yellow

    # rustc now and then crashes (access violation) in the big LTO compiles: run the build again, up to three times.
    # cmd merges stderr (cargo's progress) so PowerShell 5.1 does not show it as errors.
    $ok = $false
    for ($attempt = 1; $attempt -le 3 -and -not $ok; $attempt++) {
        if ($attempt -gt 1) { Write-Host "Build attempt $attempt of 3 ..." -ForegroundColor Yellow }
        & cmd /c "cargo $cargoArgs 2>&1" | Tee-Object -FilePath $Log -Append | Out-Host
        $ok = ($LASTEXITCODE -eq 0)
    }
    if (-not $ok) { Fail "cargo build failed (see $Log)." }
    foreach ($f in @($Exe) + @(if (-not $NoTui) { $Tui })) { if (-not (Test-Path $f)) { Fail "The build finished but $f is not there." } }

    $mb = [Math]::Round((Get-Item $Exe).Length / 1MB, 1)
    Write-Host ""
    Write-Host "Built: $Exe ($mb MB)" -ForegroundColor Green
    if (-not $NoTui) { Write-Host "Built: $Tui ($([Math]::Round((Get-Item $Tui).Length / 1KB)) KB)" -ForegroundColor Green }

    # Sanity check: the program answers --version (it is a windowed program: its answer goes to a file here).
    $out = Join-Path $OutDir "version.txt"
    $p = Start-Process -FilePath $Exe -ArgumentList "--version" -Wait -PassThru -NoNewWindow -RedirectStandardOutput $out
    if ($p.ExitCode -ne 0) { Fail "$Exe --version exited with code $($p.ExitCode)." }
    $answer = (Get-Content $out -ErrorAction SilentlyContinue) -join " "
    Write-Host "  --version: $answer"

    Write-Host ""
    Write-Host "Run the IDE:           $Exe"
    if (-not $NoTui) {
        Write-Host "Run it in a terminal:  open Windows Terminal, make it large (160 x 48 or more), then run:"
        Write-Host "                       & `"$Tui`""
    }
    Finish 0
}
catch {
    Write-Host $_.Exception.Message -ForegroundColor Red
    Finish 1
}
