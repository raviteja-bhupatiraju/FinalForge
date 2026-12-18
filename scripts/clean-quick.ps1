<#
.SYNOPSIS
  Removes what the quick build (build-installer.ps1 -Quick) made, so the next one starts from nothing.

.DESCRIPTION
  Removes:
    target\release-fast   the quick build's compiler output (the IDE with the release-fast profile)
    dist\quick            the staged, runnable copy of the quick build
  Never touches target\release (the full release build, the data packages' DLLs), installer\stage or dist\installer.

.PARAMETER All          Also remove the -Fast build's compiler output (target\fastrel) and its installer
                        (dist\installer\*-fast.exe).
.PARAMETER KillRunning  Stop a Final Forge running from dist\quick or from one of the folders above.
                        Without it, the script stops and says what runs.
.PARAMETER DryRun       Only list what would be removed.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\clean-quick.ps1
#>
param(
    [switch]$All,
    [switch]$KillRunning,
    [switch]$DryRun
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
$targets = @((Join-Path $Root "target\release-fast"), (Join-Path $Root "dist\quick"))
if ($All) {
    $targets += (Join-Path $Root "target\fastrel")
    $targets += @(Get-ChildItem (Join-Path $Root "dist\installer") -Filter "*-fast.exe" -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
}
$targets = @($targets | Where-Object { Test-Path $_ })
if (-not $targets.Count) { Write-Host "Nothing to clean."; return }

$running = @(Get-Process -ErrorAction SilentlyContinue | Where-Object {
    $path = $_.Path
    $path -and @($targets | Where-Object { $path.StartsWith($_, [StringComparison]::OrdinalIgnoreCase) }).Count
})
if ($running.Count) {
    $list = ($running | ForEach-Object { "pid $($_.Id): $($_.Path)" }) -join "`n  "
    if ($KillRunning -and -not $DryRun) {
        Write-Host "Stopping:`n  $list" -ForegroundColor Yellow
        $running | Stop-Process -Force
        Start-Sleep -Seconds 1
    } elseif (-not $DryRun) {
        throw "A program runs from a folder to clean:`n  $list`nClose it, or rerun with -KillRunning."
    }
}

foreach ($t in $targets) {
    $item = Get-Item $t
    $mb = if ($item.PSIsContainer) { [math]::Round(((Get-ChildItem $t -Recurse -File -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum) / 1MB, 1) } else { [math]::Round($item.Length / 1MB, 1) }
    if ($DryRun) { Write-Host ("Would remove {0} ({1} MB)" -f $t, $mb); continue }
    Remove-Item $t -Recurse -Force
    Write-Host ("Removed {0} ({1} MB)" -f $t, $mb)
}
