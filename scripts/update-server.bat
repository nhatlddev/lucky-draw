@echo off
chcp 65001 >nul
setlocal EnableExtensions
pushd "%~dp0"

set "SERVICE_NAME=LuckyDrawServer"
set "TARGET_EXE=%CD%\ld-api.exe"
set "BACKUP_EXE=%CD%\ld-api.exe.bak"
set "NEW_EXE=%~1"
if not defined NEW_EXE set "NEW_EXE=%CD%\ld-api.new.exe"

net session >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Please run this script as Administrator ^(Run as administrator^).
    pause
    popd
    exit /b 1
)

if not exist "%NEW_EXE%" (
    echo [ERROR] New binary not found: %NEW_EXE%
    echo Place the new binary next to this script as "ld-api.new.exe", or pass its path:
    echo   update-server.bat C:\path\to\ld-api.exe
    pause
    popd
    exit /b 1
)

REM Read port from .env if present
set "LD_BIND=0.0.0.0:8899"
if exist ".env" (
    for /f "usebackq eol=# tokens=1,* delims==" %%A in (".env") do (
        if /I "%%~A"=="LD_BIND" set "LD_BIND=%%~B"
    )
)

set "APP_PORT=8899"
for /f "tokens=2 delims=:" %%P in ("%LD_BIND%") do (
    if not "%%P"=="" set "APP_PORT=%%P"
)

REM Detect whether LuckyDrawServer is installed as a Windows Service or Scheduled Task
set "RUN_MODE=none"
sc query "%SERVICE_NAME%" >nul 2>&1
if not errorlevel 1 (
    set "RUN_MODE=service"
) else (
    schtasks /query /tn "%SERVICE_NAME%" >nul 2>&1
    if not errorlevel 1 set "RUN_MODE=task"
)

echo [1/4] Stopping %SERVICE_NAME% ^(mode: %RUN_MODE%^)...
if "%RUN_MODE%"=="service" (
    net stop "%SERVICE_NAME%" >nul 2>&1
) else if "%RUN_MODE%"=="task" (
    schtasks /end /tn "%SERVICE_NAME%" >nul 2>&1
)
taskkill /IM ld-api.exe /F >nul 2>&1
timeout /t 1 /nobreak >nul

echo [2/4] Backing up current binary and installing new binary ^(data\ untouched^)...
if exist "%TARGET_EXE%" (
    copy /y "%TARGET_EXE%" "%BACKUP_EXE%" >nul
    if errorlevel 1 (
        echo [ERROR] Failed to create backup %BACKUP_EXE%.
        goto start_and_fail
    )
)

copy /y "%NEW_EXE%" "%TARGET_EXE%" >nul
if errorlevel 1 (
    echo [ERROR] Failed to copy new binary to %TARGET_EXE%.
    goto rollback
)

echo [3/4] Starting %SERVICE_NAME%...
call :start_app

echo [4/4] Probing http://127.0.0.1:%APP_PORT%/health ...
call :check_health
if errorlevel 1 (
    echo [ERROR] New binary failed health check. Rolling back...
    goto rollback
)

if /I "%NEW_EXE%"=="%CD%\ld-api.new.exe" (
    del /q "%NEW_EXE%" >nul 2>&1
)

echo.
echo [OK] Update completed and server is healthy at http://127.0.0.1:%APP_PORT%
echo      Previous binary saved at: %BACKUP_EXE%
pause
popd
exit /b 0

:rollback
if not exist "%BACKUP_EXE%" (
    echo [ERROR] No backup found to roll back.
    goto start_and_fail
)
if "%RUN_MODE%"=="service" (
    net stop "%SERVICE_NAME%" >nul 2>&1
) else if "%RUN_MODE%"=="task" (
    schtasks /end /tn "%SERVICE_NAME%" >nul 2>&1
)
taskkill /IM ld-api.exe /F >nul 2>&1
timeout /t 1 /nobreak >nul
copy /y "%BACKUP_EXE%" "%TARGET_EXE%" >nul
call :start_app
call :check_health
if errorlevel 1 (
    echo [ERROR] Rollback restarted, but /health is still not responding.
) else (
    echo [WARN] Rolled back to previous binary successfully.
)
pause
popd
exit /b 1

:start_and_fail
call :start_app
pause
popd
exit /b 1

:start_app
if "%RUN_MODE%"=="service" (
    net start "%SERVICE_NAME%" >nul 2>&1
) else if "%RUN_MODE%"=="task" (
    schtasks /run /tn "%SERVICE_NAME%" >nul 2>&1
) else (
    echo [WARN] Service/Task %SERVICE_NAME% not found; start ld-api.exe manually via start.bat.
)
exit /b 0

:check_health
powershell -NoProfile -Command "$ok=$false; for($i=0;$i -lt 20;$i++){ try { $r=Invoke-WebRequest -UseBasicParsing -Uri 'http://127.0.0.1:%APP_PORT%/health' -TimeoutSec 2; if($r.StatusCode -eq 200){ $ok=$true; break } } catch { Start-Sleep -Milliseconds 500 } }; if($ok){ exit 0 } else { exit 1 }"
exit /b %ERRORLEVEL%
