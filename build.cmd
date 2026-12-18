@echo off
rem Builds the release executable and copies it to the project root.
setlocal
cd /d "%~dp0"

cargo build --release
if errorlevel 1 (
    echo Build failed.
    exit /b 1
)

rem A running dirtle.exe cannot be overwritten, but it can be renamed.
rem Move it aside so the new build always lands. Copies moved aside by
rem earlier builds are removed once the windows using them have closed.
del /F /Q "dirtle.old*.exe" >nul 2>&1
if exist "dirtle.exe" (
    del /F /Q "dirtle.exe" >nul 2>&1
)
if exist "dirtle.exe" (
    move /Y "dirtle.exe" "dirtle.old-%RANDOM%.exe" >nul
    if errorlevel 1 (
        echo Could not replace dirtle.exe.
        exit /b 1
    )
)

copy /Y "target\release\dirtle.exe" "dirtle.exe" >nul
if errorlevel 1 (
    echo Copy failed.
    exit /b 1
)

if exist "dirtle.old*.exe" (
    echo Built %~dp0dirtle.exe. A running Dirtle is still an old build; restart it.
) else (
    echo Built %~dp0dirtle.exe
)
endlocal
