@echo off
setlocal
title ThumbForge 0.6
cd /d "%~dp0"
powershell.exe -NoProfile -STA -File "%~dp0Manager.ps1" %*
if errorlevel 1 pause
