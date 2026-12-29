# Packaging Snapera Live for itch.io

    .\package.cmd        (in the Snapera folder)

It builds a release copy with DLSS in its own build folder
(`target\package`, with Microsoft's Visual C++ runtime built in so players
install nothing), then makes:

- `dist\Snapera-Live-<version>-windows-portable.zip`: the no-install version;
- `dist\Snapera-Live-<version>-setup.exe` and `...-windows-setup.zip`: the
  installer (see below).

The program folder itself is put together in `target\package\stage` and
taken away again: only the files to upload are left in `dist`.

The first run is a full build (slow); later ones only rebuild what changed.

## The installer

With Inno Setup 6 on this PC (`winget install JRSoftware.InnoSetup`),
`package.cmd` also makes `dist\Snapera-Live-<version>-setup.exe` from
`installer.iss`, and `dist\Snapera-Live-<version>-windows-setup.zip` with
it inside (what to upload for people who want an installer).

- Installs to `Program Files\Snapera\Snapera Live`, with a Snapera group
  in the Start menu (other Snapera apps go beside it).
- A newer setup installs over the older version (the script's `AppId`
  must never change).
- Offers the Snapera Camera on Windows 11 (it runs the program with
  `--install-camera`), and takes it out again when uninstalling.
- Settings (`%APPDATA%\Snapera Live`) and the library
  (`Documents\Snapera`) are never touched, by installing or uninstalling.

## What goes in

| | |
|---|---|
| `Snapera Live.exe` (renamed from `snapera-live.exe`; icon built in), `snapera_vcam.dll` (Snapera Camera), `nvngx_dlss.dll` (NVIDIA, unchanged) | from the build |
| `assets\fsr\` | AMD's two FSR DLLs |
| `assets\avatars`, `props`, `scenes` | a note each (`folder notes\`) |
| anything in `packaging\starter\` | starter avatars/props/scenes (same folder names) |
| `README.txt` | for players |
| `licenses\` | `notices\` + the Manrope font's license |
| `.itch.toml` | tells the itch app to start `Snapera Live.exe` |

People's own library is `Documents\Snapera` (since 1.1.0). The first time
Snapera Live starts and finds it empty, it copies the `avatars`, `props` and
`scenes` folders from beside the program into it: the starter avatar, desk
and folder notes. After that, the copies beside the program aren't used.

The tracking models, fonts and icon are built into the program. None of
your own avatars, props, scenes or settings go in.

## Licenses (`notices\`)

- `NVIDIA DLSS.txt`: sections 9.5 and 9.6 of NVIDIA's DLSS Programming
  Guide, which NVIDIA's license says to include.
- `AMD FidelityFX SDK.txt`: AMD's license for the FSR DLLs (binary
  redistribution; it is not MIT).
- `Google MediaPipe models (Apache 2.0).txt`.
- `Rust libraries.txt`: every Rust library's license, made with
  cargo-about (`about.toml`, `about.hbs` here). Remake it when
  dependencies change:
  `cargo about generate -c packaging/about.toml --manifest-path "Snapera Live/Cargo.toml" --features dlss packaging/about.hbs`
  (and the same for `crates/vcam/Cargo.toml`).

## Uploading

On itch.io: Edit game → Uploads → upload the zip, tick **Windows**.
