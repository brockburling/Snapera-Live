@echo off
rem Builds Snapera Live with NVIDIA DLSS and starts it (see third_party\README.md).
rem Use this instead of "cargo run --release": plain cargo commands build Snapera
rem Live WITHOUT DLSS again and replace the program this one made.
setlocal
set "ROOT=%~dp0"
set "DLSS_SDK=%ROOT%third_party\DLSS"
if not defined VULKAN_SDK set "VULKAN_SDK=%ROOT%third_party\Vulkan-Headers"
if not defined LIBCLANG_PATH if not exist "%ProgramFiles%\LLVM\bin\libclang.dll" set "LIBCLANG_PATH=%ROOT%third_party\libclang"
rem Settings are kept where the installed program keeps them (%APPDATA%\Snapera
rem Live), and avatars, props and scenes in Documents\Snapera, so both match.
cd /d "%ROOT%"
rem Builds go in the "snt" folder here, whatever else is set on this PC.
set "CARGO_TARGET_DIR=%~dp0snt"
rem Builds more than three versions old are taken out of Cargo's build folder
rem first (see packaging\clean-builds.ps1): it grew past 250 GB without this.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0packaging\clean-builds.ps1" -Quiet
cargo run --release --features snapera-live/dlss %*
