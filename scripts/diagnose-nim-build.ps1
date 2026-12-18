# diagnose-nim-build.ps1: why Nim programs do not build on this computer, and how fast they can build.
#
# Run it with no arguments: right-click > Run with PowerShell, or from a terminal
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\diagnose-nim-build.ps1
#
# It installs nothing and changes no settings. It reads the tools on this computer and the
# Final Forge installation, builds small Nim programs in a temporary folder (deleted at the
# end), and writes everything it prints to diagnose-nim-build.log beside this script (or in
# %TEMP% when that folder is read-only). Send the log back.
#
# When no tcc is on the PATH, section 6 downloads the Tiny C Compiler's official Windows zip
# (tcc-0.9.27-win64-bin.zip, about 480 KB, checked by SHA-256) into the temporary folder.
# Section 8 (debug information) is optional: it only reports what it finds.

$ErrorActionPreference = "Continue"
$ScriptDir = if ($PSScriptRoot) { $PSScriptRoot } else { (Get-Location).Path }
$Log = Join-Path $ScriptDir "diagnose-nim-build.log"
try { Set-Content -Path $Log -Value "diagnose-nim-build $(Get-Date -Format s)" -Encoding ASCII -ErrorAction Stop }
catch { $Log = Join-Path $env:TEMP "diagnose-nim-build.log"; Set-Content -Path $Log -Value "diagnose-nim-build $(Get-Date -Format s)" -Encoding ASCII }

# What rustc printed (native-static-libs) for ccl.lib built for x86_64-pc-windows-msvc, duplicates removed.
$FullNativeLibs = "gdi32.lib kernel32.lib winspool.lib user32.lib shell32.lib shcore.lib msimg32.lib ole32.lib comdlg32.lib comctl32.lib advapi32.lib imm32.lib dwmapi.lib ntdll.lib uxtheme.lib userenv.lib ws2_32.lib dbghelp.lib /defaultlib:msvcrt"
$TccZipUrl = "https://download.savannah.nongnu.org/releases/tinycc/tcc-0.9.27-win64-bin.zip"
$TccZipSha256 = "34a721949a2583fdff725312da092fa0f5f1f284b702e6f811c6954714faabb2"
$AppId = "{9DC3B7D1-134F-4C89-8729-BDF697E719CF}_is1"
$Summary = New-Object System.Collections.Generic.List[string]

function Say([string]$Text = "") { Write-Host $Text; Add-Content -Path $Log -Value $Text -Encoding ASCII }
function Head([string]$Text) { Say ""; Say ("==== " + $Text) }
function Note([string]$Text) { Say $Text; $Summary.Add($Text) }
function Cut([string]$s, [int]$n = 300) { if ($s.Length -gt $n) { $s.Substring(0, $n) + " ..." } else { $s } }
function Slash([string]$p) { $p -replace '\\', '/' }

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

# One argument as CreateProcess reads it back.
function Quote-Arg([string]$a) {
    if ($a -eq "") { return '""' }
    if ($a -notmatch '[\s"]') { return $a }
    return '"' + (($a -replace '(\\*)"', '$1$1\"') -replace '(\\+)$', '$1$1') + '"'
}

# Runs a program, its output (both streams) captured; a run past the time limit is stopped with its children.
function Invoke-Tool([string]$Exe, [string[]]$ArgList, [string]$Dir, [int]$TimeoutSec = 300) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Exe
    $psi.Arguments = (@($ArgList | ForEach-Object { Quote-Arg $_ }) -join " ")
    $psi.WorkingDirectory = $Dir
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    try { $p = [System.Diagnostics.Process]::Start($psi) }
    catch { return [pscustomobject]@{ Code = -1; Seconds = 0.0; Output = "could not start ${Exe}: $($_.Exception.Message)"; TimedOut = $false } }
    $out = $p.StandardOutput.ReadToEndAsync()
    $err = $p.StandardError.ReadToEndAsync()
    $timedOut = -not $p.WaitForExit($TimeoutSec * 1000)
    if ($timedOut) { & taskkill.exe /T /F /PID $p.Id 2>&1 | Out-Null }
    $p.WaitForExit(15000) | Out-Null
    $sw.Stop()
    $text = ""
    if ($out.Wait(5000)) { $text += $out.Result }
    if ($err.Wait(5000)) { $text += $err.Result }
    $code = if ($timedOut) { -2 } else { $p.ExitCode }
    [pscustomobject]@{ Code = $code; Seconds = [Math]::Round($sw.Elapsed.TotalSeconds, 2); Output = $text; TimedOut = $timedOut }
}

function Status($r) { if ($r.TimedOut) { "TIMED OUT" } elseif ($r.Code -eq 0) { "OK" } else { "FAILED (exit $($r.Code))" } }

# The result of a build: status and time, and on failure its first error lines.
function Show-Result([string]$Label, $r, [int]$Max = 12) {
    Say ("  {0,-46} {1,-18} {2,8:N2} s" -f $Label, (Status $r), $r.Seconds)
    if ($r.Code -ne 0) {
        $all = @($r.Output -split "`r?`n" | Where-Object { $_.Trim() })
        $lines = @($all | Where-Object { $_ -match 'error|undefined|unresolved|LNK[0-9]|not found|cannot|failed|Hint: vcvarsall' } | Select-Object -First $Max)
        if (-not $lines.Count) { $lines = @($all | Select-Object -Last $Max) }
        foreach ($l in $lines) { Say ("      | " + (Cut $l)) }
    }
}

function Find-Exe([string]$Name) {
    $c = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($c) { $c.Path } else { $null }
}
function First-Line([string]$Exe, [string[]]$A) {
    $r = Invoke-Tool $Exe $A $env:TEMP 60
    $l = @($r.Output -split "`r?`n" | Where-Object { $_.Trim() } | Select-Object -First 1)
    if ($l.Count) { $l[0] } else { "(no output, exit $($r.Code))" }
}

# The section names of a PE file (.debug_* is DWARF, .stab is stabs; a PDB is a separate file).
function Get-PeSections([string]$Path) {
    $b = [IO.File]::ReadAllBytes($Path)
    $pe = [BitConverter]::ToInt32($b, 0x3c)
    $n = [BitConverter]::ToUInt16($b, $pe + 6)
    $symPtr = [BitConverter]::ToUInt32($b, $pe + 12)
    $nSym = [BitConverter]::ToUInt32($b, $pe + 16)
    $opt = [BitConverter]::ToUInt16($b, $pe + 20)
    $o = $pe + 24 + $opt
    $names = @()
    for ($i = 0; $i -lt $n; $i++) {
        $raw = [Text.Encoding]::ASCII.GetString($b, $o + 40 * $i, 8)
        $z = $raw.IndexOf([char]0); if ($z -ge 0) { $raw = $raw.Substring(0, $z) }
        if ($raw.StartsWith("/") -and $symPtr -gt 0) {
            $st = [int]($symPtr + 18 * $nSym + [int]$raw.Substring(1))
            $end = [Array]::IndexOf($b, [byte]0, $st)
            $raw = [Text.Encoding]::ASCII.GetString($b, $st, $end - $st)
        }
        $names += $raw
    }
    $names
}

$Temp = Join-Path $env:TEMP ("ff-nim-diag-" + $PID)
New-Item -ItemType Directory -Force $Temp | Out-Null

try {
    # ---- 1 ---------------------------------------------------------------------------------
    Head "1. This computer"
    Say ("Windows " + [Environment]::OSVersion.Version + ", PowerShell " + $PSVersionTable.PSVersion + ", " + $env:PROCESSOR_ARCHITECTURE + ", " + [Environment]::ProcessorCount + " logical processors")
    Say ("User profile: " + $env:USERPROFILE + $(if ($env:USERPROFILE -match ' ') { "   <- has a space" } else { "" }))
    Say ("Temporary folder: " + $Temp)
    Say ("Log: " + $Log)

    # ---- 2 ---------------------------------------------------------------------------------
    Head "2. Nim"
    $nim = Find-Exe "nim"
    if (-not $nim) {
        $cands = @(Join-Path $env:USERPROFILE ".nimble\bin\nim.exe")
        $cands += @(Get-ChildItem -Path (Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages\nim.nim_*\nim-*\bin\nim.exe") -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
        $nim = $cands | Where-Object { $_ -and (Test-Path $_) } | Select-Object -First 1
        if ($nim) { Note "nim is NOT on the PATH; found at $nim (used below)." }
    }
    if (-not $nim) { Note "nim was not found: install it (winget install nim.nim) and run this again."; Finish 1 }
    $nimDir = Split-Path $nim
    $env:PATH = $nimDir + ";" + $env:PATH
    Say ("nim:    " + $nim + "   " + (First-Line $nim @("-v")))
    $nimble = Find-Exe "nimble"
    if ($nimble) { Say ("nimble: " + $nimble + "   " + (First-Line $nimble @("-v"))) } else { Note "nimble was not found (the IDE builds with nimble)." }
    $vccexe = Join-Path $nimDir "vccexe.exe"
    Say ("vccexe.exe beside nim: " + $(if (Test-Path $vccexe) { "yes" } else { "NO (--cc:vcc cannot work)" }))
    $nimRoot = Split-Path $nimDir
    foreach ($cfg in @((Join-Path $nimRoot "config\nim.cfg"), (Join-Path $env:APPDATA "nim\nim.cfg"))) {
        if (Test-Path $cfg) {
            $cc = @(Get-Content $cfg | Where-Object { $_ -match '^\s*-*cc\s*[:=]' -or $_ -match '^\s*(gcc|vcc|clang|tcc)\.(exe|path)' })
            Say ("config " + $cfg + ": " + $(if ($cc.Count) { $cc -join " | " } else { "chooses no C compiler" }))
        }
    }

    # ---- 3 ---------------------------------------------------------------------------------
    Head "3. C compilers"
    $compilers = @{}
    foreach ($n in @("gcc", "cc", "clang", "tcc", "zig", "cl")) {
        $p = Find-Exe $n
        if (-not $p) { Say ("  {0,-6} not on the PATH" -f $n); continue }
        $compilers[$n] = $p
        $ver = switch ($n) { "tcc" { First-Line $p @("-v") } "zig" { First-Line $p @("version") } "cl" { First-Line $p @() } default { First-Line $p @("--version") } }
        Say ("  {0,-6} {1}   {2}" -f $n, $p, $ver)
    }
    # The places Final Forge looks for gcc when it is not on the PATH (crates/forge-kit/src/lang/nim_cc.rs).
    $usual = @((Join-Path $nimRoot "dist\mingw64\bin"), (Join-Path $nimRoot "dist\mingw32\bin"), (Join-Path $nimRoot "mingw64\bin"))
    $usual += @(Get-ChildItem -Path (Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Packages") -Directory -Filter "BrechtSanders.WinLibs*" -ErrorAction SilentlyContinue | ForEach-Object { Join-Path $_.FullName "mingw64\bin" })
    $usual += @("C:\msys64\ucrt64\bin", "C:\msys64\mingw64\bin", "C:\mingw64\bin", "C:\w64devkit\bin")
    foreach ($d in $usual) {
        if (Test-Path (Join-Path $d "gcc.exe")) {
            Say ("  gcc.exe in a usual place: " + $d)
            if (-not $compilers.ContainsKey("gcc")) { $compilers["gcc"] = Join-Path $d "gcc.exe"; $env:PATH = $d + ";" + $env:PATH; Say "    (not on the PATH: the IDE adds it for the programs it starts; so does this script)" }
        }
    }
    $saved = ([Environment]::GetEnvironmentVariable("Path", "User") + ";" + [Environment]::GetEnvironmentVariable("Path", "Machine")) -split ';' | Where-Object { $_ }
    foreach ($d in $saved) {
        if ((Test-Path (Join-Path $d "gcc.exe")) -and -not (($env:PATH -split ';') -contains $d)) {
            Note "gcc.exe is in $d, on the saved PATH but not on this window's PATH: a program started before the install (the IDE) does not see it until it is restarted."
        }
    }
    $vswhere = Join-Path ${env:ProgramFiles(x86)} "Microsoft Visual Studio\Installer\vswhere.exe"
    $vs = $null
    if (Test-Path $vswhere) {
        $vs = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        $all = @(& $vswhere -all -products * -property displayName)
        Say ("  Visual Studio installations: " + $(if ($all.Count) { $all -join "; " } else { "none" }))
    } else { Say "  vswhere.exe: not found (no Visual Studio installer)" }
    if ($vs) {
        $vcvars = Join-Path $vs "VC\Auxiliary\Build\vcvarsall.bat"
        Say ("  MSVC C++ tools (what --cc:vcc needs): " + $vs + $(if (Test-Path $vcvars) { "" } else { "   (vcvarsall.bat MISSING)" }))
    } else { Note "The MSVC C++ tools (Visual Studio Build Tools, 'Desktop development with C++') were not found: projects with forms build with --cc:vcc and cannot build." }

    # ---- 4 ---------------------------------------------------------------------------------
    Head "4. Final Forge and its CCL runtime"
    $app = $null
    foreach ($root in @("HKCU:", "HKLM:")) {
        foreach ($k in @("Software\Microsoft\Windows\CurrentVersion\Uninstall\$AppId", "Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\$AppId")) {
            $v = Get-ItemProperty -Path (Join-Path $root $k) -ErrorAction SilentlyContinue
            if (-not $app -and $v -and $v.InstallLocation) { $app = $v.InstallLocation.TrimEnd('\') }
        }
    }
    if (-not $app) {
        $app = @((Join-Path $env:LOCALAPPDATA "Programs\FinalForge"), (Join-Path $env:ProgramFiles "FinalForge")) | Where-Object { Test-Path (Join-Path $_ "final-forge.exe") } | Select-Object -First 1
    }
    $rt = $null
    if ($app) {
        Say ("Installed in: " + $app)
        $rt = Join-Path $app "ccl-runtime\windows-x86_64"
        if (-not (Test-Path (Join-Path $rt "lib\ccl.lib"))) { Say "  no prebuilt CCL runtime in it"; $rt = $null }
    } else { Say "Final Forge's installation was not found." }
    $runtimes = @()
    if ($rt) { $runtimes += $rt }
    $runtimes += @(Get-ChildItem -Path (Join-Path $env:LOCALAPPDATA "FinalForge\ccl-runtime") -Directory -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
    foreach ($r in $runtimes) {
        Say ("  runtime " + $r)
        foreach ($s in @("prebuilt.stamp", ".stamp")) {
            $f = Join-Path $r $s
            if (Test-Path $f) { Say ("    " + $s + ": " + ((Get-Content $f | Where-Object { $_ -match '^(source|packages|recipe|id|prebuilt-id|target)=' }) -join "  ")) }
        }
        $lib = Join-Path $r "lib\ccl.lib"
        if (Test-Path $lib) { Say ("    ccl.lib: {0:N1} MB" -f ((Get-Item $lib).Length / 1MB)) }
        $nl = Join-Path $r "lib\native-libs.txt"
        if (Test-Path $nl) {
            $text = (Get-Content $nl -Raw).Trim()
            Say ("    native-libs.txt ({0} characters): {1}" -f $text.Length, $text)
            $missing = @("ole32.lib", "dwmapi.lib", "uxtheme.lib", "imm32.lib", "comctl32.lib", "ws2_32.lib") | Where-Object { $text -notmatch [regex]::Escape($_) }
            if ($missing.Count) { Note ("native-libs.txt of $r lacks " + ($missing -join ", ") + ": the link of a program with forms fails (unresolved externals). Known cause: the installer's build cut rustc's line at 120 columns.") }
        }
    }

    # ---- 5 ---------------------------------------------------------------------------------
    Head "5. The cost of vccexe (Nim runs it for every C file and for the link; each run calls vcvarsall.bat)"
    if ((Test-Path $vccexe) -and $vs) {
        $times = @()
        for ($i = 0; $i -lt 3; $i++) { $r = Invoke-Tool $vccexe @("--noCommand", "--platform:amd64") $Temp 120; $times += $r.Seconds }
        Note ("vccexe --noCommand (finding Visual Studio and running vcvarsall.bat): " + ($times -join " s, ") + " s")
    } else { Say "  skipped (no vccexe or no MSVC tools)" }

    # ---- 6 ---------------------------------------------------------------------------------
    Head "6. Hello world with each C compiler (cold: empty nimcache; warm: built again, nothing changed)"
    $hello = Join-Path $Temp "hello"
    New-Item -ItemType Directory -Force $hello | Out-Null
    Set-Content -Path (Join-Path $hello "hello.nim") -Value 'echo "Hello from Nim"' -Encoding ASCII
    if (-not $compilers.ContainsKey("tcc")) {
        Say "  tcc is not on the PATH: downloading $TccZipUrl into the temporary folder"
        $zip = Join-Path $Temp "tcc.zip"
        try {
            [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
            Invoke-WebRequest -Uri $TccZipUrl -OutFile $zip -UseBasicParsing -ErrorAction Stop
            $sha = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
            if ($sha -ne $TccZipSha256) { Say "  the zip's SHA-256 is $sha, not $TccZipSha256 : not used" }
            else {
                Expand-Archive -Path $zip -DestinationPath (Join-Path $Temp "tcc-dl") -Force
                $t = Join-Path $Temp "tcc-dl\tcc\tcc.exe"
                if (Test-Path $t) { $compilers["tcc"] = $t; Say ("  tcc: " + $t + "   " + (First-Line $t @("-v"))) }
            }
        } catch { Say ("  download failed: " + $_.Exception.Message) }
    }
    $variants = New-Object System.Collections.Generic.List[object]
    if ($compilers.ContainsKey("gcc")) { $variants.Add(@("gcc", @("--cc:gcc"))) }
    if ($vs -and (Test-Path $vccexe)) { $variants.Add(@("vcc", @("--cc:vcc"))) }
    if ($compilers.ContainsKey("clang")) { $variants.Add(@("clang", @("--cc:clang"))) }
    if ($compilers.ContainsKey("zig")) {
        $wrap = Join-Path $Temp "zigcc.cmd"
        Set-Content -Path $wrap -Value "@`"$($compilers['zig'])`" cc %*" -Encoding ASCII
        $variants.Add(@("zig cc", @("--cc:clang", "--clang.exe:$wrap", "--clang.linkerexe:$wrap")))
    }
    if ($compilers.ContainsKey("tcc")) {
        $t = $compilers["tcc"]
        # Nim 2's default --threads:on does not compile with tcc (atomicStoreN).
        $variants.Add(@("tcc", @("--cc:tcc", "--tcc.exe:$t", "--tcc.linkerexe:$t", "--threads:off")))
    }
    $helloOk = @()
    foreach ($v in $variants) {
        $name = $v[0]; $flags = $v[1]
        $tag = $name -replace '[^a-z]', ''
        $exe = Join-Path $hello "hello-$tag.exe"
        $base = @("c", "--hints:off", "--nimcache:nc-$tag", "-o:$exe") + $flags
        $cold = Invoke-Tool $nim ($base + @("hello.nim")) $hello 300
        Show-Result "$name, cold" $cold
        if ($cold.Code -ne 0) { continue }
        $warm = Invoke-Tool $nim ($base + @("hello.nim")) $hello 300
        Show-Result "$name, warm" $warm
        $run = Invoke-Tool $exe @() $hello 30
        Say ("    runs: " + $(if ($run.Output -match "Hello from Nim") { "yes" } else { "NO: " + (Cut $run.Output) }))
        # The IDE's debug build (Run > Debug): DWARF lines for the .nim files, no optimization.
        # (tcc 0.9.27 never finishes the C of --debugger:native: it loops on Nim's #line directives.)
        $dbg = Invoke-Tool $nim (@("c", "--hints:off", "--nimcache:ncd-$tag", "-o:" + (Join-Path $hello "hellod-$tag.exe"), "--debugger:native", "--opt:none") + $flags + @("hello.nim")) $hello 60
        Show-Result "$name, debug build, cold" $dbg
        $helloOk += ("{0} {1} s cold / {2} s warm" -f $name, $cold.Seconds, $warm.Seconds)
    }
    if ($helloOk.Count) { Note ("hello world: " + ($helloOk -join "; ")) } else { Note "hello world built with NO compiler." }

    # ---- 7 ---------------------------------------------------------------------------------
    Head "7. The CCL form sample (bindings\nim\hello) as Final Forge builds it, and other ways"
    $bind = if ($app) { Join-Path $app "ccl\bindings\nim" } else { $null }
    if (-not $rt -or -not $bind -or -not (Test-Path (Join-Path $bind "ccl.nim"))) {
        Say "  skipped: the installed prebuilt runtime or bindings\nim was not found"
    } else {
        $work = Join-Path $Temp "ccl"
        Copy-Item -Path $bind -Destination (Join-Path $work "nim") -Recurse -Force
        $bindgen = Join-Path $rt "bin\ccl-bindgen.exe"
        if (Test-Path $bindgen) {
            $g = Invoke-Tool $bindgen @("classes", "nim") $work 120
            if ($g.Code -eq 0 -and $g.Output.Length -gt 1000) { [IO.File]::WriteAllText((Join-Path $work "nim\ccl_classes.nim"), $g.Output) } else { Say "  ccl-bindgen failed: the shipped ccl_classes.nim is used" }
        }
        $libDir = Join-Path $work "lib"; $dllDir = Join-Path $work "dynlib"
        New-Item -ItemType Directory -Force $libDir, $dllDir | Out-Null
        Copy-Item (Join-Path $rt "lib\ccl.lib") $libDir
        # The DLL's import library under the name ccl.nim links: the program then links ccl.dll dynamically.
        Copy-Item (Join-Path $rt "lib\dll\ccl.dll.lib") (Join-Path $dllDir "ccl.lib")
        $native = (Get-Content (Join-Path $rt "lib\native-libs.txt") -Raw).Trim()
        $src = Join-Path $work "nim\hello"
        Copy-Item (Join-Path $rt "lib\dll\ccl.dll") $src
        $common = @("c", "--hints:off", "--app:console")
        $builds = New-Object System.Collections.Generic.List[object]
        if ($vs -and (Test-Path $vccexe)) {
            $builds.Add(@("A vcc, static, native-libs.txt (as the IDE)", @("--cc:vcc", "--passC:/MD", "-d:cclLibDir=" + (Slash $libDir), "-d:cclNativeLibs=$native"), $null))
            $builds.Add(@("B vcc, static, rustc's full list", @("--cc:vcc", "--passC:/MD", "-d:cclLibDir=" + (Slash $libDir), "-d:cclNativeLibs=$FullNativeLibs"), $null))
            $builds.Add(@("C vcc, ccl.dll", @("--cc:vcc", "--passC:/MD", "-d:cclLibDir=" + (Slash $dllDir), "-d:cclNativeLibs=kernel32.lib"), $null))
        }
        if ($compilers.ContainsKey("gcc")) {
            $builds.Add(@("D gcc (MinGW), static MSVC library", @("--cc:gcc", "-d:cclLibDir=" + (Slash $libDir)), $null))
            $builds.Add(@("E gcc (MinGW), ccl.dll", @("--cc:gcc", "-d:cclLibDir=" + (Slash $dllDir), "-d:cclNativeLibs=-lkernel32"), $null))
        }
        if ($compilers.ContainsKey("tcc")) {
            # ccl.nim's link flags are gcc's (-Wl,--gc-sections) and name a .lib: compile with Nim, link by hand against the DLL.
            $builds.Add(@("F tcc, ccl.dll (linked by hand)", @("--cc:tcc", "--tcc.exe:" + $compilers["tcc"], "--tcc.linkerexe:" + $compilers["tcc"], "--threads:off", "-d:cclLibDir=" + (Slash $dllDir), "-d:cclNativeLibs=-lkernel32", "--compileOnly"), "tcc"))
        }
        $cclOk = @()
        foreach ($b in $builds) {
            $label = $b[0]; $tag = $label.Substring(0, 1)
            $exe = Join-Path $src "hello-$tag.exe"
            $args1 = $common + @("--nimcache:nc-$tag", "-o:$exe") + $b[1] + @("hello.nim")
            $r = Invoke-Tool $nim $args1 $src 600
            if ($b[2] -eq "tcc" -and $r.Code -eq 0) {
                $t = $compilers["tcc"]
                $def = Invoke-Tool $t @("-impdef", (Join-Path $src "ccl.dll"), "-o", (Join-Path $src "ccl.def")) $src 60
                $objs = @(Get-ChildItem -Path (Join-Path $src "nc-$tag") -Filter "*.o" | ForEach-Object { $_.FullName })
                $link = Invoke-Tool $t (@("-o", $exe) + $objs + @((Join-Path $src "ccl.def"), "-luser32", "-lkernel32")) $src 120
                Show-Result "$label (link alone)" $link
                $r = [pscustomobject]@{ Code = $link.Code; Seconds = [Math]::Round($r.Seconds + $def.Seconds + $link.Seconds, 2); Output = $link.Output; TimedOut = $link.TimedOut }
            }
            Show-Result "$label, cold" $r
            if ($r.Code -ne 0) { $cclOk += "$tag failed"; continue }
            if ($b[2] -ne "tcc") { Show-Result "$label, warm" (Invoke-Tool $nim $args1 $src 600) }
            $run = Invoke-Tool $exe @("--selftest") $src 60
            Say ("    --selftest: " + (Cut (($run.Output -split "`r?`n" | Where-Object { $_.Trim() } | Select-Object -Last 1) -join "")) + "   (exit $($run.Code))")
            Say ("    size: {0:N0} KB" -f ((Get-Item $exe).Length / 1KB))
            $cclOk += ("{0} {1} s" -f $tag, $r.Seconds)
        }
        Note ("CCL form sample: " + ($cclOk -join "; ") + "   (A as the IDE; B full libs; C/E/F ccl.dll; D MinGW static)")
    }

    # ---- 8 ---------------------------------------------------------------------------------
    Head "8. Optional: debug information of a tcc build (what the IDE's debugger could read)"
    if ($compilers.ContainsKey("tcc")) {
        $t = $compilers["tcc"]
        $dd = Join-Path $Temp "dbg"
        New-Item -ItemType Directory -Force $dd | Out-Null
        Set-Content -Path (Join-Path $dd "dbg.nim") -Encoding ASCII -Value @(
            "proc addUp(n: int): int =", "  var total = 0", "  for i in 1..n:", "    total += i", "  result = total", "", "echo addUp(7)")
        Set-Content -Path (Join-Path $dd "probe.c") -Value "int main(void) { return 0; }" -Encoding ASCII
        $dw = Invoke-Tool $t @("-gdwarf", "-o", (Join-Path $dd "probe.exe"), (Join-Path $dd "probe.c")) $dd 60
        $g = if ($dw.Code -eq 0) { "-gdwarf" } else { "-g" }
        Say ("  tcc -gdwarf: " + $(if ($dw.Code -eq 0) { "supported" } else { "not supported (this tcc only writes stabs with -g)" }))
        $dflags = @("c", "--hints:off", "--nimcache:nc", "-o:dbg-tcc.exe", "--cc:tcc", "--tcc.exe:$t", "--tcc.linkerexe:$t", "--threads:off", "--tcc.options.debug:$g", "--passL:$g")
        $r = Invoke-Tool $nim ($dflags + @("--debugger:native", "--opt:none", "dbg.nim")) $dd 60
        Show-Result "tcc $g, --debugger:native" $r
        if ($r.Code -ne 0) {
            $r = Invoke-Tool $nim ($dflags + @("dbg.nim")) $dd 60
            Show-Result "tcc $g, without --debugger:native (no .nim lines)" $r
        }
        if ($r.Code -eq 0) {
            Say ("  sections of dbg-tcc.exe: " + ((Get-PeSections (Join-Path $dd "dbg-tcc.exe")) -join " "))
            foreach ($dbgName in @("gdb", "lldb")) {
                $d = Find-Exe $dbgName
                if (-not $d) { Say "  $dbgName is not on the PATH"; continue }
                $cmd = if ($dbgName -eq "gdb") { @("-q", "-batch", "-ex", "break dbg.nim:4", "-ex", "run", "-ex", "info locals", "-ex", "bt 3", "dbg-tcc.exe") } else { @("-b", "-o", "breakpoint set --file dbg.nim --line 4", "-o", "run", "-o", "frame variable", "-o", "bt 3", "dbg-tcc.exe") }
                $x = Invoke-Tool $d $cmd $dd 60
                Say "  $dbgName on the tcc build (a breakpoint at dbg.nim:4, the locals):"
                foreach ($l in @($x.Output -split "`r?`n" | Where-Object { $_.Trim() } | Select-Object -First 15)) { Say ("      | " + (Cut $l)) }
            }
        }
        Say "  (CodeLLDB, the IDE's first debugger on Windows, is LLDB: the lldb lines above tell whether it can read this build.)"
    } else { Say "  skipped: no tcc" }

    Head "Summary"
    foreach ($s in $Summary) { Say ("- " + $s) }
} finally {
    Remove-Item -Path $Temp -Recurse -Force -ErrorAction SilentlyContinue
}
Say ""
Say ("Written to " + $Log)
Finish 0
