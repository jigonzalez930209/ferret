@echo off
rem Informe de solo lectura: accesos, Aplicaciones instaladas y productos MSI de Ferret.
rem Arrastra un .msi encima de este archivo para instalarlo con log completo.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0ferret-install-check.ps1" %1
pause
