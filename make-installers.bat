@echo off
rem ======================================================================
rem  Flash Metadata Editor - installer maker
rem  Builds, into the dist folder:
rem    FlashMetadataEditor-<version>-x64.msi     (Windows Installer package)
rem    FlashMetadataEditor-<version>-Setup.exe   (install wizard, contains the MSI)
rem  The version comes from Cargo.toml ([workspace.package] version).
rem  Needs: Rust (https://rustup.rs) and the .NET SDK (for WiX, installed
rem  automatically the first time if it's missing). MKVToolNix is downloaded
rem  automatically the first time (needs 7-Zip, or an installed MKVToolNix).
rem  The same build also runs on GitHub (Actions) for every push.
rem ======================================================================
setlocal EnableExtensions EnableDelayedExpansion
cd /d "%~dp0"
title Flash Metadata Editor - making installers

rem ---- version -----------------------------------------------------------
set "VER="
for /f "usebackq tokens=2 delims==" %%v in (`findstr /b /c:"version = " Cargo.toml`) do (
    if not defined VER set "VER=%%v"
)
if not defined VER (
    echo Couldn't read the version from Cargo.toml.
    goto :fail
)
set "VER=%VER: =%"
set VER=%VER:"=%
echo Flash Metadata Editor %VER%
echo.

rem ---- tools ---------------------------------------------------------------
where cargo >nul 2>nul
if errorlevel 1 (
    echo Rust is not installed. Install it from https://rustup.rs and run this again.
    goto :fail
)
where wix >nul 2>nul
if errorlevel 1 (
    where dotnet >nul 2>nul
    if errorlevel 1 (
        echo WiX Toolset needs the .NET SDK. Install it from https://dotnet.microsoft.com/download and run this again.
        goto :fail
    )
    echo Installing WiX Toolset 6.0.2 [one time only]...
    dotnet tool install --global wix --version 6.0.2
    if errorlevel 1 goto :fail
    set "PATH=!PATH!;%USERPROFILE%\.dotnet\tools"
)
set "WIXVER="
set "WIXMAJOR=0"
for /f "tokens=1 delims=+ " %%w in ('wix --version') do if not defined WIXVER set "WIXVER=%%w"
for /f "tokens=1 delims=." %%m in ("%WIXVER%") do set "WIXMAJOR=%%m"
echo Using WiX Toolset %WIXVER%

rem WiX 7 and later ask you to accept their Open Source Maintenance Fee EULA.
set "EULA="
if %WIXMAJOR% GEQ 7 (
    echo.
    echo WiX %WIXVER% requires accepting its OSMF EULA: https://wixtoolset.org/osmf/
    choice /c YN /m "Accept the WiX OSMF EULA and continue"
    if errorlevel 2 goto :fail
    set "EULA=-acceptEula wix%WIXMAJOR%"
)

rem The UI extension must match the WiX version exactly.
wix extension add -g WixToolset.UI.wixext/%WIXVER% %EULA% >nul 2>nul

if not exist dist mkdir dist
set "MSI=%CD%\dist\FlashMetadataEditor-%VER%-x64.msi"
set "SETUP=%CD%\dist\FlashMetadataEditor-%VER%-Setup.exe"

rem ---- 1. MKVToolNix ---------------------------------------------------------
echo.
echo [1/4] Getting MKVToolNix...
powershell -NoProfile -ExecutionPolicy Bypass -File "%CD%\get-mkvtoolnix.ps1"
if errorlevel 1 goto :fail

rem ---- 2. the app ------------------------------------------------------------
echo.
echo [2/4] Building Flash Metadata Editor...
cargo build --release -p flash-metadata-editor
if errorlevel 1 goto :fail

rem ---- 3. the MSI ------------------------------------------------------------
echo.
echo [3/4] Building the MSI...
wix build installer\FlashMetadataEditor.wxs -arch x64 -ext WixToolset.UI.wixext/%WIXVER% %EULA% ^
    -d Version=%VER% ^
    -d "AppExe=%CD%\target\release\FlashMetadataEditor.exe" ^
    -d "AssetsDir=%CD%\assets" ^
    -d "InstallerDir=%CD%\installer" ^
    -d "ProjectDir=%CD%" ^
    -d "ToolsDir=%CD%\vendor\mkvtoolnix" ^
    -o "%MSI%"
if errorlevel 1 goto :fail

rem ---- 4. Setup.exe (contains the MSI) ---------------------------------------
echo.
echo [4/4] Building Setup.exe...
set "FLASH_MSI=%MSI%"
cargo build --release -p flash-metadata-editor-setup
if errorlevel 1 goto :fail
copy /y "target\release\FlashMetadataEditor-Setup.exe" "%SETUP%" >nul
if errorlevel 1 goto :fail
del /q "dist\*.wixpdb" >nul 2>nul

echo.
echo ======================================================================
echo  Finished. In %CD%\dist :
echo    FlashMetadataEditor-%VER%-x64.msi
echo    FlashMetadataEditor-%VER%-Setup.exe
echo ======================================================================
start "" "%CD%\dist"
pause
exit /b 0

:fail
echo.
echo BUILD FAILED - copy the messages above and send them to Claude.
pause
exit /b 1
