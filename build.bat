@echo off
REM ============================================================
REM  FreekTweak unified build launcher
REM  Usage:
REM    build.bat                         interactive menu
REM    build.bat windows [X.Y.Z]
REM    build.bat android [X.Y.Z]
REM    build.bat macos   [X.Y.Z]
REM    build.bat all     [X.Y.Z]
REM ============================================================
setlocal EnableExtensions EnableDelayedExpansion
cd /d "%~dp0"

set "TARGET=%~1"
set "VERSION=%~2"

if /i "%TARGET%"=="--help" goto usage
if /i "%TARGET%"=="-h" goto usage

if "%TARGET%"=="" (
  echo.
  echo  FreekTweak build targets
  echo   1^) Windows desktop
  echo   2^) Android APK ^(all ABIs^)
  echo   3^) macOS ^(only when running on macOS; skipped here^)
  echo   4^) All targets available on this host
  echo.
  set /p "CHOICE=Select target [1-4]: "
  if "!CHOICE!"=="1" set "TARGET=windows"
  if "!CHOICE!"=="2" set "TARGET=android"
  if "!CHOICE!"=="3" set "TARGET=macos"
  if "!CHOICE!"=="4" set "TARGET=all"
  set /p "VERSION=Build version X.Y.Z ^(empty = keep current^): "
)

if /i not "%TARGET%"=="windows" if /i not "%TARGET%"=="android" if /i not "%TARGET%"=="macos" if /i not "%TARGET%"=="all" goto usage

if not "%VERSION%"=="" (
  powershell -NoProfile -ExecutionPolicy Bypass -File "tools\set-version.ps1" -Version "%VERSION%"
  if errorlevel 1 goto fail
)

set "FAILED=0"
if /i "%TARGET%"=="windows" call :build_windows
if /i "%TARGET%"=="android" call :build_android
if /i "%TARGET%"=="macos" call :build_macos
if /i "%TARGET%"=="all" (
  call :build_windows
  call :build_android
  call :build_macos
)

if "%FAILED%"=="1" goto fail
echo.
echo  [FreekTweak] Build finished successfully.
pause
exit /b 0

:build_windows
echo.
echo  [1] Building Windows desktop...
if not exist "src-tauri\tauri.conf.json" (
  echo  [ERROR] src-tauri\tauri.conf.json not found.
  set "FAILED=1"
  exit /b 1
)
where cargo >nul 2>nul
if errorlevel 1 (
  echo  Rust/cargo not found. Installing rustup...
  powershell -NoProfile -ExecutionPolicy Bypass -Command "Invoke-WebRequest -UseBasicParsing -Uri 'https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe' -OutFile '%TEMP%\rustup-init.exe'"
  if errorlevel 1 (
    echo  [ERROR] Could not download rustup-init.exe
    set "FAILED=1"
    exit /b 1
  )
  "%TEMP%\rustup-init.exe" -y --default-toolchain stable --profile minimal
  if errorlevel 1 (
    echo  [ERROR] rustup installation failed
    set "FAILED=1"
    exit /b 1
  )
  set "PATH=%USERPROFILE%\.cargo\bin;%PATH%"
  where cargo >nul 2>nul
  if errorlevel 1 (
    echo  [ERROR] cargo is still unavailable after rustup installation.
    echo         Close this window, open a new terminal, then run build.bat again.
    set "FAILED=1"
    exit /b 1
  )
)
cargo tauri --version >nul 2>nul
if errorlevel 1 (
  echo  Installing Tauri CLI...
  cargo install tauri-cli --version "^2.0.0" --locked
  if errorlevel 1 set "FAILED=1" & exit /b 1
)
pushd src-tauri
set "RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=freek -C link-arg=/PDBALTPATH:freektweak.pdb"
cargo tauri build
set "RC=%ERRORLEVEL%"
popd
if not "%RC%"=="0" (
  echo  [ERROR] Windows build failed.
  set "FAILED=1"
  exit /b 1
)
echo  Windows output: src-tauri\target\release\bundle\nsis\
exit /b 0

:build_android
echo.
echo  [2] Building Android APKs...
powershell -NoProfile -ExecutionPolicy Bypass -File "tools\build-android.ps1" -Configuration release
if errorlevel 1 (
  echo  [ERROR] Android build failed.
  set "FAILED=1"
  exit /b 1
)
echo  Android output: freektweak-android\dist\
exit /b 0

:build_macos
echo.
echo  [3] macOS target...
if /i "%OS%"=="Windows_NT" (
  echo  [SKIP] macOS .app/.dmg cannot be produced on Windows.
  echo         Copy this repository to a Mac and run: cd freektweak-mac ^&^& ./build.sh
  exit /b 0
)
if exist "freektweak-mac\build.sh" (
  bash "freektweak-mac\build.sh"
  if errorlevel 1 set "FAILED=1" & exit /b 1
) else (
  echo  [SKIP] freektweak-mac\build.sh not found.
)
exit /b 0

:usage
echo.
echo  Usage:
echo    build.bat                         interactive menu
echo    build.bat windows [X.Y.Z]
echo    build.bat android [X.Y.Z]
echo    build.bat macos   [X.Y.Z]
echo    build.bat all     [X.Y.Z]
echo.
echo  Examples:
echo    build.bat android 1.1.0
echo    build.bat all 1.1.0
exit /b 2

:fail
echo.
echo  [FreekTweak] Build failed or partially failed.
pause
exit /b 1
