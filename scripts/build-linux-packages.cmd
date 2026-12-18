@echo off
rem Builds the Linux packages (.deb, .rpm, AppImage) on the build server and brings them to dist\linux
rem Any option is passed on, e.g.  build-linux-packages -Only appimage   or   build-linux-packages -DryRun
rem (see the header of scripts\build-linux-packages.ps1 for all of them).
setlocal
cd /d "%~dp0.."
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\build-linux-packages.ps1" %*
set RC=%ERRORLEVEL%
if not "%RC%"=="0" echo.& echo Build failed ^(exit %RC%^). The message above names the step and the command to continue from it.
exit /b %RC%
