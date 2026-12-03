@echo off
rem Makes the Snapera Live download for itch.io (see packaging\README.md):
rem builds a release copy with DLSS, then puts it together in
rem dist\Snapera Live and zips it as dist\Snapera-Live-<version>-windows-portable.zip.
setlocal
set "ROOT=%~dp0"
set "DLSS_SDK=%ROOT%third_party\DLSS"
if not defined VULKAN_SDK set "VULKAN_SDK=%ROOT%third_party\Vulkan-Headers"
if not defined LIBCLANG_PATH if not exist "%ProgramFiles%\LLVM\bin\libclang.dll" set "LIBCLANG_PATH=%ROOT%third_party\libclang"
rem Its own build folder, so run-dlss.cmd's copy is left alone. Microsoft's
rem Visual C++ runtime is built into the program (crt-static), so players
rem don't have to install it. no-console: players get no terminal window
rem (the log is in %APPDATA%\Snapera Live\logs). (No --target: the flag must reach the build
rem scripts too, or DLSS's picks NVIDIA's library for the other runtime.)
set "CARGO_TARGET_DIR=%ROOT%target\package"
set "RUSTFLAGS=-C target-feature=+crt-static"
cd /d "%ROOT%"
echo Building Snapera Live for release. The first time takes a while (a full build); later ones are quicker.
cargo build --release --features snapera-live/dlss,snapera-live/no-console
if errorlevel 1 goto failed
powershell -NoProfile -ExecutionPolicy Bypass -File "%ROOT%packaging\package.ps1"
if errorlevel 1 goto failed
exit /b 0
:failed
echo.
echo Packaging stopped: see the message above.
exit /b 1
