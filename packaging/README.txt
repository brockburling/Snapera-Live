SNAPERA LIVE
============

Your avatar, live: face and hand tracking from your webcam, for streams,
calls and recordings. https://brockzilla.itch.io/snaperalive

STARTING
--------
Open "Snapera Live.exe". Nothing needs installing: keep this whole folder
together (the program uses the files beside it).

Windows may say "Windows protected your PC" the first time, because the
program is new and not yet signed. Click "More info", then "Run anyway".

NEEDS
-----
- Windows 10 or 11, 64-bit (the Snapera Camera needs Windows 11; on
  Windows 10, capture the output window in OBS instead)
- A webcam. A microphone is optional (for lip sync from your voice).
- Graphics with DirectX 12 or Vulkan. NVIDIA DLSS works on GeForce RTX
  cards; AMD FSR 4 / 3.1 on cards with Vulkan 1.2; FSR 1 on any card.

THE SNAPERA CAMERA
------------------
To use your avatar as a webcam in Discord, Zoom, OBS and so on, click
"Install Snapera Camera" in Snapera Live (Output). Windows asks for
permission once. Before deleting this folder, click "Uninstall" there.

YOUR FILES
----------
- Avatars, props and scenes: Documents\Snapera ("Open folder" in Snapera
  Live opens it). The first time, the starter avatar and desk are put
  there. Updating or removing Snapera Live leaves this folder alone.
- Settings and sign-ins: %APPDATA%\Snapera Live
- If something goes wrong, the log is in %APPDATA%\Snapera Live\logs
  (snapera-live.log). Please send it with your report.

LICENSES
--------
Snapera Live includes software by others; their licenses and notices are
in the "licenses" folder: NVIDIA DLSS, AMD FidelityFX (FSR), Google
MediaPipe tracking models, the Manrope font, and the open-source Rust
libraries Snapera Live is built with.

Avatars and props from Browse keep their makers' licenses: a
".credit.txt" file beside each one says what it is and who made it.
