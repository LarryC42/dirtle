@echo off
rem Builds the release executable and copies it to the project root.
setlocal
cd /d "%~dp0"

cargo build --release
if errorlevel 1 (
    echo Build failed.
    exit /b 1
)

copy /Y "target\release\dirtle.exe" "%~dp0dirtle.exe" >nul
if errorlevel 1 (
    echo Copy failed.
    exit /b 1
)

echo Built %~dp0dirtle.exe
endlocal
