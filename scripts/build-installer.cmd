@echo off
rem Builds the Windows installer: dist\installer\FinalForge-Setup-<version>.exe
rem Any option is passed on, e.g.  build-installer -From stage   or   build-installer -NoCraw -Force
rem (see the header of scripts\build-installer.ps1 for all of them).
setlocal
cd /d "%~dp0.."
powershell -NoProfile -ExecutionPolicy Bypass -File "scripts\build-installer.ps1" %*
set RC=%ERRORLEVEL%
if not "%RC%"=="0" echo.& echo Build failed ^(exit %RC%^). The message above names the step and the command to continue from it.
exit /b %RC%
