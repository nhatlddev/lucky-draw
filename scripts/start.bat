@echo off
chcp 65001 >nul
setlocal EnableExtensions
pushd "%~dp0"

set "IS_SERVICE=0"
if /I "%~1"=="--service" set "IS_SERVICE=1"

REM Load environment variables from .env if present (skip blank and # comment lines)
if exist ".env" (
    for /f "usebackq eol=# tokens=1,* delims==" %%A in (".env") do (
        if not "%%~A"=="" set "%%~A=%%~B"
    )
)

if not defined LD_BIND set "LD_BIND=0.0.0.0:8899"
set "LD_BIND=%LD_BIND: =%"

REM Extract port from LD_BIND (substring after :)
set "APP_PORT=8899"
for /f "tokens=2 delims=:" %%P in ("%LD_BIND%") do (
    if not "%%P"=="" set "APP_PORT=%%P"
)

REM Locate ld-api.exe: prefer current directory, then target\release, then target\debug
set "APP_EXE="
if exist "ld-api.exe" (
    set "APP_EXE=%CD%\ld-api.exe"
) else if exist "..\target\release\ld-api.exe" (
    set "APP_EXE=%CD%\..\target\release\ld-api.exe"
) else if exist "..\target\debug\ld-api.exe" (
    set "APP_EXE=%CD%\..\target\debug\ld-api.exe"
)

if not defined APP_EXE (
    echo [ERROR] ld-api.exe not found!
    echo Run build-release.bat first or place ld-api.exe next to start.bat.
    if "%IS_SERVICE%"=="0" pause
    popd
    exit /b 1
)

if not exist "data" mkdir "data"

echo ================================================================
echo   LUCKY DRAW SERVER
echo ================================================================
echo   Executable : %APP_EXE%
echo   LD_BIND    : %LD_BIND%
echo   Local URL  : http://127.0.0.1:%APP_PORT%
powershell -NoProfile -Command "try { Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.IPAddress -notlike '127.*' -and $_.IPAddress -notlike '169.254.*' } | ForEach-Object { Write-Host ('  LAN URL    : http://' + $_.IPAddress + ':%APP_PORT%') } } catch {}" 2>nul
echo   Press Ctrl+C to stop the server.
echo ================================================================
echo.

if "%IS_SERVICE%"=="1" (
    "%APP_EXE%" >> "data\service.log" 2>> "data\service-error.log"
    set "EXIT_CODE=%ERRORLEVEL%"
) else (
    "%APP_EXE%"
    set "EXIT_CODE=%ERRORLEVEL%"
    echo.
    echo Server exited ^(code: %EXIT_CODE%^).
    pause
)

popd
exit /b %EXIT_CODE%
