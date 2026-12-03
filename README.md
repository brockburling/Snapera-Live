# Snapera Live

**Snapera Live turns your webcam into a fully tracked 3D avatar** for
streams, calls and recordings. It's free, open source, and written in Rust
as a native Windows program (not a web page in a wrapper or a game engine
running in the background), so it starts fast and stays light while you
game and stream.

- **Download:** https://brockzilla.itch.io/snaperalive
- **Website, privacy policy and terms:** https://brockburling.github.io/Snapera-Live/
- **What's new in each version:** [`Snapera Live/CHANGELOG.md`](Snapera%20Live/CHANGELOG.md)
- **License:** MIT (see [`LICENSE`](LICENSE)). Third-party parts keep their
  own licenses (see [`packaging/notices`](packaging/notices)).

Full disclosure: I'm not a software engineer. I had a vision I didn't see
met elsewhere, and built it by prompting an AI coding tool. Suggestions and
bug reports are welcome in [Issues](../../issues).

## Features

### Tracking

- **Face, hand and finger tracking from one ordinary webcam.** No extra
  hardware, no phone app.
- **Voice lip sync** from your microphone.
- **Your avatar leans and turns** with your head.
- **Hand calibration** to fit your desk and camera, and poses you can set
  for the arms and body.

### Avatars

- **VRM avatars** (VRM 0.x and 1.0).
- **Rigged characters are converted for you.** Add a `.glb`, a `.gltf`
  with its files, or an `.fbx` (Mixamo, Sketchfab, game characters) and
  Snapera makes it into an avatar: it finds the bones and face shapes by
  their names, straightens the arms, and fixes the size.
- **Add the zip as you downloaded it.** Snapera unpacks it, finds the model
  and its textures, and tidies up after itself.

### Props and scenes

- **Props**: desks, chairs, monitors, headphones, hats. Standing in the
  scene or attached to your avatar, from `.glb`, `.gltf` or `.fbx` files.
- **Hands rest on props** such as a mouse or keyboard, and let go when you
  move.
- **Scenes** saved for each avatar, with its props, pose and camera.
- **Collision** you can switch on piece by piece: worn props, body, arms.
- **Face cutouts** to show your real face through the avatar.

### Browse

- **A built-in browser for free avatars and props** from Sketchfab, Poly
  Pizza, Poly Haven, Open Source Avatars and VRoid Hub.
- **Filters** for avatars or props, free or paid, and avatars with face
  expressions. Leave out any site you don't want.
- **One click to download and add**, with the maker's credit and license
  kept beside the file.

### Output

- **Snapera Camera**, a virtual webcam for Discord, Zoom, Teams and OBS
  (Windows 11).
- **Spout2** with a transparent background, and a plain **output window**
  to capture in OBS.
- **Raw camera** switch: send your real webcam picture instead of the
  avatar, without changing anything in your streaming app.
- **DLSS and FSR upscaling**, so the avatar costs less of your graphics
  card while you game.

### Triggers

- **Twitch, YouTube and Kick**: chat commands, channel points, follows,
  subs, Super Chats and memberships can switch your scene, change your
  pose, play an animation, or show and hide props. (Kick: chat commands.)
- **Hotkeys**: a trigger can go on a key you press.
- **Each avatar keeps its own triggers**, and can import another's.
- Sign-ins are optional and read-only. Snapera can't post or change
  anything on your channel.

### Untested features

These are in the app but were written without the hardware or the other
program to try them on. They may work, half work, or not work at all. If
you try one, please [say how it went](https://github.com/brockburling/Snapera-Live/issues).

- **VR headsets through SteamVR** (head and controllers).
- **VMC in and out** (body trackers and other tracking programs).
- **iPhone face tracking** through the iFacialMocap app.
- **Hotkeys pressed while another program has the keyboard**, and
  **triggers set off by other programs** (a Stream Deck, a script).
- **FSR 4 / 3.1 on Radeon cards.**

### Privacy and offline use

- **Tracking runs entirely on your PC.** Your camera picture never leaves
  it.
- **No accounts, analytics or telemetry.**
- **Every online feature has its own switch** (Browse, Twitch, YouTube,
  update checks), asked on first launch and changeable in Settings. With
  them off, Snapera Live never goes online.

## System requirements

| | Minimum |
|---|---|
| Windows | Windows 10 64-bit. The Snapera Camera needs Windows 11; on Windows 10, capture the output window in OBS instead. |
| Processor | 4 cores, from about 2017 on (Intel Core 8th gen, AMD Ryzen 1000 series, or newer) |
| Memory | 8 GB |
| Graphics | Any DirectX 12 or Vulkan graphics from the same years, integrated included. DLSS needs a GeForce RTX card. |
| Webcam | Any webcam Windows can use |
| Microphone | Optional, for voice lip sync |

Details: [`Snapera Live/SYSTEM_REQUIREMENTS.md`](Snapera%20Live/SYSTEM_REQUIREMENTS.md).

## Roadmap

What's planned, roughly in this order. None of it has a date.

- **YouTube without signing in.** Reading chat the way the web page does
  isn't something YouTube offers apps; this waits on a way that is.
- **More natural hands** when reaching for the desk, and steadier tracking
  in low light.
- **A room behind the avatar** (a picture can be put there since 1.6.0),
  and a camera you move with the mouse.
- **Trackers, further:** VMC in and out, iPhone face tracking and
  animations are in since 1.7.0, not yet tried against the real programs.
  A headset read straight from SteamVR is in since 1.8.0 (head and
  controllers), also untried. Next: where the body stands in the room,
  hips that move in animations, fingers and body trackers from SteamVR.
- **Kick, further:** chat commands are in since 1.7.0; follows, subs and
  gifts next.
- **More to control from outside:** keys and a local address that set off
  triggers are in since 1.6.0; next, setting single things (a scene, a
  prop) directly, and a Stream Deck plugin.

Not planned: custom Unity shaders and physics (those need Unity), MMD
models (convert them to VRM first), and a modding SDK (the source is right
here).

## Snapera Create

Snapera Create, for making and editing avatars, is a separate app with its
own repository. It isn't needed to use Snapera Live.

## Building from source

Just want to use Snapera Live? Get the download above; nothing here applies.

You need Rust (stable) on Windows.

- `cargo run --release` builds and starts Snapera Live.
- `cargo test -p snapera-live` runs its tests.
- **DLSS:** `.\run-dlss.cmd` builds with NVIDIA DLSS and starts it. What
  that needs isn't in git; see [`third_party/README.md`](third_party/README.md).
- **FSR 4 / 3.1:** AMD's two DLLs aren't in git either; see
  [`assets/fsr/README.md`](assets/fsr/README.md). Without them Snapera Live
  uses FSR 1.

| Folder | What's in it |
|---|---|
| `Snapera Live/` | The app (`snapera-live.exe`). |
| `shared/` | Code shared with Snapera Create: the look, where files are kept, reading and writing avatar files. |
| `vcam/`, `vcam-shared/` | The Snapera Camera (the virtual camera). |
| `sysinfo/` | Graphics card, memory and disk checks. |
| `assets/` | What ships with the app: the tracking models, fonts and the icon. |
| `packaging/` | Making the download, and the third-party license notices. |
| `docs/` | The website. |

Your own avatars, props and scenes live in `Documents\Snapera`, and settings
in `%APPDATA%\Snapera Live`.
