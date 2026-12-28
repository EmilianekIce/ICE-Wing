@echo off
setlocal
cd /d "%~dp0.."
python web\serve.py --open
if errorlevel 1 pause
