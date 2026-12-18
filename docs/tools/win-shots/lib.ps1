<#
  Shared harness for the help's screenshots, taken natively on Windows (dot-source it: . "$PSScriptRoot\lib.ps1").

  The IDE runs with --stdin-commands (commands such as "select AddButton", "exec Start Page", "key Escape"),
  in a fresh, private profile (APPDATA and LOCALAPPDATA point into a scratch folder), on copies of the samples
  under a neutral folder (C:\Projects by default) so that the paths the IDE shows are neutral.
  Windows are captured with PrintWindow (PW_RENDERFULLCONTENT): only the IDE's own window ends up in a shot,
  never other windows of the desktop, and the real mouse and keyboard are never touched.

  The Win32 widgetset follows the monitor's DPI (per-monitor v2); there is no scale override.  Shots are
  therefore taken at the display's own scale (1x at 100 %, 2x if the display is at 200 %), unscaled.
#>

$ErrorActionPreference = "Stop"
$script:Repo = (Resolve-Path (Join-Path $PSScriptRoot "..\..\..")).Path
# The staged copy of the release build (installer\stage, a hard link to target\release\final-forge.exe) has the data
# package (ccl_data.dll: SQLite and the other engines), the design packages and the help beside it.
if (-not $script:Ide) {
    $script:Ide = Join-Path $Repo "installer\stage\final-forge.exe"
    if (-not (Test-Path $script:Ide)) { $script:Ide = Join-Path $Repo "target\release\final-forge.exe" }
}
if (-not $script:Images) { $script:Images = Join-Path $Repo "docs\src\images" }
# Nothing is ever deleted: each run has its own scratch folder; see Show-Cleanup.
if (-not $script:Work) { $script:Work = Join-Path ([IO.Path]::GetTempPath()) ("ff-shots\run-" + (Get-Date -Format "yyyyMMdd-HHmmss")) }
if (-not $script:ProjRoot) { $script:ProjRoot = "C:\Projects" }
$script:ProjRootCreated = -not (Test-Path $ProjRoot)
$script:ProfileN = 0
New-Item -ItemType Directory -Force $Work, $ProjRoot | Out-Null
if (-not (Test-Path $Ide)) { throw "Final Forge is not built: $Ide" }

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public static class WinShot {
    delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder sb, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr hwnd, StringBuilder sb, int max);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT r);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] static extern IntPtr SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int ht, uint flags);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint msg, IntPtr w, IntPtr l);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr hwnd, int attr, out RECT r, int size);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }

    public static uint Flags = 2;
    public static void DpiAware() { try { SetProcessDpiAwarenessContext(new IntPtr(-4)); } catch { } }

    // Visible top-level windows of a process: "hwnd|title|w|h|class".
    public static List<string> Windows(int pid) {
        var list = new List<string>();
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == (uint)pid && IsWindowVisible(h)) {
                var sb = new StringBuilder(512); GetWindowText(h, sb, 512);
                var cb = new StringBuilder(256); GetClassName(h, cb, 256);
                RECT r; GetWindowRect(h, out r);
                list.Add(h.ToInt64() + "|" + sb.ToString().Replace("|", "/") + "|" + (r.Right - r.Left) + "|" + (r.Bottom - r.Top) + "|" + cb.ToString());
            }
            return true;
        }, IntPtr.Zero);
        return list;
    }

    public static int Dpi(long hwnd) { return (int)GetDpiForWindow(new IntPtr(hwnd)); }

    public static string Rect(long hwnd) {
        RECT r; GetWindowRect(new IntPtr(hwnd), out r);
        return r.Left + "," + r.Top + "," + (r.Right - r.Left) + "," + (r.Bottom - r.Top);
    }

    public static void MoveTo(long hwnd, int x, int y) { SetWindowPos(new IntPtr(hwnd), IntPtr.Zero, x, y, 0, 0, 0x0001 | 0x0004 | 0x0010); }

    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr hwnd, out RECT r);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr hwnd, ref POINT p);
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [StructLayout(LayoutKind.Sequential)] public struct MENUBARINFO { public int cbSize; public RECT rcBar; public IntPtr hMenu, hwndMenu; public int flags; }
    [DllImport("user32.dll")] static extern bool GetMenuBarInfo(IntPtr hwnd, int idObject, int idItem, ref MENUBARINFO mbi);

    // The window as it paints itself (PW_RENDERFULLCONTENT), cut to its client area (no title bar or frame: in a
    // disconnected session DWM draws dialog captions garbled), then to crop (x, y, w, h in device pixels relative to
    // the client area; w = 0: all).
    // A window as it paints itself into a new bitmap (window rectangle).
    static Bitmap Paint(IntPtr h, out RECT r) {
        GetWindowRect(h, out r);
        int w = r.Right - r.Left, ht = r.Bottom - r.Top;
        if (w <= 0 || ht <= 0) throw new Exception("empty window");
        var bmp = new Bitmap(w, ht, PixelFormat.Format32bppArgb);
        using (var g = Graphics.FromImage(bmp)) {
            var hdc = g.GetHdc();
            if (!PrintWindow(h, hdc, Flags)) PrintWindow(h, hdc, 0);
            g.ReleaseHdc(hdc);
        }
        return bmp;
    }

    // The client area (with the menu bar) of hwnd, in screen coordinates.
    static Rectangle Area(IntPtr h) {
        RECT c; GetClientRect(h, out c);
        var o = new POINT(); ClientToScreen(h, ref o);
        int top = o.Y;
        // The menu bar (non-client) belongs to the shot.
        var mbi = new MENUBARINFO(); mbi.cbSize = Marshal.SizeOf(typeof(MENUBARINFO));
        if (GetMenuBarInfo(h, -3, 0, ref mbi) && mbi.rcBar.Bottom > mbi.rcBar.Top && mbi.rcBar.Top < top) top = mbi.rcBar.Top;
        return new Rectangle(o.X, top, c.Right, c.Bottom + (o.Y - top));
    }

    // The window's client area (no title bar or frame: in a disconnected session DWM draws dialog captions garbled),
    // with the windows in overlays (popups, the tour window: their client areas) drawn over it where they are on
    // the screen, then cut to crop (x, y, w, h in device pixels relative to the area; w = 0: all).
    public static string Capture(long hwnd, string file, int cx, int cy, int cw, int ch, long[] overlays) {
        var h = new IntPtr(hwnd);
        RECT r;
        Rectangle area = Area(h);
        using (var bmp = Paint(h, out r))
        using (var full = new Bitmap(area.Width, area.Height, PixelFormat.Format24bppRgb)) {
            using (var g = Graphics.FromImage(full)) {
                g.DrawImage(bmp, new Rectangle(0, 0, area.Width, area.Height), new Rectangle(area.X - r.Left, area.Y - r.Top, area.Width, area.Height), GraphicsUnit.Pixel);
                foreach (var ov in overlays ?? new long[0]) {
                    var oh = new IntPtr(ov); RECT orr;
                    using (var ob = Paint(oh, out orr)) {
                        // Its client area with a 1-pixel border (its caption would be garbled too).
                        Rectangle oa = Area(oh);
                        Rectangle vis = new Rectangle(oa.X - orr.Left, oa.Y - orr.Top, oa.Width, oa.Height);
                        var dst = new Rectangle(oa.X - area.X, oa.Y - area.Y, oa.Width, oa.Height);
                        g.DrawImage(ob, dst, vis, GraphicsUnit.Pixel);
                        using (var pen = new Pen(Color.FromArgb(160, 160, 160))) g.DrawRectangle(pen, dst.X - 1, dst.Y - 1, dst.Width + 1, dst.Height + 1);
                    }
                }
            }
            Rectangle crop = new Rectangle(0, 0, area.Width, area.Height);
            if (cw > 0 && ch > 0) crop = Rectangle.Intersect(crop, new Rectangle(cx, cy, cw, ch));
            using (var cut = full.Clone(crop, PixelFormat.Format24bppRgb)) {
                cut.Save(file, ImageFormat.Png);
                return cut.Width + "x" + cut.Height;
            }
        }
    }

    // Child windows of a window: "hwnd|class|text".
    delegate bool ChildProc(IntPtr hwnd, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, ChildProc cb, IntPtr lParam);
    public static List<string> Children(long hwnd) {
        var list = new List<string>();
        EnumChildWindows(new IntPtr(hwnd), (c, l) => {
            var sb = new StringBuilder(512); GetWindowText(c, sb, 512);
            var cb = new StringBuilder(256); GetClassName(c, cb, 256);
            list.Add(c.ToInt64() + "|" + cb.ToString() + "|" + sb.ToString().Replace("|", "/"));
            return true;
        }, IntPtr.Zero);
        return list;
    }
}
"@
[WinShot]::DpiAware()

# ---- projects --------------------------------------------------------------------------------------------------------
# A copy of a sample (src + Cargo files) at $ProjRoot\<dest>, CCL named by the repository's path.
function Copy-Sample([string]$name, [string]$dest = "", [string]$from = "") {
    if (-not $from) { $from = Join-Path $Repo "samples\$name" }
    if (-not $dest) { $dest = $name }
    $dst = Join-Path $ProjRoot $dest
    Move-Aside $dst
    New-Item -ItemType Directory -Force $dst | Out-Null
    Copy-Item -Recurse (Join-Path $from "src") $dst
    foreach ($f in "Cargo.toml", "Cargo.lock", "build.rs") {
        $src = Join-Path $from $f
        if (Test-Path $src) { Copy-Item $src $dst }
    }
    $toml = Join-Path $dst "Cargo.toml"
    $repoFwd = $Repo -replace '\\', '/'
    Write-Utf8 $toml ((Get-Content $toml -Raw).Replace('path = "../..', "path = `"$repoFwd"))
    return $dst
}

# A fresh project folder at $ProjRoot\<dest> with the given files (relative path => text).
function New-Project([string]$dest, [hashtable]$files) {
    $dst = Join-Path $ProjRoot $dest
    Move-Aside $dst
    New-Item -ItemType Directory -Force $dst | Out-Null
    foreach ($k in $files.Keys) {
        $p = Join-Path $dst $k
        New-Item -ItemType Directory -Force (Split-Path $p) | Out-Null
        Write-Utf8 $p $files[$k]
    }
    return $dst
}

# A project folder left by an earlier scene or run is moved into this run's scratch folder (never deleted), so each
# scene starts from a fresh copy at the same neutral path.
function Move-Aside([string]$dst) {
    if (-not (Test-Path $dst)) { return }
    $aside = Join-Path $Work ("old-projects\" + (Split-Path $dst -Leaf) + "-" + [Guid]::NewGuid().ToString("N").Substring(0, 6))
    New-Item -ItemType Directory -Force (Split-Path $aside) | Out-Null
    for ($i = 0; $i -lt 10; $i++) {
        try { Move-Item $dst $aside -ErrorAction Stop; return } catch { Start-Sleep 2 }   # a language server may hold it a moment
    }
    throw "cannot move $dst aside"
}

function Write-Utf8([string]$path, [string]$text) { [IO.File]::WriteAllText($path, $text, (New-Object Text.UTF8Encoding $false)) }

# ---- the IDE -----------------------------------------------------------------------------------------------------------
# Default settings of a shot profile: no language-server offers, no rust-analyzer question, no Python package build.
# The project folder is trusted (no Restricted Mode bar).
$script:BaseSettings = @("python_package=off", "analyzer_start=manual", "feature.setup.no_offer.rust=true",
    "feature.toolchain.prompted=rust-analyzer", "feature.trust.folder.shots=$ProjRoot")

# Starts the IDE on $open (a folder or file; "" for none) with a fresh profile.  -Settings: more settings.txt lines.
# -Env: more environment variables.  -Profile: a scriptblock called with the settings folder (to seed files).
function Start-Ide([string]$open, [string[]]$Settings = @(), [hashtable]$Env = @{}, [scriptblock]$Profile = $null,
                   [int]$Width = 1400, [int]$Height = 920, [string]$Theme = "light") {
    $script:ProfileN++
    $prof = Join-Path $Work "profile-$ProfileN"
    $script:Profile = $prof
    $roam = Join-Path $prof "Roaming"; $local = Join-Path $prof "Local"
    New-Item -ItemType Directory -Force (Join-Path $roam "Final Forge"), $local | Out-Null
    Write-Utf8 (Join-Path $roam "Final Forge\settings.txt") ((@($BaseSettings) + $Settings) -join "`r`n")
    if ($Profile) { & $Profile (Join-Path $roam "Final Forge") }
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Ide
    $psi.Arguments = if ($open) { "--stdin-commands `"$open`"" } else { "--stdin-commands" }
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    # The IDE's replies to the commands ("> window 1400 920: Window 1400x920.") go to this console when tracing.
    $psi.RedirectStandardOutput = -not $env:FF_SHOTS_TRACE
    $psi.RedirectStandardError = -not $env:FF_SHOTS_TRACE
    $psi.WorkingDirectory = if ($open -and (Test-Path $open -PathType Container)) { $open } else { $Work }
    $psi.EnvironmentVariables["APPDATA"] = $roam
    $psi.EnvironmentVariables["LOCALAPPDATA"] = $local
    if ($Theme) { $psi.EnvironmentVariables["FINAL_FORGE_THEME"] = $Theme }
    $psi.EnvironmentVariables["FINAL_FORGE_NO_BROWSER"] = "1"
    foreach ($k in $Env.Keys) { $psi.EnvironmentVariables[$k] = $Env[$k] }
    $p = [System.Diagnostics.Process]::Start($psi)
    if (-not $env:FF_SHOTS_TRACE) { $p.BeginOutputReadLine(); $p.BeginErrorReadLine() }
    $script:IdeProc = $p
    if (-not (Wait-Window "Final Forge" 90)) { throw "no Final Forge window" }
    Start-Sleep -Seconds 4
    Close-Prompts
    # The IDE lays its window out once it has loaded: a size sent before that is undone, so repeat until it holds.
    for ($i = 0; $i -lt 6; $i++) {
        Send "window $Width $Height" 2000
        $mw = Main-Window
        $s = [WinShot]::Dpi($mw) / 96.0
        $r = ([WinShot]::Rect($mw)).Split(',') | ForEach-Object { [int]$_ / $s }
        if ($env:FF_SHOTS_TRACE) { Write-Host "  window (logical): $($r -join ',')" }
        if ([Math]::Abs($r[2] - $Width) -lt 40 -and [Math]::Abs($r[3] - $Height) -lt 90) { break }
    }
    # Not moved: a move makes the IDE fit itself to the screen again, and PrintWindow does not need it on screen.
    Start-Sleep -Milliseconds 800
    return $p
}

function Send([string]$line, [int]$waitMs = 1500) {
    $bytes = [Text.Encoding]::UTF8.GetBytes("$line`n")
    $IdeProc.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
    $IdeProc.StandardInput.BaseStream.Flush()
    Start-Sleep -Milliseconds $waitMs
}

function Ide-Windows { return @([WinShot]::Windows($IdeProc.Id) | ForEach-Object {
    $a = $_.Split('|'); [pscustomobject]@{ H = [long]$a[0]; Title = $a[1]; W = [int]$a[2]; Ht = [int]$a[3]; Class = $a[4] } }) }

# The largest visible window of the IDE whose title contains $title (-Smallest: the smallest).
function Find-Window([string]$title, [switch]$Smallest) {
    $c = @(Ide-Windows | Where-Object { $_.Title -like "*$title*" -and $_.W -gt 60 -and $_.Ht -gt 40 } | Sort-Object { $_.W * $_.Ht })
    if ($c.Count -eq 0) { return 0 }
    if ($Smallest) { return $c[0].H } else { return $c[-1].H }
}

function Wait-Window([string]$title, [int]$seconds = 20, [switch]$Smallest) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        $h = Find-Window $title -Smallest:$Smallest
        if ($h) { return $h }
        Start-Sleep -Milliseconds 300
    }
    return 0
}

function Main-Window { return Find-Window "Final Forge" }

# Closes start-up prompts (small windows titled "Final Forge") with Escape.
function Close-Prompts {
    foreach ($w in Ide-Windows) {
        if ($w.Title -like "*Final Forge*" -and $w.W -lt 700) {
            [void][WinShot]::PostMessage([IntPtr]$w.H, 0x0100, [IntPtr]0x1B, [IntPtr]0)
            [void][WinShot]::PostMessage([IntPtr]$w.H, 0x0101, [IntPtr]0x1B, [IntPtr]0)
            Start-Sleep -Milliseconds 800
        }
    }
}

# Captures the client area (with the menu bar) of the window titled $title to $Out\<name>.png.  -Crop x,y,w,h: logical
# pixels relative to that area (scaled by the window's DPI).
# -With: titles of other IDE windows to draw over it (the tour window); -Popups: every other visible window of the IDE
# that is smaller (menus, completion lists, hints).
function Snap([string]$title, [string]$name, [int[]]$Crop = @(), [switch]$Smallest, [string[]]$With = @(), [switch]$Popups) {
    $h = Wait-Window $title 15 -Smallest:$Smallest
    if (-not $h) {
        Write-Warning "${name}: no window titled '$title' (have: $((Ide-Windows | ForEach-Object { $_.Title + ' ' + $_.W + 'x' + $_.Ht }) -join '; '))"
        return
    }
    $s = [WinShot]::Dpi($h) / 96.0
    $c = if ($Crop.Count -eq 4) { $Crop | ForEach-Object { [int][Math]::Round($_ * $s) } } else { @(0, 0, 0, 0) }
    $ov = @($With | ForEach-Object { Find-Window $_ -Smallest } | Where-Object { $_ -and $_ -ne $h })
    if ($Popups) {
        $main = Ide-Windows | Where-Object { $_.H -eq $h } | Select-Object -First 1
        $ov += @(Ide-Windows | Where-Object { $_.H -ne $h -and $_.W * $_.Ht -lt $main.W * $main.Ht -and $_.W -gt 4 -and $_.Ht -gt 4 } | ForEach-Object { $_.H })
    }
    $ov = [long[]]$ov
    $file = Join-Path $script:Out "$name.png"
    $size = [WinShot]::Capture($h, $file, $c[0], $c[1], $c[2], $c[3], $ov)
    Write-Host "  $name.png $size"
}

# Clicks a button (a native child window, by its text) of a window of the IDE that the MCP tree does not reach.
function Click-Child([string]$title, [string]$text) {
    $w = Find-Window $title -Smallest
    if (-not $w) { Write-Warning "no window '$title'"; return }
    $kids = @([WinShot]::Children($w) | ForEach-Object { $a = $_.Split('|'); [pscustomobject]@{ H = [long]$a[0]; Class = $a[1]; Text = $a[2] } })
    $b = $kids | Where-Object { $_.Text -eq $text } | Select-Object -First 1
    if (-not $b) { Write-Warning "no '$text' in '$title' (have: $(($kids | ForEach-Object { $_.Class + ':' + $_.Text }) -join '; '))"; return }
    if ($b.Class -eq "Button") { [void][WinShot]::PostMessage([IntPtr]$b.H, 0x00F5, [IntPtr]0, [IntPtr]0) }   # BM_CLICK
    else {   # a CCL control: a left click at (6, 6)
        [void][WinShot]::PostMessage([IntPtr]$b.H, 0x0201, [IntPtr]1, [IntPtr]0x00060006)
        [void][WinShot]::PostMessage([IntPtr]$b.H, 0x0202, [IntPtr]0, [IntPtr]0x00060006)
    }
    Start-Sleep -Milliseconds 1200
}

function Stop-Ide {
    $p = $script:IdeProc
    if ($p -and -not $p.HasExited) {
        try { $p.StandardInput.Close() } catch { }
        & taskkill.exe /T /F /PID $p.Id 2>&1 | Out-Null
    }
    $script:IdeProc = $null
    Start-Sleep -Milliseconds 800
}

# Nothing is deleted while shots are taken; this lists what the run left behind, for the owner to remove.
function Show-Cleanup([string[]]$projects) {
    Write-Host ""
    Write-Host "Left behind (delete when done; nothing was removed automatically):"
    Write-Host "  $Work   (profiles, moved-aside projects, traces)"
    foreach ($d in ($projects | Sort-Object -Unique)) { Write-Host "  $(Join-Path $ProjRoot $d)" }
    if ($ProjRootCreated) { Write-Host "  $ProjRoot   (made by this run)" }
}

# ---- the IDE's MCP server (clicks, dialogs, the UI tree), for what stdin commands cannot do ---------------------
$script:McpPort = 27465
Add-Type -AssemblyName System.Net.Http
$script:Http = New-Object System.Net.Http.HttpClient
$Http.Timeout = [TimeSpan]::FromSeconds(120)

# The assistant.txt of a shot profile: MCP on $McpPort, no token, UI input without asking.  Call from -Profile.
function Seed-Mcp([string]$dir, [string[]]$more = @()) {
    $lines = @("provider=gemini", "mcp_port=$McpPort", "mcp_require_token=false", "mcp_auto_ui=true",
               "mcp_auto_destructive=true", "mcp_audit_log=false") + $more
    Write-Utf8 (Join-Path $dir "assistant.txt") ($lines -join "`n")
}

function Mcp-Post([string]$tool, [hashtable]$arguments) {
    $body = @{ jsonrpc = "2.0"; id = 1; method = "tools/call"; params = @{ name = $tool; arguments = $arguments } } | ConvertTo-Json -Depth 10 -Compress
    $c = New-Object System.Net.Http.StringContent($body, [Text.Encoding]::UTF8, "application/json")
    $req = New-Object System.Net.Http.HttpRequestMessage([System.Net.Http.HttpMethod]::Post, "http://127.0.0.1:$McpPort/mcp")
    $req.Content = $c
    [void]$req.Headers.TryAddWithoutValidation("Accept", "application/json, text/event-stream")
    return $Http.SendAsync($req)
}

# Calls an IDE tool and returns the text of its answer (structured content as JSON).
function Mcp([string]$tool, [hashtable]$arguments = @{}, [int]$timeoutSec = 60) {
    $t = Mcp-Post $tool $arguments
    if (-not $t.Wait($timeoutSec * 1000)) { Write-Warning "mcp ${tool}: no answer"; return $null }
    $text = $t.Result.Content.ReadAsStringAsync().Result
    foreach ($l in $text -split "`n") { if ($l.StartsWith("data:")) { $text = $l.Substring(5) } }
    $r = $text | ConvertFrom-Json
    if ($r.error) { Write-Warning "mcp ${tool}: $($r.error | ConvertTo-Json -Compress)"; return $null }
    if ($null -ne $r.result.structuredContent) { return ($r.result.structuredContent | ConvertTo-Json -Depth 30 -Compress) }
    return (($r.result.content | ForEach-Object { $_.text }) -join "")
}

# A call that opens a modal menu or dialog does not answer until it closes: start it, do not wait.
function Mcp-Bg([string]$tool, [hashtable]$arguments = @{}) { [void](Mcp-Post $tool $arguments); Start-Sleep -Milliseconds 1500 }

function Wait-Mcp([int]$seconds = 60) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        try { $t = Mcp-Post "get_dialog" @{}; if ($t.Wait(6000) -and $t.Result.IsSuccessStatusCode) { return $true } } catch { }
        Start-Sleep -Seconds 1
    }
    Write-Warning "no MCP answer"; return $false
}

# All nodes of the UI tree under root ("window", "dialog", ...).
function Ui-Nodes([string]$root = "window") {
    $j = Mcp "get_ui_tree" @{ root = $root; interactive_only = $false }
    if (-not $j) { return @() }
    $t = ($j | ConvertFrom-Json).tree
    $out = New-Object System.Collections.ArrayList
    $stack = New-Object System.Collections.Stack; $stack.Push($t)
    while ($stack.Count) {
        $n = $stack.Pop(); [void]$out.Add($n)
        if ($n.children) { for ($i = $n.children.Count - 1; $i -ge 0; $i--) { $stack.Push($n.children[$i]) } }
    }
    return $out
}

# The id of the nth control whose name contains $name (and whose role contains $role).
function Ui-Find([string]$name, [string]$role = "", [string]$root = "window", [int]$nth = 0) {
    $nodes = @(Ui-Nodes $root | Where-Object { -not $role -or "$($_.role)".ToLower().Contains($role.ToLower()) })
    $exact = @($nodes | Where-Object { "$($_.name)".Replace("&", "").Trim().ToLower() -eq $name.ToLower() })
    $part = @($nodes | Where-Object { "$($_.name)".Replace("&", "").ToLower().Contains($name.ToLower()) })
    $hits = @(if ($exact.Count -gt $nth) { $exact } else { $part })
    if ($hits.Count -gt $nth) { return $hits[$nth].id }
    Write-Warning "no control '$name' ($role) in $root"; return $null
}

function Ui-Click([string]$name, [string]$role = "", [string]$root = "window", [switch]$Double, [switch]$Bg) {
    $id = Ui-Find $name $role $root
    if (-not $id) { return }
    $a = @{ id = $id }; if ($Double) { $a.double = $true }
    if ($Bg) { Mcp-Bg "ui_click" $a } else { [void](Mcp "ui_click" $a); Start-Sleep -Milliseconds 1000 }
}

function Ui-Type([string]$name, [string]$role, [string]$text, [string]$root = "dialog", [int]$nth = 0) {
    $id = Ui-Find $name $role $root $nth
    if ($id) { [void](Mcp "ui_type" @{ id = $id; text = $text; replace = $true }); Start-Sleep -Milliseconds 1200 }
}

# Writes the UI tree (id, role, name, bounds) to $Work\tree-<tag>.txt when FF_SHOTS_TRACE is set (to find names).
function Dump-Tree([string]$tag, [string]$root = "window") {
    if (-not $env:FF_SHOTS_TRACE) { return }
    Ui-Nodes $root | ForEach-Object { "$($_.id) $($_.role) '$($_.name)' '$($_.value)' $($_.bounds | ConvertTo-Json -Compress)" } |
        Out-File (Join-Path $Work "tree-$tag.txt") -Encoding utf8
}

# A click at the middle of a node of the open dialog, by position (a grid cell takes the focus this way; a click by id
# does not move it).
function Click-At-Node([string]$id, [string]$root = "dialog") {
    $nodes = @(Ui-Nodes $root)
    $n = $nodes | Where-Object { $_.id -eq $id } | Select-Object -First 1
    $b = @($n.bounds); $r = @($nodes[0].bounds)
    [void](Mcp "ui_click" @{ x = [int](($b[0] + $b[2]) / 2 - $r[0]); y = [int](($b[1] + $b[3]) / 2 - $r[1]) })
    Start-Sleep 1
}

function Ui-Key([string]$key) { [void](Mcp "ui_key" @{ key = $key }); Start-Sleep -Milliseconds 800 }

# Closes whatever dialogs are open (Don't Save / Discard / No / Close, else Escape).
function Close-Dialogs {
    for ($i = 0; $i -lt 6; $i++) {
        $j = Mcp "get_dialog" @{}
        if (-not $j) { return }
        $d = $j | ConvertFrom-Json
        if (-not $d.open) { return }
        $b = @($d.buttons | Where-Object { -not $_.disabled })
        $hit = $null
        foreach ($want in "don't save", "discard", "no", "close", "cancel") {
            $hit = $b | Where-Object { "$($_.name)".Replace("&", "").Trim().ToLower() -eq $want } | Select-Object -First 1
            if ($hit) { break }
        }
        if ($hit) { Mcp-Bg "ui_click" @{ id = $hit.id } } else { Mcp-Bg "ui_key" @{ key = "Escape" } }
    }
}

if (-not $script:Out) { $script:Out = $Images }
