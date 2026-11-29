@echo off
setlocal
where cl >nul 2>&1 || (echo Use x64 Native Tools Command Prompt for VS 2022.& exit /b 1)
set "ROOT=%~dp0.."
set "OUT=%TEMP%\viper-v23-compute-bench"
if not exist "%OUT%" mkdir "%OUT%"
pushd "%OUT%" || exit /b 1
cl /nologo /std:c++17 /EHsc /O2 "%ROOT%\tools\v23-compute-bench\main.cpp" /Fe:compute-bench.exe /link d3d12.lib dxgi.lib d3dcompiler.lib
if errorlevel 1 (popd& exit /b 1)
compute-bench.exe > "%OUT%\results.txt" 2>&1
set "RC=%ERRORLEVEL%"
type "%OUT%\results.txt"
echo Report: "%OUT%\results.txt"
popd
exit /b %RC%
