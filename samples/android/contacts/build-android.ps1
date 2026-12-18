<#
Builds the app into a debug-signed APK, and installs and starts it when asked.

  powershell -ExecutionPolicy Bypass -File build-android.ps1            # APK for x86_64 and arm64-v8a
  powershell -ExecutionPolicy Bypass -File build-android.ps1 -Run       # ... install on the running emulator or device and start it
  -Abis x86_64                                                          # only the emulator's ABI (faster)
  -Run -Serial emulator-5554                                            # install on that device (adb devices); its ABI is detected
  -Abi auto                                                             # the ABI of the device in -Serial (the default with -Serial)

Needs: Rust with the android targets (rustup target add aarch64-linux-android x86_64-linux-android),
cargo-ndk (cargo install cargo-ndk), and the Android SDK with an NDK and build-tools
(ANDROID_SDK_ROOT, or %LOCALAPPDATA%\Android\Sdk).
#>
param([string[]]$Abis = @('x86_64', 'arm64-v8a'), [switch]$Run, [string]$Platform = 'android-34', [string]$Serial = '', [string]$Abi = '')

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
$ErrorActionPreference = 'Stop'
# The SDK folder: ANDROID_SDK_ROOT, ANDROID_HOME (a variable naming platform-tools is corrected) or the default place.
$sdk = $null
foreach ($c in @($env:ANDROID_SDK_ROOT, $env:ANDROID_HOME, "$env:LOCALAPPDATA\Android\Sdk")) {
    if (-not $c) { continue }
    $c = $c.TrimEnd([char]92, '/')
    if ((Split-Path $c -Leaf) -in 'platform-tools', 'emulator') { $c = Split-Path $c -Parent }
    if (Test-Path "$c\platform-tools") { $sdk = $c; break }
}
if (-not $sdk) { throw 'Android SDK not found (set ANDROID_SDK_ROOT)' }
$adb = "$sdk\platform-tools\adb.exe"
$dev = if ($Serial) { @('-s', $Serial) } else { @() }
# For one device build only the ABI it runs (-Abi, else asked of the device), unless -Abis was given.
if (-not $PSBoundParameters.ContainsKey('Abis')) {
    if ($Abi -and $Abi -ne 'auto') { $Abis = @($Abi) }
    elseif ($Serial -or $Abi -eq 'auto') {
        $got = (& $adb @dev shell getprop ro.product.cpu.abi | Out-String).Trim()
        if ($LASTEXITCODE -or -not $got) { throw "adb could not read the ABI of $Serial (is it connected and authorized?)" }
        Write-Host "Device ABI: $got"
        $Abis = @($got)
    }
}
$ndk = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else { (Get-ChildItem "$sdk\ndk" | Sort-Object Name | Select-Object -Last 1).FullName }
$bt = (Get-ChildItem "$sdk\build-tools" | Sort-Object { [version]($_.Name -replace '[^\d.]','') } | Select-Object -Last 1).FullName
$jar = "$sdk\platforms\$Platform\android.jar"
$env:ANDROID_NDK_HOME = $ndk
Set-Location $PSScriptRoot
$manifest = [xml](Get-Content android\AndroidManifest.xml)
$pkg = $manifest.manifest.package
$lib = ($manifest.manifest.application.activity.'meta-data' | Where-Object { $_.name -eq 'android.app.lib_name' }).value
$activity = $manifest.manifest.application.activity.name
# The Java half of the host (system bars, file pickers, the input method bridge): ccl-host.dex becomes classes.dex.
$dex = @("android\ccl-host.dex", (Join-Path $PSScriptRoot 'android\ccl-host.dex'), (Join-Path $PSScriptRoot '..\..\..\src\widgetsets\skia\android_host\ccl-host.dex')) | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($activity -like 'dev.finalforge.ccl.*' -and -not $dex) { throw 'the manifest uses dev.finalforge.ccl.CclActivity but ccl-host.dex was not found (copy it to android\ccl-host.dex)' }
# The default resources (the theme: no flash at start, transparent bars; the launcher icon): the project's android\res, else CCL's own.
$res = @("android\res", (Join-Path $PSScriptRoot '..\..\..\src\widgetsets\skia\android_host\res')) | Where-Object { Test-Path $_ } | Select-Object -First 1
$out = "target\apk"
Remove-Item $out -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force $out | Out-Null

$t = @(); foreach ($a in $Abis) { $t += '-t'; $t += $a }
cargo ndk @t -o "$out/stage/lib" build --release --lib
if ($LASTEXITCODE) { throw 'cargo ndk failed' }

$resArgs = @()
if ($res) {
    & "$bt\aapt2.exe" compile --dir $res -o "$out\res.zip"
    if ($LASTEXITCODE) { throw 'aapt2 compile failed' }
    $resArgs = @("$out\res.zip")
}
& "$bt\aapt2.exe" link --manifest android\AndroidManifest.xml -I $jar @resArgs -o "$out\base.apk" --min-sdk-version 26 --target-sdk-version 34
if ($LASTEXITCODE) { throw 'aapt2 failed' }
if ($dex) { Copy-Item $dex "$out\stage\classes.dex" -Force }
Push-Location "$out\stage"
foreach ($f in Get-ChildItem -Recurse -Filter "lib$lib.so") {
    $rel = (Resolve-Path -Relative $f.FullName).TrimStart('.\').Replace('\', '/')
    & "$bt\aapt.exe" add ..\base.apk $rel | Out-Null
}
if ($dex) { & "$bt\aapt.exe" add ..\base.apk classes.dex | Out-Null }
Pop-Location
& "$bt\zipalign.exe" -f -p 4 "$out\base.apk" "$out\$lib.apk"
$ks = "$env:USERPROFILE\.android\debug.keystore"
if (-not (Test-Path $ks)) { & keytool -genkeypair -keystore $ks -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Android Debug,O=Android,C=US' }
& "$bt\apksigner.bat" sign --ks $ks --ks-pass pass:android --key-pass pass:android --ks-key-alias androiddebugkey "$out\$lib.apk"
if ($LASTEXITCODE) { throw 'apksigner failed' }
Write-Host "APK: $PSScriptRoot\$out\$lib.apk"
if ($Run) {
    & $adb @dev install -r "$out\$lib.apk"
    if ($LASTEXITCODE) { throw 'adb install failed' }
    & $adb @dev shell am start -n "$pkg/$activity"
    if ($LASTEXITCODE) { throw 'adb could not start the app' }
}
