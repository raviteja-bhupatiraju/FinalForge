<#
Builds this Craw app into a debug-signed APK, and installs and starts it when asked.  The options are those of the
Rust Android projects; the work is `craw build --target android` (it writes .craw\android\ and runs the same
cargo-ndk / aapt2 / zipalign / apksigner steps, no Gradle).

  powershell -ExecutionPolicy Bypass -File build-android.ps1                       # APK for x86_64 and arm64-v8a
  powershell -ExecutionPolicy Bypass -File build-android.ps1 -Run                  # ... install on the running emulator or device and start it
  -Abis x86_64                                                                     # only the emulator's ABI (faster)
  -Run -Serial emulator-5554                                                       # install on that device (adb devices); its ABI is detected
  -Abi auto                                                                        # the ABI of the device in -Serial
  -Runtime C:\android-runtime                                                      # folder with <abi>\libccl.so (or CRAW_ANDROID_RUNTIME)

Needs the Craw tools (craw on the PATH, or in CRAW_BIN_DIR), Rust with the android targets, cargo-ndk, the Android
SDK with an NDK and build-tools, and CCL's C library built for Android (see ANDROID.md of the Craw repository).
#>
param([string[]]$Abis = @(), [switch]$Run, [string]$Platform = 'android-34', [string]$Serial = '', [string]$Abi = '', [string]$Runtime = '')
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$entry = 'main.craw'
if (Test-Path craw.toml) { $m = Select-String -Path craw.toml -Pattern '^\s*entry\s*=\s*"([^"]+)"' | Select-Object -First 1; if ($m) { $entry = $m.Matches[0].Groups[1].Value } }
$craw = $null
$fromEnv = if ($env:CRAW_BIN_DIR) { Join-Path $env:CRAW_BIN_DIR 'craw.exe' }
foreach ($c in @($fromEnv, (Get-Command craw -ErrorAction SilentlyContinue).Source, (Join-Path $env:USERPROFILE '.cargo\bin\craw.exe'))) { if ($c -and (Test-Path $c)) { $craw = $c; break } }
if (-not $craw) { throw 'craw not found: put it on the PATH or set CRAW_BIN_DIR' }
$a = @('build', '--target', 'android')
$list = @($Abis | ForEach-Object { $_ -split '[,; ]+' } | Where-Object { $_ })
if ($Abi -and $Abi -ne 'auto' -and -not $list) { $list = @($Abi) }
foreach ($x in $list) { $a += @('--abi', $x) }
if ($Run) { $a += '--run' }
if ($Serial) { $a += @('--serial', $Serial) }
if ($Runtime) { $a += @('--runtime', $Runtime) }
$a += $entry
& $craw @a
if ($LASTEXITCODE) { throw "craw build --target android failed ($LASTEXITCODE)" }
