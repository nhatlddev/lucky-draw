@echo off
chcp 65001 >nul
setlocal EnableExtensions
pushd "%~dp0"

set "SERVICE_NAME=LuckyDrawServer"
set "FW_RULE=Lucky Draw Server"

REM Require Administrator privileges
net session >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Please run this script as Administrator ^(Run as administrator^).
    pause
    popd
    exit /b 1
)

if not exist "ld-api.exe" (
    echo [ERROR] ld-api.exe not found in %CD%.
    echo Run build-release.bat first, then copy dist\lucky-draw-win\ to the server.
    pause
    popd
    exit /b 1
)

if not exist "data" mkdir "data"

REM Read port from .env if present
set "LD_BIND=0.0.0.0:8899"
if exist ".env" (
    for /f "usebackq eol=# tokens=1,* delims==" %%A in (".env") do (
        if /I "%%~A"=="LD_BIND" set "LD_BIND=%%~B"
    )
)
set "LD_BIND=%LD_BIND: =%"

set "APP_PORT=8899"
for /f "tokens=2 delims=:" %%P in ("%LD_BIND%") do (
    if not "%%P"=="" set "APP_PORT=%%P"
)

echo [1/3] Opening TCP port %APP_PORT% in Windows Firewall...
netsh advfirewall firewall delete rule name="%FW_RULE%" >nul 2>&1
netsh advfirewall firewall add rule name="%FW_RULE%" dir=in action=allow protocol=TCP localport=%APP_PORT% >nul
if errorlevel 1 (
    echo [WARN] Failed to create firewall rule automatically. Open TCP %APP_PORT% manually.
)

echo [2/3] Registering background startup service ^(%SERVICE_NAME%^)...
where nssm >nul 2>&1
if not errorlevel 1 (
    echo   NSSM detected - installing Windows Service...
    nssm stop %SERVICE_NAME% >nul 2>&1
    nssm remove %SERVICE_NAME% confirm >nul 2>&1
    nssm install %SERVICE_NAME% "%CD%\ld-api.exe"
    if errorlevel 1 (
        echo [ERROR] Failed to install service via NSSM.
        pause
        popd
        exit /b 1
    )
    nssm set %SERVICE_NAME% AppDirectory "%CD%"
    nssm set %SERVICE_NAME% DisplayName "Lucky Draw Server"
    nssm set %SERVICE_NAME% Start SERVICE_AUTO_START
    nssm set %SERVICE_NAME% AppStdout "%CD%\data\service.log"
    nssm set %SERVICE_NAME% AppStderr "%CD%\data\service-error.log"
    if exist ".env" (
        for /f "usebackq eol=# tokens=1,* delims==" %%A in (".env") do (
            if not "%%~A"=="" nssm set %SERVICE_NAME% AppEnvironmentExtra +%%~A=%%~B >nul
        )
    ) else (
        nssm set %SERVICE_NAME% AppEnvironmentExtra "LD_BIND=%LD_BIND%" >nul
    )
    nssm start %SERVICE_NAME%
) else (
    echo   NSSM not found - creating Windows Scheduled Task ^(SYSTEM, on startup^)...
    schtasks /end /tn "%SERVICE_NAME%" >nul 2>&1
    schtasks /delete /tn "%SERVICE_NAME%" /f >nul 2>&1
    powershell -NoProfile -Command "$action = New-ScheduledTaskAction -Execute '%CD%\start.bat' -Argument '--service' -WorkingDirectory '%CD%'; $trigger = New-ScheduledTaskTrigger -AtStartup; $principal = New-ScheduledTaskPrincipal -UserId 'SYSTEM' -LogonType ServiceAccount -RunLevel Highest; $settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1); Register-ScheduledTask -TaskName '%SERVICE_NAME%' -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null"
    if errorlevel 1 (
        echo [ERROR] Failed to create Scheduled Task %SERVICE_NAME%.
        pause
        popd
        exit /b 1
    )
    schtasks /run /tn "%SERVICE_NAME%"
)

echo [3/3] Probing health endpoint http://127.0.0.1:%APP_PORT%/health ...
powershell -NoProfile -Command "$ok=$false; for($i=0;$i -lt 20;$i++){ try { $r=Invoke-WebRequest -UseBasicParsing -Uri 'http://127.0.0.1:%APP_PORT%/health' -TimeoutSec 2; if($r.StatusCode -eq 200){ $ok=$true; break } } catch { Start-Sleep -Milliseconds 500 } }; if($ok){ Write-Host '[OK] Server is up and healthy.' -ForegroundColor Green } else { Write-Host '[WARN] /health did not respond yet - check data\service-error.log or port %APP_PORT%.' -ForegroundColor Yellow }"

echo.
echo Open in browser: http://127.0.0.1:%APP_PORT%/setup
echo To uninstall, run uninstall-service.bat as Administrator.
pause
popd
exit /b 0
