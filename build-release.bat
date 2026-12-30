@echo off
chcp 65001 >nul
setlocal EnableExtensions
pushd "%~dp0"

where npm >nul 2>&1
if errorlevel 1 (
    echo [ERROR] npm ^(Node.js^) not found. Please install Node.js 20+ before building.
    pause
    popd
    exit /b 1
)

where cargo >nul 2>&1
if errorlevel 1 (
    echo [ERROR] cargo ^(Rust^) not found. Please install Rustup before building.
    pause
    popd
    exit /b 1
)

echo [1/3] Building React frontend ^(web\^)...
pushd web
if not exist "node_modules" (
    call npm ci
    if errorlevel 1 (
        echo [ERROR] npm ci failed.
        popd
        pause
        popd
        exit /b 1
    )
)
call npm run build
if errorlevel 1 (
    echo [ERROR] npm run build failed.
    popd
    pause
    popd
    exit /b 1
)
popd

echo [2/3] Building Rust release binary ^(ld-api.exe^)...
cargo build --release --bin ld-api
if errorlevel 1 (
    echo [ERROR] cargo build --release --bin ld-api failed.
    pause
    popd
    exit /b 1
)

echo [3/3] Packaging portable deployment bundle into dist\lucky-draw-win\...
set "DIST_DIR=dist\lucky-draw-win"
if exist "%DIST_DIR%" rmdir /s /q "%DIST_DIR%"
mkdir "%DIST_DIR%"
mkdir "%DIST_DIR%\data"

copy /y "target\release\ld-api.exe" "%DIST_DIR%\ld-api.exe" >nul
copy /y "scripts\start.bat" "%DIST_DIR%\start.bat" >nul
copy /y "scripts\install-service.bat" "%DIST_DIR%\install-service.bat" >nul
copy /y "scripts\uninstall-service.bat" "%DIST_DIR%\uninstall-service.bat" >nul
copy /y "scripts\update-server.bat" "%DIST_DIR%\update-server.bat" >nul
copy /y "scripts\web.config.example" "%DIST_DIR%\web.config.example" >nul
copy /y ".env.example" "%DIST_DIR%\.env.example" >nul
copy /y "README.md" "%DIST_DIR%\README.md" >nul

echo.
echo ================================================================
echo   [DONE] Portable package created at: %CD%\%DIST_DIR%
echo.
echo   Windows Server deployment steps:
echo     1. Copy the entire dist\lucky-draw-win\ folder to the server
echo     2. ^(Optional^) Rename .env.example to .env to configure port / DB
echo     3. Run start.bat to test in console
echo        or right-click install-service.bat ^> Run as administrator
echo        to open the firewall and install as a startup service.
echo ================================================================
echo.
pause
popd
exit /b 0
