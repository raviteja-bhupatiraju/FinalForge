<#
.SYNOPSIS
    Builds Final Forge on this machine, then starts it.  -Server builds on the build server instead; -NoBuild starts
    the newest build already on disk.

.DESCRIPTION
    Run it from a PowerShell prompt or right-click > Run with PowerShell.  Anything it does not know is passed to
    Final Forge, so `.\scripts\run.ps1 C:\Code\MyProject` opens that project.

    The builds it looks at, newest file wins:
      dist\quick\FinalForge\final-forge.exe                 scripts\build-installer.ps1 -Quick
      target-win\x86_64-pc-windows-msvc\release\            scripts\build-release.ps1 (the shipping build)
      target\release-fast\final-forge.exe                   a local quick build
      dist\dn1\windows-release\final-forge.exe              dn1-build release (the cross build from the server)

    (default)    build first on this machine with scripts\build-release.ps1 (MSVC, the shipping settings); then
                 start it.
    -NativeCpu   build for this machine's CPU (the result will not run on other machines).
    -Server      build on the build server instead: the Windows cross build (`dn1-build release` through WSL).
                 It has no CCL beside it, so it uses this repository's.
    -NoBuild     do not build: start the newest build already on disk.
    -NoRun       build only.
    -Tui         the terminal IDE in this console (`--widgetset=tui`).
    -Widgetset   any other front end by name (win32, qt, gtk, text ...).
    -List        shows the builds it found, with their age, and starts nothing.
    -Exe         a final-forge.exe of your own instead of the newest one.
#>
[CmdletBinding()]
param(
    [switch]$NoBuild,
    [switch]$Server,
    [switch]$NativeCpu,
    [switch]$NoRun,
    [switch]$Tui,
    [string]$Widgetset,
    [switch]$List,
    [string]$Exe,
    [Parameter(ValueFromRemainingArguments = $true)] [string[]]$Rest
)
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot

function Build-Native {
    $flags = @()
    if ($NativeCpu) { $flags += '-NativeCpu' }
    & (Join-Path $PSScriptRoot 'build-release.ps1') @flags
    if ($LASTEXITCODE) { throw "build-release.ps1 failed (exit $LASTEXITCODE)" }
}

function Build-Server {
    if (-not (Get-Command wsl.exe -ErrorAction SilentlyContinue)) {
        throw 'The server build needs WSL (it calls dn1-build). Leave out -Server to build on this machine.'
    }
    $linuxRoot = (& wsl.exe -e wslpath -a $Root).Trim()
    & wsl.exe -e bash -lc "cd '$linuxRoot' && dn1-build release"
    if ($LASTEXITCODE) { throw "dn1-build release failed (exit $LASTEXITCODE)" }
}

function Find-Builds {
    @(
        'dist\quick\FinalForge\final-forge.exe'
        'target-win\x86_64-pc-windows-msvc\release\final-forge.exe'
        'target\release-fast\final-forge.exe'
        'dist\dn1\windows-release\final-forge.exe'
    ) | ForEach-Object { Join-Path $Root $_ } | Where-Object { Test-Path $_ } |
        ForEach-Object { Get-Item $_ } | Sort-Object LastWriteTime -Descending
}

if (-not $List -and -not $Exe -and -not $NoBuild) {
    if ($Server) { Build-Server } else { Build-Native }
    if ($NoRun) { return }
}
$candidates = Find-Builds

if ($List) {
    if (-not $candidates) { Write-Host 'No build found. Run .\scripts\run.ps1 to build one.'; return }
    $candidates | ForEach-Object {
        $age = [int]((Get-Date) - $_.LastWriteTime).TotalHours
        '{0,-80} {1:yyyy-MM-dd HH:mm}  ({2} h old)' -f $_.FullName.Substring($Root.Length + 1), $_.LastWriteTime, $age
    }
    return
}

if ($Exe) {
    if (-not (Test-Path $Exe)) { throw "No such file: $Exe" }
    $target = Get-Item $Exe
} elseif ($candidates) {
    $target = $candidates | Select-Object -First 1
} else {
    throw 'No Final Forge build found.'
}

$arguments = @()
if ($Tui) { $arguments += '--widgetset=tui' } elseif ($Widgetset) { $arguments += "--widgetset=$Widgetset" }
if ($Rest) { $arguments += $Rest }

$age = [int]((Get-Date) - $target.LastWriteTime).TotalHours
Write-Host ("Starting {0}  (built {1:yyyy-MM-dd HH:mm}, {2} h ago)" -f $target.FullName, $target.LastWriteTime, $age) -ForegroundColor Cyan
if ($age -gt 24 -and -not $Exe) { Write-Host 'This build is old. Run .\scripts\run.ps1 without -NoBuild to build the current source first.' -ForegroundColor Yellow }

if ($Tui -or $Widgetset -eq 'tui' -or $Widgetset -eq 'text') {
    & $target.FullName @arguments          # a console front end: it uses this console and ends with it
} else {
    $start = @{ FilePath = $target.FullName; WorkingDirectory = $target.DirectoryName }
    if ($arguments.Count -gt 0) { $start.ArgumentList = $arguments }   # Start-Process rejects an empty list
    Start-Process @start
}
