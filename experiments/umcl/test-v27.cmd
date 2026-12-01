@echo off
setlocal
cd /d "%~dp0..\.."
where rustc >nul 2>&1 || (echo Rust compiler not found & exit /b 1)
where cl >nul 2>&1 || (echo Run this from an x64 Native Tools Command Prompt for VS 2022. & exit /b 1)
if not exist work\umcl-v27 mkdir work\umcl-v27
rustc --edition=2024 --test crates\victory-gpu\src\umcl_v27.rs -O -o work\umcl-v27\ledger-tests.exe
if errorlevel 1 exit /b 1
work\umcl-v27\ledger-tests.exe --nocapture
if errorlevel 1 exit /b 1
pushd work\umcl-v27
set "FLAGS="
if /i "%~1"=="--gpu-upload" set "FLAGS=/DUMCL_GPU_UPLOAD"
cl /nologo /EHsc /std:c++17 /O2 /W4 /DNOMINMAX /FI d3d12sdklayers.h %FLAGS% ..\..\experiments\umcl\hardware_v27.cpp /Fe:hardware-v27.exe /link d3d12.lib dxgi.lib d3dcompiler.lib
if errorlevel 1 (popd & exit /b 1)
hardware-v27.exe
set "RESULT=%ERRORLEVEL%"
popd
exit /b %RESULT%
