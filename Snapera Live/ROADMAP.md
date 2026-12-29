# Snapera Live roadmap

## Done

- **Snapera Live and Snapera Create** (0.11.0): Create split into its own
  app, the two linked (edit in Create, saved avatars show in Live), one
  shared assets folder, and the supported file formats listed where you add
  avatars and props.

- **Microphone lip sync** (0.12.0): the mouth follows your voice, with vowel
  shapes, so it keeps moving when the camera loses your face.
- **Scenes per avatar** (0.13.0): each avatar has its own scenes, which keep
  its pose and placement; import from other avatars; rename.
- **Output switch and performance modes** (0.14.0): Snapera Camera or OBS
  window from the top bar; the avatar rendered smaller and upscaled with
  FSR 1.

- **AMD's FSR SDK** (0.15.0): FSR 4 on Radeon cards, FSR 3.1 on the others,
  beside FSR 1. Still to be tested on real graphics cards.

- **Webcam hand tracking** (0.16.0): arms, hands and fingers. First
  version, to be tuned on a live camera.
- **Props on props, and handles in the preview** (0.17.0): attach a prop
  to another prop or a body part, pick the spot in the preview, and move
  or turn the selected prop with arrows and circles there. Avatars can be
  renamed again.
- **DLSS** (0.18.0): NVIDIA's upscaler as a third choice, in builds made
  with `.\build-dlss.cmd`. Still to be tested on an RTX card.
- **Twitch triggers** (0.19.0): chat commands, channel point rewards,
  follows, subs, gifted subs, raids and bits load a scene, take a scene's
  pose, or show or hide a prop, for a while or for good. Sign-in from
  Snapera with a code.
- **YouTube triggers** (0.20.0): chat commands, Super Chats and Super
  Stickers, new members and gifted memberships do the same things, from the
  channel's live chat. Sign-in from Snapera with a code, read-only.
- **Spout2 output** (0.21.0): the output shared with other apps on the
  computer, with a transparent background. Confirmed in OBS on Windows.
- **Transparency with DLSS and FSR 4/3.1** (0.23.0): the avatar's alpha kept
  beside the upscaler. Confirmed with DLSS 4; FSR 4/3.1 still to be tested
  on a Radeon card.

- **Upper body** (0.26): the body leans and turns following the head, and
  hands posed on a mouse or keyboard stay put.

- **Face tracking seen on real avatars** (0.28.0): brows, smile and eye
  direction checked on VRoid's sample avatar and on Seed-san; VRoid's shape
  names recognised, and eyes kept within the avatar's own range.
- **The finer face** (1.18.0, built from Create's chat at the user's
  word: "full capabilities compared to other vtube apps"): frown,
  one-sided smile and brows, mouth to a side and wide eyes from the
  webcam; all of ARKit's other shapes passed through from an iPhone or
  VMC (`face_more.rs`). To be seen on a real face. Next in the same
  direction: cheek puff and tongue from the webcam need a different
  model (MediaPipe's blendshape model); Create giving its avatars more
  of these shapes; the face-shape editor offering them by hand.
- **The new interface** (1.19.0): a Home page with the steps to go live,
  pages with tabs, plainer words, a new look, and the setup guide shown
  once more to everyone.
- **YouTube chat by Google's pushed stream** (0.28.0): gRPC, with asking
  every 15 seconds as the fallback. Still to be seen with a live broadcast.
- **Spout without the copy with any upscaler** (0.28.0): it turned out not
  to need DirectX 12 work. Snapera runs on Vulkan with FSR 1 too.

- **Hands that hold props** (0.29.0): a shape for each hand's fingers per
  prop, ready-made or fitted to the prop's surface; and a prop on a desk that
  slides with the tracked hand on it (0.29.1). Still to come: a hand that
  reaches a prop standing in the scene, the arm bending to keep it there.

- **Magnetizing** (0.30.0): mice and keyboards snap onto a desk and attach
  to it, hands rest on them by themselves, and the mouse slides with the
  real mouse pointer. With **undo** (Ctrl+Z) for scene edits.

- **Collision** (0.46.0, second try; the first, 0.31.0, was taken out in
  0.32.0 as shaky): worn props (headphones) and the avatar's head, hair and
  chest stop at props as it leans and turns its head; elbows swing round
  props; a hand the camera moves stays out of them. Not yet: props
  stopping at each other while dragged, arms against the avatar's body.

- **Calibration** (0.33.0): the hands lined up with yours, and the face
  cutouts centred on your eyes and mouth, a few seconds each.

- **Idle animations** (0.34.0): breathing, and the head, eyes and blinks
  kept moving while the camera doesn't see you.

- **Browse** (0.35.0): search Poly Haven, Poly Pizza (0.36.0), Sketchfab and VRoid Hub inside
  Live, filter by type, price, site and kind of prop, download free items
  into the library (with credits), open paid ones in the browser. Open
  Source Avatars and rigged .glb characters turned into VRM (0.42.0), a 3D
  preview (0.44.0). Confirmed working by the user.

- **1.0.0** (2026-11-28): Snapera Live called feature complete by the user.
  Starter avatar and desk for a fresh install (0.45.1). Still to watch:
  short freezes (under 10 s) that the log doesn't catch yet.

- **1.5.0 and 1.6.0** (2026-12-02): the face-shape mapping editor; Browse's
  stricter Sketchfab search, "Worked" marks and "Use it anyway"; keys and
  a local address that set off triggers (`shortcuts`); a background
  picture, camera Turn/Tilt/Side and a light color; YouTube looking for a
  broadcast less often while idle. Built while the user was away: the keys
  (pressed for real), the address (from a real Stream Deck), the picture
  picker's dialog and the face editor's sliders are still to be tried by
  hand.

- **1.7.0** (2026-12-02): one "Stream triggers" section for Twitch, YouTube
  and Kick, with triggers that go for every platform; Kick chat (`kick`,
  seen connecting to a real channel); VMC in and out and iPhone face
  tracking (`remote`); animations from `.vrma` and animated `.glb` files
  (`animation`, seen raising an arm on a VRM 0.x avatar). VMC and the
  phone were never tried against a real sender. "VR Mode" is VMC in for
  now (Virtual Motion Capture or SlimeVR in between), not SteamVR read
  directly.
- **Not built: YouTube chat without signing in.** It means calling the
  address YouTube's own page uses while passing for a browser; trying
  that out was refused as unauthorized access, so it was left. Needs the
  user's decision, or an official way.

- **1.9.0** (2026-12-03): MMD models (.pmx) and Unity packages as avatars,
  Arktoon's toon shading kept, sway for hair and tails, unnamed face shapes
  found by what they move, the camera by mouse, hips that move in
  animations, Kick follows and subs, triggers that switch avatars, and a
  recorded hotkey.
- **1.8.0** (2026-12-02): a headset and its controllers read straight from
  SteamVR (`steamvr`: SteamVR's own library loaded from where it's
  installed, asked through its C function table; background app, nothing
  drawn in the headset). Head turn and controller hands only. Never run
  against SteamVR: this PC has none installed, so even loading its
  library is untried. Left: palm turn and fingers from controllers, waist
  and foot trackers without VMC, blinking while the headset is on, a
  headset without SteamVR (OpenXR).

## Next (after 1.0)

Asked for on 2026-12-02, first of all: a **First-run wizard** (webcam,
microphone, output with pros and cons and a recommendation, look, online
switches, where to find avatars and props; as plain as possible), then a
real **installer** (into Program Files\Snapera\Snapera Live, with room for
other Snapera apps; a new version installs over the old one). Raw camera
should also stop the avatar and scene while it's on.

Agreed on 2026-11-30/12-02, ahead of the list below: converted characters' rest
pose (done, 1.2.9), FBX and zip import (done, 1.3.0-1.3.1), then the
face-shape mapping editor (next). The README's Roadmap section is the
public version of this list: keep the two in step.

Asked for by the user on 2026-11-30, after the first Reddit feedback. In
this order:

1. **YouTube**: (idle spending cut in 1.6.0) a
   no-sign-in fallback (reading chat the way the web page does) when the
   allowance runs out or the person would rather not sign in.
2. **Tracking and controls**: hands stiff when reaching for the desk; an
   expression/blendshape mapping editor; lighting controls; free camera;
   custom animations (.vrma, .glb clips); backgrounds/environments (an
   image or a room behind the avatar).
3. **More ways to track**: VMC protocol in and out (covers iPhone ARKit
   apps, VSeeFace, SlimeVR, other mocap); direct iPhone face tracking
   (iFacialMocap / VTube Studio format) with ARKit "perfect sync" models.
4. **VR Mode**, in Live after all (not a separate app): its own section
   and its own VR scene, in place of the regular scenes while on; headset,
   controllers and trackers through SteamVR, full body. Can't be tested
   without a headset: the user tests.
5. **Control from outside**: keys and a local address that set off
   triggers are in (1.6.0), and a scene, pose, prop, animation, avatar
   or switch directly by address (1.16.0), and a Stream Deck plugin
   (1.17.0, untested on a real Stream Deck).
- Also open: logging short freezes; Sketchfab sign-in (waiting on
  Sketchfab); pixiv's approval for VRoid Hub; Google verification and a
  larger YouTube allowance (the user applies).
- A short demo video and better screenshots for the itch page (the user).

Left out on purpose: custom Unity shaders and physics (Unity only), MMD
models (convert to VRM), a modding SDK (it's open source).

## Not planned

- **Mouse buttons and keyboard keys** on the avatar (fingers clicking and
  pressing the real keys): dropped by the user (0.45.1).

Avatar expressions and emotes (from hotkeys, triggers or detected from the
face): the face cutouts show the real face. GIF stickers / post-processing /
MP4 recording, a real-face AR filter mode, rule-based automation, an AI chat
avatar, multiplayer collab.
