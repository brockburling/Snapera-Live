# Snapera: notes for Claude

Read this first in a new chat. It replaces the long history of earlier chats.
Keep it current: when something here changes, update it in the same delivery.

## What Snapera is

Two native Rust apps in one Cargo workspace, Windows first (Linux later):

- **Snapera Live** (`Snapera Live/`): the live webcam avatar app (VRM avatar
  driven by face and hand tracking, props, scenes, virtual camera / OBS
  window / Spout output, DLSS/FSR upscaling, Twitch and YouTube triggers).
  This is where all current work happens.
- **Snapera Create** (`Snapera Create/`): makes and edits avatars and
  props. Started again from scratch 2026-11-28 and worked on in its own
  chat, which keeps its notes in `Snapera Create/CLAUDE.md` (read that
  for anything about Create). In Live, anything about Create is marked
  "(coming soon)" (there are beta testers).
- Shared code: `shared/` (UI look and widgets), `sysinfo/`, `vcam/`,
  `vcam-shared/`. Shared assets: `assets/`. DLSS SDK files: `third_party/`
  (on the PC only).

Stack: Bevy 0.18.1, wgpu 27, egui (bevy_egui), windows 0.62, Rust 1.97.

Current version: see `Snapera Live/Cargo.toml` (1.0.0 on 2026-11-28: the
user called Live feature complete; changes since are 1.x).

Where Live keeps things (1.1.0): settings in `%APPDATA%\Snapera Live` for
every build, dev included (`run-dlss.cmd` no longer sets
`SNAPERA_SETTINGS_DIR`; it still works for tests). People's own avatars,
props, scenes and Browse previews in the **library**,
`snapera_shared::paths::library_dir()` = `Documents\Snapera`
(`SNAPERA_LIBRARY_DIR` overrides, for tests); filled once on first run
from the program's assets folder (`fill_library`). Bevy's default asset
source (`locked.rs`) reads `avatars/`, `props/`, `scenes/`, `.preview/`
and loose .vrm/.glb from the library, everything else (fonts, icons,
models, fsr) from the program's `assets`. Snapera Create still uses
`assets_dir()` for its library: it needs moving to `library_dir()` too
(not done; Create is worked on in its own chat).

The look (`ThemeSettings`: colors, shapes, glass, sizes) is shared by both
apps (Live 1.1.1): `%APPDATA%\Snapera\look.json`
(`snapera_shared::paths::look_file`, `shared_settings_dir`; with
`SNAPERA_SETTINGS_DIR` set, its `Snapera` subfolder).
`snapera_shared::look::load_shared(&own)` reads it (the first time it's
made from the app's own look); `save_shared` writes it when it changed.
Live calls them in `settings::load` / `save`; each app keeps its own copy
in its settings too, but the shared file wins at start.

Repositories: this folder is pushed to GitHub as "Snapera Live" (public);
`Snapera Create/` and `CREATE_SETUP.md` are git-ignored here, as Create gets
its own repository. The root `Cargo.toml` lists members as "Snapera *" so a
copy without Create still builds.

GitHub (public, MIT, `LICENSE`, 2026-11-28): never put keys or secrets in
the code. Poly Pizza's key and the VRoid Hub and YouTube client secrets
come from `secrets.env` at the workspace root (git-ignored; template
`secrets.env.example`), passed in by `Snapera Live/build.rs`
(`pass_secrets`) as `env!` values; missing ones build as empty. Client IDs
(Twitch, YouTube, VRoid) are public and stay in the code. Kept out of git
too: people's library and Create's output in `assets`, AMD's FSR DLLs,
`dist`, `old files`.

`old files/` (2026-11-28, git-ignored): a backup of what went out of use:
the dev settings folder (`settings\Snapera Live`, with sign-in tokens),
the 0.31.5 collision code, Create's two old CoolPotato edit backups,
Steamboat Summer, test .glb files. The library still in `assets\avatars`,
`props`, `scenes` goes there too once the user's first 1.1 run has copied
it into `Documents\Snapera`. What's been done:
`Snapera Live/CHANGELOG.md`. What's next: `Snapera Live/ROADMAP.md`.

## Where things are

- The user's PC: `C:\Users\burli\Desktop\Snapera` (a git repo, no remote).
  Reached with the device tools: `device_bash` sees it at
  `$HOME/mnt/Desktop--Snapera` (was `$HOME/mnt/Snapera` before other folders were added) in a Linux VM that **cannot run Windows programs**
  (no building or running Snapera there; reading, hashing, small edits only).
- Writes into `.cargo` on the PC are refused. Don't work around it.
- Work happens in the cloud workspace, in a copy of the project
  (e.g. `~/work/Snapera`). A new chat has no copy yet: bring one over from
  the PC first (the source is small, about 25 MB without `target/` and
  `third_party/`), for example by staging the source files you need, or by
  having device_bash pack `Snapera Live`, `shared`, `sysinfo`, `vcam`,
  `vcam-shared`, `Snapera Create` (it's a workspace member, so it must be
  there to build) and the root `Cargo.toml`/`Cargo.lock` into one archive in
  the project folder, staging that, unpacking it into a new empty folder,
  and removing the archive from the PC afterwards (ask for delete
  permission; it's a file you made). The build also needs a few asset
  files compiled into the apps: stage `assets/fonts/Manrope-*.ttf`,
  `assets/icon/snapera-256.png`, `assets/icon/snapera.ico` and
  `assets/models/*.onnx` into the copy's `assets/` too. On a new
  workspace, first `apt-get update && apt-get install -y libwayland-dev
  libasound2-dev libudev-dev libxkbcommon-dev libx11-dev pkg-config
  libclang-dev cmake gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64` (the last
  four for Snapera Create and the Windows check).
  The first build takes about 15 minutes for `cargo check` and 40 more
  for the tests: run them in the background with a long timeout.

## Settings and library (since 1.1.0)

Dev and installed copies now share one place (the user asked, 2026-11-28):
- **Settings**: `%APPDATA%\Snapera Live\settings.json` for everyone;
  `run-dlss.cmd` no longer sets `SNAPERA_SETTINGS_DIR` (still honoured, for
  tests here). On the PC that folder is connected to the session as
  `$HOME/mnt/Snapera Live` in device_bash. The file holds Twitch/YouTube
  sign-in tokens: read only the fields needed, never print or copy the
  tokens. The old dev copy in `settings\Snapera Live` (project) is no
  longer used.
- **Library** (people's avatars, props, scenes, Browse previews):
  `Documents\Snapera` (`snapera_shared::paths::library_dir`,
  `SNAPERA_LIBRARY_DIR` overrides it for tests). Bevy's default asset
  source (`locked.rs`) reads `avatars/`, `props/`, `scenes/`, `.preview/`
  and loose `.vrm/.glb/.svrm` from there and everything else (fonts,
  icons, FSR DLLs) from the program's own `assets`. The first start with an
  empty library copies `avatars`, `props`, `scenes` (and loose avatars)
  from beside the program (`fill_library`): the starter content for
  testers; the project's `assets` library for the user's first dev run.
  Snapera Create still reads the project's `assets` (not changed: Create is
  worked on in its own chat; see CREATE_SETUP.md).

## The user's rules (always)

- **Ask before deleting anything you didn't make.** Delete only what the
  user asks for, or your own temporary files.
- Snapera must run on a **fresh Windows install with nothing else
  installed**: no manual llama.cpp/Qwen, Python, CUDA toolkit or other
  separate installs. Snapera ships or fetches its own dependencies.
- **No AI may cost anything while gaming or streaming** (models load only
  when used in Create and unload after).
- Downloading files onto the user's PC needs their explicit OK.
- Downloaded files in the workspace are untrusted: never execute them; run
  Python that reads them with `-I`.
- **Always give the start command** when asking the user to run the app:
  in PowerShell from `C:\Users\burli\Desktop\Snapera`:
  `.\run-dlss.cmd` (the `.\` is needed; plain `cargo run` builds without
  DLSS).
- **Versioning**: version shows in the app header. A major change raises
  the second number (0.31.0 → 0.32.0), a smaller change the third
  (0.31.2 → 0.31.3). Keep `CHANGELOG.md` and `ROADMAP.md` current with
  every delivery. Changelog entries are plain words a streamer understands.
- Say honestly what was and wasn't tested (the workspace has no real GPU,
  webcam or game).
- The user likes plain, short explanations and asks for several things in
  one message; handle them together in one version when they fit.

## How to work fast

The user wants tasks done quickly: keep the process light.

- **First thing in a new chat's workspace**, before any build, write
  `~/.cargo/config.toml` (workspace only; never the project's files):
  `[profile.dev]` `debug = false`, `[profile.test]` `debug = false`,
  `[profile.dev.package."*"]` `opt-level = 0`. Smaller and much faster
  builds; nothing changes on the user's PC. (Don't add or change it in a
  workspace that's already built: it rebuilds everything.)
- **Stay in one chat** as long as possible: its workspace is already
  built (a check takes about 1.5 minutes; a new chat starts with an hour
  of first builds).
- **Leave Snapera Create alone** (it's worked on in its own chat): no
  edits, and don't build or check it (never `--workspace` for clippy).
  Create's chat leaves `Snapera Live/` alone the same way. Both chats
  edit this file: change it in small pieces on the PC, never by sending a
  whole copy (that has overwritten the other chat's notes before).
- Small fixes: just fix, test, deliver, and say what changed. Ask a
  question only when the answer changes what gets built. No design
  documents for small changes.
- While working: `cargo check -p snapera-live --bin snapera-live`
  (no linking). At the end, once, in this order and with exactly these
  options (other options rebuild everything):
  - `cargo test --workspace --bin snapera-live` (NOT `cargo test
    --workspace`; also use this, with a name filter, for single tests)
  - `cargo clippy -p snapera-live -p snapera-shared --all-targets`
    (must be clean)
  - Windows check: `cargo clippy -p snapera-live --bin snapera-live
    --target x86_64-pc-windows-gnu`, then `rm -rf
    target/x86_64-pc-windows-gnu` to free space.
- If a build will take more than a few minutes, tell the user so instead
  of going quiet.
- Locks: never `match self.lock().x…` (or `if let`) and lock again inside:
  the guard lives through the whole match (a deadlock froze Browse in
  0.35.0). Read into a local first.
- Run anything longer than a couple of minutes in the background with its
  output to a log (`> /tmp/build.log 2>&1; echo "exit $?" >> /tmp/build.log`)
  and poll the log.
- **Disk fills up** (Bevy builds are huge; about 30 GB free at the
  start). Signs: linker "Bus error", "No space left on device". Free space
  with `rm -rf target/debug/incremental target/x86_64-pc-windows-gnu`.
  Old test programs `target/debug/deps/snapera_live-<hash>` (no file
  extension, about 2.6 GB each, one per test build) are safe to delete:
  keep only the newest. Don't delete other files in `target/debug/deps` (the check and test builds
  each need their own; deleting "duplicates" there cost a 40-minute
  rebuild), nor the whole `target/`.
- Running the app here (it works, slowly): `cargo build -p snapera-live
  --bin snapera-live` (first time about 35 min: other dependency builds than
  the tests'), then from `Snapera Live/`: `CARGO_MANIFEST_DIR=$PWD
  SNAPERA_SETTINGS_DIR=/tmp/set SNAPERA_LIBRARY_DIR=/tmp/lib SNAPERA_SHOTS=/tmp/shots SNAPERA_SHOTS_AFTER=40
  VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json xvfb-run -a -s
  "-screen 0 1600x1000x24" ../target/debug/snapera-live` (needs
  `mesa-vulkan-drivers`; a small settings.json in /tmp/set/Snapera Live,
  never the user's). Delete `target/debug/snapera-live` (2.6 GB) after.
- Skip rendered screenshot tests (Xvfb + software Vulkan) unless something
  really needs seeing; they're slow and can't reproduce tracking or games.
  Prefer unit tests and let the user test on the PC.
- Developer switches for tests in the app: `SNAPERA_TEST_FACE` (brow,
  smile, gaze_x/y, yaw, pitch, roll, mouth, blink, wide, shift, near),
  `SNAPERA_TEST_HAND="arm,x,y,depth"`, `SNAPERA_TEST_MOUSE="x,y"`,
  `SNAPERA_TEST_SNAP`, `SNAPERA_TEST_FIT`.
- Never leave test assets in the project (e.g. `assets/props/_test_*`).

## Delivering to the PC

1. Copy each changed file to `/mnt/user-data/outputs/snapera/<same path>`.
2. Wait a few seconds (`sleep 8`), then `device_commit_files` with
   `force: true` to `C:\Users\burli\Desktop\Snapera\<same path>`.
3. **Always compare** sha256 (first 12 characters) of the workspace file
   and the PC file (via device_bash). Report only after they match.
4. Tell the user what changed, what wasn't tested, and the start command.

## Browse preview (0.44.0)

- `browse_preview.rs`: clicked item → `Browse::fetch_preview` into
  `assets/.preview/<n>/` (cleared at start/close) → loaded as plain glTF,
  scene under `PreviewRoot` (Propagate RenderLayers 7) → fit node scales to
  1.8 units → its own camera (order -20, active only while open) into a
  768² image the panel shows in place of the output card. 3D for Open
  Source Avatars, Poly Pizza, Poly Haven only. Dev check:
  `SNAPERA_SECTION=browse SNAPERA_PREVIEW_FILE=<assets path>` (checked
  here with Quaternius "Adventurer").

## Rigged characters (0.42.0)

- `glb_avatar.rs`: .glb character → VRM 1.0 (adds `VRMC_vrm`: humanoid by
  joint names, expressions by morph target names, size fix by wrapping the
  scene in a scaled node if head-to-feet is outside 0.4–4 m). Saved by
  `library::save_character` as avatars/<name>.vrm; `Library.notice` shows
  the result. Checked here (lavapipe) with Poly Pizza's Quaternius
  "Adventurer" and a Mixamo character: both load, pose and face the camera.
  `real_characters` test (ignored) converts a folder of .glb.
- Open Source Avatars: IPFS links go through `IPFS_GATEWAY` (Filebase,
  since 1.1.3), with `IPFS_BACKUP` (Pinata) when it fails;
  dweb.link/w3s.link/ipfs.io/nftstorage.link answer 429, 4everland times
  out (2026-11-28).

## For Snapera Create later (ideas the user saved)

- Everything for resuming Create is in `CREATE_SETUP.md` (to be started in
  a new chat).

- CharacterStudio (github.com/M3-org/CharacterStudio): open-source VRM
  avatar creator (web, three.js); build it in, or make something like it.
- A VRChat → VRM converter (VRChat avatars are Unity packages; free Unity
  tools exist: VRM Converter for VRChat, SoulFlame VRM Exporter).

## Lean running (0.40.0)

- `overlays.rs`: first thing in main, `VK_LOADER_LAYERS_DISABLE=~implicit~`
  (no Vulkan implicit layers: Overwolf, Steam, Discord, OBS, RTSS, the
  GPU-switching layers) and the extension-point mitigation policy (no
  AppInit/global-hook DLLs). Opt out: `SNAPERA_ALLOW_OVERLAYS=1`.
- Spout no-copy guard: `failed_last_time()` is read once; after 60 s
  `forgive()` removes the marker so the next start retries. (Before, one
  failed start meant readback copies forever: the user's 3.5 h stream on
  2026-11-26/27 copied 2560×1440@60 every frame.)
- `browse.view()` only while the Browse section is open.

## Splash screen (0.39.0)

- `splash.rs`: a Win32 window on its own thread (GDI, no GPU), shown first
  thing in `main`; the art is `assets/icon/snapera-splash.png` (1920×1080,
  rendered from the design artifact's Splash.dc.html with headless Chrome;
  Manrope Bold stands in for 800). `splash::stage(text, fraction)` before
  the app; `follow_loading` (Update) after: graphics (3 frames), avatar,
  props, then the main window (`visible: false` at start) shows and the
  splash closes; 30 s at most.
- Feature `no-console` (package.cmd sets it): `windows_subsystem =
  "windows"`, no terminal for players. run-dlss.cmd keeps the terminal.

## Logs and freezes (0.38.0)

- `logfile.rs`: everything logged (and `log_line!`, used for the
  `[tracking]` lines) also goes to `<settings dir>/logs/snapera-live.log`
  (`%APPDATA%\Snapera Live\logs`); 4 earlier runs kept.
  Panics are written there with a backtrace.
- Freeze detector: a heartbeat each update (First); after 10 s without one
  it logs FROZEN and writes `freeze-<unix secs>.dmp` (MiniDumpWriteDump,
  all threads). To read one: stage the .dmp and the matching
  `target\release\snapera_live.pdb`, then use rust-minidump
  (`minidump-stackwalk`, with symbols from `dump_syms` on the pdb).
- Open: a freeze after ~20 min of gaming (2026-11-26): window dead (no
  clicks), Output section open, Spout on with OBS closed, tracking lines
  still printing. Cause unknown; waiting for a log/snapshot.

## Starter content

A fresh install (no settings.json) starts with `settings::Settings::starter()`:
VIPE Hero #15 (`avatars/VIPE Hero 15.vrm`, CC-BY, Polygonal Mind / VIPE,
from Open Source Avatars) in front of the Standing Desk
(`props/Poly Pizza/Standing Desk.glb`, CC-BY 3.0, dook, Poly Pizza
uxIo5ge0pw). The files live in `packaging/starter/` (copied into assets by
package.ps1), each with a `.credit.txt`. Steamboat Summer was tried first
and dropped (a 1928 Mickey: trademark risk).

IPFS thumbnails have their own four threads (so a slow gateway doesn't
hold up other sites'). `fetch` retries a 429 from Filebase (1, 2 s), then
tries Pinata, which only takes one at a time (2, 4, 8, 16 s waits).
Started from inside the zip (Explorer runs just the exe from %TEMP%):
`vcam::run_from_zip` shows a warning at the top, and installing the camera
says why it can't (1.1.3).

## Releasing (itch.io)

- `.\package.cmd` (Snapera folder, on the PC) builds a release copy with
  DLSS in `target\package` (crt-static via RUSTFLAGS; no `--target`, or
  dlss_wgpu's build script links NVIDIA's /MD library `nvsdk_ngx_d` and the
  link fails)
  and makes `dist\Snapera Live\` and `dist\Snapera-Live-<version>-windows.zip`.
  Details and what goes in: `packaging/README.md`. The download names the program `Snapera Live.exe` (package.ps1
  renames it; Cargo still builds `snapera-live.exe`). Starter content goes in
  `packaging/starter/` (none yet). Licenses: `packaging/notices/`
  (`Rust libraries.txt` made with cargo-about; remake when deps change).
- I can't run the Windows build here: the user runs package.cmd.
- Later (user said not now): a real installer. Recommended per-user to
  `%LOCALAPPDATA%\Programs\Snapera Live` (no admin; assets stay beside
  the program, which must be writable, so not Program Files unless the
  library moves to Documents). Start menu shortcut, uninstall entry,
  uninstall the Snapera Camera on removal.

## Public page

- itch.io: https://brockzilla.itch.io/snaperalive (also VRoid Hub's Service
  URL for Snapera's app). Cover and splash art: the design canvas "Snapera
  Live splash art" (cover 630×500, splash 960×540).

## Built-in accounts (already in the code)

- Twitch: public client, Client ID in `Snapera Live/src/twitch.rs`
  (`a3xpa26m9f7cs2znkcdrz2vqv6i8ls`, registered as **Public**, so sign-ins
  renew without a secret; renewals last as long as Snapera is opened at
  least once a month). A `client_id` saved in a user's settings.json
  overrides it; one Twitch refuses is cleared automatically since 0.32.1
  (this bit the user: "invalid client"). The old app `st3wnj6…` was Confidential and is no
  longer used.
- YouTube/Google: client ID and secret in `Snapera Live/src/youtube.rs`
  (Google Cloud project "snapera"). Sign-ins last 7 days until Google
  reviews the app.

- VRoid Hub: app "Snapera" (registered by the user, redirect
  `http://127.0.0.1:47631/vroidhub`, scope default); client ID and secret
  in `Snapera Live/src/browse.rs` since 0.35.2. Not yet approved by pixiv.
  VRoid Hub requires PKCE (S256): added in 0.36.0 (`pkce()` in browse.rs,
  sent for Sketchfab too). Sign-in confirmed by the user 2026-11-26.
- Sketchfab: sign-in app requested by the user; Sketchfab out until Monday
  2026-11-30.
- Open Source Avatars (0.41.0): no key. `projects.json` +
  `avatars/<collection>.json` from raw.githubusercontent.com/ToxSam/
  open-source-avatars/main/data (VIPE Heroes is 7 MB, 3000 avatars); read
  once per session, collections mixed in turn; files on arweave.net/IPFS
  (checked from the PC 2026-11-27: VRM, gif thumbnails).
- Poly Pizza: API key (user's account) in `browse.rs` `POLY_PIZZA_KEY`
  since 0.36.0, sent as `X-Auth-Token`. No sign-in. Checked against the
  real API 2026-11-26 (from the PC's shell, which reaches it): only
  `/v1/search/{words}?Limit=&Page=` (0-based) and `/v1/model/{id}`; no
  popular list (404); answer `{total, results:[{ID, Title, Thumbnail
  (.webp), Download (.glb), Licence, Creator{Username}, Category, Tags,
  Tri Count, Animated}]}`.
- Sketchfab: not registered yet (by request to Sketchfab).

## Live's code map (Snapera Live/src)

- `rig.rs`: posing the avatar each frame (face, body lean, arms and hands,
  resting hands on props, sliding with the mouse, "Snap to props" range).
- `magnet.rs`: props snapping onto props, where hands rest on a prop
  (keyboard → WASD), fitting new props' size.
- `collide.rs`: collision, second try (0.46.0, asked for by the user; the
  first, 0.31, was removed in 0.32 as shaky; its code is still in
  `old files/backups/collision-0.31.5`). Each prop not worn by the avatar is measured
  once, on its own thread, into a distance map (`Sdf`: grid of distances
  to its surface, read smoothly between points; thin parts read as
  touching, not inside). `Solids` lists them each frame. `BodyPoints`: the
  avatar's torso/head/hair vertices (by dominant joint) plus points over
  props worn on those bones, at rest. In `pose_bones`, `lean_share` finds
  how much of the tracked lean and head turn fits before any of those
  points comes within `MARGIN` of a prop (checked along the way in steps,
  then finely; points already that close in the pose may stay, not go
  deeper) and scales the lean and head turn by it, before the arms are
  placed. After all bone turns are gathered, `keep_arm_out` pushes a
  camera-moved hand (fingers too) out of props and swings an elbow round
  them (eased, remembers which way). Not handled: dragging props into each
  other, arms against the avatar's own body.
- `realmouse.rs`: the real mouse: pointer on the desktop, raw mouse
  movement in games (hidden pointer), drifting back to centre.
- `hands.rs`, `handrig.rs`, `grip.rs`: hand tracking and finger poses.
- `tracking.rs`, `faceanchor.rs`, `stabilize.rs`: face tracking.
- `props.rs`, `settings.rs`, `persist.rs`, `library.rs`: props, settings
  (saved as JSON), avatar/prop library.
- `output.rs`, `vcam.rs`, `spout*.rs`, `upscale*`, `dlss.rs`, `fsr_sdk.rs`:
  output and upscaling.
- `twitch.rs`, `youtube*.rs`, `triggers.rs`: stream triggers.
- `ui/panel.rs`: the side panel (all settings cards).
- `browse.rs` (threads, sign-ins, downloads), `browse_api.rs` (each site's
  addresses and answers), `ui/browse.rs` (the Browse section), `locked.rs`
  (VRoid Hub avatars kept encrypted as `.svrm`; every avatar read goes
  through `locked::read`, and Bevy's assets folder reader unlocks them).
  Sketchfab/VRoid Hub client IDs are empty consts in `browse.rs` until the
  user registers the apps; sign-ins come back to 127.0.0.1:47631.

## Open items (next session)

1. Hand and face-cutout calibration came in 0.33.0 (`calibrate.rs`:
   timed poses read from tracking; `handrig::fit_from` /
   `HandFit`, settings `hand_range`/`hand_offset`; `cutouts::fit_from` /
   `fitted`, settings `cutouts.fit`/`eye_shift`/`mouth_shift`). The user
   said the cutouts were off-centre on their eyes/mouth and the eyes
   uneven. Waiting for them to try it.
2. Then the roadmap: idle animations are done (0.34.0, `idle.rs`); next
   is Browse (see ROADMAP.md). **Paused, don't start unasked**
   (the user finds the project getting heavy): VR (which
   may become its own connected side app, like Create; VMC goes with
   it, not in Live).
3. Browse came in 0.35.0; VRoid Hub set up in 0.35.2 (first sign-in
   failed: no PKCE; added 0.36.0, untested); Poly Pizza added 0.36.0
   (untested on the real site);
   Sketchfab still needs registering (see ROADMAP.md "Next"). The
   workspace can't reach those sites (TLS through the proxy fails), so
   searches and downloads are untested beyond parsing.
4. The scene hold waited its full 20 s because the readiness check asked
   the load state of a dropped handle (fixed 0.34.4: `PropSource` keeps a
   strong handle; ready = scene made and meshes measured). Unconfirmed on the
   PC so far: no resizing on avatar switch (0.34.3), Miku's outline fix (0.34.2,
   `vrm1_support::world_outlines_on_screen`; checked here in a software-
   rendered run: transparent, thin outline), scenes held until their props load
   (0.34.1, `props::SceneLoading`; the user asked for faster reloads, not
   for props kept in memory while unused), idle animations (0.34.0), both
   calibrations (0.33.0), settings
   moved into the project (0.32.2),
   Twitch "Sign out" (0.32.1), the app
   with collision removed (0.32.0), the hand twist limits and the panel width fix (0.31.5), output fps back to
   normal after 0.31.1, the avatar's mouse moving in games (0.31.2),
   Twitch staying signed in (0.31.3).

Hands since 0.31.5: `handrig::wrist_within_limits` keeps the tracked hand
turn to what a wrist does (bend 1.3 rad; twist from palm-down 1.75 rad
over, π to palm up) and gives 80% of the twist to the forearm;
`handrig::turn_toward` caps how fast the hand turns (12 rad/s). If the
user still sees wrong rolls, the next suspect is the hand model's depth
guess (the palm frame in `palm_turn` uses its z).

UI: `shared` `widgets::row` sets text wrapping for its content; a long
label beside a control used to run on and widen every card after it.
