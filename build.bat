@echo off
REM ============================================================
REM  FreekTweak — local build script (Windows)
REM  Produces: src-tauri\target\release\freektweak.exe
REM       and  an NSIS installer under target\release\bundle\nsis
REM ============================================================
setlocal

REM Always run from the folder that contains this script, then enter src-tauri
REM (where tauri.conf.json lives). This works no matter how the script is launched.
cd /d "%~dp0"

if not exist "src-tauri\tauri.conf.json" (
  echo  [ERROR] src-tauri\tauri.conf.json not found next to this script.
  echo          Run build.bat from inside the unzipped "freektweak" folder.
  echo          Current folder: %cd%
  pause
  exit /b 1
)

echo.
echo  [FreekTweak] Checking toolchain...

where cargo >nul 2>nul
if errorlevel 1 (
  echo  [ERROR] Rust/cargo not found.
  echo          Install from https://rustup.rs  then re-run this script.
  pause
  exit /b 1
)

REM Tauri CLI (installed as a cargo subcommand). Installed once, then cached.
cargo tauri --version >nul 2>nul
if errorlevel 1 (
  echo  [FreekTweak] Installing Tauri CLI ^(one-time^)...
  cargo install tauri-cli --version "^2.0.0" --locked
  if errorlevel 1 (
    echo  [ERROR] Failed to install tauri-cli.
    pause
    exit /b 1
  )
)

echo  [FreekTweak] Building release ^(this takes a few minutes the first time^)...
cd /d "%~dp0src-tauri"

REM Scrub developer-machine paths out of the binary so shipped builds carry
REM no personal metadata: panic locations use remapped paths (C:\Users\*
REM becomes "freek") and the PE debug record stores a bare PDB name instead
REM of the absolute path to the build folder.
set "RUSTFLAGS=--remap-path-prefix=%USERPROFILE%=freek -C link-arg=/PDBALTPATH:freektweak.pdb"

cargo tauri build
if errorlevel 1 (
  echo  [ERROR] Build failed.
  pause
  exit /b 1
)

echo.
echo  [FreekTweak] Done.
echo  Executable:  src-tauri\target\release\freektweak.exe
echo  Installer :  src-tauri\target\release\bundle\nsis\
echo.
echo  Run freektweak.exe as Administrator ^(it will prompt via UAC^).
pause
