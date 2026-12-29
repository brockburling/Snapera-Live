# third_party

What building Snapera Live **with DLSS** needs. Nothing here is used by the
ordinary build (`cargo build --release`), and none of it is kept in git.

    .\run-dlss.cmd        (build, then start Snapera Live)
    .\packaging\build-dlss.cmd      (build only)

(in the Snapera folder; they set the three variables below and run
`cargo run` or `cargo build` with `--release --features snapera-live/dlss`).

Plain `cargo run --release` or `cargo build --release` builds Snapera Live
**without** DLSS again and replaces the program, so start the DLSS copy with
`.\run-dlss.cmd`, or by opening `snapera-live.exe` itself.

| Folder | What | From |
| --- | --- | --- |
| `DLSS/` | NVIDIA's DLSS SDK 310.4.0: its headers, the library the build links (`lib/Windows_x86_64/x64/nvsdk_ngx_d.lib`), `nvngx_dlss.dll`, and its license. | github.com/NVIDIA/DLSS, tag v310.4.0 |
| `Vulkan-Headers/Include/` | The Vulkan headers NVIDIA's headers refer to. | github.com/KhronosGroup/Vulkan-Headers, tag v1.4.321 |
| `libclang/` | A spare `libclang.dll` 18.1.1 (see below). | the `libclang` package on PyPI |

`.\packaging\build-dlss.cmd` points the build at these: `DLSS_SDK` at `DLSS`, and, unless
this PC already has them, `VULKAN_SDK` at `Vulkan-Headers` (a full Vulkan SDK
is used instead if installed) and `LIBCLANG_PATH` at `libclang` (an installed
LLVM in Program Files is used instead; building Snapera Create needs one
anyway).

The build copies `nvngx_dlss.dll` beside `snapera-live.exe`; DLSS doesn't
start without it there.

## Giving Snapera Live to others

NVIDIA's terms (`DLSS/LICENSE.txt`) apply to anything that ships with DLSS:

- send `nvngx_dlss.dll` along, beside `snapera-live.exe`, unchanged (if it
  isn't there, Snapera offers to download it from NVIDIA's repository);
- include the copyright and license texts from section 9.5 of
  `DLSS/doc/DLSS_Programming_Guide_Release.pdf`;
- the SDK itself (this folder) must not be passed on.

## If the build stops

- "Unable to find libclang": install LLVM (`winget install LLVM.LLVM`) and
  run `.\packaging\build-dlss.cmd` again.
- "DLSS_SDK environment variable not set": the build was started with plain
  `cargo build --features ...` instead of `.\packaging\build-dlss.cmd`.
