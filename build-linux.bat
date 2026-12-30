@echo off
chcp 65001 >nul
setlocal EnableExtensions
pushd "%~dp0"

where docker >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Docker not found. Please install Docker Desktop first.
    pause
    popd
    exit /b 1
)

docker info >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Docker daemon is not running. Start Docker Desktop and try again.
    pause
    popd
    exit /b 1
)

echo [1/3] Building Linux amd64 Docker image ^(lucky-draw:latest^)...
docker build --platform linux/amd64 -t lucky-draw:latest .
if errorlevel 1 (
    echo [ERROR] Docker build failed.
    pause
    popd
    exit /b 1
)

echo [2/3] Extracting standalone Linux binary bundle to dist\lucky-draw-linux\...
set "LINUX_DIR=dist\lucky-draw-linux"
if exist "%LINUX_DIR%" rmdir /s /q "%LINUX_DIR%"
mkdir "%LINUX_DIR%"

docker rm -f ld-extract >nul 2>&1
docker create --name ld-extract lucky-draw:latest >nul
if errorlevel 1 (
    echo [ERROR] Failed to create temporary container for binary extraction.
    pause
    popd
    exit /b 1
)
docker cp ld-extract:/usr/local/bin/ld-api "%LINUX_DIR%\ld-api"
set "COPY_ERR=%ERRORLEVEL%"
docker rm -f ld-extract >nul 2>&1
if not "%COPY_ERR%"=="0" (
    echo [ERROR] Failed to extract /usr/local/bin/ld-api from container.
    pause
    popd
    exit /b 1
)

copy /y "scripts\linux\start.sh" "%LINUX_DIR%\start.sh" >nul
copy /y "scripts\linux\install-service.sh" "%LINUX_DIR%\install-service.sh" >nul
copy /y "scripts\linux\uninstall-service.sh" "%LINUX_DIR%\uninstall-service.sh" >nul
copy /y ".env.example" "%LINUX_DIR%\.env.example" >nul
copy /y "README.md" "%LINUX_DIR%\README.md" >nul

echo [3/3] Saving Docker image archive to dist\lucky-draw-docker\...
set "DOCKER_DIR=dist\lucky-draw-docker"
if exist "%DOCKER_DIR%" rmdir /s /q "%DOCKER_DIR%"
mkdir "%DOCKER_DIR%"

docker save lucky-draw:latest -o "%DOCKER_DIR%\lucky-draw-image.tar"
if errorlevel 1 (
    echo [ERROR] docker save failed.
    pause
    popd
    exit /b 1
)

copy /y "scripts\linux\load-and-run.sh" "%DOCKER_DIR%\load-and-run.sh" >nul
copy /y ".env.example" "%DOCKER_DIR%\.env.example" >nul

echo.
echo ================================================================
echo   [DONE] Linux deployment bundles created:
echo.
echo   1. Binary bundle (no Docker needed on Linux server):
echo      %CD%\%LINUX_DIR%
echo      Copy folder to server, then run:
echo        chmod +x *.sh ld-api
echo        ./start.sh                 (run in foreground)
echo        sudo ./install-service.sh  (install systemd service)
echo.
echo   2. Docker image bundle (for Linux servers with Docker):
echo      %CD%\%DOCKER_DIR%
echo      Copy folder to server, then run:
echo        chmod +x load-and-run.sh
echo        ./load-and-run.sh
echo ================================================================
echo.
pause
popd
exit /b 0
