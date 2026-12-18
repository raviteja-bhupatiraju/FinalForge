@echo off
rem Removes what build-quick made (target\release-fast and dist\quick).  Options: -All (also the -Fast build's
rem target\fastrel and its installer), -KillRunning, -DryRun.  See scripts\clean-quick.ps1.
setlocal
cd /d "%~dp0.."
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\clean-quick.ps1" %*
exit /b %ERRORLEVEL%
