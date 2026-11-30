@echo off
setlocal
cd /d "%~dp0"
if not defined VSCMD_VER call "C:\Program Files\Microsoft Visual Studio\2022\Community\VC\Auxiliary\Build\vcvars64.bat"
where cl >nul 2>&1 || (echo MSVC not found & exit /b 1)
cl /nologo /EHsc /std:c++17 /O2 /W4 /FI d3d12sdklayers.h /DUMCL_GPU_UPLOAD hardware_v03.cpp /Fe:umcl-v03.exe /link d3d12.lib dxgi.lib
if errorlevel 1 (
 echo Retrying without optional recent SDK GPU upload feature...
 cl /nologo /EHsc /std:c++17 /O2 /W4 /FI d3d12sdklayers.h hardware_v03.cpp /Fe:umcl-v03.exe /link d3d12.lib dxgi.lib
 if errorlevel 1 exit /b 1
)
umcl-v03.exe %*
exit /b %errorlevel%
