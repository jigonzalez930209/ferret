@echo off
rem Prueba automatica: abre Ferret, mide el desfase y crea un ZIP con capturas y logs.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0ferret-frame-probe.ps1"
pause
