<#
.SYNOPSIS
  Self-test of scripts\build-linux-packages.ps1 (no Pester, no server, no network).

.DESCRIPTION
  Compiles one tiny stand-in program and installs it as ssh.exe, scp.exe, rsync.exe and wsl.exe in folders placed first on the
  PATH.  The stand-ins log their arguments (FAKE_LOG), answer the way the real tools would for the driver's commands and
  copy canned packages.  The driver runs in a throw-away copy of a small repository whose path has a space in it.

  Checked: -DryRun runs nothing; the command sequence; quoting of paths with spaces; the exclude list (rsync arguments, and the
  files in the tar stream); incremental tar sync (nothing changed = nothing sent; a change and a deletion = just those);
  exit code propagation of the remote build; the unreachable-host and rejected-key messages; checksum, magic-byte and
  missing-package failures; -NoSync / -NoBuild / -Jobs / -NoDesignLibs / -SshConfig / -Port / -IdentityFile / the environment host.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File scripts\test-build-linux-packages.ps1
#>
param([switch]$KeepWork)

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
$Driver = Join-Path $PSScriptRoot "build-linux-packages.ps1"
$work = Join-Path ([IO.Path]::GetTempPath()) ("ff-linux-pkg-test-" + [guid]::NewGuid().ToString("N").Substring(0, 8))
New-Item -ItemType Directory -Path $work | Out-Null
$pass = 0; $fail = 0
function Check([bool]$ok, [string]$what, [string]$detail = "") {
    if ($ok) { $script:pass++; Write-Host "  ok    $what" -ForegroundColor Green }
    else { $script:fail++; Write-Host "  FAIL  $what" -ForegroundColor Red; if ($detail) { Write-Host ("        " + ($detail -replace "`n", "`n        ")) -ForegroundColor DarkRed } }
}
function Section([string]$t) { Write-Host ""; Write-Host $t -ForegroundColor Cyan }

# ---- the stand-in program -----------------------------------------------------------------
$src = @'
using System;
using System.IO;
using System.Linq;
using System.Text;
using System.Security.Cryptography;
using System.Text.RegularExpressions;
public static class Fake {
  static string Env(string n, string d) { var v = Environment.GetEnvironmentVariable(n); return string.IsNullOrEmpty(v) ? d : v; }
  public static int Main(string[] args) {
    string name = Path.GetFileNameWithoutExtension(System.Reflection.Assembly.GetExecutingAssembly().Location).ToLowerInvariant();
    string log = Env("FAKE_LOG", null), dir = Env("FAKE_STATE", Path.GetTempPath()), remote = Env("FAKE_REMOTE_DIR", "");
    if (log != null) File.AppendAllText(log, name + "\t" + string.Join("\t", args.Select(a => a.Replace("\n", "\\n"))) + "\n");
    byte[] input = new byte[0];
    if (Console.IsInputRedirected) { using (var ms = new MemoryStream()) { Console.OpenStandardInput().CopyTo(ms); input = ms.ToArray(); } }
    string last = args.Length > 0 ? args[args.Length - 1] : "";
    if (name == "wsl") return int.Parse(Env("FAKE_WSL_EXIT", "1"));
    if (name == "rsync") { Console.WriteLine("fake rsync"); return int.Parse(Env("FAKE_RSYNC_EXIT", "0")); }
    if (name == "scp") {
      string srcSpec = args[args.Length - 2];
      string file = srcSpec.Substring(srcSpec.LastIndexOf('/') + 1);
      string from = Path.Combine(remote, file);
      if (!File.Exists(from)) { Console.Error.WriteLine("scp: " + srcSpec + ": No such file or directory"); return 1; }
      File.Copy(from, Path.Combine(Directory.GetCurrentDirectory(), file), true);
      return 0;
    }
    // ssh
    if (last == "true") {
      string mode = Env("FAKE_SSH_UNREACHABLE", "");
      if (mode == "resolve") { Console.Error.WriteLine("ssh: Could not resolve hostname dn1: No such host is known."); return 255; }
      if (mode == "auth") { Console.Error.WriteLine("me@dn1: Permission denied (publickey)."); return 255; }
      return 0;
    }
    if (last.Contains("FF_STEP=home")) { Console.WriteLine("HOME=/home/tester"); return 0; }
    if (last.Contains("FF_STEP=probe")) {
      Console.WriteLine("HOME=/home/tester");
      foreach (var t in new[] { "cargo", "dpkg-deb", "podman", "curl", "wget", "tar", "rsync", "python3" }) Console.WriteLine("tool:" + t + "=yes");
      Console.WriteLine("ARCH=x86_64"); Console.WriteLine("dir=yes"); return 0;
    }
    if (last.Contains("FF_STEP=syncstate")) { string m = Path.Combine(dir, "marker.txt"); if (File.Exists(m)) Console.WriteLine(File.ReadAllText(m)); return 0; }
    if (last.Contains("FF_STEP=extract")) {
      int n = Directory.GetFiles(dir, "extract-*.tar").Length + 1;
      File.WriteAllBytes(Path.Combine(dir, "extract-" + n + ".tar"), input);
      var mm = Regex.Match(last, @"printf %s ([0-9a-f]+) >");
      if (mm.Success) File.WriteAllText(Path.Combine(dir, "marker.txt"), mm.Groups[1].Value);
      return 0;
    }
    if (last.Contains("FF_STEP=remove")) { int n = Directory.GetFiles(dir, "remove-*.txt").Length + 1; File.WriteAllBytes(Path.Combine(dir, "remove-" + n + ".txt"), input); return 0; }
    if (last.Contains("FF_STEP=build")) {
      Console.WriteLine("fake build: compiling"); Console.Error.WriteLine("fake build: a warning on stderr");
      return int.Parse(Env("FAKE_BUILD_EXIT", "0"));
    }
    if (last.Contains("FF_STEP=list")) { if (Directory.Exists(remote)) foreach (var f in Directory.GetFiles(remote).Select(Path.GetFileName).OrderBy(x => x)) Console.WriteLine(f); return 0; }
    if (last.Contains("FF_STEP=sums")) {
      foreach (var f in Directory.GetFiles(remote)) {
        string n = Path.GetFileName(f);
        if (!last.Contains("'" + n + "'") && !last.Contains(" " + n)) continue;
        using (var sha = SHA256.Create()) {
          string h = BitConverter.ToString(sha.ComputeHash(File.ReadAllBytes(f))).Replace("-", "").ToLowerInvariant();
          if (Env("FAKE_BAD_SUM", "") != "") h = new string('0', 64);
          Console.WriteLine(h + "  " + n);
        }
      }
      return 0;
    }
    return 0;
  }
}
'@
$bin = Join-Path $work "fake bin"          # a space in the PATH folder too
$binRsync = Join-Path $work "fake rsync"
$binWsl = Join-Path $work "fake wsl"
New-Item -ItemType Directory -Path $bin, $binRsync, $binWsl | Out-Null
$exe = Join-Path $bin "ssh.exe"
Add-Type -TypeDefinition $src -OutputAssembly $exe -OutputType ConsoleApplication
Copy-Item $exe (Join-Path $bin "scp.exe")
Copy-Item $exe (Join-Path $binRsync "rsync.exe")
Copy-Item $exe (Join-Path $binWsl "wsl.exe")
Copy-Item $exe (Join-Path $binWsl "ssh.exe")      # the WSL case needs no rsync.exe but the same ssh/scp
Copy-Item (Join-Path $bin "scp.exe") (Join-Path $binWsl "scp.exe")
Copy-Item $exe (Join-Path $bin "wsl.exe")         # by default WSL "has no rsync" (exit 1)

# ---- a small repository to run the driver in -------------------------------------------------
function New-File([string]$path, [string]$text = "x") { New-Item -ItemType Directory -Path (Split-Path $path) -Force | Out-Null; [IO.File]::WriteAllText($path, $text) }
$repo = Join-Path $work "my repo"
New-File "$repo\crates\final-forge\Cargo.toml" "[package]`nname = ""final-forge""`nversion = ""1.2.3""`n"
New-File "$repo\scripts\linux\app.env" "APP_VERSION=""1.2.3""`n"
New-Item -ItemType Directory -Path "$repo\installer" | Out-Null
Copy-Item $Driver "$repo\scripts\build-linux-packages.ps1"
$kept = @("src\main.rs", "src\a b.rs", "keep.txt", "docs\src\g.md", "scripts\package-linux.sh", "samples\app\src\lib.rs", "crates\final-forge\src\targets.rs")
$left = @("target\x", "target-foo\y", ".git\config", "node_modules\z", "dist\q", "docs\out\h.html", "installer\stage\s", "samples\app\target\t", ".craw\c", "big.apk", "a.log", "src\__pycache__\p.pyc", ".forge\f", "dist-linux\old.deb")
foreach ($f in $kept + $left) { New-File (Join-Path $repo $f) }
$driver = "$repo\scripts\build-linux-packages.ps1"

# canned packages "on the server"
$remote = Join-Path $work "remote dist"
New-Item -ItemType Directory -Path $remote | Out-Null
function New-ArMember([string]$name, [byte[]]$data) {
    $h = ($name + "/").PadRight(16) + "0".PadRight(12) + "0".PadRight(6) + "0".PadRight(6) + "100644".PadRight(8) + ("$($data.Length)").PadRight(10) + "``" + "`n"
    $b = [Text.Encoding]::ASCII.GetBytes($h) + $data
    if ($data.Length % 2) { $b += [byte]10 }
    , $b
}
$debBytes = [Text.Encoding]::ASCII.GetBytes("!<arch>`n") + (New-ArMember "debian-binary" ([Text.Encoding]::ASCII.GetBytes("2.0`n"))) + (New-ArMember "control.tar.gz" (1..20 | ForEach-Object { [byte]$_ })) + (New-ArMember "data.tar.xz" (1..64 | ForEach-Object { [byte]$_ }))
[IO.File]::WriteAllBytes("$remote\final-forge_1.2.3_amd64.deb", $debBytes)
[IO.File]::WriteAllBytes("$remote\final-forge-1.2.3-1.x86_64.rpm", ([byte[]](0xED, 0xAB, 0xEE, 0xDB, 3, 0, 0, 0) + (1..200 | ForEach-Object { [byte]7 })))
$appBytes = [byte[]](0x7F, 0x45, 0x4C, 0x46, 2, 1, 1, 0, 0x41, 0x49, 2, 0, 0, 0, 0, 0) + (1..500 | ForEach-Object { [byte]9 })
[IO.File]::WriteAllBytes("$remote\FinalForge-1.2.3-x86_64.AppImage", $appBytes)
[IO.File]::WriteAllBytes("$remote\final-forge-1.2.3-linux-x86_64.tar.gz", ([byte[]](0x1F, 0x8B, 8, 0) + (1..100 | ForEach-Object { [byte]5 })))

# ---- running the driver ------------------------------------------------------------------------
$script:caseNo = 0
function Invoke-Driver([string[]]$DriverArgs, [hashtable]$Env = @{}, [string[]]$PathDirs = @($bin), [string]$State = "") {
    $script:caseNo++
    $case = Join-Path $work ("case" + $script:caseNo)
    if (-not $State) { $State = Join-Path $case "state" }
    New-Item -ItemType Directory -Path $State, $case -Force | Out-Null
    $log = Join-Path $case "calls.log"
    $saved = @{}
    $vars = @{ FAKE_LOG = $log; FAKE_STATE = $State; FAKE_REMOTE_DIR = $remote; FINAL_FORGE_SYNC_STATE = (Join-Path $work "sync state"); PATH = (($PathDirs -join ";") + ";" + $env:PATH) }
    foreach ($k in $Env.Keys) { $vars[$k] = $Env[$k] }
    foreach ($k in $vars.Keys) { $saved[$k] = [Environment]::GetEnvironmentVariable($k); [Environment]::SetEnvironmentVariable($k, [string]$vars[$k]) }
    $eap = $ErrorActionPreference; $ErrorActionPreference = "Continue"
    try {
        $out = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $driver @DriverArgs 2>&1 | ForEach-Object { "$_" }
        $code = $LASTEXITCODE
    } finally { $ErrorActionPreference = $eap; foreach ($k in $vars.Keys) { [Environment]::SetEnvironmentVariable($k, $saved[$k]) } }
    $calls = @()
    if (Test-Path $log) { $calls = @(Get-Content $log | ForEach-Object { $p = $_ -split "`t"; [pscustomobject]@{ Name = $p[0]; Args = @($p | Select-Object -Skip 1); Line = $_ } }) }
    [pscustomobject]@{ Code = $code; Out = ($out -join "`n"); Calls = $calls; State = $State; Case = $case }
}
function Get-Step($calls, [string]$step) { @($calls | Where-Object { $_.Name -eq "ssh" -and $_.Args[-1] -like "*FF_STEP=$step*" }) }

$outDir = Join-Path $work "out dir"
$common = @("-OutDir", $outDir, "-SyncMethod", "tar")

# ===== 1. dry run =====
Section "1. -DryRun prints the commands and runs nothing"
$r = Invoke-Driver ($common + @("-DryRun"))
Check ($r.Code -eq 0) "exit code 0" "exit $($r.Code)`n$($r.Out)"
Check ($r.Calls.Count -eq 0) "no stand-in tool was started" ($r.Calls | ForEach-Object { $_.Line })
Check ($r.Out -match '\[dry-run\] ssh\.exe -o BatchMode=yes -o ConnectTimeout=10 dn1 true') "prints the reachability check"
Check ($r.Out -match 'tar\.exe -cf - -C "[^"]*my repo" -T ') "tar command quotes the repository path with a space"
Check ($r.Out -match 'package-linux\.sh --only deb,rpm,appimage --out dist-linux') "prints the remote build command"
Check ($r.Out -match 'scp\.exe .* dn1:~/code/RustStudio/dist-linux/FinalForge-1\.2\.3-x86_64\.AppImage \.') "prints the scp of the AppImage"
Check (-not (Test-Path $outDir)) "the output folder was not created"
Check (-not (Test-Path (Join-Path $work "sync state"))) "no sync manifest was written"

# ===== 2. options in the commands =====
Section "2. ssh options, jobs, design libs, environment host (dry run)"
$cfg = Join-Path $work "my ssh config"; New-File $cfg "# empty"
$key = Join-Path $work "my key"; New-File $key "k"
$r = Invoke-Driver (@("-DryRun", "-SyncMethod", "tar", "-SshConfig", $cfg, "-Port", "2222", "-IdentityFile", $key, "-SshOptions", "StrictHostKeyChecking=accept-new", "-Jobs", "4", "-NoDesignLibs", "-NoBuild", "-Only", "deb,tar", "-BuildHost", "me@10.0.0.5", "-RemoteDir", "~/src/ff"))
Check ($r.Out -match '-F "[^"]*my ssh config"') "-F with a path that has a space is quoted"
Check ($r.Out -match '-p 2222') "ssh gets -p 2222"
Check ($r.Out -match 'scp\.exe .*-P 2222') "scp gets -P 2222"
Check ($r.Out -match '-i "[^"]*my key"') "-i with a path that has a space is quoted"
Check ($r.Out -match 'StrictHostKeyChecking=accept-new') "-SshOptions entry becomes -o"
Check ($r.Out -match 'export CARGO_BUILD_JOBS=4') "-Jobs 4 sets CARGO_BUILD_JOBS"
Check ($r.Out -match 'package-linux\.sh --no-build --no-design-libs --only deb,tar --out dist-linux') "-NoBuild -NoDesignLibs -Only deb,tar"
Check ($r.Out -match 'me@10\.0\.0\.5') "-BuildHost user@address"
Check ($r.Out -match '"\$HOME"/\x27\x27\\\x27\x27src/ff|\$HOME') 'the remote folder is relative to the host home ($HOME)'
Check ($r.Out -match 'dist-linux/final-forge-1\.2\.3-linux-x86_64\.tar\.gz') "tar.gz is fetched when asked"
$r = Invoke-Driver @("-DryRun", "-SyncMethod", "tar", "-OutDir", $outDir) -Env @{ FINAL_FORGE_BUILD_HOST = "envhost" }
Check ($r.Out -match 'envhost true') "FINAL_FORGE_BUILD_HOST is the default host"

# ===== 3. rsync arguments =====
Section "3. rsync: arguments and exclude list (dry run, then a real run with the stand-in)"
$r = Invoke-Driver @("-DryRun", "-SyncMethod", "rsync", "-OutDir", $outDir) -PathDirs @($bin, $binRsync)
Check ($r.Code -eq 0) "dry run exit 0" $r.Out
$rs = ($r.Out -split "`n" | Where-Object { $_ -match '^\[dry-run\] rsync\.exe' } | Select-Object -First 1)
Check ($rs -ne $null) "an rsync command is printed" $r.Out
foreach ($x in @("--delete", "--exclude=target-*/", "--exclude=target/", "--exclude=.git/", "--exclude=node_modules/", "--exclude=/dist/", "--exclude=/docs/out/", "--exclude=/installer/stage/", "--exclude=.craw/", "--exclude=.forge/", "--exclude=*.apk", "--exclude=*.log", "--exclude=__pycache__/", "--exclude=/dist-linux/")) {
    Check ($rs -and $rs.Contains($x)) "rsync excludes/has $x" $rs
}
Check ($rs -match '"?/[a-z]/[^ ]*my repo/"? dn1:~/code/RustStudio/$' -or $rs -match '/my repo/" dn1:~/code/RustStudio/') "source is a POSIX path with the space, destination is the repo folder" $rs
Check ($rs -match '-e ') "rsync is given the ssh command (-e)"
$r = Invoke-Driver ($common[0..1] + @("-SyncMethod", "rsync")) -PathDirs @($bin, $binRsync)
Check ($r.Code -eq 0) "real run with stand-in rsync: exit 0" $r.Out
$names = ($r.Calls | ForEach-Object { $_.Name }) -join " "
Check ($names -match '^ssh ssh ssh rsync ssh ssh scp scp scp ssh$') "sequence: ssh true, probe, mkdir, rsync, build, list, 3 x scp, sums" $names
Check (@($r.Calls | Where-Object { $_.Name -eq "rsync" }).Count -eq 1) "exactly one rsync call"
$e = ($r.Calls | Where-Object { $_.Name -eq "rsync" }).Args
Check ($e -contains "BatchMode=yes" -or ($e -join " ") -match "BatchMode=yes") "rsync's ssh is non-interactive"
$r = Invoke-Driver ($common[0..1] + @("-SyncMethod", "rsync")) -PathDirs @($bin, $binRsync) -Env @{ FAKE_RSYNC_EXIT = "23" }
Check ($r.Code -eq 23) "rsync exit code 23 is the script's exit code" "exit $($r.Code)`n$($r.Out)"
Check ($r.Out -match "Step 'sync' failed" -and $r.Out -match '-From sync') "failure names the step and the command that continues from it"
Check (@($r.Calls | Where-Object { $_.Name -eq "scp" }).Count -eq 0) "nothing is fetched after a failed sync"

# ===== 4. WSL rsync =====
Section "4. rsync through WSL: paths are translated"
$r = Invoke-Driver @("-DryRun", "-OutDir", $outDir) -PathDirs @($binWsl) -Env @{ FAKE_WSL_EXIT = "0" }
$hasNative = [bool](Get-Command rsync -CommandType Application -ErrorAction SilentlyContinue)
if ($hasNative) { Write-Host "  skip  (a real rsync is on the PATH here)" }
else {
    $rs = ($r.Out -split "`n" | Where-Object { $_ -match '^\[dry-run\] wsl' } | Select-Object -First 1)
    Check ($rs -match 'wsl\.exe --exec rsync') "uses wsl --exec rsync" $r.Out
    Check ($rs -match '"/mnt/[a-z]/[^"]*my repo/"') "the Windows path became /mnt/<drive>/... (quoted, with the space)" $rs
    Check ($rs -match '-e "?ssh\.exe') "WSL's rsync starts the Windows ssh.exe" $rs
    $r = Invoke-Driver @("-DryRun", "-OutDir", $outDir)
    Check ($r.Out -match 'tar\.exe -cf -') "WSL without rsync: the tar sync is chosen" $r.Out
}

# ===== 5. unreachable host =====
Section "5. unreachable host and rejected key"
$r = Invoke-Driver ($common) -Env @{ FAKE_SSH_UNREACHABLE = "resolve" }
Check ($r.Code -eq 255) "exit code is ssh's 255" "exit $($r.Code)"
Check ($r.Out -match 'Host dn1' -and $r.Out -match 'HostName <address' -and $r.Out -match '\.ssh\\config') "explains the Host entry for ~/.ssh/config" $r.Out
Check ($r.Out -match '-BuildHost user@address' -and $r.Out -match '-SshConfig' -and $r.Out -match '-Port' -and $r.Out -match '-IdentityFile') "mentions -BuildHost/-SshConfig/-Port/-IdentityFile"
Check ($r.Calls.Count -eq 1 -and $r.Calls[0].Args[-1] -eq "true") "only the reachability check ran" ($r.Calls | ForEach-Object { $_.Line })
Check ($r.Out -match "Step 'connect' failed") "names the failed step"
$r = Invoke-Driver ($common) -Env @{ FAKE_SSH_UNREACHABLE = "auth" }
Check ($r.Code -eq 255 -and $r.Out -match 'authorized_keys' -and $r.Out -match '-IdentityFile') "rejected key: explains authorized_keys / -IdentityFile" $r.Out

# ===== 6. full run with the tar sync =====
Section "6. full run, tar sync: sequence, stream contents, artifacts"
Remove-Item -Recurse -Force (Join-Path $work "sync state") -ErrorAction SilentlyContinue
$state1 = Join-Path $work "shared state"
$r = Invoke-Driver ($common) -State $state1
Check ($r.Code -eq 0) "exit code 0" "exit $($r.Code)`n$($r.Out)"
$seq = ($r.Calls | ForEach-Object { if ($_.Name -eq "ssh") { $m = [regex]::Match($_.Args[-1], 'FF_STEP=(\w+)'); if ($m.Success) { "ssh:" + $m.Groups[1].Value } else { "ssh:" + $_.Args[-1] } } else { $_.Name } }) -join " "
Check ($seq -eq "ssh:true ssh:probe ssh:mkdir ssh:extract ssh:build ssh:list scp scp scp ssh:sums") "command sequence" $seq
$build = (Get-Step $r.Calls "build")[0].Args[-1]
Check ($build.StartsWith("bash -lc ")) "the build runs under bash -lc" $build
Check ($build -match 'cd "\$HOME"/\x27\\\x27\x27code/RustStudio' -or $build -match 'code/RustStudio') "cd into the remote checkout" $build
Check ($build -match 'CARGO_TARGET_DIR="\$PWD/target-linux-release"') "CARGO_TARGET_DIR is kept in the checkout" $build
Check ($build -match 'scripts/package-linux\.sh --only deb,rpm,appimage --out dist-linux') "package-linux.sh --only deb,rpm,appimage --out dist-linux" $build
$tarFile = Join-Path $state1 "extract-1.tar"
Check (Test-Path $tarFile) "a tar stream reached the stand-in ssh"
$members = @(& tar.exe -tf $tarFile | ForEach-Object { $_.Replace("\", "/").TrimEnd("/") })
foreach ($k in $kept) { $k2 = $k.Replace("\", "/"); Check ($members -contains $k2) "tar stream contains $k2" ($members -join ", ") }
foreach ($l in $left) { $l2 = $l.Replace("\", "/").Split("/")[0]; Check (-not ($members | Where-Object { $_ -eq $l.Replace("\", "/") -or $_.StartsWith($l2 + "/") -and $l2 -in @("target", "target-foo", ".git", "node_modules", "dist", ".craw", ".forge", "dist-linux") })) "tar stream leaves out $($l.Replace('\','/'))" }
Check (-not ($members | Where-Object { $_ -like "docs/out*" -or $_ -like "installer/stage*" -or $_ -like "*.log" -or $_ -like "*.apk" -or $_ -like "*__pycache__*" -or $_ -like "samples/app/target*" })) "tar stream has none of docs/out, installer/stage, *.log, *.apk, __pycache__, samples/**/target"
$scps = @($r.Calls | Where-Object { $_.Name -eq "scp" })
Check ($scps[0].Args -contains "dn1:/home/tester/code/RustStudio/dist-linux/final-forge_1.2.3_amd64.deb") "scp of the deb uses the absolute remote path" ($scps[0].Line)
Check ($scps[0].Args[-1] -eq ".") "scp copies into the current folder (no drive letter for scp to mistake for a host)"
foreach ($n in "final-forge_1.2.3_amd64.deb", "final-forge-1.2.3-1.x86_64.rpm", "FinalForge-1.2.3-x86_64.AppImage") { Check (Test-Path (Join-Path $outDir $n)) "fetched $n into the output folder with a space" }
$sums = Get-Content (Join-Path $outDir "SHA256SUMS")
$h = (Get-FileHash (Join-Path $outDir "FinalForge-1.2.3-x86_64.AppImage") -Algorithm SHA256).Hash.ToLower()
Check ($sums -contains "$h  FinalForge-1.2.3-x86_64.AppImage" -and $sums.Count -eq 3) "SHA256SUMS lists the 3 packages with the right hashes" ($sums -join "`n")
Check ((Test-Path (Join-Path $outDir "build-linux-packages.log")) -and (Get-Content (Join-Path $outDir "build-linux-packages.log") -Raw) -match 'fake build: compiling') "the build log has the build output"
Check ($r.Out -match 'fake build: compiling' -and $r.Out -match 'ok\s+FinalForge-1\.2\.3-x86_64\.AppImage') "build output is shown, verification passes"
Check ($r.Out -match 'sudo apt install' -and $r.Out -match 'dnf install' -and $r.Out -match 'chmod \+x') "install hints for deb, rpm and AppImage"

# ===== 7. second run: nothing changed, then a change and a deletion =====
Section "7. incremental tar sync"
$state2 = Join-Path $work "shared state 2"
$r = Invoke-Driver ($common) -State $state2
Check ($r.Code -eq 0 -and (Test-Path (Join-Path $state2 "marker.txt")) -eq $true) "run A (already synced once with this manifest) ok" $r.Out
# the manifest from section 6 exists; the stand-in host's marker is in $state2 only after a send: send everything once here
$beforeCount = @(Get-ChildItem $state2 -Filter "extract-*.tar").Count
$r = Invoke-Driver ($common) -State $state2
Check ($r.Code -eq 0) "unchanged run exit 0" $r.Out
Check (@(Get-ChildItem $state2 -Filter "extract-*.tar").Count -eq $beforeCount) "unchanged tree: nothing was sent" $r.Out
Check ($r.Out -match 'Nothing changed') "says nothing changed"
Check (@(Get-Step $r.Calls "syncstate").Count -eq 1) "asks the host for its sync marker"
Start-Sleep -Milliseconds 50
[IO.File]::WriteAllText("$repo\src\main.rs", "changed content, longer")
New-File "$repo\src\new file.rs" "n"
Remove-Item "$repo\keep.txt"
$r = Invoke-Driver ($common) -State $state2
$n = @(Get-ChildItem $state2 -Filter "extract-*.tar").Count
Check ($r.Code -eq 0 -and $n -eq $beforeCount + 1) "a change: one more stream" $r.Out
$m2 = @(& tar.exe -tf (Join-Path $state2 "extract-$n.tar") | ForEach-Object { $_.Replace("\", "/") })
Check (($m2 -contains "src/main.rs") -and ($m2 -contains "src/new file.rs") -and $m2.Count -eq 2) "the stream has only the changed and the new file" ($m2 -join ", ")
$rm = Get-ChildItem $state2 -Filter "remove-*.txt" | Sort-Object Name | Select-Object -Last 1
Check ($rm -and ((Get-Content $rm.FullName) -contains "keep.txt")) "the deleted file is removed on the host"
$r = Invoke-Driver ($common) -State $state2 -Env @{ }
Check ((Test-Path "$state2\marker.txt")) "marker kept"
# a host that lost its tree (marker differs) gets everything again
Set-Content (Join-Path $state2 "marker.txt") "deadbeef"
$before = @(Get-ChildItem $state2 -Filter "extract-*.tar").Count
$r = Invoke-Driver ($common) -State $state2
$latest = Get-ChildItem $state2 -Filter "extract-*.tar" | Sort-Object { [int]($_.BaseName -replace '\D', '') } | Select-Object -Last 1
$m3 = @(& tar.exe -tf $latest.FullName | ForEach-Object { $_.Replace("\", "/") })
Check (@(Get-ChildItem $state2 -Filter "extract-*.tar").Count -eq $before + 1 -and $m3.Count -ge 6) "a host whose marker differs gets the whole tree again" ($r.Out)

# ===== 8. failures =====
Section "8. exit codes and failures"
$r = Invoke-Driver ($common) -Env @{ FAKE_BUILD_EXIT = "7" }
Check ($r.Code -eq 7) "the remote build's exit code 7 is the script's exit code" "exit $($r.Code)"
Check ($r.Out -match "Step 'build' failed" -and $r.Out -match '-From build') "failure names the build step and how to continue"
Check (@($r.Calls | Where-Object { $_.Name -eq "scp" }).Count -eq 0) "no fetch after a failed build"
$r = Invoke-Driver ($common + @("-NoSync", "-NoBuild"))
Check ($r.Code -eq 0) "-NoSync -NoBuild run ok" $r.Out
Check (@(Get-Step $r.Calls "extract").Count -eq 0 -and @(Get-Step $r.Calls "mkdir").Count -eq 0) "-NoSync: nothing is sent"
Check ((Get-Step $r.Calls "build")[0].Args[-1] -match 'package-linux\.sh --no-build --only') "-NoBuild: --no-build"
$r = Invoke-Driver ($common) -Env @{ FAKE_BAD_SUM = "1" }
Check ($r.Code -ne 0 -and $r.Out -match 'SHA-256') "a damaged transfer is detected" "exit $($r.Code)`n$($r.Out)"
Move-Item "$remote\final-forge-1.2.3-1.x86_64.rpm" "$work\rpm.hold"
$r = Invoke-Driver ($common + @("-NoSync"))
Check ($r.Code -ne 0 -and $r.Out -match 'did not produce: rpm') "a missing rpm is reported by kind" $r.Out
Move-Item "$work\rpm.hold" "$remote\final-forge-1.2.3-1.x86_64.rpm"
$good = [IO.File]::ReadAllBytes("$remote\FinalForge-1.2.3-x86_64.AppImage")
[IO.File]::WriteAllBytes("$remote\FinalForge-1.2.3-x86_64.AppImage", ([byte[]](0x7F, 0x45, 0x4C, 0x46, 2, 1, 1, 0, 0, 0, 0, 0) + (1..50 | ForEach-Object { [byte]1 })))
$r = Invoke-Driver ($common + @("-NoSync"))
Check ($r.Code -ne 0 -and $r.Out -match "AI") "an ELF without the AppImage marker fails verification" $r.Out
[IO.File]::WriteAllBytes("$remote\FinalForge-1.2.3-x86_64.AppImage", $good)
$r = Invoke-Driver @("-Only", "deb,bogus", "-DryRun")
Check ($r.Code -ne 0 -and $r.Out -match "unknown package kind 'bogus'") "-Only rejects an unknown kind" $r.Out

# ---- result --------------------------------------------------------------------------------
Write-Host ""
if (-not $KeepWork) { Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue } else { Write-Host "Work folder kept: $work" }
Write-Host "passed: $pass, failed: $fail" -ForegroundColor $(if ($fail) { "Red" } else { "Green" })
exit $(if ($fail) { 1 } else { 0 })
