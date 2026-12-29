@echo off
rem The installation waits for this one: the checks go on by themselves.
start "" /min powershell -NoProfile -ExecutionPolicy Bypass -File C:\OEM\windows-client.ps1
