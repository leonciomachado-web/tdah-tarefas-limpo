@echo off
rem Stops the connector and the tunnel, and revokes every login that Claude holds.
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0connector.ps1" emergency
pause
