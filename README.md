# Snapera Live

**Snapera Live turns your webcam into a fully tracked 3D avatar** for
streams, calls and recordings: face and hand tracking, voice lip sync,
props and scenes, Browse for free avatars and props, Spout2 and a virtual
webcam, DLSS / FSR upscaling, and Twitch and YouTube triggers.

It's written in Rust as a native Windows program, not a web page in a
wrapper or a game engine running in the background, so it starts fast and
stays light while you game and stream.

- **Download:** https://brockzilla.itch.io/snaperalive
- **Website, privacy policy and terms:** https://brockburling.github.io/Snapera-Live/
- **What's new:** [`Snapera Live/CHANGELOG.md`](Snapera%20Live/CHANGELOG.md)
- **Snapera Create** (making and editing avatars) has its own repository.
- **License:** MIT (see [`LICENSE`](LICENSE)). Third-party parts keep their
  own licenses (see [`packaging/notices`](packaging/notices)).

Full disclosure: I'm not a software engineer. I had a vision I didn't see
met elsewhere, and built it by prompting an AI coding tool.

## Privacy and offline use

- Tracking and output run entirely on your PC. Your camera picture never
  leaves it.
- No accounts, analytics or telemetry. Snapera Live only goes online for
  what you ask of it: Browse (searching and downloading avatars and props),
  and the Twitch, YouTube and VRoid Hub sign-ins if you use them.
- Everything else works with no internet connection.
- Sign-ins are read-only (Snapera can't post or change anything on your
  channel), and their tokens stay in your settings folder on your PC.

---

## The project

Two Windows apps for a face-tracked avatar, in one project folder:

- **Snapera Live** (`Snapera Live/`): your avatar live, for streams and
  calls. Face tracking, voice lip sync, pose, scenes and props (each avatar
  has its own), face cutouts, the output window (for OBS) and the Snapera
  Camera.
- **Snapera Create** (`Snapera Create/`): makes and edits avatars and props.
  Started again from scratch in 0.11 (AI Create, Editor, Library); it looks
  like Live and shares its look and its library.

Each app has its own CHANGELOG.md, ROADMAP.md and SYSTEM_REQUIREMENTS.md.

## Folders

| Folder | What's in it |
|---|---|
| `assets/` | What ships with the apps: the face-tracking models, fonts and the icon. `assets/link/` holds the messages between the apps. People's own avatars, props and scenes live in `Documents\Snapera` (since Live 1.1). |
| `Snapera Live/` | Snapera Live's code (`snapera-live.exe`). |
| `Snapera Create/` | Snapera Create's code (`snapera-create.exe`). |
| `shared/` | Code both apps use: their look (colors, fonts, controls), where the assets folder and settings are, the supported file formats, the link between the apps, and reading and writing avatar files. |
| `vcam/`, `vcam-shared/` | The Snapera Camera (the virtual camera DLL) and what it shares with Live. |
| `third_party/` | What building Live with DLSS needs (NVIDIA's SDK and two helpers). Not in git. |
| `sysinfo/` | Graphics card, memory and disk checks (Create's AI card). |

## How the apps work together

- Both read and write the same `assets/` folder, so an avatar or prop added
  in one is in the other's library.
- In Live, **Edit in Create** (on each avatar) and **+ New in Create** open
  Snapera Create, starting it if needed.
- In Create, saving or creating an avatar shows it in Live within a second;
  **Show in Snapera Live** does it for the saved file.
- Each keeps its own settings: `%APPDATA%\Snapera Live\settings.json` and
  `%APPDATA%\Snapera Create\settings.json`.

## Building from source (developers only)

Just want to use Snapera Live? Get the download above; nothing here applies.

- `cargo build` builds Snapera Live and the camera DLL; `cargo run` starts Live.
- `cargo run -p snapera-create` builds and starts Snapera Create (nothing
  extra to install since 0.11).
- `cargo build --workspace` builds both. Live's **Edit in Create** finds
  `snapera-create.exe` next to `snapera-live.exe`, so build Create once
  before using it.
- `.\run-dlss.cmd` builds Live with NVIDIA DLSS and starts it
  (`.\build-dlss.cmd` only builds). Plain cargo commands build it without. What that needs is in
  `third_party/` (see its README).
- `cargo test --workspace` runs every test.
- **Keys (only if you build it yourself):** the download from itch or
  Releases has everything built in. You never enter a key or make a
  Google project: you just sign in. If you compile from this source,
  Snapera's own app keys for Poly Pizza, VRoid Hub and YouTube aren't
  included (they can't be published). To use those three, make a file
  named `secrets.env` beside this README with your own, one per line:
  `SNAPERA_POLY_PIZZA_KEY=…`, `SNAPERA_VROID_CLIENT_SECRET=…`,
  `SNAPERA_YOUTUBE_CLIENT_SECRET=…`. Everything else builds and works
  without them.
- **AMD FSR 4 / 3.1:** its two DLLs aren't in git either; see
  `assets/fsr/README.md`. Without them Live uses FSR 1.
