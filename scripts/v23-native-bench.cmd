@echo off
setlocal
where cl >nul 2>&1 || (echo Run from x64 Native Tools Command Prompt for VS 2022 with a recent Windows SDK.& exit /b 1)
set "ROOT=%~dp0.."
set "OUT=%TEMP%\viper-v23-native-bench"
if not exist "%OUT%" mkdir "%OUT%"
pushd "%OUT%" || exit /b 1
cl /nologo /std:c++17 /EHsc /O2 "%ROOT%\tools\v23-native-bench\main.cpp" /Fe:native-bench.exe /link d3d12.lib dxgi.lib
if errorlevel 1 (popd& exit /b 1)
native-bench.exe %* > "%OUT%\results.txt" 2>&1
set "RC=%ERRORLEVEL%"
type "%OUT%\results.txt"
echo Report: "%OUT%\results.txt"
popd
exit /b %RC%
