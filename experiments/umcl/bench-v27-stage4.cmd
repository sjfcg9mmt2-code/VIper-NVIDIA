@echo off
setlocal
cd /d "%~dp0..\.."
where cargo >nul 2>&1 || (echo Cargo not found & exit /b 1)
where cl >nul 2>&1 || (echo Run from Visual Studio x64 Developer PowerShell or Native Tools Command Prompt & exit /b 1)
if not exist work\umcl-v27 mkdir work\umcl-v27
echo ==== V27 stage 4 correctness tests ====
cargo test --release -p victory-gpu --lib umcl_ -- --nocapture
if errorlevel 1 exit /b 1
echo ==== V27 4G cross-address CPU backing benchmark ====
cargo test --release -p victory-gpu --lib umcl_shadow_cross_address_benchmark -- --ignored --nocapture
if errorlevel 1 exit /b 1
echo ==== V27 4H sparse Windows commitment benchmark ====
cargo test --release -p victory-gpu --lib umcl_sparse_benchmark -- --ignored --nocapture
if errorlevel 1 exit /b 1
echo ==== V27 4I D3D12 allocation benchmark ====
pushd work\umcl-v27
cl /nologo /EHsc /std:c++17 /O2 /W4 /DNOMINMAX /FI d3d12sdklayers.h ..\..\experiments\umcl\hardware_v27.cpp /Fe:hardware-v27-stage4.exe /link d3d12.lib dxgi.lib d3dcompiler.lib
if errorlevel 1 (popd & exit /b 1)
hardware-v27-stage4.exe --compare
set "RESULT=%ERRORLEVEL%"
popd
if not "%RESULT%"=="0" exit /b %RESULT%
echo ==== V27 4J versioned ownership CPU simulation benchmark ====
cargo test --release -p victory-gpu --lib umcl_shadow_ownership_benchmark -- --ignored --nocapture
if errorlevel 1 exit /b 1
echo PASS V27 stage 4 isolated benchmarks. Not gameplay or production backing validation.
exit /b 0
