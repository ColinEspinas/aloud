@echo off
rem Builds the program that makes the voices of a graphics card, qwentts.cpp,
rem into dist\natural, with the libraries it needs. For Vulkan: it runs on the
rem cards of every maker, and is fifty times smaller than for CUDA, as fast.
rem
rem Needs git, Visual Studio 2022 or later with C++ and CMake, and the Vulkan SDK,
rem whose folder is in VULKAN_SDK (scripts\vulkan-windows.ps1 brings it). The
rem folder to build in is to have a short path: the compiler stops at 250
rem characters, and a hundred and fifty are used below it.
rem
rem   scripts\build-natural.cmd [<folder to build in>]
setlocal
set VERSION=f7e9ad57e01b2fb6a3f55785d683e09a19cc0153
set ROOT=%~dp0..
set WORK=%~1
if "%WORK%"=="" set WORK=%ROOT%\target\natural
if "%VULKAN_SDK%"=="" echo VULKAN_SDK isn't set & exit /b 1
for /f "usebackq delims=" %%i in (`"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe" -latest -property installationPath`) do set VS=%%i
call "%VS%\VC\Auxiliary\Build\vcvars64.bat" >nul || exit /b 1
set EXTENSIONS=%VS%\Common7\IDE\CommonExtensions\Microsoft\CMake
set PATH=%EXTENSIONS%\CMake\bin;%EXTENSIONS%\Ninja;%PATH%
if not exist "%WORK%\source" git clone https://github.com/ServeurpersoCom/qwentts.cpp "%WORK%\source" || exit /b 1
git -C "%WORK%\source" checkout --quiet %VERSION% || exit /b 1
git -C "%WORK%\source" submodule update --init --recursive || exit /b 1
rem Not for the processor it is built on alone.
cmake -G Ninja -S "%WORK%\source" -B "%WORK%\build" -DCMAKE_BUILD_TYPE=Release -DGGML_VULKAN=ON -DGGML_NATIVE=OFF -DGGML_AVX2=ON -DQWEN_SHARED=ON -DGGML_CCACHE=OFF -DCMAKE_PREFIX_PATH="%VULKAN_SDK%" || exit /b 1
cmake --build "%WORK%\build" --target tts-server || exit /b 1
set TO=%ROOT%\dist\natural
if not exist "%TO%" mkdir "%TO%"
for %%f in (tts-server.exe ggml.dll ggml-base.dll ggml-cpu.dll ggml-vulkan.dll) do copy /y "%WORK%\build\%%f" "%TO%" >nul || exit /b 1
rem Its folders have the number of the compiler in their names.
for /d %%d in ("%VCToolsRedistDir%x64\Microsoft.VC*.CRT") do set CRT=%%d
for /d %%d in ("%VCToolsRedistDir%x64\Microsoft.VC*.OpenMP") do set OPENMP=%%d
for %%f in (msvcp140 vcruntime140 vcruntime140_1) do copy /y "%CRT%\%%f.dll" "%TO%" >nul || exit /b 1
copy /y "%OPENMP%\vcomp140.dll" "%TO%" >nul || exit /b 1
rem It says how it is used when it is started with nothing.
"%TO%\tts-server.exe" 2>&1 | findstr /b "Usage:" >nul || (echo it doesn't start & exit /b 1)
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0natural-licenses.ps1" -Source "%WORK%\source" -To "%TO%\LICENSES.txt" || exit /b 1
echo built %TO%
