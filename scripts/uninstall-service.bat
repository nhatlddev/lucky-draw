@echo off
chcp 65001 >nul
setlocal EnableExtensions
pushd "%~dp0"

set "SERVICE_NAME=LuckyDrawServer"
set "FW_RULE=Lucky Draw Server"

net session >nul 2>&1
if errorlevel 1 (
    echo [ERROR] Please run this script as Administrator ^(Run as administrator^).
    pause
    popd
    exit /b 1
)

echo Removing %SERVICE_NAME%...

where nssm >nul 2>&1
if not errorlevel 1 (
    nssm stop %SERVICE_NAME% >nul 2>&1
    nssm remove %SERVICE_NAME% confirm >nul 2>&1
)

schtasks /end /tn "%SERVICE_NAME%" >nul 2>&1
schtasks /delete /tn "%SERVICE_NAME%" /f >nul 2>&1

taskkill /IM ld-api.exe /F >nul 2>&1

echo Removing Windows Firewall rule "%FW_RULE%"...
netsh advfirewall firewall delete rule name="%FW_RULE%" >nul 2>&1

echo [OK] Service and firewall rule removed. The data\ folder was kept intact.
pause
popd
exit /b 0
