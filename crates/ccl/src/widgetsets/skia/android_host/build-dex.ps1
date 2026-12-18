<#
Rebuilds ccl-host.dex from the .java files here (CclActivity, CclInput) (needs a JDK 17+ and the Android SDK build-tools).  The dex is checked in and
copied into Android projects, so users of CCL never need this.
  powershell -ExecutionPolicy Bypass -File build-dex.ps1
#>
param([string]$Platform = 'android-34')
$ErrorActionPreference = 'Stop'
$sdk = if ($env:ANDROID_SDK_ROOT) { $env:ANDROID_SDK_ROOT } else { "$env:LOCALAPPDATA\Android\Sdk" }
$bt = (Get-ChildItem "$sdk\build-tools" | Sort-Object { [version]($_.Name -replace '[^\d.]','') } | Select-Object -Last 1).FullName
$jar = "$sdk\platforms\$Platform\android.jar"
$tmp = Join-Path $env:TEMP 'ccl-dex'
Remove-Item $tmp -Recurse -Force -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$tmp\cls" | Out-Null
$sources = Get-ChildItem "$PSScriptRoot" -Filter *.java | ForEach-Object { $_.FullName }
javac --release 8 -cp $jar -d "$tmp\cls" @sources
if ($LASTEXITCODE) { throw 'javac failed' }
$classes = Get-ChildItem "$tmp\cls" -Recurse -Filter *.class | ForEach-Object { $_.FullName }
& "$bt\d8.bat" --min-api 26 --lib $jar --output $tmp @classes
if ($LASTEXITCODE) { throw 'd8 failed' }
Copy-Item "$tmp\classes.dex" "$PSScriptRoot\ccl-host.dex" -Force
Write-Host "wrote $PSScriptRoot\ccl-host.dex"
