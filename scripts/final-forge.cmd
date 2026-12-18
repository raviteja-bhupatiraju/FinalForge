@echo off
rem Builds (if needed) and starts Final Forge; arguments are passed on
rem (a form or project to open).  The data package (the data components'
rem storage engines) is built beside it, where Final Forge loads it from.
rem
rem Speed:
rem  - The two builds are independent (the package uses CCL with other features, so they share no
rem    compiled code), so they run at the same time.  cargo locks a target folder while it builds,
rem    which is why the package gets a folder of its own (inside the target folder) and its library
rem    is copied beside the program when both are done.
rem  - With a nightly toolchain installed, rustc's parallel front end is on (-Zthreads=N, N = the
rem    number of processors, at most 16: more threads than that stopped paying off when measured),
rem    which spreads the big crates over the cores; cargo builds the crates of the dependency graph
rem    in parallel as before.  The nightly build has its own folder, target\nightly, so it does not
rem    rebuild what the stable build (build-installer) keeps in target\.
rem    Set RS_FRONTEND_THREADS to use another N.  Without nightly this builds with stable.
rem  - RS_FAST=1 builds Final Forge with the fastrel profile (no link-time optimization, 16 code generation
rem    units, incremental) instead of release (fat LTO, one unit): the fat LTO of the whole program is one
rem    thread and takes the better part of ten minutes on every edit, the link itself takes seconds.  Slower
rem    at run time; use it while editing, leave it unset for the real thing.
setlocal
cd /d "%~dp0.."
if not exist target mkdir target

set "TC="
set "TARGET=target"
if not defined RS_FRONTEND_THREADS if defined FF_FRONTEND_THREADS set "RS_FRONTEND_THREADS=%FF_FRONTEND_THREADS%"
if not defined RS_FAST if defined FF_FAST set "RS_FAST=%FF_FAST%"
set "FT=%RS_FRONTEND_THREADS%"
cargo +nightly -V >nul 2>&1 || goto stable
set "TC=+nightly"
set "TARGET=target\nightly"
if not defined FT set "FT=%NUMBER_OF_PROCESSORS%"
if not defined RS_FRONTEND_THREADS if %FT% GTR 16 set "FT=16"
set "RUSTFLAGS=%RUSTFLAGS% -Zthreads=%FT%"
echo Nightly toolchain: parallel front end, -Zthreads=%FT%.
goto build
:stable
echo No nightly toolchain installed: building with stable ^(rustup toolchain install nightly, for the parallel front end^).

:build
if not exist "%TARGET%" mkdir "%TARGET%"
set "PROFILE=release"
if defined RS_FAST set "PROFILE=fastrel"
set "DATA_TARGET=%TARGET%\data-build"
set "DATA_LOG=%TARGET%\data-build.log"
set "DATA_DONE=%TARGET%\data-build.done"
if exist "%DATA_DONE%" del "%DATA_DONE%"

rem 1. The data package, in the background (its output goes to %DATA_LOG%; the file %DATA_DONE% holds 0 or 1 when it is over).
start "ccl-data build" /b cmd /c "cargo %TC% build --release --manifest-path packages\data\Cargo.toml --target-dir %DATA_TARGET% > %DATA_LOG% 2>&1 && (>%DATA_DONE% echo 0) || (>%DATA_DONE% echo 1)"

rem 2. Final Forge itself, meanwhile.
cargo %TC% build --profile %PROFILE% --bin final-forge --target-dir "%TARGET%"
if errorlevel 1 (
    echo Final Forge failed to build; the data package build is still running and will finish on its own.
    exit /b 1
)

rem 3. Wait for the package, put its library beside the IDE.
:wait
if not exist "%DATA_DONE%" (
    timeout /t 1 /nobreak >nul
    goto wait
)
set /p DATA_RC=<"%DATA_DONE%"
if not "%DATA_RC%"=="0" (
    echo The data package failed to build:
    type "%DATA_LOG%"
    exit /b 1
)
copy /y "%DATA_TARGET%\release\ccl_data.dll" "%TARGET%\%PROFILE%\ccl_data.dll" >nul
if errorlevel 1 (
    echo Could not copy ccl_data.dll to %TARGET%\%PROFILE% ^(is Final Forge running?^)
    exit /b 1
)

rem 4. Start it (everything is built: no second cargo pass).
"%TARGET%\%PROFILE%\final-forge.exe" %*
