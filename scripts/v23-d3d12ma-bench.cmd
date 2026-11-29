@echo off
setlocal
where cl >nul 2>&1 || (echo Use x64 Native Tools Command Prompt for VS 2022.& exit /b 1)
where git >nul 2>&1 || exit /b 1
set "ROOT=%~dp0.."
set "PIN=600949266be004553f74c9ef809384380a9d44cf"
if "%~1"=="" (echo Usage: %~nx0 path-to-clean-pinned-D3D12MA-checkout& exit /b 1)
set "DEP=%~f1"
if not exist "%DEP%\include\D3D12MemAlloc.h" exit /b 1
if not exist "%DEP%\src\D3D12MemAlloc.cpp" exit /b 1
if not exist "%DEP%\LICENSE.txt" exit /b 1
set "ACTUAL="
for /f "delims=" %%G in ('git -C "%DEP%" rev-parse HEAD') do set "ACTUAL=%%G"
if /i not "%ACTUAL%"=="%PIN%" (echo Dependency commit mismatch.& exit /b 1)
git -C "%DEP%" diff --quiet HEAD -- || (echo Dependency tracked files modified.& exit /b 1)
set "OUT=%TEMP%\viper-v23-d3d12ma-bench"
if not exist "%OUT%" mkdir "%OUT%"
pushd "%OUT%" || exit /b 1
copy /y "%DEP%\LICENSE.txt" D3D12MA-LICENSE.txt >nul || (popd& exit /b 1)
cl /nologo /std:c++17 /EHsc /O2 /DV23_D3D12MA /I"%DEP%\include" "%ROOT%\tools\v23-native-bench\main.cpp" "%DEP%\src\D3D12MemAlloc.cpp" /Fe:allocator-bench.exe /link d3d12.lib dxgi.lib
if errorlevel 1 (popd& exit /b 1)
allocator-bench.exe --allocation > "%OUT%\results.txt" 2>&1
set "RC=%ERRORLEVEL%"
type "%OUT%\results.txt"
echo Report: "%OUT%\results.txt"
popd
exit /b %RC%
