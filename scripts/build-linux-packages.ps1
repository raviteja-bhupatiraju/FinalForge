<#
.SYNOPSIS
  Builds Final Forge's Linux packages (.deb, .rpm, AppImage, optionally the portable tar.gz and the Arch package) on the
  Linux build server and brings them back: dist\linux\final-forge_<version>_amd64.deb, final-forge-<version>-1.x86_64.rpm,
  FinalForge-<version>-x86_64.AppImage, SHA256SUMS and build-linux-packages.log.

.DESCRIPTION
  The packages are made by scripts/package-linux.sh, which runs on the server (cargo, dpkg-deb, rootless podman; no sudo).
  This script is the Windows side of that:

    connect   ssh to the build host without a prompt (BatchMode), find out its $HOME and tools; says what to fix
              (a missing `Host dn1` entry in ~/.ssh/config, a key that is not accepted, ...) when it cannot
    sync      sends this source tree to <RemoteDir> on the host and removes there what was removed here.
              rsync when there is one (rsync.exe on the PATH, or rsync in WSL), else a stream of `tar` over ssh
              that sends only the files that changed since the last sync (a manifest of sizes and times is kept in
              %LOCALAPPDATA%\FinalForge\linux-sync; a sync without changes sends nothing).  The exclude list is the
              repository's build output and tool folders (target*, .git, node_modules, dist, docs\out, installer\stage,
              .craw, .forge, *.apk, *.log, ...); the server's target-linux-release folder and dist-linux are never
              touched by a sync, so cargo builds stay incremental.
    build     `bash -lc 'cd <RemoteDir> && scripts/package-linux.sh --only ... --out dist-linux'` over ssh, the output
              shown live.  CARGO_TARGET_DIR is <RemoteDir>/target-linux-release and is kept between runs.
              The exit code of the remote build is this script's exit code.
    fetch     scp of the packages into -OutDir, then SHA256SUMS (checked against the server's sha256sum) and the log
    verify    checks on this machine: size > 0, the deb's `ar` members, the rpm lead magic (ED AB EE DB), the ELF magic
              and the 'AI' marker of the AppImage; then how to install or run each

  Needs on this machine: OpenSSH (ssh.exe, scp.exe: Windows 10/11 have them) and tar.exe (in Windows too); rsync is optional.
  Needs on the server: the user's key in ~/.ssh/authorized_keys, the Rust toolchain, dpkg-deb, podman (rpm, and the Arch
  package), curl or wget once (the AppImage tool: appimagetool is downloaded into ~/.cache/final-forge; with no internet
  copy appimagetool-x86_64.AppImage there and set APPIMAGETOOL=/path in the server's environment, see docs).

  Setting up the host (once).  Add to %USERPROFILE%\.ssh\config:

      Host dn1
          HostName <address or DNS name of the build server>
          User <your user name on it>
          IdentityFile ~/.ssh/id_ed25519

  and check:  ssh -o BatchMode=yes dn1 true      (no prompt, exit 0).  Without such an entry give the host with
  -BuildHost user@address and, as needed, -Port, -IdentityFile, -SshConfig, -SshOptions.

  AppImage and GTK: the IDE loads GTK 3 with dlopen at run time and the AppImage does not bundle it; the AppImage needs the
  host's GTK 3 (AppRun says so when it is missing).  The Skia widgetset (no GTK) is not part of the IDE's build yet, so there
  is no -AppImageWidgetset option.

  If a step fails, the message names it and the command that continues from it.

.PARAMETER BuildHost     The ssh host (default: $env:FINAL_FORGE_BUILD_HOST, else dn1): a Host name from ~/.ssh/config or user@address.
.PARAMETER RemoteDir     The checkout folder on the host (default ~/code/RustStudio; the folder name was kept on purpose).
.PARAMETER Only          Which packages: deb, rpm, appimage, tar, arch (comma separated; default deb,rpm,appimage).
.PARAMETER NoBuild       Do not build the IDE again: package the host's existing release build (package-linux.sh --no-build).
.PARAMETER NoSync        Skip the source sync (the host's tree is built as it is).
.PARAMETER OutDir        Where the packages go (default dist\linux).
.PARAMETER Version       The version in the file names (default: the IDE crate's, like build-installer.ps1).  The packages are
                         named after APP_VERSION in scripts/linux/app.env; a difference is reported.
.PARAMETER SshConfig     An ssh config file (ssh -F).
.PARAMETER Port          The ssh port (ssh -p, scp -P).
.PARAMETER IdentityFile  A private key (ssh -i).
.PARAMETER SshOptions    More ssh arguments, e.g. -SshOptions "StrictHostKeyChecking=accept-new" (an entry that is not an option
                         and has an = becomes -o entry; entries starting with - are passed as they are).
.PARAMETER SyncMethod    auto (default: rsync, rsync in WSL, then tar), rsync or tar.
.PARAMETER NoDesignLibs  Pass --no-design-libs: leave the Net and Charts design-time libraries out of the packages (they are built by default, REL-16; the builds are long).
.PARAMETER Jobs          Cargo's job count on the host (CARGO_BUILD_JOBS; default: the host decides).
.PARAMETER Clean         Start cold: delete the host's target-linux-release and dist-linux, the local copies of the packages, and
                         the sync manifest (the next sync sends everything).
.PARAMETER DryRun        Print every command that would run and run nothing that changes anything (the local read-only checks still run).
.PARAMETER From          Start at this step (connect, sync, build, fetch, verify). Default: connect.

.EXAMPLE
  scripts\build-linux-packages.ps1 -DryRun
.EXAMPLE
  scripts\build-linux-packages.ps1
.EXAMPLE
  scripts\build-linux-packages.ps1 -Only appimage -BuildHost me@10.0.0.5 -IdentityFile C:\keys\dn1
.EXAMPLE
  scripts\build-linux-packages.ps1 -NoSync -NoBuild -Only deb,rpm,appimage,tar
#>
param(
    [string]$BuildHost = $(if ($env:FINAL_FORGE_BUILD_HOST) { $env:FINAL_FORGE_BUILD_HOST } else { "dn1" }),
    [string]$RemoteDir = "~/code/RustStudio",
    [string[]]$Only = @("deb", "rpm", "appimage"),
    [switch]$NoBuild,
    [switch]$NoSync,
    [string]$OutDir = "",
    [string]$Version = "",
    [string]$SshConfig = "",
    [int]$Port = 0,
    [string]$IdentityFile = "",
    [string[]]$SshOptions = @(),
    [ValidateSet("auto", "rsync", "tar")][string]$SyncMethod = "auto",
    [switch]$NoDesignLibs,
    [int]$Jobs = 0,
    [switch]$Clean,
    [switch]$DryRun,
    [ValidateSet("connect", "sync", "build", "fetch", "verify")][string]$From = "connect"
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
$Script = "scripts\build-linux-packages.ps1"
$Steps  = @("connect", "sync", "build", "fetch", "verify")
$Current = ""
$script:FailCode = 1
$script:Log = New-Object System.Collections.Generic.List[string]
$script:RemoteHome = $null
$RemoteOut = "dist-linux"           # the server's output folder (inside RemoteDir; never synced, never deleted)
$RemoteTarget = "target-linux-release"

# ---- parameters ----------------------------------------------------------------------------
$OnlyList = @($Only | ForEach-Object { $_ -split "[,;\s]+" } | Where-Object { $_ } | ForEach-Object { $_.ToLowerInvariant() } | Select-Object -Unique)
foreach ($k in $OnlyList) { if (@("deb", "rpm", "appimage", "tar", "arch") -notcontains $k) { throw "-Only: unknown package kind '$k' (deb, rpm, appimage, tar, arch)" } }
if (-not $OnlyList.Count) { throw "-Only is empty (deb, rpm, appimage, tar, arch)" }
if (-not $OutDir) { $OutDir = Join-Path $Root "dist\linux" }
elseif (-not [IO.Path]::IsPathRooted($OutDir)) { $OutDir = Join-Path (Get-Location).Path $OutDir }
$OutDir = [IO.Path]::GetFullPath($OutDir)
if (-not $Version) {
    $Version = (Select-String -Path (Join-Path $Root "crates\final-forge\Cargo.toml") -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
}
$AppEnvVersion = $null
$appEnv = Join-Path $Root "scripts\linux\app.env"
if (Test-Path $appEnv) {
    $m = Select-String -Path $appEnv -Pattern '^APP_VERSION="([^"]+)"' | Select-Object -First 1
    if ($m) { $AppEnvVersion = $m.Matches[0].Groups[1].Value }
}
if ($RemoteDir -notmatch '^[A-Za-z0-9_./~@+=,:-]+$') { throw "-RemoteDir '$RemoteDir' has characters this script does not quote (use letters, digits and _ . / ~ - only)" }
if ($RemoteDir -match '(^|/)\.\.(/|$)') { throw "-RemoteDir must not contain '..'" }

# ---- quoting and processes -----------------------------------------------------------------
# One argument the way CreateProcess / the C runtime parse it (what the child receives, and what -DryRun prints).
function ConvertTo-WinArg([string]$a) {
    if ($a.Length -gt 0 -and $a -notmatch '[\s"]') { return $a }
    $sb = New-Object System.Text.StringBuilder
    [void]$sb.Append('"')
    $bs = 0
    foreach ($c in $a.ToCharArray()) {
        if ($c -eq [char]'\') { $bs++ }
        elseif ($c -eq [char]'"') { [void]$sb.Append([char]'\', $bs * 2 + 1); [void]$sb.Append('"'); $bs = 0 }
        else { if ($bs) { [void]$sb.Append([char]'\', $bs) }; [void]$sb.Append($c); $bs = 0 }
    }
    if ($bs) { [void]$sb.Append([char]'\', $bs * 2) }
    [void]$sb.Append('"')
    $sb.ToString()
}

# A word for a POSIX shell: single-quoted.
function ConvertTo-ShWord([string]$s) { "'" + $s.Replace("'", "'\''") + "'" }

function Format-Cmd([string]$Exe, [string[]]$CmdArgs) {
    $name = [IO.Path]::GetFileName($Exe)
    (@($name) + @($CmdArgs | ForEach-Object { ConvertTo-WinArg $_ })) -join " "
}

function Add-Log([string]$line) { $script:Log.Add($line) }

function Find-Tool([string]$Name) {
    $c = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($c) { $c.Source } else { $null }
}

function New-Proc([string]$Exe, [string[]]$CmdArgs, [string]$WorkDir = "") {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Exe
    $psi.Arguments = (@($CmdArgs | ForEach-Object { ConvertTo-WinArg $_ })) -join " "
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    if ($WorkDir) { $psi.WorkingDirectory = $WorkDir }
    $psi.StandardOutputEncoding = [Text.Encoding]::UTF8
    $psi.StandardErrorEncoding = [Text.Encoding]::UTF8
    # Process writes the console's input encoding's preamble (a UTF-8 BOM) into the child's stdin: that would corrupt a tar stream.
    $savedEnc = $null
    try { $savedEnc = [Console]::InputEncoding; [Console]::InputEncoding = New-Object System.Text.UTF8Encoding $false } catch { }
    try { [System.Diagnostics.Process]::Start($psi) }
    finally { if ($savedEnc) { try { [Console]::InputEncoding = $savedEnc } catch { } } }
}

# Runs a tool: returns Code, Out (stdout lines) and Err (stderr lines).  -Stream shows the lines as they come (and logs them).
# -Stdin is sent as bytes.  -Always runs it also in -DryRun (read-only probes only).  In -DryRun the command is printed instead.
function Invoke-Tool([string]$Exe, [string[]]$CmdArgs, [switch]$Stream, [byte[]]$Stdin, [switch]$Always, [string]$Note = "", [string]$WorkDir = "") {
    $text = Format-Cmd $Exe $CmdArgs
    if ($Note) { $text += "    # $Note" }
    if ($DryRun -and -not $Always) {
        Write-Host "[dry-run] $text" -ForegroundColor DarkYellow
        Add-Log "[dry-run] $text"
        return [pscustomobject]@{ Code = 0; Out = @(); Err = @(); Skipped = $true }
    }
    Write-Host "> $text" -ForegroundColor DarkGray
    Add-Log "> $text"
    $p = New-Proc $Exe $CmdArgs $WorkDir
    try {
        if ($Stdin -and $Stdin.Length) { $p.StandardInput.BaseStream.Write($Stdin, 0, $Stdin.Length); $p.StandardInput.BaseStream.Flush() }
        try { $p.StandardInput.Close() } catch { }
        $out = New-Object System.Collections.Generic.List[string]
        $err = New-Object System.Collections.Generic.List[string]
        $tOut = $p.StandardOutput.ReadLineAsync(); $tErr = $p.StandardError.ReadLineAsync()
        while ($tOut -or $tErr) {
            $pending = @(); if ($tOut) { $pending += $tOut }; if ($tErr) { $pending += $tErr }
            [void][System.Threading.Tasks.Task]::WaitAny([System.Threading.Tasks.Task[]]$pending)
            if ($tOut -and $tOut.IsCompleted) {
                $l = $tOut.Result
                if ($null -eq $l) { $tOut = $null } else { $out.Add($l); if ($Stream) { Write-Host $l; Add-Log $l }; $tOut = $p.StandardOutput.ReadLineAsync() }
            }
            if ($tErr -and $tErr.IsCompleted) {
                $l = $tErr.Result
                if ($null -eq $l) { $tErr = $null } else { $err.Add($l); if ($Stream) { Write-Host $l -ForegroundColor Yellow; Add-Log $l }; $tErr = $p.StandardError.ReadLineAsync() }
            }
        }
        $p.WaitForExit()
        $code = $p.ExitCode
    } finally { $p.Dispose() }
    if (-not $Stream) { foreach ($l in $out) { Add-Log $l }; foreach ($l in $err) { Add-Log $l } }
    [pscustomobject]@{ Code = $code; Out = $out.ToArray(); Err = $err.ToArray(); Skipped = $false }
}

# producer | consumer, byte for byte (tar | ssh).  Returns the consumer's result; throws when the producer fails.
function Invoke-Pipe([string]$ProdExe, [string[]]$ProdArgs, [string]$ConsExe, [string[]]$ConsArgs, [string]$Note = "") {
    $text = (Format-Cmd $ProdExe $ProdArgs) + " | " + (Format-Cmd $ConsExe $ConsArgs)
    if ($Note) { $text += "    # $Note" }
    if ($DryRun) { Write-Host "[dry-run] $text" -ForegroundColor DarkYellow; Add-Log "[dry-run] $text"; return [pscustomobject]@{ Code = 0; Out = @(); Err = @() } }
    Write-Host "> $text" -ForegroundColor DarkGray
    Add-Log "> $text"
    $prod = New-Proc $ProdExe $ProdArgs
    $cons = New-Proc $ConsExe $ConsArgs
    try {
        $prodErr = $prod.StandardError.ReadToEndAsync(); $consErr = $cons.StandardError.ReadToEndAsync(); $consOut = $cons.StandardOutput.ReadToEndAsync()
        try { $prod.StandardInput.Close() } catch { }
        $buf = New-Object byte[] 262144
        $total = 0L
        $src = $prod.StandardOutput.BaseStream; $dst = $cons.StandardInput.BaseStream
        try {
            while (($n = $src.Read($buf, 0, $buf.Length)) -gt 0) { $dst.Write($buf, 0, $n); $total += $n }
            $dst.Flush()
        } catch [System.IO.IOException] { }   # the consumer ended early: its exit code and message tell why
        try { $cons.StandardInput.Close() } catch { }
        $prod.WaitForExit(); $cons.WaitForExit()
        $res = [pscustomobject]@{ Code = $cons.ExitCode; ProducerCode = $prod.ExitCode; Bytes = $total; Out = @($consOut.Result -split "\r?\n" | Where-Object { $_ }); Err = @($consErr.Result -split "\r?\n" | Where-Object { $_ }); ProducerErr = $prodErr.Result }
    } finally { $prod.Dispose(); $cons.Dispose() }
    foreach ($l in $res.Out) { Write-Host $l; Add-Log $l }
    foreach ($l in $res.Err) { Write-Host $l -ForegroundColor Yellow; Add-Log $l }
    $res
}

function Stop-Step([string]$Message, [int]$Code = 1) {
    $script:FailCode = if ($Code -gt 0) { $Code } else { 1 }
    throw $Message
}

# ---- ssh / scp setup ------------------------------------------------------------------------
$Ssh = Find-Tool "ssh"; $Scp = Find-Tool "scp"
$SshArgs = @("-o", "BatchMode=yes", "-o", "ConnectTimeout=10")
$ScpArgs = @("-o", "BatchMode=yes", "-o", "ConnectTimeout=10")
$RsyncSsh = @("-o", "BatchMode=yes", "-o", "ConnectTimeout=10")     # the same options as one list for rsync -e
if ($SshConfig)    { $SshConfig = [IO.Path]::GetFullPath($SshConfig); $SshArgs += @("-F", $SshConfig); $ScpArgs += @("-F", $SshConfig); $RsyncSsh += @("-F", $SshConfig) }
if ($Port -gt 0)   { $SshArgs += @("-p", "$Port"); $ScpArgs += @("-P", "$Port"); $RsyncSsh += @("-p", "$Port") }
if ($IdentityFile) { $IdentityFile = [IO.Path]::GetFullPath($IdentityFile); $SshArgs += @("-i", $IdentityFile); $ScpArgs += @("-i", $IdentityFile); $RsyncSsh += @("-i", $IdentityFile) }
foreach ($o in $SshOptions) {
    if (-not $o) { continue }
    $pair = if ($o.StartsWith("-")) { @($o) } elseif ($o.Contains("=")) { @("-o", $o) } else { @($o) }
    $SshArgs += $pair; $ScpArgs += $pair; $RsyncSsh += $pair
}

# The remote path as a shell word (inside the script that bash -lc runs), and the way the host's login shell sees it.
if ($RemoteDir -eq "~") { $RemoteExpr = '"$HOME"' }
elseif ($RemoteDir.StartsWith("~/")) { $RemoteExpr = '"$HOME"/' + (ConvertTo-ShWord $RemoteDir.Substring(2)) }
elseif ($RemoteDir.StartsWith("/")) { $RemoteExpr = ConvertTo-ShWord $RemoteDir }
else { $RemoteExpr = '"$HOME"/' + (ConvertTo-ShWord $RemoteDir) }

# A command on the host: ssh <options> <host> bash -lc '<script>'
function Invoke-Remote([string]$ScriptText, [switch]$Stream, [byte[]]$Stdin, [switch]$Always, [string]$Note = "") {
    if (-not $Ssh) { Stop-Step "ssh.exe was not found on the PATH (Windows: Settings > Apps > Optional features > OpenSSH Client)" }
    $cmd = "bash -lc " + (ConvertTo-ShWord $ScriptText)
    if ($DryRun -and -not $Always) { Write-Host "            on $BuildHost the shell runs: $cmd" -ForegroundColor DarkYellow }
    Invoke-Tool $Ssh ($SshArgs + @($BuildHost, $cmd)) -Stream:$Stream -Stdin $Stdin -Always:$Always -Note $Note
}
function Get-RemoteAbs {
    # The absolute path of RemoteDir on the host (needs the home folder when it starts with ~).
    if ($RemoteDir.StartsWith("/")) { return $RemoteDir.TrimEnd("/") }
    $home_ = $script:RemoteHome
    if (-not $home_) {
        if ($DryRun) { return $RemoteDir.TrimEnd("/") }
        $r = Invoke-Remote 'FF_STEP=home; printf "HOME=%s\n" "$HOME"' -Always
        if ($r.Code) { Stop-Step "cannot ask $BuildHost for its home folder (ssh exit $($r.Code))" $r.Code }
        $line = @($r.Out | Where-Object { $_ -like "HOME=*" })[0]
        if (-not $line) { Stop-Step "$BuildHost did not answer with its home folder" }
        $home_ = $line.Substring(5).TrimEnd("/"); $script:RemoteHome = $home_
    }
    if ($RemoteDir -eq "~") { $home_ } elseif ($RemoteDir.StartsWith("~/")) { "$home_/" + $RemoteDir.Substring(2).TrimEnd("/") } else { "$home_/" + $RemoteDir.TrimEnd("/") }
}

# ---- what the sync leaves out (rsync --exclude and the tar walker use the same lists) ---------------
$ExcludeDirNames = @("target", "node_modules", ".git", ".forge", ".craw", ".vs", ".idea", "zig-out", ".zig-cache", "nimcache", "__pycache__", ".rust-studio", ".claude")
$ExcludeDirGlobs = @("target-*")                                  # target-agent1, target-linux-release, ...
$ExcludeRootDirs = @("dist", "dist-linux", "docs/out", "installer/stage")   # relative to the repository root
$ExcludeFileGlobs = @("*.apk", "*.log", "*.pdb", "*.pyc", "*.swp", ".DS_Store", "Thumbs.db")
$ExcludeRootFiles = @(".final-forge-sync-id")                       # the marker the tar sync keeps on the host
function Get-RsyncExcludes {
    $x = @()
    foreach ($d in $ExcludeRootDirs) { $x += "--exclude=/$d/" }
    foreach ($f in $ExcludeRootFiles) { $x += "--exclude=/$f" }
    foreach ($d in $ExcludeDirNames) { $x += "--exclude=$d/" }
    foreach ($d in $ExcludeDirGlobs) { $x += "--exclude=$d/" }
    foreach ($f in $ExcludeFileGlobs) { $x += "--exclude=$f" }
    $x
}
function Test-ExcludedDir([string]$name, [string]$rel) {
    if ($ExcludeDirNames -contains $name) { return $true }
    foreach ($g in $ExcludeDirGlobs) { if ($name -like $g) { return $true } }
    $ExcludeRootDirs -contains $rel
}
function Test-ExcludedFile([string]$name, [string]$rel) {
    foreach ($g in $ExcludeFileGlobs) { if ($name -like $g) { return $true } }
    $ExcludeRootFiles -contains $rel
}

# All files to send: relative path (forward slashes) -> "size|ticks".  Read-only.
function Get-SyncFiles {
    $files = @{}
    $stack = New-Object System.Collections.Generic.Stack[string]
    $stack.Push("")
    while ($stack.Count) {
        $rel = $stack.Pop()
        $di = New-Object System.IO.DirectoryInfo ($(if ($rel) { [IO.Path]::Combine($Root, $rel.Replace("/", "\")) } else { $Root }))
        foreach ($e in $di.EnumerateFileSystemInfos()) {
            $name = $e.Name
            $path = if ($rel) { "$rel/$name" } else { $name }
            if ($e.Attributes -band [IO.FileAttributes]::Directory) {
                if ($e.Attributes -band [IO.FileAttributes]::ReparsePoint) { continue }
                if (Test-ExcludedDir $name $path) { continue }
                $stack.Push($path)
            } else {
                if (Test-ExcludedFile $name $path) { continue }
                $files[$path] = "{0}|{1}" -f $e.Length, $e.LastWriteTimeUtc.Ticks
            }
        }
    }
    $files
}

# ---- output names ----------------------------------------------------------------------------
$V = [regex]::Escape($Version)
$Kinds = [ordered]@{
    deb      = @{ Pattern = "^final-forge_${V}_(amd64|arm64)\.deb$";                  Name = "final-forge_${Version}_amd64.deb";             Glob = "final-forge_*.deb" }
    rpm      = @{ Pattern = "^final-forge-${V}-1\.(x86_64|aarch64)\.rpm$";            Name = "final-forge-${Version}-1.x86_64.rpm";          Glob = "final-forge-*.rpm" }
    appimage = @{ Pattern = "^FinalForge-${V}-(x86_64|aarch64)\.AppImage$";           Name = "FinalForge-${Version}-x86_64.AppImage";        Glob = "FinalForge-*.AppImage" }
    tar      = @{ Pattern = "^final-forge-${V}-linux-(x86_64|aarch64)\.tar\.gz$";     Name = "final-forge-${Version}-linux-x86_64.tar.gz";   Glob = "final-forge-*-linux-*.tar.gz" }
    arch     = @{ Pattern = "^(PKGBUILD|final-forge-${V}-1-(x86_64|aarch64)\.pkg\.tar\.(zst|xz|gz))$"; Name = "final-forge-${Version}-1-x86_64.pkg.tar.zst"; Glob = "final-forge-*.pkg.tar.* PKGBUILD" }
}

function Write-Banner([int]$n, [string]$name, [string]$what) {
    Write-Host ""
    Write-Host "=== Step $n/$($Steps.Count): $name - $what ===" -ForegroundColor Cyan
    Add-Log ""; Add-Log "=== Step $n/$($Steps.Count): $name - $what ==="
}

# ---- step: connect --------------------------------------------------------------------------
function Step-Connect {
    Write-Banner 1 "connect" "ssh to $BuildHost"
    if (-not $Ssh) { Stop-Step "ssh.exe is not on the PATH. Windows 10/11: Settings > Apps > Optional features > OpenSSH Client (or install Git for Windows and use its ssh)." }
    $r = Invoke-Tool $Ssh ($SshArgs + @($BuildHost, "true")) -Always:$false -Note "reachability"
    if ($r.Skipped) { } elseif ($r.Code) { Stop-Step (Get-ConnectHelp $r) $r.Code }
    if (-not $DryRun) {
        Write-Host "Reachable."
        $probe = 'FF_STEP=probe; printf "HOME=%s\n" "$HOME"; for t in cargo dpkg-deb podman curl wget tar rsync python3; do if command -v $t >/dev/null 2>&1; then echo "tool:$t=yes"; else echo "tool:$t=no"; fi; done; printf "ARCH=%s\n" "$(uname -m)"; if [ -d ' + $RemoteExpr + ' ]; then echo "dir=yes"; else echo "dir=no"; fi'
        $p = Invoke-Remote $probe -Always -Note "home folder and tools"
        if ($p.Code) { Stop-Step "the probe on $BuildHost failed (exit $($p.Code)): $($p.Err -join ' ')" $p.Code }
        $tools = @{}
        foreach ($l in $p.Out) {
            if ($l -like "HOME=*") { $script:RemoteHome = $l.Substring(5).TrimEnd("/") }
            elseif ($l -match '^tool:([^=]+)=(yes|no)$') { $tools[$Matches[1]] = ($Matches[2] -eq "yes") }
        }
        if (-not $script:RemoteHome) { Stop-Step "$BuildHost did not report its home folder (is 'bash' installed there?)" }
        $arch = (@($p.Out | Where-Object { $_ -like "ARCH=*" })[0]) -replace '^ARCH=', ''
        Write-Host ("Host {0}: home {1}, {2}, checkout {3}" -f $BuildHost, $script:RemoteHome, $arch, (Get-RemoteAbs))
        $need = @{ deb = @("dpkg-deb"); rpm = @("podman"); arch = @("podman"); appimage = @() }
        if (-not $NoBuild) { if (-not $tools["cargo"]) { Write-Warning "cargo is not on the PATH of a login shell on ${BuildHost}: the IDE build will fail (install rustup there, or use -NoBuild)." } }
        foreach ($k in $OnlyList) { foreach ($t in $need[$k]) { if (-not $tools[$t]) { Write-Warning "$t is not on $BuildHost; it is needed for the $k package." } } }
        if ($OnlyList -contains "appimage" -and -not ($tools["curl"] -or $tools["wget"])) { Write-Warning "neither curl nor wget is on ${BuildHost}: copy appimagetool-x86_64.AppImage there and set APPIMAGETOOL=<path> (docs: guides/linux)." }
        if (-not $tools["python3"]) { Write-Warning "python3 is not on ${BuildHost}: scripts/package-linux.sh needs it (icons, the CCL manifest)." }
        if (-not $tools["tar"]) { Stop-Step "tar is not on $BuildHost" }
    }
    if ($Clean) {
        Write-Host "Clean: deleting the host's $RemoteTarget and $RemoteOut, the local packages and the sync manifest."
        $c = Invoke-Remote ('FF_STEP=clean; set -e; cd ' + $RemoteExpr + ' 2>/dev/null && rm -rf ' + $RemoteTarget + ' ' + $RemoteOut + ' .final-forge-sync-id || true')
        if ($c.Code) { Stop-Step "the remote clean failed (exit $($c.Code))" $c.Code }
        if (Test-Path -LiteralPath $OutDir) {
            foreach ($k in $Kinds.Keys) { foreach ($g in ($Kinds[$k].Glob -split ' ')) { Get-ChildItem -LiteralPath $OutDir -Filter $g -File -ErrorAction SilentlyContinue | ForEach-Object { if ($DryRun) { Write-Host "[dry-run] delete $($_.FullName)" -ForegroundColor DarkYellow } else { Remove-Item -LiteralPath $_.FullName -Force } } }
            }
        }
        $mf = Get-ManifestPath
        if (Test-Path -LiteralPath $mf) { if ($DryRun) { Write-Host "[dry-run] delete $mf" -ForegroundColor DarkYellow } else { Remove-Item -LiteralPath $mf -Force } }
    }
}

function Get-ConnectHelp($r) {
    $err = ($r.Err -join "`n").Trim()
    $cfg = Join-Path $env:USERPROFILE ".ssh\config"
    $head = "Cannot reach '$BuildHost' over ssh (exit $($r.Code))"
    if ($err) { $head += ":`n  " + ($err -replace "`n", "`n  ") }
    $tail = "`nTest it by hand with:  ssh -o BatchMode=yes -o ConnectTimeout=10 $BuildHost true   (it must print nothing and exit 0)."
    if ($err -match 'Could not resolve hostname|Name or service not known|No such host|nodename nor servname') {
        return "$head`n`nThe name '$BuildHost' does not resolve on this machine. Add a Host entry to $cfg :`n`n    Host $BuildHost`n        HostName <address or DNS name of the build server>`n        User <your user name on it>`n        IdentityFile ~/.ssh/id_ed25519`n`nor give the machine directly: -BuildHost user@address  (and, as needed, -Port N, -IdentityFile <key>, -SshConfig <file>, -SshOptions ...).$tail"
    }
    if ($err -match 'Permission denied|publickey|no mutual signature|Too many authentication failures') {
        return "$head`n`nThe server refused the key. The ssh key must be in the server's ~/.ssh/authorized_keys and usable without a prompt (BatchMode):`n    ssh-keygen -t ed25519            (once, if you have no key)`n    type %USERPROFILE%\.ssh\id_ed25519.pub | ssh $BuildHost ""cat >> ~/.ssh/authorized_keys""   (asks the password this once)`nor name the key: -IdentityFile <path>. A key with a passphrase needs ssh-agent (Get-Service ssh-agent | Set-Service -StartupType Manual; Start-Service ssh-agent; ssh-add).$tail"
    }
    if ($err -match 'Host key verification failed|REMOTE HOST IDENTIFICATION|authenticity of host') {
        return "$head`n`nThe host key is not trusted yet (or it changed). Connect once by hand to accept it:  ssh $BuildHost   -- or pass -SshOptions StrictHostKeyChecking=accept-new.$tail"
    }
    if ($err -match 'timed out|Connection refused|No route to host|Network is unreachable') {
        return "$head`n`nThe machine did not answer on the ssh port. Is it on (VPN, campus network)? Another port: -Port N.$tail"
    }
    "$head$tail"
}

# ---- step: sync -----------------------------------------------------------------------------
function Get-StateDir {
    if ($env:FINAL_FORGE_SYNC_STATE) { $env:FINAL_FORGE_SYNC_STATE } else { Join-Path $env:LOCALAPPDATA "FinalForge\linux-sync" }
}
function Get-ManifestPath {
    $sha = [Security.Cryptography.SHA256]::Create()
    $key = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes("$BuildHost|$RemoteDir|$Root"))).Replace("-", "").Substring(0, 16).ToLowerInvariant()
    Join-Path (Get-StateDir) "$key.manifest"
}
function Read-Manifest([string]$path) {
    $m = @{ Id = $null; Files = @{} }
    if (-not (Test-Path -LiteralPath $path)) { return $m }
    foreach ($l in [IO.File]::ReadAllLines($path)) {
        if ($l.StartsWith("id=")) { $m.Id = $l.Substring(3) }
        elseif ($l -match '^(\d+\|\d+)\|(.+)$') { $m.Files[$Matches[2]] = $Matches[1] }
    }
    $m
}

function ConvertTo-PosixPath([string]$p, [string]$style) {
    $full = [IO.Path]::GetFullPath($p).TrimEnd("\")
    if ($full -match '^([A-Za-z]):(.*)$') {
        $drive = $Matches[1].ToLowerInvariant(); $rest = $Matches[2].Replace("\", "/")
        switch ($style) { "wsl" { return "/mnt/$drive$rest" } "cygwin" { return "/cygdrive/$drive$rest" } default { return "/$drive$rest" } }
    }
    $full.Replace("\", "/")
}

# "native", "wsl" or $null: how rsync can run here.
function Find-Rsync {
    if ($SyncMethod -eq "tar") { return $null }
    $r = Find-Tool "rsync"
    if ($r) { return @{ Kind = "native"; Exe = $r } }
    $wsl = Find-Tool "wsl"
    if ($wsl) {
        $probe = Invoke-Tool $wsl @("--exec", "rsync", "--version") -Always
        if ($probe.Code -eq 0) { return @{ Kind = "wsl"; Exe = $wsl } }
    }
    $null
}

function Step-Sync {
    Write-Banner 2 "sync" "source tree to ${BuildHost}:$RemoteDir"
    if ($NoSync) { Write-Host "Skipped (-NoSync): the host's tree is built as it is."; return }
    $abs = Get-RemoteAbs
    $parts = @($abs.Trim("/") -split "/" | Where-Object { $_ })
    if ($parts.Count -lt 2 -or ($script:RemoteHome -and $abs.TrimEnd("/") -eq $script:RemoteHome)) { Stop-Step "refusing to sync into '$abs': the checkout folder must be a folder of its own below the home folder (a sync deletes files there)" }
    $m = Invoke-Remote ('FF_STEP=mkdir; mkdir -p ' + $RemoteExpr) -Note "the checkout folder"
    if ($m.Code) { Stop-Step "cannot create $RemoteDir on $BuildHost (ssh exit $($m.Code)): $($m.Err -join ' ')" $m.Code }
    $rs = Find-Rsync
    if ($SyncMethod -eq "rsync" -and -not $rs) { Stop-Step "-SyncMethod rsync: no rsync.exe on the PATH and none in WSL (wsl --exec rsync). Install one, or use -SyncMethod tar." }
    if ($rs) { Sync-Rsync $rs $abs } else { Sync-Tar $abs }
}

function Sync-Rsync($rs, [string]$abs) {
    $style = "msys"
    if ($rs.Kind -eq "wsl") { $style = "wsl" } elseif ($rs.Exe -match 'cwrsync|cygwin') { $style = "cygwin" }
    $src = (ConvertTo-PosixPath $Root $style).TrimEnd("/") + "/"
    # rsync starts ssh itself: the same ssh and options as everywhere else; WSL's rsync starts the Windows ssh.exe.
    $sshCmd = if ($rs.Kind -eq "wsl") { "ssh.exe" } else { ConvertTo-WinArg ($Ssh.Replace("\", "/")) }
    $sshOpts = @($RsyncSsh | ForEach-Object { if ($rs.Kind -eq "wsl" -and $_ -match '^[A-Za-z]:\\') { $_.Replace("\", "/") } else { ConvertTo-WinArg ($_.Replace("\", "/")) } })
    $e = ($sshCmd + " " + ($sshOpts -join " ")).Trim()
    $a = @("-rltz", "--delete", "-i", "--stats", "-e", $e) + (Get-RsyncExcludes) + @($src, "${BuildHost}:$abs/")
    if ($rs.Kind -eq "wsl") { $exe = $rs.Exe; $a = @("--exec", "rsync") + $a } else { $exe = $rs.Exe }
    Write-Host "Sync with rsync ($($rs.Kind)); --delete acts only inside $abs"
    $r = Invoke-Tool $exe $a -Stream -Note "source sync"
    if ($r.Code) { Stop-Step "rsync failed (exit $($r.Code)). Run it again; if rsync cannot start ssh here, use -SyncMethod tar." $r.Code }
}

function Sync-Tar([string]$abs) {
    $tar = Find-Tool "tar"
    if (-not $tar) { Stop-Step "no tar.exe on the PATH (Windows 10/11 have C:\Windows\System32\tar.exe; Git for Windows has one too) and no rsync: nothing to send the files with" }
    Write-Host "Sync with tar over ssh (no rsync): only files that changed since the last sync are sent"
    $t0 = [Diagnostics.Stopwatch]::StartNew()
    $now = Get-SyncFiles
    $mfPath = Get-ManifestPath
    $old = Read-Manifest $mfPath
    # Is the host still the tree the manifest describes?  (Its marker file holds the manifest's id.)
    $full = $false
    if (-not $old.Id) { $full = $true; Write-Host "No manifest yet: first sync, everything is sent." }
    elseif (-not $DryRun) {
        $c = Invoke-Remote ('FF_STEP=syncstate; cat ' + $RemoteExpr + '/.final-forge-sync-id 2>/dev/null || true') -Always -Note "is the host in the state of the last sync?"
        $hostId = (@($c.Out)[0])
        if ($hostId -ne $old.Id) { $full = $true; Write-Host "The host's tree is not the one the manifest describes: everything is sent." }
    }
    $changed = New-Object System.Collections.Generic.List[string]
    $removed = New-Object System.Collections.Generic.List[string]
    foreach ($k in ($now.Keys | Sort-Object { $_ }  -CaseSensitive)) { if ($full -or -not $old.Files.ContainsKey($k) -or $old.Files[$k] -ne $now[$k]) { $changed.Add($k) } }
    if (-not $full) { foreach ($k in ($old.Files.Keys | Sort-Object -CaseSensitive)) { if (-not $now.ContainsKey($k)) { $removed.Add($k) } } }
    $bytes = 0L; foreach ($k in $changed) { $bytes += [long]($now[$k].Split("|")[0]) }
    Write-Host ("{0} files in the tree, {1} to send ({2:N1} MB), {3} to delete on the host" -f $now.Count, $changed.Count, ($bytes / 1MB), $removed.Count)
    $newId = [guid]::NewGuid().ToString("N")
    if ($changed.Count -or $full) {
        $list = Join-Path ([IO.Path]::GetTempPath()) ("ff-sync-" + $newId + ".txt")
        if (-not $DryRun) { [IO.File]::WriteAllText($list, (($changed -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false)) }
        $remote = 'FF_STEP=extract; set -e; cd ' + $RemoteExpr + ' && tar -xmf - --no-same-owner && printf %s ' + $newId + ' > .final-forge-sync-id'
        $cmd = "bash -lc " + (ConvertTo-ShWord $remote)
        try {
            $r = Invoke-Pipe $tar @("-cf", "-", "-C", $Root, "-T", $list) $Ssh ($SshArgs + @($BuildHost, $cmd)) -Note "$($changed.Count) files"
        } finally { if (Test-Path -LiteralPath $list) { Remove-Item -LiteralPath $list -Force } }
        if (-not $DryRun) {
            if ($r.ProducerCode) { Stop-Step "tar failed (exit $($r.ProducerCode)): $($r.ProducerErr)" $r.ProducerCode }
            if ($r.Code) { Stop-Step "the extraction on $BuildHost failed (exit $($r.Code))" $r.Code }
            Write-Host ("Sent {0:N1} MB in {1}" -f ($r.Bytes / 1MB), (Format-Span $t0.Elapsed))
        }
    } else {
        Write-Host "Nothing changed: nothing to send."
    }
    if ($removed.Count) {
        $body = [Text.Encoding]::UTF8.GetBytes((($removed | Where-Object { $_ -notmatch '(^|/)\.\.(/|$)' }) -join "`n") + "`n")
        $rm = Invoke-Remote ('FF_STEP=remove; cd ' + $RemoteExpr + ' && while IFS= read -r f; do rm -f -- "$f"; done') -Stdin $body -Note "$($removed.Count) deleted files"
        if ($rm.Code) { Stop-Step "removing the deleted files on $BuildHost failed (exit $($rm.Code))" $rm.Code }
    }
    if ($DryRun) { return }
    # Remember the state only when the host has it.
    if (-not (Test-Path -LiteralPath (Get-StateDir))) { New-Item -ItemType Directory -Path (Get-StateDir) -Force | Out-Null }
    if (-not $changed.Count -and -not $full) { $newId = $old.Id }
    elseif (-not $changed.Count) { }
    $lines = New-Object System.Collections.Generic.List[string]
    $lines.Add("# final-forge-linux-sync 1"); $lines.Add("id=$newId")
    foreach ($k in ($now.Keys | Sort-Object -CaseSensitive)) { $lines.Add("$($now[$k])|$k") }
    [IO.File]::WriteAllLines($mfPath, $lines, (New-Object Text.UTF8Encoding $false))
}

function Format-Span([TimeSpan]$t) { if ($t.TotalHours -ge 1) { "{0}h {1:00}m {2:00}s" -f [int]$t.TotalHours, $t.Minutes, $t.Seconds } elseif ($t.TotalMinutes -ge 1) { "{0}m {1:00}s" -f [int]$t.TotalMinutes, $t.Seconds } else { "{0:N1}s" -f $t.TotalSeconds } }

# ---- step: build ----------------------------------------------------------------------------
function Step-Build {
    Write-Banner 3 "build" "scripts/package-linux.sh on $BuildHost ($($OnlyList -join ','))"
    $pk = @("scripts/package-linux.sh")
    if ($NoBuild) { $pk += "--no-build" }
    if ($NoDesignLibs) { $pk += "--no-design-libs" }
    $pk += @("--only", ($OnlyList -join ","), "--out", $RemoteOut)
    $stale = @()
    foreach ($k in $OnlyList) { foreach ($g in ($Kinds[$k].Glob -split ' ')) { $stale += "$RemoteOut/$g" } }
    $script = 'FF_STEP=build; set -e; cd ' + $RemoteExpr + ' && ' +
        'chmod +x scripts/package-linux.sh scripts/linux/*.sh 2>/dev/null || true; ' +
        '(grep -lP "\\r" scripts/package-linux.sh scripts/linux/*.sh scripts/linux/app.env 2>/dev/null | xargs -r sed -i "s/\r$//") || true; ' +
        'export CARGO_TARGET_DIR="$PWD/' + $RemoteTarget + '"; ' +
        $(if ($Jobs -gt 0) { "export CARGO_BUILD_JOBS=$Jobs; " } else { "" }) +
        'rm -f ' + ($stale -join ' ') + '; ' +
        ($pk -join ' ')
    Write-Host "CARGO_TARGET_DIR=$RemoteDir/$RemoteTarget (kept between runs: the build is incremental). The first build takes long."
    $r = Invoke-Remote $script -Stream -Note "remote build"
    if ($r.Code) { Stop-Step "the build on $BuildHost failed (exit $($r.Code)); the output above says where. Fix it, then continue with -From build (-NoSync if the host's tree is already right)." $r.Code }
}

# ---- step: fetch ----------------------------------------------------------------------------
$script:Fetched = @()
function Step-Fetch {
    Write-Banner 4 "fetch" "packages from $BuildHost to $OutDir"
    if (-not $Scp) { Stop-Step "scp.exe is not on the PATH (it comes with the Windows OpenSSH Client, like ssh.exe)" }
    $abs = Get-RemoteAbs
    $names = @()
    if ($DryRun) {
        foreach ($k in $OnlyList) { $names += $Kinds[$k].Name }
        Write-Host "[dry-run] would list $abs/$RemoteOut and fetch: $($names -join ', ')"
        $ls = Invoke-Remote ('FF_STEP=list; cd ' + $RemoteExpr + '/' + $RemoteOut + ' && ls -1')
    } else {
        $ls = Invoke-Remote ('FF_STEP=list; cd ' + $RemoteExpr + '/' + $RemoteOut + ' && ls -1') -Note "what the build produced"
        if ($ls.Code) { Stop-Step "cannot list $RemoteDir/$RemoteOut on $BuildHost (exit $($ls.Code)): the build produced no output folder" $ls.Code }
        $have = @($ls.Out | ForEach-Object { $_.Trim() } | Where-Object { $_ })
        $missing = @()
        foreach ($k in $OnlyList) {
            $hit = @($have | Where-Object { $_ -match $Kinds[$k].Pattern })
            if (-not $hit.Count) { $missing += $k } else { $names += $hit }
        }
        if ($missing.Count) {
            $hint = "the build did not produce: $($missing -join ', '). Expected e.g. $(($missing | ForEach-Object { $Kinds[$_].Name }) -join ', '); the host has: $($have -join ', ')."
            if ($AppEnvVersion -and $AppEnvVersion -ne $Version) { $hint += " The packages are named after APP_VERSION=$AppEnvVersion in scripts/linux/app.env, this script looks for $Version (-Version)." }
            $hint += " Look in the build output above (rpm and Arch failures are only reported as messages by package-linux.sh)."
            Stop-Step $hint
        }
    }
    if (-not $DryRun) { New-Item -ItemType Directory -Path $OutDir -Force | Out-Null }
    $names = @($names | Select-Object -Unique)
    # scp runs in the output folder and copies into "." (a path like C:\... would look like a host to it)
    foreach ($n in $names) {
        $r = Invoke-Tool $Scp ($ScpArgs + @("${BuildHost}:$abs/$RemoteOut/$n", ".")) -Note "to $OutDir" -WorkDir $(if ($DryRun) { "" } else { $OutDir })
        if ($r.Code) { Stop-Step "scp of $n failed (exit $($r.Code)): $($r.Err -join ' ')" $r.Code }
        if (-not $DryRun) { Write-Host ("  {0}  {1:N1} MB" -f $n, ((Get-Item -LiteralPath (Join-Path $OutDir $n)).Length / 1MB)) }
    }
    $script:Fetched = $names
    if ($DryRun) { Write-Host "[dry-run] would write $OutDir\SHA256SUMS and $OutDir\build-linux-packages.log"; return }
    # SHA256SUMS of everything of this version in the folder; the fetched files are compared with the host's sha256sum.
    $remoteSums = @{}
    $sr = Invoke-Remote ('FF_STEP=sums; cd ' + $RemoteExpr + '/' + $RemoteOut + ' && sha256sum ' + (($names | ForEach-Object { ConvertTo-ShWord $_ }) -join ' ')) -Always -Note "integrity check"
    if ($sr.Code -eq 0) { foreach ($l in $sr.Out) { if ($l -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') { $remoteSums[$Matches[2]] = $Matches[1].ToLowerInvariant() } } }
    else { Write-Warning "could not get sha256sum from the host (exit $($sr.Code)); the transfer is not checked against it" }
    $sum = New-Object System.Collections.Generic.List[string]
    foreach ($f in (Get-ChildItem -LiteralPath $OutDir -File | Sort-Object Name)) {
        $isOurs = $false
        foreach ($k in $Kinds.Keys) { if ($f.Name -match $Kinds[$k].Pattern) { $isOurs = $true } }
        if (-not $isOurs) { continue }
        $h = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        if ($remoteSums.ContainsKey($f.Name) -and $remoteSums[$f.Name] -ne $h) { Stop-Step "$($f.Name): the SHA-256 here ($h) differs from the host's ($($remoteSums[$f.Name])): the transfer is damaged, fetch again (-From fetch)" }
        $sum.Add("$h  $($f.Name)")
    }
    [IO.File]::WriteAllText((Join-Path $OutDir "SHA256SUMS"), (($sum -join "`n") + "`n"), (New-Object Text.UTF8Encoding $false))
    Write-Host "Wrote $(Join-Path $OutDir 'SHA256SUMS') ($($sum.Count) files; checked against the host: $($remoteSums.Count))"
}

# ---- step: verify ---------------------------------------------------------------------------
function Read-Head([string]$path, [int]$n) {
    $fs = [IO.File]::OpenRead($path)
    try { $b = New-Object byte[] $n; $got = $fs.Read($b, 0, $n); if ($got -lt $n) { [Array]::Resize([ref]$b, $got) }; , $b } finally { $fs.Dispose() }
}
function Get-ArMembers([string]$path) {
    $fs = [IO.File]::OpenRead($path)
    try {
        $magic = New-Object byte[] 8
        if ($fs.Read($magic, 0, 8) -ne 8 -or [Text.Encoding]::ASCII.GetString($magic) -ne "!<arch>`n") { return $null }
        $names = @()
        while ($fs.Position + 60 -le $fs.Length) {
            $h = New-Object byte[] 60
            [void]$fs.Read($h, 0, 60)
            $s = [Text.Encoding]::ASCII.GetString($h)
            $names += $s.Substring(0, 16).Trim().TrimEnd("/")
            $size = [long]($s.Substring(48, 10).Trim())
            $fs.Position += $size + ($size % 2)
        }
        $names
    } finally { $fs.Dispose() }
}
function Test-Artifact([string]$path, [string]$name) {
    $len = (Get-Item -LiteralPath $path).Length
    if ($len -le 0) { return "empty file" }
    $h = Read-Head $path 16
    if ($name -match '\.deb$') {
        $mem = Get-ArMembers $path
        if (-not $mem) { return "not an ar archive (a .deb starts with !<arch>)" }
        if (($mem -notcontains "debian-binary") -or -not ($mem | Where-Object { $_ -like "control.tar*" }) -or -not ($mem | Where-Object { $_ -like "data.tar*" })) { return "ar members are: $($mem -join ', ') (expected debian-binary, control.tar.*, data.tar.*)" }
        $ar = Find-Tool "ar"
        if ($ar) { $r = Invoke-Tool $ar @("t", $path) -Always; if ($r.Code) { return "ar t failed: $($r.Err -join ' ')" } }
        return ""
    }
    if ($name -match '\.rpm$') { if ($h.Length -ge 4 -and $h[0] -eq 0xED -and $h[1] -eq 0xAB -and $h[2] -eq 0xEE -and $h[3] -eq 0xDB) { return "" } else { return "no rpm magic ED AB EE DB" } }
    if ($name -match '\.AppImage$') {
        if (-not ($h.Length -ge 4 -and $h[0] -eq 0x7F -and $h[1] -eq 0x45 -and $h[2] -eq 0x4C -and $h[3] -eq 0x46)) { return "not an ELF file" }
        if (-not ($h.Length -ge 11 -and $h[8] -eq 0x41 -and $h[9] -eq 0x49)) { return "no AppImage 'AI' marker at offset 8" }
        if ($h[10] -ne 2) { return "AppImage type $($h[10]) (expected 2)" }
        return ""
    }
    if ($name -match '\.tar\.gz$') { if ($h.Length -ge 2 -and $h[0] -eq 0x1F -and $h[1] -eq 0x8B) { return "" } else { return "not gzip" } }
    if ($name -match '\.pkg\.tar\.zst$') { if ($h.Length -ge 4 -and $h[0] -eq 0x28 -and $h[1] -eq 0xB5 -and $h[2] -eq 0x2F -and $h[3] -eq 0xFD) { return "" } else { return "not zstd" } }
    ""
}

function Step-Verify {
    Write-Banner 5 "verify" "the packages in $OutDir"
    if ($DryRun) { Write-Host "[dry-run] would check sizes, the deb's ar members, the rpm magic (ED AB EE DB), the AppImage ELF + 'AI' marker"; Write-InstallHints $true; return }
    $names = if ($script:Fetched.Count) { $script:Fetched } else {
        @(Get-ChildItem -LiteralPath $OutDir -File -ErrorAction SilentlyContinue | Where-Object { $n = $_.Name; ($Kinds.Keys | Where-Object { $OnlyList -contains $_ -and $n -match $Kinds[$_].Pattern }) } | ForEach-Object { $_.Name })
    }
    if (-not $names.Count) { Stop-Step "no packages of the requested kinds ($($OnlyList -join ', ')) in $OutDir" }
    $bad = 0
    foreach ($n in $names) {
        $path = Join-Path $OutDir $n
        if (-not (Test-Path -LiteralPath $path)) { Write-Host ("  MISSING {0}" -f $n) -ForegroundColor Red; $bad++; continue }
        $why = Test-Artifact $path $n
        $size = (Get-Item -LiteralPath $path).Length
        if ($why) { Write-Host ("  BAD     {0}: {1}" -f $n, $why) -ForegroundColor Red; $bad++ }
        else { Write-Host ("  ok      {0}  ({1:N1} MB)" -f $n, ($size / 1MB)) -ForegroundColor Green }
    }
    if ($bad) { Stop-Step "$bad package(s) failed the checks above" }
    Write-InstallHints $false
}

function Write-InstallHints([bool]$planned) {
    Write-Host ""
    Write-Host "Install and run:" -ForegroundColor Cyan
    foreach ($k in $OnlyList) {
        $n = $Kinds[$k].Name
        switch ($k) {
            "deb"      { Write-Host "  Debian, Ubuntu    sudo apt install ./$n        (or: sudo dpkg -i $n)" }
            "rpm"      { Write-Host "  Fedora, RHEL      sudo dnf install ./$n        (or: sudo rpm -i $n)" }
            "appimage" { Write-Host "  Any distribution  chmod +x $n && ./$n          (needs GTK 3 from the distribution; no FUSE: ./$n --appimage-extract-and-run)" }
            "tar"      { Write-Host "  Portable          tar xzf $n && ./final-forge-$Version-linux-x86_64/bin/final-forge   (or ./install.sh)" }
            "arch"     { Write-Host "  Arch              sudo pacman -U final-forge-$Version-1-x86_64.pkg.tar.zst" }
        }
    }
    Write-Host "  Checksums         sha256sum -c SHA256SUMS      (in $OutDir on Linux)"
}

# ---- run ------------------------------------------------------------------------------------
Write-Host "Final Forge $Version Linux packages ($($OnlyList -join ', ')) on ${BuildHost}:$RemoteDir$(if ($DryRun) { ' [dry run: nothing is executed]' })"
if ($AppEnvVersion -and $AppEnvVersion -ne $Version) { Write-Warning "scripts/linux/app.env says APP_VERSION=$AppEnvVersion (the packages are named after it); this script expects $Version. Make them equal, or pass -Version $AppEnvVersion." }
Add-Log "build-linux-packages $(Get-Date -Format o) host=$BuildHost remote=$RemoteDir only=$($OnlyList -join ',') version=$Version dryrun=$DryRun"
$Times = [ordered]@{}
$Total = [Diagnostics.Stopwatch]::StartNew()
function Write-Times {
    Write-Host ""
    Write-Host "Time per step:" -ForegroundColor Cyan
    foreach ($k in $Times.Keys) { Write-Host ("  {0,-8} {1}" -f $k, (Format-Span $Times[$k])) }
    Write-Host ("  {0,-8} {1}" -f "total", (Format-Span $Total.Elapsed)) -ForegroundColor Cyan
}
function Save-Log {
    if ($DryRun) { return }
    try {
        New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
        [IO.File]::WriteAllText((Join-Path $OutDir "build-linux-packages.log"), (($script:Log -join "`r`n") + "`r`n"), (New-Object Text.UTF8Encoding $false))
    } catch { Write-Warning "could not write the log: $($_.Exception.Message)" }
}
try {
    $first = [array]::IndexOf($Steps, $From)
    foreach ($s in $Steps[$first..($Steps.Count - 1)]) {
        $Current = $s
        $clock = [Diagnostics.Stopwatch]::StartNew()
        try {
            switch ($s) {
                "connect" { Step-Connect }
                "sync"    { Step-Sync }
                "build"   { Step-Build }
                "fetch"   { Step-Fetch }
                "verify"  { Step-Verify }
            }
        } finally {
            $Times[$s] = $clock.Elapsed
            Write-Host ("Step {0} took {1}" -f $s, (Format-Span $clock.Elapsed)) -ForegroundColor DarkGray
        }
    }
} catch {
    Write-Times
    Add-Log "FAILED in step '$Current': $($_.Exception.Message)"
    Save-Log
    Write-Host ""
    Write-Host "Step '$Current' failed: $($_.Exception.Message)" -ForegroundColor Red
    Write-Host "Fix the cause, then continue from that step with:" -ForegroundColor Red
    $again = "powershell -ExecutionPolicy Bypass -File $Script -BuildHost $BuildHost -Only $($OnlyList -join ',') -From $Current"
    if ($RemoteDir -ne "~/code/RustStudio") { $again += " -RemoteDir $RemoteDir" }
    if ($NoBuild) { $again += " -NoBuild" }
    Write-Host "  $again" -ForegroundColor Red
    exit $script:FailCode
}
Write-Times
Save-Log
Write-Host ""
if ($DryRun) { Write-Host "Dry run done: nothing was executed." -ForegroundColor Green } else { Write-Host "Done. Packages are in $OutDir" -ForegroundColor Green }
exit 0
