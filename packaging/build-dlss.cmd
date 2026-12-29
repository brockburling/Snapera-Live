@echo off
rem Builds Snapera Live with NVIDIA DLSS (see third_party\README.md).
rem It points the build at NVIDIA's SDK and the Vulkan headers in third_party,
rem then runs the usual release build with DLSS switched on.
setlocal
for %%I in ("%~dp0..") do set "ROOT=%%~fI\"
set "DLSS_SDK=%ROOT%third_party\DLSS"
rem A full Vulkan SDK or an installed LLVM on this PC is used if there is one.
if not defined VULKAN_SDK set "VULKAN_SDK=%ROOT%third_party\Vulkan-Headers"
if not defined LIBCLANG_PATH if not exist "%ProgramFiles%\LLVM\bin\libclang.dll" set "LIBCLANG_PATH=%ROOT%third_party\libclang"
cd /d "%ROOT%"
rem Builds go in the "snt" folder beside this one, whatever else is set on this PC.
set "CARGO_TARGET_DIR=%ROOT%snt"
cargo build --release --features snapera-live/dlss %*
