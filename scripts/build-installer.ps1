<#
.SYNOPSIS
  Builds Final Forge's installer: dist\installer\FinalForge-Setup-<version>.exe.
  Restartable: a step that is done (its output newer than its inputs) is skipped.
  Self-test of the native-libs parsing (no build): $env:FF_NO_PAUSE = "1"; build-installer.ps1 -SelfTestNativeLibs

.DESCRIPTION
  Concurrency: the steps keep their order, but the work that does not depend on the IDE build runs beside it in a
  memory-aware background pool (below normal priority, so the IDE's fat-LTO build keeps the cores): the data package, the Net and
  Charts design libraries, the Craw tools, the prebuilt CCL runtime (bindings\capi, in target\par\capi) and CCL's source bundle
  (installer\stage-ccl).  Each cargo job has a target folder of its own, so no cargo lock is shared.  A step waits for its own
  pool item, and when an item failed the step does the work itself, in the foreground, as before.  The release settings
  (profile, fat LTO, one code generation unit, +crt-static, remapped paths) are not touched.  Signing runs -SignJobs files at once.
  -Plan shows the schedule; -Serial turns the pool off.

  Six steps, in order:
    build-ide    the release build of Final Forge            -> target\release\final-forge.exe and final-forge-tui.exe (the terminal IDE's launcher)
    build-data   the release build of the data package       -> target\release\ccl_data.dll
    build-net    (also the Charts package: ccl_design_ccl_charts.dll) the Net package's design-time library       -> target\release\ccl_design_ccl_net.dll
                 (a small generated crate, target\design\ccl-net, as scripts\build-windows-on-dn1.sh
                 step 2b makes it; the IDE loads it from beside its exe instead of building it)
    build-craw   the Craw tools, release: the one executable craw (craw repl, craw lsp and craw dap
                 are its modes) from the Craw folder: $env:CRAW_SRC, else the sibling folder of
                 this repository (C:\Code\Craw) -> <Craw>\target\release\craw.exe. rustc can crash
                 on Craw (SIGSEGV, see its README): the build is retried up to 3 times. No Craw
                 folder: a warning, and the installer gets no Craw tools. -NoCraw skips the step.
    stage        installer\stage: the exe, the data packages, the Craw tools (stage\craw), the help,
                 the README and ccl\ (CCL's source, bindings (Go, C API), packages, assets and samples:
                 what the IDE needs to build programs; it finds this copy beside its exe)
    installer    Inno Setup (ISCC) on installer\FinalForge.iss -> dist\installer\

  If a step fails, the message names it and the command that continues from it.

.PARAMETER From         Start at this step (build-ide, build-data, build-net, build-craw, stage, installer). Default: build-ide.
.PARAMETER To           Stop after this step. Default: installer.
.PARAMETER Force        Redo the steps even when they are up to date.
.PARAMETER KillRunning  Stop a Final Forge that runs from the target folder (it locks the files the
                        build replaces). Without it, the script asks you to close it.
.PARAMETER NoCraw       Leave the Craw tools out of the installer (no build-craw, nothing staged under craw\).
.PARAMETER Quick        The quickest build to try something: the IDE with the `release-fast` profile (opt-level 1, no LTO, 32 code
                        generation units, incremental, no symbols), staged into dist\quick\FinalForge (its own folder: the
                        installer's stage and the release build are not touched, and running it does not block them), no
                        installer, and Final Forge is started from there.  Never for a release.  Clean it with
                        scripts\clean-quick.ps1 (clean-quick.cmd).
.PARAMETER NoRun        With -Quick: build and stage, do not start Final Forge.
.PARAMETER Jobs         Cargo's job count (default: the number of logical processors).
.PARAMETER Nightly      Build the IDE with the nightly compiler and its parallel front end (-Zthreads=$FrontendThreads): the type
                        checking of one big crate runs on several threads instead of one.  Off by default: nightly can fail on
                        code that stable builds, and switching compilers rebuilds the IDE's target folder once each way.  The
                        data packages and the Craw tools always use the default toolchain.
.PARAMETER FrontendThreads  Threads of the nightly front end (default 8; more raises the memory use).
.PARAMETER Iscc         ISCC.exe, when it is not where Inno Setup puts it.
.PARAMETER SignTool     REL-19: the code-signing command, with $f for the file (default: $env:FINAL_FORGE_SIGNTOOL), for example
                        signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 /a $f
                        Every staged .exe/.dll, the setup program and the uninstaller are signed with it. Empty: nothing is signed
                        (the run ends with a NOT SIGNED line). The certificate and its password come from the environment.
.PARAMETER Serial       Debugging: no background work (every step builds in the foreground, in order, as before the pool existed), one signing job.
.PARAMETER Plan         Print what would run, and what would run at the same time, then stop (nothing is built, staged or changed).
.PARAMETER SignJobs     How many files are signed at once (default 4; 1 for a hardware token that cannot sign in parallel).
.PARAMETER CompressThreads  Opt-in: LZMA2 block threads of Inno Setup (default 1: one stream, the smallest installer). More threads compress
                        faster and make the installer a little larger.
.PARAMETER Fast         A quick test installer, never for a release: the IDE is built with the `fastrel` profile (no link-time
                        optimization, 16 code generation units, incremental; target\fastrel) instead of `release` (fat LTO, one
                        unit: one thread optimizes and generates the whole program, many minutes), the installer is named
                        FinalForge-Setup-<version>-fast.exe and compressed with lzma2/fast. The data packages and Craw tools are
                        built as always. Switching between -Fast and the normal build redoes the stage and installer steps by itself.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1
.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\build-installer.ps1 -From stage
#>
param(
    [ValidateSet("build-ide", "build-data", "build-net", "build-craw", "stage", "installer")][string]$From = "build-ide",
    [ValidateSet("build-ide", "build-data", "build-net", "build-craw", "stage", "installer")][string]$To = "installer",
    [switch]$Force,
    [switch]$KillRunning,
    [switch]$NoCraw,
    [switch]$Fast,
    [switch]$Quick,
    [switch]$NoRun,
    [switch]$SelfTestNativeLibs,
    [switch]$SelfTestParallel,
    [switch]$Serial,
    [switch]$Plan,
    [int]$SignJobs = 4,
    [int]$CompressThreads = 1,
    [int]$Jobs = [Environment]::ProcessorCount,
    [switch]$Nightly,
    [int]$FrontendThreads = 8,
    [string]$Iscc = "",
    [string]$SignTool = $env:FINAL_FORGE_SIGNTOOL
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
$Root   = Split-Path -Parent $PSScriptRoot
$InstallerDir = Join-Path $Root "installer"   # FinalForge.iss, and the stage it packs

# The system libraries rustc says a static library needs: the tokens after "native-static-libs:" (.lib names, /defaultlib:
# and -l forms), de-duplicated in order.  The text is whatever the capture holds, so the tokens may have been wrapped onto
# further lines; reading stops at the first token that is no library.  A list that is empty, short (rustc names about
# 45 libraries, 19 of them different) or lacking the basic Windows libraries throws: a truncated list makes every CCL link of a forms project fail (unresolved externals).
function Get-NativeStaticLibs([string]$Text) {
    $tokens = @($Text -split '\s+' | Where-Object { $_ })
    $at = [array]::IndexOf($tokens, 'native-static-libs:')
    if ($at -lt 0) { throw "rustc printed no native-static-libs line" }
    $libs = @()
    foreach ($t in $tokens[($at + 1)..($tokens.Count - 1)]) {
        if ($t -notmatch '^([\w.+-]+\.lib|/defaultlib:\S+|-l\S+)$') { break }
        if ($libs -notcontains $t) { $libs += $t }
    }
    $missing = @("kernel32.lib", "advapi32.lib", "userenv.lib", "ws2_32.lib", "ntdll.lib", "ole32.lib", "dwmapi.lib" | Where-Object { $libs -notcontains $_ })
    if ($libs.Count -lt 15 -or $missing.Count) { throw "rustc's native-static-libs list looks truncated ($($libs.Count) libraries, missing: $($missing -join ' ')): $($libs -join ' ')" }
    $libs
}

# True when the file holds a list that Get-NativeStaticLibs accepts (a missing, empty or short file is stale).
function Test-NativeLibsFile([string]$Path) {
    if (-not (Test-Path $Path)) { return $false }
    try { [void](Get-NativeStaticLibs ("native-static-libs: " + (Get-Content $Path -Raw))); $true } catch { $false }
}

# ---- the background pool ---------------------------------------------------------------
# Runs independent command lines beside the foreground work.  One scheduler runs in a runspace of this process and starts a
# cmd.exe per step (output to a log file, below normal priority); it admits a heavy item (a cargo build, Weight = its GB of
# memory) only while the free commit memory leaves room for it (rustc crashes with an access violation when Windows runs out),
# retries a step that matches .Retry (rustc crashes) up to 3 times, and copies the item's outputs when its steps are done.
# Item: @{ Name; Log; Weight; Dir; Env = @{}; Steps = @(@{ Cmd; OkBelow (exit codes below it pass, default 1); Retry (regex of
# the log that allows a retry); Log (own log file) }); Copies = @(@{ From; To }) }.  Light items (Weight <= 0.5) start at once.
$script:BgSchedulerText = @'
param($Items, $State, $MaxHeavy, $Headroom)
$ErrorActionPreference = "Continue"
function Stop-Tree([int]$id) { & cmd.exe /d /c "taskkill.exe /PID $id /T /F >nul 2>&1" }
function Get-FreeGB {
    try { [math]::Round((Get-CimInstance Win32_OperatingSystem).FreeVirtualMemory / 1MB, 1) } catch { 1000 }
}
function Start-Step($it) {
    $st = $it.Steps[$it.Idx]
    $log = if ($st.Log) { $st.Log } else { $it.Log }
    $mode = if ($st.Log -or $it.Idx -eq 0) { ">" } else { ">>" }
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName = $env:ComSpec
    $psi.Arguments = '/d /s /c "' + $st.Cmd + ' ' + $mode + ' "' + $log + '" 2>&1"'
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    if ($it.Dir) { $psi.WorkingDirectory = $it.Dir }
    foreach ($k in $it.Env.Keys) { $psi.EnvironmentVariables[$k] = [string]$it.Env[$k] }
    $p = [Diagnostics.Process]::Start($psi)
    try { $p.PriorityClass = [Diagnostics.ProcessPriorityClass]::BelowNormal } catch { }
    $State.Pids[$p.Id] = 1
    $it.Proc = $p
    $it.StepLog = $log
}
function Note([string]$m) { $State.Messages.Enqueue($m) }
function Finish-Item($it, [string]$result) {
    $State.Results[$it.Name] = $result
    $secs = [int]((Get-Date) - $it.Started).TotalSeconds
    Note ("{0}: {1} ({2}s)" -f $it.Name, $result, $secs)
}
$pending = New-Object Collections.Generic.List[object]
foreach ($i in $Items) { $i.Idx = 0; $i.Try = 1; $i.Proc = $null; $pending.Add($i) }
$running = New-Object Collections.Generic.List[object]
$freeAt = [datetime]::MinValue; $free = 1000
try {
    while ($pending.Count -or $running.Count) {
        if ($State.Cancel) { break }
        foreach ($it in $running.ToArray()) {
            if (-not $it.Proc.HasExited) { continue }
            $running.Remove($it) | Out-Null
            $rc = $it.Proc.ExitCode; $State.Pids.Remove($it.Proc.Id)
            $st = $it.Steps[$it.Idx]
            $okBelow = if ($st.OkBelow) { [int]$st.OkBelow } else { 1 }
            if ($rc -ge 0 -and $rc -lt $okBelow) {
                $it.Idx++; $it.Try = 1
                if ($it.Idx -lt $it.Steps.Count) { Start-Step $it; $running.Add($it); continue }
                try {
                    foreach ($c in $it.Copies) { [IO.File]::Copy($c.From, $c.To, $true) }
                    Finish-Item $it "ok"
                } catch { Finish-Item $it ("failed (copy: " + $_.Exception.Message + ")") }
            } elseif ($st.Retry -and $it.Try -lt 3 -and (Test-Path $it.StepLog) -and ([IO.File]::ReadAllText($it.StepLog) -match $st.Retry)) {
                $it.Try++; Note ("{0}: rustc crashed, run {1} of 3" -f $it.Name, ($it.Try - 1)); Start-Step $it; $running.Add($it)
            } else { Finish-Item $it ("failed (exit $rc, log " + $it.StepLog + ")") }
        }
        # Admit: the first pending items that fit.  A heavy item is held back while the free commit memory, less what the
        # heavy items started in the last minute are still going to take, would leave under $Headroom GB; one heavy item always runs.
        foreach ($it in $pending.ToArray()) {
            $heavy = @($running.ToArray() | Where-Object { $_.Weight -gt 0.5 })
            $ok = $true
            if ($it.Weight -gt 0.5 -and $heavy.Count) {
                if (((Get-Date) - $freeAt).TotalSeconds -gt 3) { $free = Get-FreeGB; $freeAt = Get-Date }
                $ramp = 0.0
                foreach ($h in $heavy) { if (((Get-Date) - $h.Started).TotalSeconds -lt 60) { $ramp += $h.Weight } }
                $ok = ($heavy.Count -lt $MaxHeavy) -and (($free - $ramp - $it.Weight) -ge $Headroom)
            }
            if (-not $ok) { continue }
            $pending.Remove($it) | Out-Null
            $it.Started = Get-Date
            try { Start-Step $it; $running.Add($it); Note ("{0}: started" -f $it.Name) }
            catch { Finish-Item $it ("failed to start: " + $_.Exception.Message) }
        }
        Start-Sleep -Milliseconds 400
    }
} finally {
    foreach ($it in $running.ToArray()) { if ($it.Proc -and -not $it.Proc.HasExited) { Stop-Tree $it.Proc.Id } }
    $State.Done = $true
}
'@

# Starts the pool; $null when there is nothing to run.
function Start-BgPool([object[]]$Items, [int]$MaxHeavy = 2, [double]$Headroom = 5.0) {
    if (-not $Items -or -not $Items.Count) { return $null }
    $state = [hashtable]::Synchronized(@{ Cancel = $false; Done = $false; Results = [hashtable]::Synchronized(@{}); Pids = [hashtable]::Synchronized(@{}); Messages = (New-Object 'Collections.Concurrent.ConcurrentQueue[string]') })
    $ps = [powershell]::Create()
    $ps.Runspace = [runspacefactory]::CreateRunspace()
    $ps.Runspace.Open()
    [void]$ps.AddScript($script:BgSchedulerText).AddArgument($Items).AddArgument($state).AddArgument($MaxHeavy).AddArgument($Headroom)
    @{ PS = $ps; Handle = $ps.BeginInvoke(); State = $state; Names = @($Items | ForEach-Object { $_.Name }) }
}

# Prints what the scheduler has reported since the last call.
function Show-BgMessages($pool) {
    if (-not $pool) { return }
    $m = $null
    while ($pool.State.Messages.TryDequeue([ref]$m)) { Write-Host "  [pool] $m" -ForegroundColor DarkGray }
}

# Waits for one item; returns "ok", a failure text, or $null when the pool has no such item.
function Wait-BgItem($pool, [string]$Name) {
    if (-not $pool -or $pool.Names -notcontains $Name) { return $null }
    $announced = $false
    while (-not $pool.State.Results.ContainsKey($Name)) {
        if ($pool.Handle.IsCompleted) { Show-BgMessages $pool; return "pool stopped" }
        if (-not $announced) { Write-Host "Waiting for the background work: $Name" -ForegroundColor DarkGray; $announced = $true }
        Show-BgMessages $pool
        Start-Sleep -Milliseconds 300
    }
    Show-BgMessages $pool
    $pool.State.Results[$Name]
}

# Waits for every item.
function Wait-BgPool($pool) {
    if (-not $pool) { return }
    while (-not $pool.Handle.IsCompleted) { Show-BgMessages $pool; Start-Sleep -Milliseconds 300 }
    Show-BgMessages $pool
}

# Stops the pool and every process it started (the whole trees), after a failure or an interrupt.
function Stop-BgPool($pool) {
    if (-not $pool) { return }
    $pool.State.Cancel = $true
    [void]$pool.Handle.AsyncWaitHandle.WaitOne(15000)
    foreach ($id in @($pool.State.Pids.Keys)) { & cmd.exe /d /c "taskkill.exe /PID $id /T /F >nul 2>&1" }
    try { $pool.PS.Runspace.Close(); $pool.PS.Dispose() } catch { }
}

# Runs $Script once per item in at most $Throttle threads (runspaces); the results come back in the order of the items.
# The first failure stops the rest and is thrown.
function Invoke-Parallel([object[]]$Items, [scriptblock]$Script, [int]$Throttle = 4) {
    if (-not $Items -or -not $Items.Count) { return @() }
    $pool = [runspacefactory]::CreateRunspacePool(1, [math]::Max(1, $Throttle))
    $pool.Open()
    $jobs = @($Items | ForEach-Object { $ps = [powershell]::Create(); $ps.RunspacePool = $pool; [void]$ps.AddScript($Script).AddArgument($_); @{ PS = $ps; Handle = $ps.BeginInvoke() } })
    try {
        $left = New-Object Collections.Generic.List[object]; foreach ($j in $jobs) { $left.Add($j) }
        while ($left.Count) {
            foreach ($j in @($left.ToArray() | Where-Object { $_.Handle.IsCompleted })) {
                $left.Remove($j) | Out-Null
                try { $j.Result = @($j.PS.EndInvoke($j.Handle)) } catch { throw $(if ($_.Exception.InnerException) { $_.Exception.InnerException } else { $_.Exception }) }
            }
            if ($left.Count) { Start-Sleep -Milliseconds 50 }
        }
        @($jobs | ForEach-Object { $_.Result })
    } finally {
        foreach ($j in $jobs) { if (-not $j.Handle.IsCompleted) { $j.PS.Stop() }; $j.PS.Dispose() }
        $pool.Close()
    }
}

# -SelfTestParallel: the pool and Invoke-Parallel on dummy command lines (no cargo, nothing built).
if ($SelfTestParallel) {
    $tmp = Join-Path ([IO.Path]::GetTempPath()) "ff-pool-test-$PID"
    New-Item -ItemType Directory -Path $tmp -Force | Out-Null
    $item = { param($n, $steps, $w, $copies) @{ Name = $n; Log = "$tmp\$n.log"; Weight = $w; Dir = $tmp; Env = @{ FF_TEST = "value-$n" }; Steps = $steps; Copies = $copies } }
    $slow = @(@{ Cmd = "ping -n 3 127.0.0.1 >nul" })
    $items = @(
        (& $item "a-ok"    @(@{ Cmd = "echo %FF_TEST%" }, @{ Cmd = "echo second" }) 3.0 @(@{ From = "$tmp\a-ok.log"; To = "$tmp\a-ok.copy" })),
        (& $item "b-slow"  $slow 3.0 @()),
        (& $item "c-fail"  @(@{ Cmd = "exit 3" }) 3.0 @()),
        (& $item "d-light" @(@{ Cmd = "robocopy $tmp $tmp\x /NJH /NJS /NFL /NDL" ; OkBelow = 8 }) 0.2 @()),
        (& $item "e-retry" @(@{ Cmd = "echo STATUS_ACCESS_VIOLATION & exit 1"; Retry = "STATUS_ACCESS_VIOLATION" }) 3.0 @()))
    $sw = [Diagnostics.Stopwatch]::StartNew()
    $pool = Start-BgPool $items 2 0
    Wait-BgPool $pool
    if ($pool.PS.Streams.Error.Count) { $pool.PS.Streams.Error | ForEach-Object { Write-Host "scheduler error: $_ at $($_.InvocationInfo.PositionMessage)" -ForegroundColor Red } }
    $r = $pool.State.Results
    $cases = [ordered]@{
        "ok item copied its output"   = { $r["a-ok"] -eq "ok" -and (Test-Path "$tmp\a-ok.copy") }
        "env reached the step"        = { (Get-Content "$tmp\a-ok.log" -Raw) -match "value-a-ok" -and (Get-Content "$tmp\a-ok.log" -Raw) -match "second" }
        "slow item ok"                = { $r["b-slow"] -eq "ok" }
        "failing item reported"       = { $r["c-fail"] -like "failed (exit 3*" }
        "robocopy code 1 passes"      = { $r["d-light"] -eq "ok" }
        "crash retried 3 times, then failed" = { $r["e-retry"] -like "failed (exit 1*" -and $pool.State.Done }
    }
    $failed = @($cases.Keys | Where-Object { $ok = & $cases[$_]; Write-Host ("{0,-5} {1}" -f $(if ($ok) { "ok" } else { "FAIL" }), $_); -not $ok })
    Stop-BgPool $pool
    # cancel: a long step is killed with its tree
    $long = Start-BgPool @((& $item "z-long" @(@{ Cmd = "ping -n 60 127.0.0.1 >nul" }) 3.0 @())) 2 0
    Start-Sleep -Seconds 2
    $pid0 = @($long.State.Pids.Keys)
    Stop-BgPool $long
    $gone = $pid0.Count -eq 1 -and -not (Get-Process -Id $pid0[0] -ErrorAction SilentlyContinue)
    Write-Host ("{0,-5} {1}" -f $(if ($gone) { "ok" } else { "FAIL" }), "cancel kills the process tree")
    if (-not $gone) { $failed += "cancel" }
    # Invoke-Parallel: order kept, runs at the same time, first failure thrown
    $t = [Diagnostics.Stopwatch]::StartNew()
    $res = Invoke-Parallel @(1, 2, 3, 4) { param($n) Start-Sleep -Milliseconds 1000; $n * 10 } 4
    $par = ($res -join ",") -eq "10,20,30,40" -and $t.Elapsed.TotalSeconds -lt 3.5
    Write-Host ("{0,-5} {1} ({2:N1}s for 4 x 1s)" -f $(if ($par) { "ok" } else { "FAIL" }), "Invoke-Parallel: order kept, parallel", $t.Elapsed.TotalSeconds)
    if (-not $par) { $failed += "parallel" }
    $thrown = $false
    try { [void](Invoke-Parallel @(1, 2) { param($n) if ($n -eq 2) { throw "boom $n" } ; Start-Sleep -Seconds 5 } 2) } catch { $thrown = $_.Exception.Message -match "boom 2" }
    Write-Host ("{0,-5} {1}" -f $(if ($thrown) { "ok" } else { "FAIL" }), "Invoke-Parallel: first failure thrown, rest stopped")
    if (-not $thrown) { $failed += "throw" }
    Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
    if ($failed.Count) { throw "self-test failed: $($failed -join ', ')" }
    Write-Host ("pool self-test ok ({0:N1}s)" -f $sw.Elapsed.TotalSeconds)
    $global:LASTEXITCODE = 0
    return
}

# -SelfTestNativeLibs: checks Get-NativeStaticLibs on wrapped, long, noisy, duplicated, empty and short input, then stops.
if ($SelfTestNativeLibs) {
    $names = "kernel32 advapi32 userenv ws2_32 ntdll gdi32 user32 shell32 winspool ole32 oleaut32 comdlg32 comctl32 imm32 dwmapi shcore uxtheme dbghelp bcrypt crypt32 msimg32 opengl32 secur32 setupapi shlwapi uuid version winmm".Split(" ") | ForEach-Object { "$_.lib" }
    $line = "note: native-static-libs: " + (($names + "gdi32.lib" + "/defaultlib:msvcrt") -join " ")
    $wrapped = ($line -replace '(.{1,100})\s+', "`$1`n").TrimEnd()
    $expect = ($names + "/defaultlib:msvcrt") -join " "
    $cases = [ordered]@{
        "single long line"   = { $line.Length -gt 300 -and (Get-NativeStaticLibs $line) -join " " -eq $expect }
        "wrapped lines"      = { $wrapped -match "`n" -and (Get-NativeStaticLibs $wrapped) -join " " -eq $expect }
        "text around it"     = { (Get-NativeStaticLibs "   Compiling ccl v0.1.0`nnote: link against the following native artifacts:`n$line`nwarning: x y z.lib`n    Finished release") -join " " -eq $expect }
        "duplicates"         = { (Get-NativeStaticLibs "$line kernel32.lib") -join " " -eq $expect -and @(Get-NativeStaticLibs $line).Count -eq 29 }
        "empty input"        = { try { Get-NativeStaticLibs ""; $false } catch { $_.Exception.Message -match "no native-static-libs" } }
        "no such line"       = { try { Get-NativeStaticLibs "Finished release"; $false } catch { $_.Exception.Message -match "no native-static-libs" } }
        "file: good"         = { $f = Join-Path ([IO.Path]::GetTempPath()) "nl-good-$PID.txt"; Set-Content $f ($expect) -Encoding ASCII; $r = Test-NativeLibsFile $f; Remove-Item $f; $r }
        "file: missing"      = { -not (Test-NativeLibsFile (Join-Path ([IO.Path]::GetTempPath()) "nl-missing-$PID.txt")) }
        "file: old 8 words"  = { $f = Join-Path ([IO.Path]::GetTempPath()) "nl-old-$PID.txt"; Set-Content $f "gdi32.lib kernel32.lib gdi32.lib winspool.lib user32.lib gdi32.lib user32.lib shell32.lib" -Encoding ASCII; $r = -not (Test-NativeLibsFile $f); Remove-Item $f; $r }
        "file: empty"        = { $f = Join-Path ([IO.Path]::GetTempPath()) "nl-empty-$PID.txt"; Set-Content $f "" -Encoding ASCII; $r = -not (Test-NativeLibsFile $f); Remove-Item $f; $r }
        "truncated (5 libs)" = { try { Get-NativeStaticLibs "note: native-static-libs: gdi32.lib kernel32.lib winspool.lib user32.lib shell32.lib"; $false } catch { $_.Exception.Message -match "truncated" } }
    }
    $failed = @($cases.Keys | Where-Object { $ok = & $cases[$_]; Write-Host ("{0,-5} {1}" -f $(if ($ok) { "ok" } else { "FAIL" }), $_); -not $ok })
    if ($failed.Count) { throw "self-test failed: $($failed -join ', ')" }
    Write-Host "Get-NativeStaticLibs: $($cases.Count) cases ok"
    return
}

# rustc and LLVM crash (STATUS_ACCESS_VIOLATION) when Windows has no commit memory left: the commit limit is RAM plus the
# page files, so a machine without a page file runs out with a few big LTO compiles side by side.  Without -Jobs the
# job count follows the free commit memory (about 2 GB per rustc), and a missing page file is said.
if (-not $PSBoundParameters.ContainsKey("Jobs")) {
    $osInfo = Get-CimInstance Win32_OperatingSystem
    $freeCommitGB = [math]::Round($osInfo.FreeVirtualMemory / 1MB, 1)
    $pageGB = [math]::Round(((Get-CimInstance Win32_PageFileUsage | Measure-Object AllocatedBaseSize -Sum).Sum) / 1024, 1)
    $fit = [int][math]::Floor($freeCommitGB / 2)
    if ($fit -lt $Jobs) {
        $Jobs = [math]::Max(4, $fit)
        Write-Host "Cargo jobs: $Jobs (free commit memory $freeCommitGB GB; -Jobs overrides)" -ForegroundColor Yellow
    }
    if ($pageGB -lt 8) {
        Write-Warning "The page file is $pageGB GB: the commit limit is little more than RAM and rustc may crash (access violation) in the LTO builds. Give Windows a page file (System Properties > Advanced > Performance > Virtual memory; 32-64 GB)."
    }
}
$Stage  = Join-Path $InstallerDir "stage"
$Rel    = Join-Path $Root "target\release"
$Steps  = @("build-ide", "build-data", "build-net", "build-craw", "stage", "installer")
$Script = "scripts\build-installer.ps1"
$Current = ""

# The version of the IDE's crate.
$Version = (Select-String -Path (Join-Path $Root "crates\final-forge\Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
# REL-12: what was built, for About, --version and BUILD-INFO.txt: the commit (plus -dirty) and the UTC date.
if (-not $env:FINAL_FORGE_BUILD_ID) {
    $sha = ""; $dirty = ""
    try {
        $sha = (& git -C $Root rev-parse --short=12 HEAD 2>$null | Select-Object -First 1)
        if ($sha -and (& git -C $Root status --porcelain 2>$null)) { $dirty = "-dirty" }
    } catch { $sha = "" }
    if ($sha) { $env:FINAL_FORGE_BUILD_ID = "$sha$dirty-$((Get-Date).ToUniversalTime().ToString('yyyyMMdd'))" }
}
# REL-13: the shipped binaries carry no folder of this machine as a fall-back CCL (a -Quick build runs next to this source tree).
if (-not $Quick) { $env:CCL_SOURCE_DIR_OVERRIDE = "<not-bundled>" }
$Setup = Join-Path $Root "dist\installer\FinalForge-Setup-$Version.exe"
$ExeOut = Join-Path $Rel "final-forge.exe"
$IdeProfile = "release"
$StageMode = "ship"
if ($Fast) {
    $IdeProfile = "fastrel"; $StageMode = "fast"
    $ExeOut = Join-Path $Root "target\fastrel\final-forge.exe"
    $Setup = Join-Path $Root "dist\installer\FinalForge-Setup-$Version-fast.exe"
}
if ($Quick) {
    $IdeProfile = "release-fast"; $StageMode = "quick"
    $ExeOut = Join-Path $Root "target\release-fast\final-forge.exe"
    $Stage = Join-Path $Root "dist\quick\FinalForge"
    if ($To -eq "installer") { $To = "stage" }
}
# The terminal IDE's launcher (crates\final-forge-tui): it starts the final-forge.exe beside it with --widgetset=tui.
$TuiOut = Join-Path (Split-Path -Parent $ExeOut) "final-forge-tui.exe"
$DllOut = Join-Path $Rel "ccl_data.dll"
$NetOut = Join-Path $Rel "ccl_design_ccl_net.dll"
$ChartsOut = Join-Path $Rel "ccl_design_ccl_charts.dll"
# The Craw tools: $env:CRAW_SRC, else the sibling folder of this repository.
$CrawSrc  = if ($env:CRAW_SRC) { $env:CRAW_SRC } else { Join-Path (Split-Path -Parent $Root) "Craw" }
$CrawRel  = Join-Path $CrawSrc "target\release"
# One executable: the interpreter, the language server and the debug adapter are its modes (craw repl|lsp|dap).
$CrawBins = @("craw")
# The CCL C library the Craw `ui` library loads at run time: staged beside the Craw tools, with ui.craw. The tools
# themselves also find it in ccl-runtime\<os>-<arch>\lib\dll\, but a program `craw build` made and that runs from
# its project folder looks only beside the tools (CRAW_TOOLS_DIR), so the copy stays.
$CapiOut = Join-Path $Rel "ccl.dll"
$Stamp  = Join-Path $Stage ".staged"

# ---- helpers ---------------------------------------------------------------------------
$SkipDirs = @("target", "node_modules", ".git", ".forge", "stage", "zig-out", ".zig-cache", "nimcache", "__pycache__")

# The newest modification time of the files under $Paths (build output skipped).  A folder is read once per run (the sources
# do not change while the steps run); -Fresh reads them again (the installer step checks the stage against the sources as they are then).
$script:NewestCache = @{}
function Get-NewestOf([string]$Path) {
    $newest = [datetime]::MinValue
    $todo = New-Object System.Collections.Stack
    if ([IO.Directory]::Exists($Path) -or [IO.File]::Exists($Path)) { $todo.Push([IO.Path]::GetFullPath($Path)) }
    while ($todo.Count) {
        $p = $todo.Pop()
        if ([IO.Directory]::Exists($p)) {
            foreach ($c in [IO.Directory]::GetFileSystemEntries($p)) {
                if ($SkipDirs -notcontains [IO.Path]::GetFileName($c)) { $todo.Push($c) }
            }
        } else {
            $w = [IO.File]::GetLastWriteTime($p)
            if ($w -gt $newest) { $newest = $w }
        }
    }
    $newest
}
function Get-Newest([string[]]$Paths, [switch]$Fresh) {
    $newest = [datetime]::MinValue
    foreach ($p in $Paths) {
        if ($Fresh -or -not $script:NewestCache.ContainsKey($p)) { $script:NewestCache[$p] = Get-NewestOf $p }
        if ($script:NewestCache[$p] -gt $newest) { $newest = $script:NewestCache[$p] }
    }
    $newest
}

# Whether $Output exists and is newer than everything under $Inputs.
function Test-UpToDate([string]$Output, [string[]]$Inputs) {
    if ($Force -or -not (Test-Path $Output)) { return $false }
    (Get-Item $Output).LastWriteTime -ge (Get-Newest $Inputs)
}

function Write-Banner([int]$n, [string]$name, [string]$what) {
    Write-Host ""
    Write-Host "=== Step $n/$($Steps.Count): $name - $what ===" -ForegroundColor Cyan
    Write-Progress -Id 1 -Activity "Final Forge installer" -Status "Step $n/$($Steps.Count): $name - $what" -PercentComplete ([int](100 * ($n - 1) / $Steps.Count))
}

# A Final Forge started from the target folder locks the files cargo replaces.
function Assert-NoRunningIde {
    $running = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith((Join-Path $Root "target"), [StringComparison]::OrdinalIgnoreCase) -and $_.ProcessName -like "final-forge*" })
    if (-not $running.Count) { return }
    $list = ($running | ForEach-Object { "pid $($_.Id): $($_.Path)" }) -join "`n  "
    if ($KillRunning) {
        Write-Host "Stopping the Final Forge that runs from the target folder:`n  $list" -ForegroundColor Yellow
        $running | Stop-Process -Force
        Start-Sleep -Seconds 1
    } else {
        throw "Final Forge is running from the target folder and would block the build:`n  $list`nClose it (your work is not touched), or rerun with -KillRunning to stop it."
    }
}

# A Final Forge started from the stage folder (the -Quick one) locks the files the stage step replaces.
function Assert-NoRunningStage {
    $running = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($Stage, [StringComparison]::OrdinalIgnoreCase) })
    if (-not $running.Count) { return }
    $list = ($running | ForEach-Object { "pid $($_.Id): $($_.Path)" }) -join "`n  "
    if ($KillRunning -or $Quick) {
        Write-Host "Stopping the Final Forge that runs from the stage folder:`n  $list" -ForegroundColor Yellow
        $running | Stop-Process -Force
        Start-Sleep -Seconds 1
    } else {
        throw "Final Forge is running from the stage folder and would block the stage step:`n  $list`nClose it, or rerun with -KillRunning."
    }
}

function Assert-Cargo {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw "cargo is not on the PATH: run this from a prompt where 'cargo --version' works (rustup, https://rustup.rs)." }
}

# The sources a release build depends on.
$BuildInputs = @("crates\ccl\src", "crates\ccl\Cargo.toml", "crates\ccl-macros", "crates\tree-sitter-nim", "crates\final-forge\src", "crates\final-forge-tui\src", "crates\final-forge-tui\Cargo.toml", "crates\forge-core\src", "crates\forge-core\Cargo.toml", "crates\forge-core\build.rs", "crates\forge-kit\src", "crates\forge-kit\Cargo.toml", "crates\forge-kit\build.rs", "crates\forge-sql\src", "crates\forge-sql\Cargo.toml", "crates\forge-pkg\src", "crates\forge-pkg\Cargo.toml", "crates\forge-l10n\src", "crates\forge-l10n\Cargo.toml", "crates\forge-vsctheme\src", "crates\forge-vsctheme\Cargo.toml", "crates\forge-shell\src", "crates\forge-shell\Cargo.toml", "crates\forge-lang-cpp\src", "crates\forge-lang-cpp\Cargo.toml", "crates\forge-lang-craw\src", "crates\forge-lang-craw\Cargo.toml", "crates\forge-lang-go\src", "crates\forge-lang-go\Cargo.toml", "crates\forge-lang-haskell\src", "crates\forge-lang-haskell\Cargo.toml", "crates\forge-lang-nim\src", "crates\forge-lang-nim\Cargo.toml", "crates\forge-lang-ocaml\src", "crates\forge-lang-ocaml\Cargo.toml", "crates\forge-lang-python\src", "crates\forge-lang-python\Cargo.toml", "crates\forge-lang-rust\src", "crates\forge-lang-rust\Cargo.toml", "crates\forge-lang-web\src", "crates\forge-lang-web\Cargo.toml", "crates\forge-lang-zig\src", "crates\forge-lang-zig\Cargo.toml", "crates\forge-kit\templates", "crates\forge-core\templates", "crates\final-forge\assets", "crates\final-forge\build.rs", "crates\final-forge\Cargo.toml", "Cargo.toml", "Cargo.lock", "packages\data\src", "packages\data\Cargo.toml") | ForEach-Object { Join-Path $Root $_ }

$BuildInputs += @(
    "crates\forge-feat-db", "crates\forge-feat-tools", "crates\ccl\build.rs",
    "docs\src\components.toml", ".cargo\config.toml"
) | ForEach-Object { Join-Path $Root $_ }

# ---- the steps -------------------------------------------------------------------------
# rustc crashes now and then (STATUS_ACCESS_VIOLATION, SIGSEGV) in the big LTO compiles: a cargo build runs again (up to
# three runs; only for such a crash, any other failure is final).  The output goes to the screen and to $Log.
# Native stderr (cargo's progress) is merged by cmd: PowerShell 5.1 shows it as error records otherwise.
# REL-04 / D6: -StaticCrt links the Visual C++ runtime into the binary (the installer ships no redistributable), so a clean
# Windows has nothing to look for.  Never for bindings\capi: its static library is linked into user programs with /MD.
# REL-13: the source folder is remapped, so panic messages and debug paths do not carry this machine's folder.
# Both are added to what RUSTFLAGS holds (the nightly front-end flags of Step-BuildIde) and put back afterwards.
function Invoke-CargoRetry([string]$CargoArgs, [string]$Log, [switch]$StaticCrt) {
    $savedFlags = $env:RUSTFLAGS
    $flags = "$savedFlags"
    if ($Root -notmatch '\s') { $flags += " --remap-path-prefix=$Root=." }
    if ($StaticCrt -and $flags -notmatch 'crt-static') { $flags += " -C target-feature=+crt-static" }
    $env:RUSTFLAGS = $flags.Trim()
    try {
        foreach ($try in 1..3) {
            $script:CrateCount = 0
            & cmd /c "cargo $CargoArgs 2>&1" | ForEach-Object {
                if ($_ -match '^\s*Compiling (\S+ v\S+)') {
                    $script:CrateCount++
                    Write-Progress -Id 2 -ParentId 1 -Activity "cargo $($CargoArgs.Split(' ')[0])" -Status "$($script:CrateCount) crates done; now $($Matches[1])"
                    Show-BgMessages $script:Pool
                } elseif ($_ -match '^\s*Finished') {
                    Write-Progress -Id 2 -ParentId 1 -Activity "cargo" -Completed
                }
                $_
            } | Tee-Object -FilePath $Log | Out-Host
            $rc = $LASTEXITCODE
            if (-not $rc) { break }
            if ($try -lt 3 -and (Select-String -Path $Log -Pattern 'STATUS_ACCESS_VIOLATION|0xc0000005|SIGSEGV' -Quiet)) { Write-Warning "rustc crashed (access violation), run $try of 3: trying again" } else { break }
        }
    } finally { $env:RUSTFLAGS = $savedFlags }
    $global:LASTEXITCODE = $rc
}

# REL-19: the signing hook: does nothing without a command, throws when the command fails.  The files are signed -SignJobs at
# a time (each signing waits for the time stamp server); the output of each comes back whole.
function Invoke-Sign([string[]]$Files) {
    if (-not $SignTool) { return }
    $jobs = if ($Serial) { 1 } else { [Math]::Max(1, $SignJobs) }
    $work = @($Files | ForEach-Object { @{ File = $_; Cmd = $SignTool.Replace('$f', "`"$_`"") } })
    $results = Invoke-Parallel $work { param($w) $out = (& cmd /c "$($w.Cmd) 2>&1" | Out-String); @{ File = $w.File; Code = $LASTEXITCODE; Out = $out } } $jobs
    foreach ($r in $results) {
        Write-Host $r.Out.TrimEnd()
        if ($r.Code) { throw "signing failed for $($r.File) (exit $($r.Code))" }
    }
}

# Deletes a folder or file tree quickly (Remove-Item -Recurse is slow on thousands of files).
function Remove-TreeFast([string]$Path) {
    if ([IO.Directory]::Exists($Path)) { & cmd.exe /d /c "rd /s /q `"$Path`" >nul 2>&1"; if ([IO.Directory]::Exists($Path)) { Remove-Item $Path -Recurse -Force } }
    elseif (Test-Path $Path) { Remove-Item $Path -Force }
    $global:LASTEXITCODE = 0
}

# REL-04: dumpbin.exe (on the PATH, or found through vswhere), else $null.
$script:DumpbinPath = $false
function Find-Dumpbin {
    if ($script:DumpbinPath -ne $false) { return $script:DumpbinPath }
    $script:DumpbinPath = Find-DumpbinUncached
    $script:DumpbinPath
}
function Find-DumpbinUncached {
    $c = Get-Command dumpbin.exe -ErrorAction SilentlyContinue
    if ($c) { return $c.Source }
    $vw = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vw) {
        $p = & $vw -latest -products * -find "VC\Tools\MSVC\**\bin\Hostx64\x64\dumpbin.exe" | Select-Object -First 1
        if ($p) { return $p }
    }
    $null
}

# REL-04: fails when a shipped binary still imports the Visual C++ runtime DLLs.
function Assert-StaticCrt([string[]]$Files) {
    $dumpbin = Find-Dumpbin
    if (-not $dumpbin) { Write-Warning "dumpbin.exe was not found (Visual Studio Build Tools): not checking that the binaries are free of VCRUNTIME140 imports"; return }
    foreach ($f in $Files) {
        $deps = & $dumpbin /dependents $f 2>&1 | Out-String
        if ($deps -match '(?i)(vcruntime140\w*|msvcp140\w*)\.dll') { throw "$f imports $($Matches[0]): the Visual C++ runtime must be linked statically (-C target-feature=+crt-static)" }
    }
}

# True when none of the files imports the Visual C++ runtime (or dumpbin is missing, so nothing can be said).  A build
# made earlier without +crt-static is then not "up to date": the next run builds it again with the flag.
function Test-CrtFree([string[]]$Files) {
    $dumpbin = Find-Dumpbin
    if (-not $dumpbin) { return $true }
    foreach ($f in $Files) {
        if (-not (Test-Path -LiteralPath $f)) { continue }
        $deps = & $dumpbin /dependents $f 2>&1 | Out-String
        if ($deps -match '(?i)(vcruntime140\w*|msvcp140\w*)\.dll') { Write-Host "$f imports the Visual C++ runtime: building it again with +crt-static" -ForegroundColor Yellow; return $false }
    }
    return $true
}

# The design-time library crate of a package (net, charts): the same small crate the IDE would write for it (and
# build-windows-on-dn1.sh step 2b writes).  Returns its folder.
function Write-DesignCrate([string]$id) {
    $dir = Join-Path $Root "target\design\ccl-$id"
    New-Item -ItemType Directory -Path (Join-Path $dir "src") -Force | Out-Null
    $r = $Root -replace '\\', '/'
    $toml = @"
[package]
name = "ccl-design-ccl-$id"
version = "0.0.0"
edition = "2024"
publish = false

[lib]
crate-type = ["cdylib"]

[dependencies]
ccl = { path = "$r/crates/ccl", default-features = false }
ccl-$id = { path = "$r/packages/$id" }

[patch.crates-io]
ccl = { path = "$r/crates/ccl" }

[workspace]
"@
    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [IO.File]::WriteAllText((Join-Path $dir "Cargo.toml"), ($toml -replace "`r`n", "`n") + "`n", $utf8)
    [IO.File]::WriteAllText((Join-Path $dir "src\lib.rs"), "//! Made by scripts/build-installer.ps1.`nccl::design_package!(ccl_$id::register_classes);`n", $utf8)
    $dir
}

# ---- what runs beside the IDE build (the background pool) ------------------------------------------
# The pool (Start-BgPool above) takes the work that does not need the IDE's build: each cargo job has a target folder of its
# own (this repository's target folder lets one cargo run at a time), and its output is copied to target\release, where the
# steps after the IDE look for it.  A step waits for its item (Wait-PoolItem); a failed item is built again by its step in the
# foreground, with its output on screen.  Items start heaviest first; the pool holds a cargo job back while memory is short.
$script:Pool = $null
$BundleDir = Join-Path $InstallerDir "stage-ccl"        # CCL's source bundle, prepared while the IDE builds, moved into the stage
$BundleOk  = Join-Path $InstallerDir "stage-ccl.ok"     # written when every copy of the bundle is done
$BundleNoLock = Join-Path $InstallerDir "stage-ccl.nolock"
$BundleSources = @("crates\ccl", "crates\ccl-macros", "crates\tree-sitter-nim", "bindings", "packages", "samples", "Cargo.toml", "Cargo.lock", "README.md", "LICENSE-MIT") | ForEach-Object { Join-Path $Root $_ }
$CrashRx = 'STATUS_ACCESS_VIOLATION|0xc0000005|SIGSEGV'

function Get-RemapFlag { if ($Root -notmatch '\s') { " --remap-path-prefix=$Root=." } else { "" } }

function Wait-PoolItem([string]$Name) {
    $r = Wait-BgItem $script:Pool $Name
    if ($r -and $r -ne "ok") { Write-Host "${Name}: the background work did not finish ($r); building it here." -ForegroundColor Yellow }
}

function Test-IdeUpToDate { (Test-UpToDate $ExeOut $BuildInputs) -and (Test-Path $TuiOut) -and (Test-CrtFree @($ExeOut, $TuiOut)) }

function Test-CapiNeeded {
    $rtNative = Join-Path $Rel "native-libs.txt"
    $inputs = @((Join-Path $Root "bindings\capi\src"), (Join-Path $Root "bindings\capi\Cargo.toml"), (Join-Path $Root "crates\ccl\src"))
    $missing = @("ccl.lib", "ccl-bindgen.exe", "ccl.dll.lib") | Where-Object { -not (Test-Path (Join-Path $Rel $_)) }
    (-not (Test-UpToDate $CapiOut $inputs)) -or (-not (Test-NativeLibsFile $rtNative)) -or ($missing.Count -gt 0)
}

function Test-StepInRange([string]$Step) { $i = [array]::IndexOf($Steps, $Step); $i -ge $first -and $i -le $last }

# The items to run now (not up to date, and a step of this run needs them).  -Plan: nothing is written.
function Get-PoolItems([switch]$ForPlan) {
    $items = @()
    $bgJobs = [Math]::Max(2, [int][Math]::Floor($Jobs / 8))   # the IDE's fat-LTO link needs the memory (rustc crashed with more)
    $remap = Get-RemapFlag
    # CCL's runtime for the stage (bindings\capi: ccl.dll/.lib, ccl-bindgen.exe, native-libs.txt): about 3 minutes.
    # No +crt-static: its static library is linked into user programs with /MD (as in Step-Stage).
    if ((Test-StepInRange "stage") -and (Test-CapiNeeded)) {
        $t = Join-Path $Root "target\par\capi"
        $manifest = "bindings\capi\Cargo.toml"
        $common = "--release --locked --manifest-path $manifest --target-dir `"$t`" -j $bgJobs"
        $items += @{ Name = "capi"; Weight = 4.0; Dir = $Root; Log = "$t.log"
            Env = @{ RUSTFLAGS = ("$env:RUSTFLAGS$remap").Trim() }
            Steps = @(@{ Cmd = "cargo build $common"; Retry = $CrashRx }, @{ Cmd = "cargo rustc $common --lib -- --print native-static-libs"; Retry = $CrashRx; Log = "$t-native.log" })
            Copies = @("ccl.dll", "ccl.dll.lib", "ccl.lib", "ccl-bindgen.exe" | ForEach-Object { @{ From = (Join-Path $t "release\$_"); To = (Join-Path $Rel $_) } }) }
    }
    # The Craw tools: their own folder, their own target folder.
    if (-not $NoCraw -and (Test-Path $CrawSrc -PathType Container) -and (Test-StepInRange "build-craw")) {
        $inputs = @("src", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml") | ForEach-Object { Join-Path $CrawSrc $_ }
        $upToDate = (Test-CrawBuilt) -and (Test-CrtFree @($CrawBins | ForEach-Object { Join-Path $CrawRel "$_.exe" })) -and -not (@($CrawBins | Where-Object { -not (Test-UpToDate (Join-Path $CrawRel "$_.exe") $inputs) }).Count)
        if (-not $upToDate) {
            $binArgs = ($CrawBins | ForEach-Object { "--bin $_" }) -join " "
            $items += @{ Name = "craw"; Weight = 4.0; Dir = $CrawSrc; Log = (Join-Path $CrawSrc "craw-build.log")   # REL-04
                Env = @{ RUSTFLAGS = ("$env:RUSTFLAGS -C target-feature=+crt-static").Trim() }
                Steps = @(@{ Cmd = "cargo build --release $binArgs -j $Jobs"; Retry = $CrashRx }); Copies = @() }
        }
    }
    # The package libraries (the data package, the Net and Charts design libraries).
    $libs = @(
        @{ Name = "data";   Step = "build-data"; Manifest = (Join-Path $Root "packages\data\Cargo.toml"); Out = $DllOut;    Dll = "ccl_data.dll";               Extra = @("packages\data\src", "packages\data\Cargo.toml") },
        @{ Name = "net";    Step = "build-net";  Manifest = $null; Out = $NetOut;    Dll = "ccl_design_ccl_net.dll";    Extra = @("packages\net\src", "packages\net\Cargo.toml") },
        @{ Name = "charts"; Step = "build-net";  Manifest = $null; Out = $ChartsOut; Dll = "ccl_design_ccl_charts.dll"; Extra = @("packages\charts\src", "packages\charts\Cargo.toml") })
    foreach ($l in $libs) {
        if (-not (Test-StepInRange $l.Step)) { continue }
        $inputs = ($BuildInputs + $l.Extra) | ForEach-Object { if ([IO.Path]::IsPathRooted($_)) { $_ } else { Join-Path $Root $_ } }
        if ((Test-UpToDate $l.Out $inputs) -and (Test-CrtFree @($l.Out))) { continue }
        $manifest = if ($l.Manifest) { $l.Manifest } elseif ($ForPlan) { Join-Path $Root "target\design\ccl-$($l.Name)\Cargo.toml" } else { Join-Path (Write-DesignCrate $l.Name) "Cargo.toml" }
        $t = Join-Path $Root "target\par\$($l.Name)"
        $locked = if ($l.Manifest) { " --locked" } else { "" }
        $items += @{ Name = $l.Name; Weight = 3.0; Dir = $Root; Log = "$t.log"
            Env = @{ RUSTFLAGS = ("$env:RUSTFLAGS$remap -C target-feature=+crt-static").Trim() }   # REL-04, REL-13: as Invoke-CargoRetry -StaticCrt
            Steps = @(@{ Cmd = "cargo build --release$locked --manifest-path `"$manifest`" --target-dir `"$t`" -j $bgJobs"; Retry = $CrashRx })
            Copies = @(@{ From = (Join-Path $t "release\$($l.Dll)"); To = $l.Out }) }
    }
    # CCL's source for the stage (many small files): copied beside the IDE build, moved into the stage by Step-Stage.
    if ((Test-StepInRange "stage") -and -not (Test-BundleFresh)) {
        if (-not $ForPlan) { Initialize-CclBundle $BundleDir }
        $items += @{ Name = "bundle"; Weight = 0.3; Dir = $Root; Log = Join-Path $InstallerDir "stage-ccl.log"; Env = @{}; Steps = (Get-BundleSteps $BundleDir); Copies = @() }
    }
    $items
}

# The bundle at $BundleDir is complete and no source is newer than it.
function Test-BundleFresh {
    if (-not ((Test-Path $BundleOk) -and (Test-Path $BundleDir))) { return $false }
    (Get-Item $BundleOk).LastWriteTime -ge (Get-Newest $BundleSources -Fresh)
}

# The files of CCL's source bundle that are written one by one (the folders are copied by Get-BundleSteps).
function Initialize-CclBundle([string]$dest) {
    foreach ($x in $dest, $BundleOk, $BundleNoLock) { if (Test-Path $x) { Remove-TreeFast $x } }
    New-Item -ItemType Directory -Path $dest | Out-Null
    foreach ($f in "Cargo.toml", "README.md", "LICENSE-MIT", "Cargo.lock") { Copy-Item (Join-Path $Root $f) $dest }   # REL-22: the lock file pins what a new project resolves; cargo drops the entries the three members do not need
    # The root manifest is a workspace of CCL and Final Forge; the bundle has no IDE source, so its workspace is CCL's crates alone.
    $manifest = Join-Path $dest "Cargo.toml"
    $text = [IO.File]::ReadAllText($manifest)
    $text = [regex]::Replace($text, '(?ms)^(default-)?members = \[.*?\]', '${1}members = ["crates/ccl", "crates/ccl-macros", "crates/tree-sitter-nim"]')
    [IO.File]::WriteAllText($manifest, $text)
}

# The command lines that fill the bundle: robocopy of the source folders (no build output, tests, docs or examples; many
# threads, as it is thousands of small files), the lock file trimmed by cargo offline, then the marker.
function Get-BundleSteps([string]$dest) {
    $xd = "target node_modules .git .forge zig-out .zig-cache nimcache __pycache__"
    $steps = @()
    foreach ($d in "crates\ccl", "crates\ccl-macros", "crates\tree-sitter-nim", "bindings", "packages", "samples") {
        $from = Join-Path $Root $d
        if (Test-Path $from) { $steps += @{ Cmd = "robocopy `"$from`" `"$(Join-Path $dest $d)`" /E /MT:16 /XD $xd /XF *.pdb *.exe *.obj /NFL /NDL /NJH /NJS /NP"; OkBelow = 8 } }
    }
    $steps += @{ Cmd = "(cargo metadata --offline --format-version 1 --manifest-path `"$(Join-Path $dest 'Cargo.toml')`" >nul 2>&1 || echo x> `"$BundleNoLock`")"; OkBelow = 100000 }
    $steps += @{ Cmd = "copy /y nul `"$BundleOk`"" }
    $steps
}

# Starts the pool for the steps of this run.  Final Forge running from the target folder would block the copies into it.
function Start-BackgroundWork {
    if ($Serial) { return }
    $items = @(Get-PoolItems)
    if (-not $items.Count) { return }
    if (@($items | Where-Object { $_.Weight -gt 0.5 }).Count) { Assert-NoRunningIde }
    foreach ($i in $items) { if (-not $i.Log) { continue }; $dir = Split-Path -Parent $i.Log; if (-not (Test-Path $dir)) { New-Item -ItemType Directory -Path $dir -Force | Out-Null } }
    New-Item -ItemType Directory -Path (Join-Path $Root "target\par") -Force | Out-Null
    $maxHeavy = [Math]::Max(1, [Math]::Min(3, [int][Math]::Floor([Environment]::ProcessorCount / 8)))
    $names = ($items | ForEach-Object { $_.Name }) -join ", "
    Write-Host "Background work, beside the IDE build (below normal priority, held back when memory is short): $names" -ForegroundColor DarkGray
    $script:Pool = Start-BgPool $items $maxHeavy 5.0
}

# -Plan: what would run, and what runs at the same time.  Nothing is built or changed.
function Show-Plan {
    Write-Host ""
    Write-Host "Plan (nothing is built):" -ForegroundColor Cyan
    $osInfo = Get-CimInstance Win32_OperatingSystem
    Write-Host ("  machine: {0} logical processors, {1:N1} GB free memory, {2:N1} GB free commit; cargo jobs {3}" -f [Environment]::ProcessorCount, ($osInfo.FreePhysicalMemory / 1MB), ($osInfo.FreeVirtualMemory / 1MB), $Jobs)
    $status = [ordered]@{}
    $status["build-ide"]  = if (Test-IdeUpToDate) { "up to date" } else { "BUILD ($IdeProfile, one cargo run: its lock, fat LTO as Cargo.toml says)" }
    $status["build-data"] = if ((Test-UpToDate $DllOut $BuildInputs) -and (Test-CrtFree @($DllOut))) { "up to date" } else { "build" }
    $status["build-net"]  = "net and charts: see the pool"
    $status["build-craw"] = if ($NoCraw) { "skipped (-NoCraw)" } elseif (-not (Test-Path $CrawSrc -PathType Container)) { "no Craw folder: skipped" } else { "see the pool" }
    $status["stage"]      = "runs after the builds: copies, signing ($SignJobs at once), hashes"
    $status["installer"]  = "Inno Setup, after the stage"
    Write-Host "  steps in order:"
    foreach ($s in $Steps[$first..$last]) { Write-Host ("    {0,-11} {1}" -f $s, $status[$s]) }
    $items = @(Get-PoolItems -ForPlan)
    if ($Serial) { Write-Host "  -Serial: no background work; every step builds in the foreground." -ForegroundColor Yellow; return }
    if (-not $items.Count) { Write-Host "  background pool: nothing to do (everything it would build is up to date)"; return }
    $maxHeavy = [Math]::Max(1, [Math]::Min(3, [int][Math]::Floor([Environment]::ProcessorCount / 8)))
    Write-Host ("  background pool, started with the IDE build (at most {0} cargo jobs at once, held back when free commit memory minus 5 GB is short):" -f $maxHeavy)
    foreach ($i in $items) { Write-Host ("    {0,-7} weight {1,3} GB  {2}" -f $i.Name, $i.Weight, $i.Steps[0].Cmd.Substring(0, [Math]::Min(100, $i.Steps[0].Cmd.Length))) }
}

function Step-BuildIde {
    Write-Banner 1 "build-ide" "the release build of Final Forge"
    if (Test-IdeUpToDate) { Write-Host "Up to date: $ExeOut (-Force redoes it)"; return }
    Assert-Cargo; Assert-NoRunningIde
    # The pool (Start-BackgroundWork) is building the rest beside this: each job has a target folder of its own.
    $ideOk = $false
    $toolchain = @(); $savedFlags = $env:RUSTFLAGS
    if ($Nightly) {
        if (-not (& rustup toolchain list 2>$null | Select-String -Pattern '^nightly' -Quiet)) { throw "-Nightly needs the nightly toolchain: rustup toolchain install nightly" }
        $toolchain = @("+nightly")
        $env:RUSTFLAGS = ("$savedFlags -Zthreads=$FrontendThreads").Trim()
        Write-Host "Nightly compiler, front end on $FrontendThreads threads (RUSTFLAGS=$env:RUSTFLAGS)" -ForegroundColor Yellow
    }
    Push-Location $Root
    try {
        Invoke-CargoRetry "$($toolchain -join ' ') build --locked --profile $IdeProfile -p final-forge -p final-forge-tui --features final-forge/tui -j $Jobs" (Join-Path $Root "target\ide-build.log") -StaticCrt
        if ($LASTEXITCODE) { throw "cargo build --profile $IdeProfile -p final-forge -p final-forge-tui failed (exit $LASTEXITCODE)" }
        $ideOk = $true
    } finally {
        Pop-Location; $env:RUSTFLAGS = $savedFlags
        # The IDE build failed: stop the work beside it at once (its processes too), nothing waits for it.
        if (-not $ideOk) { Stop-BgPool $script:Pool; $script:Pool = $null }
    }
    Show-BgMessages $script:Pool
    foreach ($f in $ExeOut, $TuiOut) {
        if (-not (Test-Path $f)) { throw "The build finished but $f is not there." }
        Write-Host ("Built {0} ({1} MB)" -f $f, [math]::Round((Get-Item $f).Length / 1MB, 2))
    }
}

function Step-BuildData {
    Write-Banner 2 "build-data" "the release build of the data package (ccl_data.dll)"
    Wait-PoolItem "data"
    if ((Test-UpToDate $DllOut $BuildInputs) -and (Test-CrtFree @($DllOut))) { Write-Host "Up to date: $DllOut (-Force redoes it)"; return }
    Assert-Cargo; Assert-NoRunningIde
    Push-Location $Root
    try {
        # Into target\, beside the IDE: where the IDE looks for it.
        Invoke-CargoRetry "build --release --locked --manifest-path packages\data\Cargo.toml --target-dir target -j $Jobs" (Join-Path $Root "target\data-build.log") -StaticCrt
        if ($LASTEXITCODE) { throw "cargo build of packages\data failed (exit $LASTEXITCODE)" }
    } finally { Pop-Location }
    Write-Host ("Built {0} ({1} MB)" -f $DllOut, [math]::Round((Get-Item $DllOut).Length / 1MB, 1))
}

function Step-BuildNet {
    Write-Banner 3 "build-net" "the Net package's design-time library (ccl_design_ccl_net.dll)"
    Wait-PoolItem "net"
    $inputs = ($BuildInputs + @("packages\net\src", "packages\net\Cargo.toml")) | ForEach-Object { if ([IO.Path]::IsPathRooted($_)) { $_ } else { Join-Path $Root $_ } }
    if ((Test-UpToDate $NetOut $inputs) -and (Test-CrtFree @($NetOut))) { Write-Host "Up to date: $NetOut (-Force redoes it)"; return }
    Assert-Cargo; Assert-NoRunningIde
    $netd = Write-DesignCrate "net"
    Push-Location $Root
    try {
        Invoke-CargoRetry "build --release --manifest-path `"$(Join-Path $netd 'Cargo.toml')`" --target-dir target -j $Jobs" (Join-Path $Root "target\net-build.log") -StaticCrt
        if ($LASTEXITCODE) { throw "cargo build of the Net design library failed (exit $LASTEXITCODE)" }
    } finally { Pop-Location }
    if (-not (Test-Path $NetOut)) { throw "build output missing: $NetOut" }
    Write-Host ("Built {0} ({1} MB)" -f $NetOut, [math]::Round((Get-Item $NetOut).Length / 1MB, 1))
}

function Step-BuildCharts {
    Write-Banner 3 "build-charts" "the Charts package's design-time library (ccl_design_ccl_charts.dll)"
    Wait-PoolItem "charts"
    $inputs = ($BuildInputs + @("packages\charts\src", "packages\charts\Cargo.toml")) | ForEach-Object { if ([IO.Path]::IsPathRooted($_)) { $_ } else { Join-Path $Root $_ } }
    if ((Test-UpToDate $ChartsOut $inputs) -and (Test-CrtFree @($ChartsOut))) { Write-Host "Up to date: $ChartsOut (-Force redoes it)"; return }
    Assert-Cargo; Assert-NoRunningIde
    $chartsd = Write-DesignCrate "charts"
    Push-Location $Root
    try {
        Invoke-CargoRetry "build --release --manifest-path `"$(Join-Path $chartsd 'Cargo.toml')`" --target-dir target -j $Jobs" (Join-Path $Root "target\charts-build.log") -StaticCrt
        if ($LASTEXITCODE) { throw "cargo build of the Charts design library failed (exit $LASTEXITCODE)" }
    } finally { Pop-Location }
    if (-not (Test-Path $ChartsOut)) { throw "build output missing: $ChartsOut" }
    Write-Host ("Built {0} ({1} MB)" -f $ChartsOut, [math]::Round((Get-Item $ChartsOut).Length / 1MB, 1))
}

function Test-CrawBuilt { -not (@($CrawBins | Where-Object { -not (Test-Path (Join-Path $CrawRel "$_.exe")) }).Count) }

function Step-BuildCraw {
    Write-Banner 4 "build-craw" "the Craw tools (craw, with craw repl, craw lsp and craw dap)"
    if ($NoCraw) { Write-Host "Skipped (-NoCraw): the installer gets no Craw tools."; return }
    if (-not (Test-Path $CrawSrc -PathType Container)) {
        Write-Warning "Craw source not found at ${CrawSrc}: the installer will have no Craw tools (set CRAW_SRC, or pass -NoCraw)"
        return
    }
    Wait-PoolItem "craw"
    $inputs = @("src", "Cargo.toml", "Cargo.lock", "rust-toolchain.toml") | ForEach-Object { Join-Path $CrawSrc $_ }
    if ((Test-CrawBuilt) -and (Test-CrtFree @($CrawBins | ForEach-Object { Join-Path $CrawRel "$_.exe" })) -and -not (@($CrawBins | Where-Object { -not (Test-UpToDate (Join-Path $CrawRel "$_.exe") $inputs) }).Count)) { Write-Host "Up to date: $CrawRel (-Force redoes it)"; return }
    Assert-Cargo
    $binArgs = @($CrawBins | ForEach-Object { "--bin"; $_ })
    $log = Join-Path $CrawSrc "craw-build.log"
    $ok = $false
    Push-Location $CrawSrc
    # cargo writes its progress to stderr: that is not an error here.
    $eap = $ErrorActionPreference; $ErrorActionPreference = "Continue"
    $savedCrawFlags = $env:RUSTFLAGS
    if ($savedCrawFlags -notmatch 'crt-static') { $env:RUSTFLAGS = ("$savedCrawFlags -C target-feature=+crt-static").Trim() }   # REL-04
    try {
        foreach ($try in 1..3) {
            # cmd merges the streams: PowerShell 5.1 shows a native command's stderr lines (cargo's progress) as error records.
            & cmd /c "cargo build --release $($binArgs -join ' ') -j $Jobs 2>&1" | Tee-Object -FilePath $log | Out-Host
            if (-not $LASTEXITCODE) { $ok = $true; break }
            # rustc can crash building Craw (Craw's README): try again. Any other failure is final.
            if (Select-String -Path $log -Pattern 'SIGSEGV|STATUS_ACCESS_VIOLATION|0xc0000005' -Quiet) {
                Write-Warning "rustc crashed (SIGSEGV), attempt $try of 3"
            } else { break }
        }
    } finally { $ErrorActionPreference = $eap; $env:RUSTFLAGS = $savedCrawFlags; Pop-Location }
    if (-not $ok) { throw "cargo build of the Craw tools failed (log: $log)" }
    foreach ($b in $CrawBins) { if (-not (Test-Path (Join-Path $CrawRel "$b.exe"))) { throw "build output missing: $(Join-Path $CrawRel "$b.exe")" } }
    Write-Host "Built the Craw tools in $CrawRel"
}

# The .exe and .dll files of the stage, except CCL's source under ccl\ (read without walking its thousands of files).
function Get-ShippedBinaries([string]$StageDir) {
    $isBinary = { param($f) $f.Extension -in ".exe", ".dll" }
    $dirInfo = New-Object IO.DirectoryInfo $StageDir
    $found = @($dirInfo.EnumerateFiles() | Where-Object { & $isBinary $_ })
    foreach ($d in $dirInfo.EnumerateDirectories() | Where-Object { $_.Name -ne "ccl" }) {
        $found += @($d.EnumerateFiles("*", [IO.SearchOption]::AllDirectories) | Where-Object { & $isBinary $_ })
    }
    $found
}

function Step-Stage {
    Write-Banner 5 "stage" "installer\stage: the exe, the packages' libraries, the Craw tools, the help and CCL's source"
    foreach ($f in $ExeOut, $TuiOut, $DllOut, $NetOut, $ChartsOut) { if (-not (Test-Path $f)) { throw "$f is not there: run the build steps first (-From build-ide)" } }
    # The help: freshly generated (scripts\build-docs.ps1) when it is there, else the copy in dist\FinalForge.
    $helpHtml = Join-Path $Root "docs\out\html"
    if (-not (Test-Path $helpHtml)) { $helpHtml = Join-Path $Root "dist\FinalForge\help" }
    # REL-01 / REL-02: the license texts and the third-party notices (scripts/third-party-notices.sh makes the latter) go into every build.
    if (-not (Test-Path (Join-Path $Root "THIRD-PARTY-NOTICES.txt"))) {
        Write-Host "THIRD-PARTY-NOTICES.txt is missing: making it (scripts\third-party-notices.ps1; needs network access once)" -ForegroundColor Cyan
        & (Join-Path $Root "scripts\third-party-notices.ps1")
        if (-not $?) { throw "scripts\third-party-notices.ps1 failed" }
    }
    foreach ($f in "LICENSE-MIT", "THIRD-PARTY-NOTICES.txt") {
        if (-not (Test-Path (Join-Path $Root $f))) { throw "$f is missing from the repository root (THIRD-PARTY-NOTICES.txt: run scripts\third-party-notices.ps1)" }
    }
    # REL-07: the prebuilt runtime's recipe is the one the IDE expects (capi_cache.rs), not a copy of its number.
    $recipeLine = Select-String -Path (Join-Path $Root "crates\forge-kit\src\lang\capi_cache.rs") -Pattern '^pub const RECIPE: &str = "(\d+)";' | Select-Object -First 1
    if (-not $recipeLine) { throw "could not read RECIPE from crates\forge-kit\src\lang\capi_cache.rs" }
    $recipe = $recipeLine.Matches[0].Groups[1].Value
    $bundleSrc = @("crates", "bindings", "packages", "samples", "Cargo.toml", "Cargo.lock", "README.md", "LICENSE-MIT", "THIRD-PARTY-NOTICES.txt") | ForEach-Object { Join-Path $Root $_ }
    # The Craw tools go in when they are built (and -NoCraw is not given).
    $crawExes = @()
    if (-not $NoCraw -and (Test-CrawBuilt)) { $crawExes = @($CrawBins | ForEach-Object { Join-Path $CrawRel "$_.exe" }) }
    elseif (-not $NoCraw) { Write-Warning "the Craw tools are not built (${CrawRel}): the installer will have no Craw tools" }
    # The prebuilt CCL runtime (crates/forge-kit/src/lang/capi_cache.rs): bindings\capi built as the IDE builds the runtime of a
    # project without component packages, so the first Nim/Zig/Go form project need not compile CCL.  Complete or absent.
    $rtLib = Join-Path $Rel "ccl.lib"; $rtBindgen = Join-Path $Rel "ccl-bindgen.exe"; $rtNative = Join-Path $Rel "native-libs.txt"
    $capiInputs = @((Join-Path $Root "bindings\capi\src"), (Join-Path $Root "bindings\capi\Cargo.toml"), (Join-Path $Root "crates\ccl\src"))
    # The pool built the runtime beside the IDE (target\par\capi): its native-static-libs output becomes native-libs.txt here.
    $capiResult = Wait-BgItem $script:Pool "capi"
    if ($capiResult -eq "ok") {
        # Fails loudly on a missing or short list, as below.
        Set-Content -Path $rtNative -Value ((Get-NativeStaticLibs ([IO.File]::ReadAllText((Join-Path $Root "target\par\capi-native.log")))) -join " ") -Encoding ASCII
    } elseif ($capiResult) { Write-Host "capi: the background build did not finish ($capiResult); building it here." -ForegroundColor Yellow }
    if (-not (Test-UpToDate $CapiOut $capiInputs) -or -not (Test-NativeLibsFile $rtNative)) {
        Assert-Cargo
        Push-Location $Root
        try {
            Invoke-CargoRetry "build --release --locked --manifest-path bindings\capi\Cargo.toml --target-dir target -j $Jobs" (Join-Path $Root "target\capi-build.log")
            if ($LASTEXITCODE) { throw "cargo build of bindings\capi (ccl.dll) failed (exit $LASTEXITCODE)" }
            # The system libraries the static library needs (the IDE records them in lib\native-libs.txt).
            # cargo writes its progress to stderr: with 2>&1 that is not an error here (the exit code is checked).
            # The same RUSTFLAGS as the build above (Invoke-CargoRetry), or cargo would compile CCL again.
            $eapNative = $ErrorActionPreference; $ErrorActionPreference = "Continue"
            $rfNative = $env:RUSTFLAGS
            if ($Root -notmatch '\s') { $env:RUSTFLAGS = ("$rfNative --remap-path-prefix=$Root=.").Trim() }
            # cmd merges stderr into stdout, so PowerShell reads plain text lines: a native stderr stream (2>&1 in PowerShell itself)
            # would become error records, formatted and wrapped at the console width, and the long note line would be cut.
            try { $out = (@(& cmd /c "cargo rustc --release --locked --manifest-path bindings\capi\Cargo.toml --target-dir target -j $Jobs --lib -- --print native-static-libs 2>&1" | ForEach-Object { "$_" })) -join "`n" } finally { $ErrorActionPreference = $eapNative; $env:RUSTFLAGS = $rfNative }
            if ($LASTEXITCODE) { throw "cargo rustc of bindings\capi (native-static-libs) failed (exit $LASTEXITCODE): $out" }
            # Fails loudly on a missing or short list: a truncated native-libs.txt breaks every forms link on the user's machine.
            Set-Content -Path $rtNative -Value ((Get-NativeStaticLibs $out) -join " ") -Encoding ASCII
        } finally { Pop-Location }
    }
    if ((Test-Path $rtNative) -and -not (Test-NativeLibsFile $rtNative)) { throw "$rtNative holds a truncated or empty library list (a truncated list breaks every forms link): delete it and run the build again" }
    $runtimeFiles = @($CapiOut, $rtLib, $rtBindgen, $rtNative) | Where-Object { Test-Path $_ }
    $hasRuntime = ($runtimeFiles.Count -eq 4)
    if ($crawExes.Count) {
        # bindings\capi is its own workspace; its DLL goes into target\release with the others.
        if (-not (Test-UpToDate $CapiOut @((Join-Path $Root "bindings\capi\src"), (Join-Path $Root "bindings\capi\Cargo.toml"), (Join-Path $Root "crates\ccl\src")))) {
            Assert-Cargo
            Push-Location $Root
            try {
                Invoke-CargoRetry "build --release --locked --manifest-path bindings\capi\Cargo.toml --target-dir target -j $Jobs" (Join-Path $Root "target\capi-build.log")
                if ($LASTEXITCODE) { throw "cargo build of bindings\capi (ccl.dll) failed (exit $LASTEXITCODE)" }
            } finally { Pop-Location }
        }
        if (-not (Test-Path $CapiOut)) { throw "build output missing: $CapiOut" }
        $crawExes += $CapiOut
        $crawUi = Join-Path $CrawSrc "lib\ui.craw"
        if (Test-Path $crawUi) { $crawExes += $crawUi }
    }
    $sameMode = (Test-Path $Stamp) -and ((Get-Content $Stamp -Raw) -match "\b$StageMode\b")
    if ($sameMode -and (Test-UpToDate $Stamp ($bundleSrc + @($ExeOut, $TuiOut, $DllOut, $NetOut, $ChartsOut, $helpHtml) + $crawExes + $runtimeFiles))) { Write-Host "Up to date: $Stage (-Force redoes it)"; return }

    Assert-NoRunningStage
    Remove-TreeFast $Stage
    New-Item -ItemType Directory -Path $Stage | Out-Null
    Copy-Item $ExeOut $Stage
    Copy-Item $TuiOut $Stage
    Copy-Item $DllOut $Stage
    Copy-Item $NetOut $Stage
    Copy-Item $ChartsOut $Stage
    Copy-Item (Join-Path $Root "README.md") $Stage
    Copy-Item (Join-Path $Root "LICENSE-MIT"), (Join-Path $Root "THIRD-PARTY-NOTICES.txt") $Stage
    if ($crawExes.Count) {
        $craw = Join-Path $Stage "craw"
        New-Item -ItemType Directory -Path $craw | Out-Null
        foreach ($f in $crawExes) { Copy-Item $f $craw }
    }
    if ($hasRuntime) {
        $rt = Join-Path $Stage "ccl-runtime\windows-x86_64"
        New-Item -ItemType Directory -Path (Join-Path $rt "lib\dll"), (Join-Path $rt "bin") -Force | Out-Null
        Copy-Item $rtLib, $rtNative -Destination (Join-Path $rt "lib")
        Copy-Item $CapiOut -Destination (Join-Path $rt "lib\dll")
        Copy-Item (Join-Path $Rel "ccl.dll.lib") -Destination (Join-Path $rt "lib\dll")
        Copy-Item $rtBindgen -Destination (Join-Path $rt "bin")
        # `recipe` is capi_cache::RECIPE; `id` tells one build of the runtime from another.
        $id = (($rtLib, $CapiOut, $rtBindgen | ForEach-Object { (Get-FileHash $_ -Algorithm SHA256).Hash }) -join "").Substring(0, 16).ToLower()
        [IO.File]::WriteAllText((Join-Path $rt "prebuilt.stamp"), "target=windows-x86_64`npackages=`nid=$id`nrecipe=$recipe`n")
    } else { Write-Warning "no prebuilt CCL runtime in the stage (ccl.lib, ccl-bindgen.exe or native-libs.txt missing)" }
    if (Test-Path $helpHtml) {
        & robocopy $helpHtml (Join-Path $Stage "help") /E /MT:32 /NFL /NDL /NJH /NJS /NP | Out-Null
        if ($LASTEXITCODE -ge 8) { throw "robocopy of the help failed (exit $LASTEXITCODE)" }
        $global:LASTEXITCODE = 0
    } else { Write-Warning "no HTML help found" }

    # CCL's source: what a program built by the IDE depends on, and what the IDE reads from CCL (the packages, the C API
    # bindings, the samples). No build output, tests, docs or examples.  The pool copied it beside the IDE build
    # (installer\stage-ccl): it is moved here when no source is newer, else it is copied again now.
    $bundle = Join-Path $Stage "ccl"
    $bundleResult = Wait-BgItem $script:Pool "bundle"
    if ($bundleResult -and $bundleResult -ne "ok") { Write-Host "bundle: the background copy did not finish ($bundleResult); copying it here." -ForegroundColor Yellow }
    if ($bundleResult -eq "ok" -and (Test-BundleFresh)) {
        Move-Item $BundleDir $bundle
    } else {
        Initialize-CclBundle $bundle
        foreach ($st in (Get-BundleSteps $bundle)) {
            & cmd.exe /d /c "$($st.Cmd) >nul 2>&1"
            $okBelow = if ($st.OkBelow) { $st.OkBelow } else { 1 }
            if ($LASTEXITCODE -ge $okBelow -or $LASTEXITCODE -lt 0) { throw "copying CCL's source into the stage failed (exit $LASTEXITCODE): $($st.Cmd)" }
        }
    }
    Remove-Item $BundleOk -Force -ErrorAction SilentlyContinue
    if (Test-Path $BundleNoLock) { Write-Warning "could not trim the bundle's Cargo.lock offline; the full workspace lock is shipped"; Remove-Item $BundleNoLock -Force }
    $global:LASTEXITCODE = 0
    # REL-04: no shipped binary may import the Visual C++ runtime (bindings\capi's ccl.dll keeps the dynamic one: its library is linked with /MD).
    Assert-StaticCrt (@((Join-Path $Stage "final-forge.exe"), (Join-Path $Stage "final-forge-tui.exe"), (Join-Path $Stage "ccl_data.dll"), (Join-Path $Stage "ccl_design_ccl_net.dll"), (Join-Path $Stage "ccl_design_ccl_charts.dll")) + @($crawExes | Where-Object { $_ -like "*.exe" }))
    # REL-19: sign what this build produced (not CCL's sources).
    $shipped = @(Get-ShippedBinaries $Stage)
    Invoke-Sign @($shipped | ForEach-Object { $_.FullName })
    # REL-12: what was built, next to the exe: the build id, the compiler and the SHA-256 of each binary.
    $info = @("Final Forge $Version", "build id: $(if ($env:FINAL_FORGE_BUILD_ID) { $env:FINAL_FORGE_BUILD_ID } else { 'local build' })", "rustc: $((& rustc -V 2>$null) -join ' ')", "target: x86_64-pc-windows-msvc", "")
    $info += $shipped | ForEach-Object { "{0}  {1}" -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.FullName.Substring($Stage.Length + 1) }
    Set-Content -Path (Join-Path $Stage "BUILD-INFO.txt") -Value $info -Encoding ASCII
    Set-Content -Path $Stamp -Value "$(Get-Date -Format o) $StageMode"
    $bytes = 0L
    foreach ($f in (New-Object IO.DirectoryInfo $Stage).EnumerateFiles("*", [IO.SearchOption]::AllDirectories)) { $bytes += $f.Length }
    $mb = [math]::Round($bytes / 1MB, 1)
    Write-Host "Staged $mb MB in $Stage"
}

function Step-Installer {
    Write-Banner 6 "installer" "Inno Setup on installer\FinalForge.iss"
    if (-not (Test-Path $Stamp)) { throw "the stage is not there: run the stage step first (-From stage)" }
    # installer\stage is build output, not source: refuse to package a stage older than the sources it was built from.
    $stagedAt = (Get-Item $Stamp).LastWriteTime
    if ((Get-Newest $BuildInputs -Fresh) -gt $stagedAt) {
        $msg = "installer\stage is stale (staged $stagedAt, sources are newer): rebuild it with -From build-ide, or pass -Force to package it anyway."
        if ($Force) { Write-Warning $msg } else { throw $msg }
    }
    if (Test-UpToDate $Setup @($Stamp, (Join-Path $InstallerDir "FinalForge.iss"))) { Write-Host "Up to date: $Setup (-Force redoes it)"; return }
    $exe = $Iscc
    if (-not $exe) {
        $candidates = @((Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"), (Join-Path ${env:ProgramFiles(x86)} "Inno Setup 6\ISCC.exe"), (Join-Path $env:ProgramFiles "Inno Setup 6\ISCC.exe"))
        $exe = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
        if (-not $exe) { $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue; if ($cmd) { $exe = $cmd.Source } }
    }
    if (-not $exe) { throw "Inno Setup 6 was not found: winget install --id JRSoftware.InnoSetup --scope user (or pass -Iscc <path to ISCC.exe>)" }
    $isccArgs = @("/DAppVersion=$Version")
    # REL-19: Inno runs the command for the setup program and the uninstaller ($f is the file).
    if ($SignTool) { $isccArgs += @("/DSignToolCmd=1", "/Sffsign=$SignTool") }
    if ($Fast) { $isccArgs += @("/DFileSuffix=-fast", "/DCompressionLevel=lzma2/fast") }
    if ($CompressThreads -gt 1) { $isccArgs += "/DCompressThreads=$CompressThreads"; Write-Host "Inno Setup compresses with $CompressThreads block threads (a little larger installer than the default)" -ForegroundColor Yellow }
    & $exe @isccArgs (Join-Path $InstallerDir "FinalForge.iss")
    if ($LASTEXITCODE) { throw "ISCC failed (exit $LASTEXITCODE)" }
    Write-Host ("Installer: {0} ({1} MB)" -f $Setup, [math]::Round((Get-Item $Setup).Length / 1MB, 1))
    # REL-19: SHA256SUMS beside the installer, as the Linux script writes it.
    $sumLine = "{0}  {1}" -f (Get-FileHash $Setup -Algorithm SHA256).Hash.ToLower(), (Split-Path -Leaf $Setup)
    Set-Content -Path (Join-Path (Split-Path -Parent $Setup) "SHA256SUMS") -Value $sumLine -Encoding ASCII
    if (-not $SignTool) { Write-Host "NOT SIGNED: SmartScreen will warn (set FINAL_FORGE_SIGNTOOL or pass -SignTool)" -ForegroundColor Yellow }
}

# ---- run ---------------------------------------------------------------------------------
Write-Host "Final Forge $Version installer: steps $From to $To$(if ($Force) { ' (forced)' })"
$first = [array]::IndexOf($Steps, $From); $last = [array]::IndexOf($Steps, $To)
if ($first -gt $last) { Write-Host "-From $From is after -To ${To}: nothing to do."; exit 0 }
if ($Plan) { Show-Plan; exit 0 }
# How long each step took (compilation is most of it), printed at the end, also after a failure.
function Format-Span([TimeSpan]$t) { if ($t.TotalHours -ge 1) { "{0}h {1:00}m {2:00}s" -f [int]$t.TotalHours, $t.Minutes, $t.Seconds } elseif ($t.TotalMinutes -ge 1) { "{0}m {1:00}s" -f [int]$t.TotalMinutes, $t.Seconds } else { "{0:N1}s" -f $t.TotalSeconds } }
$Times = [ordered]@{}
$Total = [Diagnostics.Stopwatch]::StartNew()
function Write-Times {
    Write-Host ""
    Write-Host "Time per step:" -ForegroundColor Cyan
    foreach ($k in $Times.Keys) { Write-Host ("  {0,-11} {1}" -f $k, (Format-Span $Times[$k])) }
    Write-Host ("  {0,-11} {1}" -f "total", (Format-Span $Total.Elapsed)) -ForegroundColor Cyan
}
try {
    Start-BackgroundWork
    foreach ($s in $Steps[$first..$last]) {
        $Current = $s
        $clock = [Diagnostics.Stopwatch]::StartNew()
        try {
            switch ($s) {
                "build-ide"  { Step-BuildIde }
                "build-data" { Step-BuildData }
                "build-net"  { Step-BuildNet; Step-BuildCharts }
                "build-craw" { Step-BuildCraw }
                "stage"      { Step-Stage }
                "installer"  { Step-Installer }
            }
        } finally {
            $Times[$s] = $clock.Elapsed
            Write-Host ("Step {0} took {1}" -f $s, (Format-Span $clock.Elapsed)) -ForegroundColor DarkGray
        }
    }
} catch {
    Stop-BgPool $script:Pool
    Write-Times
    Write-Progress -Id 1 -Activity "Final Forge installer" -Completed
    Write-Host ""
    Write-Host "Step '$Current' failed: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host "Fix the cause, then continue from that step with:" -ForegroundColor Red
    Write-Host "  powershell -ExecutionPolicy Bypass -File $Script -From $Current" -ForegroundColor Red
    exit 1
}
Stop-BgPool $script:Pool
Write-Times
Write-Progress -Id 1 -Activity "Final Forge installer" -Completed
Write-Host ""
Write-Host "Done." -ForegroundColor Green
if ($Quick) {
    $quickExe = Join-Path $Stage "final-forge.exe"
    if (-not (Test-Path $quickExe)) { Write-Warning "no $quickExe to start" }
    elseif ($NoRun) { Write-Host "Quick build staged: $quickExe" }
    else { Write-Host "Starting $quickExe" -ForegroundColor Cyan; Start-Process -FilePath $quickExe -WorkingDirectory $Stage }
}
