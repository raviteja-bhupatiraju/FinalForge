<#
.SYNOPSIS
  Takes the help's screenshots: Final Forge (the release build) with the
  sample projects, and a few CCL sample programs.  Re-run it when the UI
  changes; the PNGs go to docs/src/images and the next docs build picks
  them up.

.DESCRIPTION
  The IDE is driven through its --stdin-commands mode (IDE commands such
  as "exec Class Diagram", "select AddButton", "events"), so the real
  mouse and keyboard are never touched.  Windows are captured with
  PrintWindow (flag 0: the window paints itself into the bitmap, so other
  windows on the screen never show up in a shot).

  Each run uses a fresh settings folder (APPDATA points at a temporary
  folder) and copies of the samples, so nothing of yours is read or
  changed.

.PARAMETER Only
  Names of the shots to take (default: all), e.g. -Only ide-overview,code-editor

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File docs\tools\capture-screenshots.ps1
#>
param(
    [string[]]$Only = @(),
    [string]$Ide = "",
    [int]$MaxWidth = 1600,
    # Keep the scratch folder (copies, settings, rust-analyzer's output).
    [switch]$KeepWork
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
$Repo = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
if (-not $Ide) { $Ide = Join-Path $Repo "target\release\final-forge.exe" }
$Images = Join-Path $Repo "docs\src\images"
# Scratch folder (copies of the samples, the settings folder): under
# docs/out, so the paths the IDE shows in a shot are the repository's.
$Work = Join-Path $Repo "docs\out\shot-work"
New-Item -ItemType Directory -Force $Images | Out-Null

if (-not (Test-Path $Ide)) { throw "Final Forge is not built: $Ide (cargo build --release)" }

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public static class Shot {
    delegate bool EnumProc(IntPtr hwnd, IntPtr lParam);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc cb, IntPtr lParam);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr hwnd, StringBuilder sb, int max);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT r);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr hwnd, IntPtr hdc, uint flags);
    [DllImport("user32.dll")] static extern IntPtr SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern IntPtr GetWindow(IntPtr hwnd, uint cmd);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr hwnd, int attr, out RECT r, int size);
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }

    public static void DpiAware() {
        // Per-monitor v2: window rectangles and bitmaps in real pixels.
        try { SetProcessDpiAwarenessContext(new IntPtr(-4)); } catch { }
    }

    // Visible, owner-less or owned top-level windows of a process: "hwnd|title|w|h".
    public static List<string> Windows(int pid) {
        var list = new List<string>();
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            if (p == (uint)pid && IsWindowVisible(h)) {
                var sb = new StringBuilder(512); GetWindowText(h, sb, 512);
                RECT r; GetWindowRect(h, out r);
                list.Add(h.ToInt64() + "|" + sb.ToString() + "|" + (r.Right - r.Left) + "|" + (r.Bottom - r.Top));
            }
            return true;
        }, IntPtr.Zero);
        return list;
    }

    // PrintWindow with flag 0, cropped to the visible frame (no shadow).
    public static void Capture(long hwnd, string file, int maxWidth) {
        var h = new IntPtr(hwnd);
        RECT r; GetWindowRect(h, out r);
        int w = r.Right - r.Left, ht = r.Bottom - r.Top;
        if (w <= 0 || ht <= 0) throw new Exception("empty window");
        using (var bmp = new Bitmap(w, ht, PixelFormat.Format32bppArgb)) {
            using (var g = Graphics.FromImage(bmp)) {
                var hdc = g.GetHdc();
                PrintWindow(h, hdc, 0);
                g.ReleaseHdc(hdc);
            }
            RECT f;
            Rectangle crop = new Rectangle(0, 0, w, ht);
            if (DwmGetWindowAttribute(h, 9, out f, Marshal.SizeOf(typeof(RECT))) == 0) {
                crop = Rectangle.Intersect(crop, new Rectangle(f.Left - r.Left, f.Top - r.Top, f.Right - f.Left, f.Bottom - f.Top));
            }
            using (var cut = bmp.Clone(crop, PixelFormat.Format32bppArgb)) {
                // Opaque: PrintWindow leaves alpha undefined.
                var full = new Bitmap(cut.Width, cut.Height, PixelFormat.Format24bppRgb);
                using (var g = Graphics.FromImage(full)) { g.DrawImageUnscaled(cut, 0, 0); }
                Bitmap outBmp = full;
                if (maxWidth > 0 && full.Width > maxWidth) {
                    int nh = (int)Math.Round(full.Height * (double)maxWidth / full.Width);
                    outBmp = new Bitmap(maxWidth, nh, PixelFormat.Format24bppRgb);
                    using (var g = Graphics.FromImage(outBmp)) {
                        g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
                        g.DrawImage(full, 0, 0, maxWidth, nh);
                    }
                    full.Dispose();
                }
                outBmp.Save(file, ImageFormat.Png);
                outBmp.Dispose();
            }
        }
    }
}
"@
[Shot]::DpiAware()

function Want([string]$name) { return ($Only.Count -eq 0) -or ($Only -contains $name) }

# ---- copies of the samples ----------------------------------------------------
function Copy-Sample([string]$name, [string]$from = "") {
    if (-not $from) { $from = Join-Path $Repo "samples\$name" }
    $dst = Join-Path $Work "projects\$name"
    if (Test-Path $dst) { Remove-Item -Recurse -Force $dst }
    New-Item -ItemType Directory -Force $dst | Out-Null
    Copy-Item -Recurse (Join-Path $from "src") $dst
    foreach ($f in "Cargo.toml", "Cargo.lock") {
        $src = Join-Path $from $f
        if (Test-Path $src) { Copy-Item $src $dst }
    }
    # The samples name CCL as "../.."; the copy names the repository.
    $toml = Join-Path $dst "Cargo.toml"
    $repoFwd = $Repo -replace '\\', '/'
    [IO.File]::WriteAllText($toml, (Get-Content $toml -Raw).Replace('path = "../..', "path = `"$repoFwd"), (New-Object Text.UTF8Encoding $false))
    return $dst
}

# ---- driving the IDE --------------------------------------------------------------
$script:log = $null
function Start-Ide([string]$open) {
    $appdata = Join-Path $Work "appdata"
    if (Test-Path $appdata) { Remove-Item -Recurse -Force $appdata }
    New-Item -ItemType Directory -Force $appdata | Out-Null
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $Ide
    $psi.Arguments = "--stdin-commands `"$open`""
    $psi.UseShellExecute = $false
    $psi.RedirectStandardInput = $true
    $psi.RedirectStandardOutput = $true
    $psi.WorkingDirectory = $Work
    $psi.EnvironmentVariables["APPDATA"] = $appdata
    # The stdin writer takes the console's input encoding: UTF-8 without
    # a byte order mark, or the first command arrives with one.
    try { [Console]::InputEncoding = New-Object Text.UTF8Encoding $false } catch { }
    $p = [System.Diagnostics.Process]::Start($psi)
    $script:log = New-Object System.Collections.Concurrent.ConcurrentQueue[string]
    $q = $script:log
    Register-ObjectEvent -InputObject $p -EventName OutputDataReceived -Action { if ($EventArgs.Data) { $Event.MessageData.Enqueue($EventArgs.Data) } } -MessageData $q | Out-Null
    $p.BeginOutputReadLine()
    Wait-Window $p "Final Forge" 60 | Out-Null
    return $p
}

function Send([System.Diagnostics.Process]$p, [string]$line, [int]$waitMs = 1500) {
    # Raw UTF-8 bytes: the StreamWriter would start with a byte order mark.
    $bytes = [Text.Encoding]::UTF8.GetBytes("$line`n")
    $p.StandardInput.BaseStream.Write($bytes, 0, $bytes.Length)
    $p.StandardInput.BaseStream.Flush()
    Start-Sleep -Milliseconds $waitMs
}

function Wait-Window([System.Diagnostics.Process]$p, [string]$title, [int]$seconds = 20) {
    $deadline = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $deadline) {
        foreach ($w in [Shot]::Windows($p.Id)) {
            $parts = $w.Split('|')
            if ($parts[1] -like "*$title*" -and [int]$parts[2] -gt 100) { return [long]$parts[0] }
        }
        Start-Sleep -Milliseconds 300
    }
    return 0
}

function Snap([System.Diagnostics.Process]$p, [string]$title, [string]$name) {
    $h = Wait-Window $p $title 15
    if (-not $h) {
        Write-Warning "${name}: no window titled '$title' (windows: $([Shot]::Windows($p.Id) -join '; '))"
        return
    }
    $file = Join-Path $Images "$name.png"
    [Shot]::Capture($h, $file, $MaxWidth)
    Write-Host "  $name.png"
}

function Stop-Tree([System.Diagnostics.Process]$p) {
    if ($p -and -not $p.HasExited) { & taskkill.exe /T /F /PID $p.Id 2>&1 | Out-Null }
    Get-EventSubscriber | Unregister-Event -ErrorAction SilentlyContinue
}

New-Item -ItemType Directory -Force $Work | Out-Null

# ---- Final Forge with the To Do sample ----------------------------------------------
$todoShots = "ide-overview", "object-inspector-events", "anchors", "form-as-text", "code-editor", "ai-assistant", "preview-form", "new-items"
if (@($todoShots | Where-Object { Want $_ }).Count -gt 0) {
$todo = Copy-Sample "todo"
$p = Start-Ide $todo
try {
    Start-Sleep -Seconds 6
    if (Want "ide-overview") { Send $p "select AddButton"; Snap $p "Final Forge" "ide-overview" }
    if (Want "object-inspector-events") { Send $p "select AddButton"; Send $p "events"; Snap $p "Final Forge" "object-inspector-events"; Send $p "properties" }
    if (Want "anchors") { Send $p "select TaskEdit"; Snap $p "Final Forge" "anchors" }
    if (Want "form-as-text") { Send $p "exec View Form as Text"; Snap $p "Final Forge" "form-as-text"; Send $p "exec View Form as Text" }
    if (Want "code-editor") { Send $p "edit src\main_form.rs 20" 4000; Snap $p "Final Forge" "code-editor" }
    if (Want "ai-assistant") { Send $p "exec AI Assistant" 2000; Snap $p "Final Forge" "ai-assistant" }
    if (Want "preview-form") { Send $p "code"; Send $p "exec Preview Form" 3000; Snap $p "To Do" "preview-form"; Send $p "key Escape" }
    # Modal dialogs last: each is captured, then closed with Escape.
    if (Want "new-items") { Send $p "exec New Items" 2500; Snap $p "New Items" "new-items"; Send $p "key Escape" }
}
finally { Stop-Tree $p }
}

# ---- Final Forge with the Component Gallery sample ------------------------------------
if (Want "designer-gallery") {
    $gallery = Copy-Sample "gallery"
    $p = Start-Ide $gallery
    try {
        Start-Sleep -Seconds 8
        if (Want "designer-gallery") { Send $p "select Pages"; Snap $p "Final Forge" "designer-gallery" }
    }
    finally { Stop-Tree $p }
}

# ---- a class diagram of a crate with types of its own (the help's generator) --------
if (Want "class-diagram") {
    $gen = Copy-Sample "docs-gen" (Join-Path $Repo "docs\gen")
    $p = Start-Ide $gen
    try {
        Start-Sleep -Seconds 6
        Send $p "edit src\components.rs 1" 3000
        Send $p "exec Class Diagram" 8000
        Snap $p "Final Forge" "class-diagram"
    }
    finally { Stop-Tree $p }
}

# ---- CCL sample programs -----------------------------------------------------------------
function Run-App([string]$exe, [string]$title, [string]$name, [scriptblock]$prepare) {
    if (-not (Test-Path $exe)) { Write-Warning "${name}: not built ($exe)"; return }
    $appdata = Join-Path $Work "appdata-$name"
    if (Test-Path $appdata) { Remove-Item -Recurse -Force $appdata }
    New-Item -ItemType Directory -Force $appdata | Out-Null
    if ($prepare) { & $prepare $appdata }
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exe
    $psi.UseShellExecute = $false
    $psi.EnvironmentVariables["APPDATA"] = $appdata
    $p = [System.Diagnostics.Process]::Start($psi)
    try {
        Start-Sleep -Seconds 3
        Snap $p $title $name
    }
    finally { Stop-Tree $p }
}

if (Want "app-todo") {
    Run-App (Join-Path $Repo "samples\todo\target\release\ccl-todo.exe") "To Do" "app-todo" {
        param($appdata)
        New-Item -ItemType Directory -Force (Join-Path $appdata "ccl-todo") | Out-Null
        [IO.File]::WriteAllText((Join-Path $appdata "ccl-todo\todo.txt"), "[x] Install Final Forge`r`n[x] Open the To Do sample`r`n[ ] Add a Clear button`r`n[ ] Build an installer`r`n", (New-Object Text.UTF8Encoding $false))
    }
}

if (-not $KeepWork) {
    # The IDEs are gone; their language servers may hold files a moment.
    for ($i = 0; $i -lt 5 -and (Test-Path $Work); $i++) {
        try { Remove-Item -Recurse -Force $Work -ErrorAction Stop } catch { Start-Sleep -Seconds 2 }
    }
}
Write-Host "Screenshots are in $Images"
