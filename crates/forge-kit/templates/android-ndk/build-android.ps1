<#
Builds the app into a debug-signed APK, and installs and starts it when asked.  A @LANG@ program on Android:
the APK holds two native libraries per ABI: libccl.so (CCL's C library with the Skia widgetset and the
Material controls; it is the NativeActivity, so it has android_main) and libapp.so (your @LANG@ code, built with
the NDK), which android_main loads and starts through its exported `int ccl_app_main(void)`.

  powershell -ExecutionPolicy Bypass -File build-android.ps1            # APK for x86_64 and arm64-v8a
  powershell -ExecutionPolicy Bypass -File build-android.ps1 -Run       # ... install and start it on the running emulator or device
  -Abis x86_64                                                          # only the emulator's ABI (faster)
  -Serial emulator-5554                                                 # which device when several are connected (adb devices)

Needs: Rust with the android targets (rustup target add aarch64-linux-android x86_64-linux-android), cargo-ndk
(cargo install cargo-ndk), the Android SDK with an NDK and build-tools (ANDROID_SDK_ROOT, or %LOCALAPPDATA%\Android\Sdk),
CCL's sources (-Ccl, or the CCL_PATH environment variable; found above this folder when the project is inside CCL)@NEEDS@.
#>
param([string[]]$Abis = @('x86_64', 'arm64-v8a'), [switch]$Run, [string]$Serial = '', [string]$Platform = 'android-34', [string]$Ccl = $env:CCL_PATH, [string]$Features = 'skia,material', [string]$Profile = 'release')
$ErrorActionPreference = 'Stop'
$sdk = if ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { "$env:LOCALAPPDATA\Android\Sdk" }
$ndk = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else { (Get-ChildItem "$sdk\ndk" | Sort-Object Name | Select-Object -Last 1).FullName }
$bt = (Get-ChildItem "$sdk\build-tools" | Sort-Object { [version]($_.Name -replace '[^\d.]','') } | Select-Object -Last 1).FullName
$jar = "$sdk\platforms\$Platform\android.jar"
$env:ANDROID_NDK_HOME = $ndk
$host_tag = if ($IsLinux) { 'linux-x86_64' } elseif ($IsMacOS) { 'darwin-x86_64' } else { 'windows-x86_64' }
$ndkbin = "$ndk\toolchains\llvm\prebuilt\$host_tag\bin"
$exe = if ($host_tag -eq 'windows-x86_64') { '.exe' } else { '' }
$cmd = if ($host_tag -eq 'windows-x86_64') { '.cmd' } else { '' }
Set-Location $PSScriptRoot
if (-not $Ccl) { $d = $PSScriptRoot; while ($d) { if (Test-Path "$d\bindings\capi\Cargo.toml") { $Ccl = $d; break }; $d = Split-Path $d -Parent } }
if (-not $Ccl -or -not (Test-Path "$Ccl\bindings\capi\Cargo.toml")) { throw 'CCL is not found: pass -Ccl <folder of CCL> or set CCL_PATH.' }
$abiTriple = @{ 'x86_64' = 'x86_64-linux-android'; 'arm64-v8a' = 'aarch64-linux-android' }
$manifest = [xml](Get-Content android\AndroidManifest.xml)
$pkg = $manifest.manifest.package
$out = "$PSScriptRoot\build-android"
Remove-Item "$out\stage", "$out\base.apk" -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$out\stage" | Out-Null

# 1. CCL's C library for each ABI: libccl.so, the activity.
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = "$out\cargo" }
$t = @(); foreach ($a in $Abis) { $t += '-t'; $t += $a }
Push-Location "$Ccl\bindings\capi"
cargo ndk @t -o "$out\ccl" build --profile $Profile --lib --features $Features
if ($LASTEXITCODE) { throw 'cargo ndk failed' }
Pop-Location
#@PRE@

# 2. The program's library for each ABI: libapp.so, linked against libccl.so.
foreach ($abi in $Abis) {
    $triple = $abiTriple[$abi]
    $cclLib = "$out\ccl\$abi"
    New-Item -ItemType Directory -Force "$out\stage\lib\$abi" | Out-Null
    Copy-Item "$cclLib\libccl.so" "$out\stage\lib\$abi\"
    $libapp = "$out\stage\lib\$abi\libapp.so"
    $clang = "$ndkbin\$triple$($Platform -replace 'android-','')-clang"
#@LANG_BUILD@
    if (-not (Test-Path $libapp)) { throw "libapp.so was not made for $abi" }
}

# 3. The APK: manifest, libraries, aligned and debug-signed.
& "$bt\aapt2.exe" link --manifest android\AndroidManifest.xml -I $jar -o "$out\base.apk" --min-sdk-version 26 --target-sdk-version 34
if ($LASTEXITCODE) { throw 'aapt2 failed' }
Push-Location "$out\stage"
foreach ($f in Get-ChildItem -Recurse -Filter '*.so') {
    $rel = (Resolve-Path -Relative $f.FullName).TrimStart('.\').Replace('\', '/')
    & "$bt\aapt.exe" add ..\base.apk $rel | Out-Null
}
Pop-Location
$apk = "$out\@APKNAME@.apk"
& "$bt\zipalign.exe" -f -p 4 "$out\base.apk" $apk
$ks = "$env:USERPROFILE\.android\debug.keystore"
if (-not (Test-Path $ks)) { & keytool -genkeypair -keystore $ks -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname 'CN=Android Debug,O=Android,C=US' }
& "$bt\apksigner.bat" sign --ks $ks --ks-pass pass:android --key-pass pass:android --ks-key-alias androiddebugkey $apk
if ($LASTEXITCODE) { throw 'apksigner failed' }
Write-Host "APK: $apk"
if ($Run) {
    $adb = "$sdk\platform-tools\adb.exe"
    $s = if ($Serial) { @('-s', $Serial) } else { @() }
    & $adb @s install -r $apk
    if ($LASTEXITCODE) { throw 'adb install failed' }
    & $adb @s shell am start -n "$pkg/android.app.NativeActivity"
}
