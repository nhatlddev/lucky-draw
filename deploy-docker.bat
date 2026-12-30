@echo off
chcp 65001 >nul
setlocal EnableExtensions
pushd "%~dp0"

where docker >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Docker not found. Please install Docker Desktop / Docker Engine first.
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

:menu
cls
echo ================================================================
echo   LUCKY DRAW - DOCKER DEPLOYMENT
echo ================================================================
echo   [1] Deploy with SQLite ^(default, lightweight^)
echo   [2] Deploy with PostgreSQL 16 container
echo   [3] Follow server logs ^(Ctrl+C to exit^)
echo   [4] Stop and remove containers ^(keep data volumes^)
echo   [0] Exit
echo ================================================================
set "CHOICE="
set /p "CHOICE=Select [0-4]: "

if "%CHOICE%"=="1" goto deploy_sqlite
if "%CHOICE%"=="2" goto deploy_postgres
if "%CHOICE%"=="3" goto view_logs
if "%CHOICE%"=="4" goto stop_all
if "%CHOICE%"=="0" goto end
goto menu

:deploy_sqlite
echo.
echo Building and starting Lucky Draw ^(SQLite^)...
docker compose up -d --build
if errorlevel 1 (
    echo [ERROR] Deployment failed.
) else (
    echo.
    echo [OK] Running at: http://127.0.0.1:8899/setup
)
pause
goto menu

:deploy_postgres
echo.
echo Building and starting Lucky Draw with PostgreSQL 16...
set "LD_POSTGRES_URL=postgresql://ld:ld-change-me@postgres:5432/lucky_draw?sslmode=disable"
docker compose --profile postgres up -d --build
if errorlevel 1 (
    echo [ERROR] Deployment failed.
) else (
    echo.
    echo [OK] Running at: http://127.0.0.1:8899/setup
    echo NOTE: Change POSTGRES_PASSWORD in docker-compose.yml for production use.
)
pause
goto menu

:view_logs
echo.
docker compose logs -f ld-api
pause
goto menu

:stop_all
echo.
docker compose --profile postgres down
pause
goto menu

:end
popd
exit /b 0
