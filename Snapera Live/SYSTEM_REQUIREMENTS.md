# Snapera Live system requirements

These are the targets Snapera Live is built and tested against. The
installer checks them and **warns** (it never blocks) when a PC falls short.
Snapera Create has its own (`../Snapera Create/SYSTEM_REQUIREMENTS.md`).

| | Minimum |
|---|---|
| Windows | Windows 10 64-bit to run Snapera Live; **Windows 11** for the Snapera Camera (the virtual camera is a Windows 11 feature; on Windows 10, capture the output window in OBS instead) |
| Processor | 4 cores, from about 2017 on: Intel Core 8th gen, AMD Ryzen 1000 series, or newer |
| Memory | 8 GB RAM |
| Graphics | Any DirectX 12 or Vulkan graphics from the same years, integrated included (Intel UHD 620, AMD Radeon Vega 8, or better) |
| Webcam | Any webcam Windows can use |
| Microphone | Optional, for voice lip sync: any microphone Windows can use |
| Disk | About 300 MB |

Nothing else needs installing by hand: the installer includes Microsoft's
Visual C++ runtime (as most Windows apps do) and registers the Snapera Camera.
Snapera Live has no AI in it, so there's nothing to download after
installing and nothing running in the background while you game or stream.

On integrated or older graphics, Output → Performance → Render size renders
the avatar smaller and upscales it (FSR 1), which is lighter on the graphics
card. It works on any graphics card Snapera runs on. The other upscaler there, FSR 4 / 3.1, uses AMD's FSR
SDK: it needs a graphics card and driver with Vulkan 1.2, and AMD's two DLLs
in `assets\fsr` (to be included by the installer). FSR 4 itself runs on
Radeon RX 6000 series cards and newer and some Ryzen graphics; other cards
get FSR 3.1.

The third, DLSS, is NVIDIA's: it needs a GeForce RTX card with a current
driver and the Vulkan renderer, a build of Snapera Live made with DLSS, and
NVIDIA's `nvngx_dlss.dll` beside `snapera-live.exe` (to be included by the
installer, with NVIDIA's license text).

## Installer (to build)

- Installs Snapera Live (with the Snapera Camera); Snapera Create is a
  separate choice.
- Checks, each with a plain warning if not met: Windows version (Windows 11
  for the Snapera Camera), processor cores, RAM, graphics (DirectX 12 /
  Vulkan).

## Building Snapera Live (developers only)

Users never need these; they're only for compiling from source on Windows:

- Rust (MSVC toolchain) and Visual Studio's C++ build tools (with the
  Windows SDK, whose rc.exe puts the app icon into snapera-live.exe)

Then, in the project folder: `cargo run` (Snapera Live). Building Snapera
Create needs more tools; see its SYSTEM_REQUIREMENTS.md.
