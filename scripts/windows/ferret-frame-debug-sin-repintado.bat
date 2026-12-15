@echo off
rem Igual que ferret-frame-debug.bat pero sin repintar tras mover o maximizar.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0ferret-frame-probe.ps1" -NoRepaint
pause
