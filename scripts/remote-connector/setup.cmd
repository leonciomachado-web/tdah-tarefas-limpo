@echo off
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0connector.ps1" setup
pause
