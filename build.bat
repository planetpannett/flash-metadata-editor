@echo off
rem Builds just the app (FlashMetadataEditor.exe) next to this file. For installers, use make-installers.bat.
rem Run on its own like this, MKV files use an installed MKVToolNix (MP4 / MOV need nothing).
setlocal
cd /d "%~dp0"
title Building Flash Metadata Editor

where cargo >nul 2>nul
if errorlevel 1 (
  echo Rust is not installed. Install it from https://rustup.rs and run this again.
  pause
  exit /b 1
)

echo Building Flash Metadata Editor (release) - the first build downloads packages and takes a few minutes...
echo.
cargo build --release -p flash-metadata-editor
if errorlevel 1 (
  echo.
  echo BUILD FAILED - copy the errors above and send them to Claude.
  pause
  exit /b 1
)

copy /y "target\release\FlashMetadataEditor.exe" "FlashMetadataEditor.exe" >nul
echo.
echo Done! Your app is here:
echo   %cd%\FlashMetadataEditor.exe
pause
