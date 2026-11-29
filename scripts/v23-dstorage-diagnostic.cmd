@echo off
setlocal
where cl >nul 2>&1
if errorlevel 1 (
    if exist "%ProgramFiles%\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat" call "%ProgramFiles%\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
)
set "DEP=%LOCALAPPDATA%\VIper-v23-public-deps"
if exist "%DEP%\nuget-6.12.1\nuget.exe" set "PATH=%DEP%\nuget-6.12.1;%PATH%"
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0v23-run-suite.ps1" -OutstandingOnly -DirectStorageDiagnostic -DirectStoragePath "%DEP%\DirectStorage-9352da00f987" -RestoreAndBuild
exit /b %ERRORLEVEL%
