@echo off
setlocal
where cl >nul 2>&1
if errorlevel 1 (
    if exist "%ProgramFiles%\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat" call "%ProgramFiles%\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
)
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0v23-full-suite.ps1" %*
exit /b %ERRORLEVEL%
