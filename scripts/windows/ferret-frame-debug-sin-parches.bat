@echo off
rem Igual que ferret-frame-debug.bat pero con todas las correcciones del marco desactivadas.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0ferret-frame-probe.ps1" -NoFix
pause
