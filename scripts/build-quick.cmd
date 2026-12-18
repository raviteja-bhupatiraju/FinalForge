@echo off
rem The quickest build to try something: the IDE with the release-fast profile (no LTO, little optimization), staged in
rem dist\quick\FinalForge (no installer), then started from there.  The full release build (build-installer) can run
rem while you test it.  Any option is passed on, e.g.  build-quick -NoRun   or   build-quick -NoCraw -Nightly
rem (see the header of scripts\build-installer.ps1).
setlocal
cd /d "%~dp0.."
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\build-installer.ps1" -Quick %*
set RC=%ERRORLEVEL%
if not "%RC%"=="0" echo.& echo Build failed ^(exit %RC%^). The message above names the step and the command to continue from it.
exit /b %RC%
