Snapera Live
============

Snapera Live puts a 3D avatar on your webcam. It tracks your face, hands
and fingers with a camera and sends the result to OBS, Discord, Zoom or
anything else that takes a webcam. It's free and open
source.

It's a native Windows program written in Rust. There's no game engine or
browser running underneath, so it starts quickly and leaves your graphics
card alone while you play.

A setup guide walks you through the first start, and the Home page shows
what's left to do before you go live.

| | |
|---|---|
| Download | https://brockzilla.itch.io/snaperalive |
| Website, privacy policy, terms | https://brockburling.github.io/Snapera-Live/ |
| What changed in each version | [Snapera Live/CHANGELOG.md](Snapera%20Live/CHANGELOG.md) |
| License | MIT ([LICENSE](LICENSE)). Third-party parts keep their own, listed in [packaging/notices](packaging/notices). |

A note from me: I'm not a software engineer. I wanted an avatar app that
didn't exist yet, so I built this one by describing what I wanted to an AI
coding tool and testing what came back. If something is broken or missing,
tell me in [Issues](../../issues).


Tracking
--------

- Follows your face, hands and fingers from one ordinary webcam. No
  headset, no phone app, no extra hardware.
- Moves the avatar's mouth to your voice, consonants included.
- Brows, smiles, frowns and where you look, each side of the face on
  its own. An iPhone adds cheeks, tongue and the rest of what it sees.
- Leans and turns the avatar with your head.
- Hand calibration for your desk and camera, and poses you can set for
  the arms and body.


Avatars
-------

- Loads VRM avatars, both 0.x and 1.0.
- Converts rigged characters for you. Drop in a .glb, a .gltf with its
  files, an .fbx from Mixamo, Sketchfab or a game, an MMD model
  (.pmx) or a Unity package (.unitypackage), and Snapera finds the bones
  and face shapes, straightens the arms and fixes the size.
- Hair, tails and skirts sway as you move.
- Unnamed face shapes are worked out from what they move, so characters
  that lost their labels can still blink and talk.
- Unity packages keep their toon shading when the materials use Arktoon,
  lilToon, Unity-chan Toon Shader or Poiyomi, and the sway they were set
  up with (Dynamic Bone or PhysBones).
- Each avatar has its own sway and shading sliders: how much its hair
  and tail swing, how dark its toon shade is and how hard its edge.
- Any piece of an avatar can be hidden, and avatars from Unity packages
  bring the outfit switches from their VRChat menu (hat off, jacket off,
  glowing eyes).
- A face-shape editor for characters whose shapes have odd names or
  none: try each shape and say which one is the blink, the smile, the "o".
- Plays animations (.vrma files, or a .glb that has one) on any avatar.


Props
-----

- Desks, chairs, monitors, headphones, hats. A prop can stand in the scene
  or be worn by the avatar.
- Hands rest on a mouse or keyboard and let go when you move.
- Optional face cutouts show your real eyes or mouth through the avatar.


Finding avatars and props
-------------------------

- A built-in browser searches Sketchfab, Poly Pizza, Poly Haven, Open
  Source Avatars, VRoid Hub and the Smithsonian's museum scans.
- A list of other places (BOOTH, Niconi Solid, Mixamo and more) opens
  them in your browser; their zips go in as they come.
- One click downloads and adds what you pick. The maker's credit and
  license are kept next to the file.
- Filters narrow it to avatars or props, free or paid, and avatars whose
  faces move.


Getting it into your stream
---------------------------

- Snapera Camera is a virtual webcam for Discord, Zoom, Teams and OBS. It
  needs Windows 11.
- Spout2 with a transparent background, or a plain output window, for
  capturing in OBS.
- A webcam switch sends your real webcam picture in place of the avatar,
  without touching your streaming app.
- DLSS and FSR upscaling keep the cost low while you game.
- Minimizing can put Snapera away in the tray, by the clock, while your
  avatar keeps going.


Triggers
--------

- A hotkey, or chat commands, channel points, follows, subs, Super Chats
  and memberships on Twitch, YouTube and Kick, can load a scene, change
  the pose, play an animation, show or hide a prop, or switch to another
  avatar and back.
- Snapera's own Stream Deck plugin, installed from inside Snapera: a
  button can set off a trigger, load a scene, show or hide a prop, play
  an animation, switch avatar, or flip one of the avatar's own switches,
  picked from Snapera's lists, and lights up while what it shows is on.
- A script or a bookmark can do the same through a local address. Only
  your own computer can reach it.
- Signing in is optional and read-only. Snapera can't post or change
  anything on your channel.


Not tested yet
--------------

These parts were written without the hardware or the other program to try
them on. They might work, half work, or not work. If you try one, please
[tell me how it went](https://github.com/brockburling/Snapera-Live/issues).

- VR headsets through SteamVR (head and controllers)
- VMC in and out, for body trackers and other tracking programs
- iPhone face tracking through the iFacialMocap app
- The finer face (frown, crooked smile, mouth to a side, wide eyes):
  not yet tried on a real face
- Hotkeys pressed while another program has the keyboard
- The Stream Deck plugin (no Stream Deck here to try it on)
- Kick follows, subs and gifted subs (Kick chat commands do work)
- Toon shading from Poiyomi materials (Arktoon, lilToon and Unity-chan
  Toon Shader have each been tried on one package)
- Unity prefab variants, and sway colliders (hair and tails kept out of
  the body): no avatar with either to try yet


Privacy
-------

Tracking happens on your PC and the camera picture never leaves it.
Snapera Live itself needs no account and sends no analytics or telemetry.

You only sign in to something when you want what it offers: Twitch or
YouTube for stream triggers, Sketchfab or VRoid Hub to download from them. Those sign-ins are with the site itself, and Snapera only reads.
Kick needs no sign-in at all.

Everything that goes online (Find more, Twitch, YouTube, Kick, update checks)
has its own switch. You're asked about each on first launch and can change
them in Settings. With all of them off, Snapera Live never connects to
anything.


System requirements
-------------------

| | Minimum |
|---|---|
| Windows | Windows 10, 64-bit. Snapera Camera needs Windows 11; on Windows 10, capture the output window in OBS. |
| Processor | 4 cores from about 2017 on (Intel Core 8th gen, AMD Ryzen 1000, or newer) |
| Memory | 8 GB |
| Graphics | Any DirectX 12 or Vulkan graphics from the same years, integrated included. DLSS needs a GeForce RTX card. |
| Webcam | Any webcam Windows can use |
| Microphone | Optional, for voice lip sync |

More detail is in [Snapera Live/SYSTEM_REQUIREMENTS.md](Snapera%20Live/SYSTEM_REQUIREMENTS.md).


What's next
-----------

Roughly in this order, with no dates.

- More natural hands when reaching for the desk, and steadier tracking in
  low light.
- A room behind the avatar. A picture can go there today.
- More from trackers: where the body stands in the room, and fingers and
  body trackers from SteamVR.
- YouTube chat without signing in. YouTube doesn't offer apps a way to do
  that, so this waits until it does.

Not planned: a modding SDK (the source is right here).


Building from source
--------------------

If you only want to use Snapera Live, get the download above and skip this.

You need stable Rust on Windows.

| Command | What it does |
|---|---|
| `cargo run --release` | Builds and starts Snapera Live. |
| `cargo test -p snapera-live` | Runs the tests. |
| `.\run-dlss.cmd` | Builds with NVIDIA DLSS and starts it. What that needs isn't in git; see [third_party/README.md](third_party/README.md). |

AMD's two DLLs for FSR 4 and 3.1 aren't in git either; see
[assets/fsr/README.md](assets/fsr/README.md). Without them Snapera Live
uses FSR 1.

| Folder | What's in it |
|---|---|
| `Snapera Live/` | The app (`snapera-live.exe`) and its Stream Deck plugin. |
| `crates/` | The parts it's built from: the look and avatar files (`shared`), the virtual webcam (`vcam`, `vcam-shared`), checks of the PC (`sysinfo`) and one library with a fix (`vendor`). |
| `assets/` | What ships with the app: tracking models, fonts, the icon. |
| `packaging/` | Build scripts, making the download, and the third-party license notices. |
| `docs/` | The website. |

Your own avatars, props and scenes live in `Documents\Snapera`. Settings
are in `%APPDATA%\Snapera Live`.
