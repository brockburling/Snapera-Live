# Snapera Live changelog

Version numbers: a major change raises the second number (0.1 → 0.2);
a smaller UI or behavior change adds or raises the third (0.1 → 0.1.1).
The version shows in the top-left corner, after "live".

Until 0.10.0 Snapera was one app, with Create inside it; those entries are
kept below. Create's own changes since then are in
`../Snapera Create/CHANGELOG.md`.

## Untested features

Some features were written without the hardware or the other program to
try them on. They're in the app and may work, may half work, or may not
work at all. Each is marked **Untested** below. If you try one, please
say how it went: https://github.com/brockburling/Snapera-Live/issues

- **The finer face** (1.18.0): the numbers pass their tests, but no
  face was in front of a camera for it, and no phone or other program
  sent it. How well a webcam tells a frown, a crooked smile, a mouth
  pulled sideways or wide eyes from an ordinary face isn't known yet;
  the amounts may need tuning. Not yet seen on an avatar in the window.
- **VR headsets through SteamVR** (1.8.0): never run with SteamVR or a
  headset.
- **VMC in and out** (1.7.0): never run against VSeeFace, VirtualMotion
  Capture, SlimeVR or any other VMC program.
- **iPhone face tracking** (1.7.0): never run against the iFacialMocap
  app.
- **Kick follows, subs and gifted subs** (1.9.0): no channel to try them
  on. Kick chat commands are tested.
- **Triggers on a key pressed while another program has the keyboard**
  (1.6.0). The key recorder, and the local address opened in a browser,
  are tested.
- **YouTube's slower checking while nobody chats** (1.6.0): not watched on
  a live channel.

## 1.20.0

Lighter on your PC, and a lot of small things put right.

- **About half the processor use**: with face tracking on, Snapera took
  about a whole processor core where it was measured, and now takes a
  little over half of one. It also shows each frame sooner.
- **Webcams that send compressed pictures** (many do at 1080p) take less
  than half as long to read.
- **Less graphics memory**: upscaling only takes what it needs while it's
  on, and Find avatars and props lets go of the pictures of earlier
  searches.
- Snapera no longer holds a silent sound stream open on your speakers, or
  watches for game controllers.
- **Your settings are safe if the power goes**: a spare copy is kept, and
  used if the settings can't be read. Before, Snapera started over with
  none of your avatars' setups.
- **Switching avatars while a trigger is showing a scene, pose or prop**
  puts that avatar's things back first. They used to end up on the new
  avatar. An avatar chosen while a trigger is visiting another one also
  keeps its own triggers.
- **YouTube** waits for the internet instead of asking you to sign in
  again, at the start and during a stream.
- **Twitch and Kick** say when they're reconnecting, and don't take longer
  and longer to come back over a long stream.
- **Your microphone is used again when you plug it back in.** The default
  one stands in for it while it's gone.
- With your face from a phone, VR or another program, lip sync set to
  help only when your face is lost now waits its turn, and the status at
  the top says your face is found.
- The status at the top no longer says "No microphone" for the first ten
  seconds: Snapera only waits a moment before it listens.
- A damaged picture from the webcam is passed over. It used to start the
  webcam again.
- "Searching" no longer stays on after a search is changed halfway.
- Adding a .gltf prop copies only the files it needs, not everything in
  the folder it's in.
- The picture shown while Snapera starts is on the monitor Snapera was
  last on, not always the main one.
- **Websites can't use Snapera's local address**: programs, a Stream Deck
  and pages on this PC can, but a website open in your browser can't
  switch your avatar or see what's in your library.
- Processor use for tracking (Output, under Speed) is now Low, Medium or
  High.

## 1.19.1

- **Minimize to tray**, in Settings under General: minimizing puts Snapera
  away as an icon by the clock, and your avatar keeps going. Click the
  icon to open Snapera again, or right-click it to quit. Starting Snapera
  while it's in the tray opens the one that's running.
- Snapera remembers that its window filled the screen. It sometimes
  forgot.

## 1.19.0

A new look, and everything in a clearer place.

- **A new Home page**: five short steps from nothing to live, what's
  already done, and a button for the next one. Snapera opens there until
  you're set up, and on the page you left after that.
- **Setup runs once more for everyone** after this version, also if you
  set Snapera up before. What you've already set stays, and you can skip
  it. After that it stays out of your way, unless you choose Run setup
  again in Settings.
- **Fewer places to look**: the menu is in three groups (your avatar,
  tracking, streaming), each page says at the top what it's for, and long
  pages are split into tabs. Settings most people never need are folded
  away. Collision is now "Bumping into things", with the props.
- **Plain words everywhere**: every label and message was gone over. The
  long explanations moved behind a small "i" next to a setting.
- **The look**: softer shadows, icons, pages that fade in, tabs that slide,
  a light theme whose cards are properly light. Less motion, in Settings
  under Look, stops the movement.
- **The top bar** says in one place whether Snapera sees and hears you.
  Click it for the webcam, face, voice and output. The switch for your
  own webcam's picture is now simply called Webcam.
- **Search results have their names back**: they were drawn in black on
  black.
- Finger joints are called tip, middle and base, instead of distal,
  intermediate and proximal. Numbers no longer read "-0".

## 1.18.0

More of your face on the avatar.

- **A frown.** The camera now sees the corners of your mouth drawn down,
  each side on its own.
- **A crooked smile and one brow at a time.** On avatars with a shape
  for each side (ARKit's names, which Snapera Create's avatars have),
  a smile can be more on one side, and each brow goes down on its own.
  Before, both sides always did the same.
- **The mouth pulled to a side, and eyes opened wide,** from the camera
  too, on avatars that have those shapes.
- **Everything an iPhone measures.** With iFacialMocap, or a program
  sending ARKit's shapes over VMC ("perfect sync"), the rest comes
  through as well: puffed cheeks, tongue out, squints, sneers, the jaw
  to a side, pursed and rolled lips, 34 shapes in all, each moving the
  avatar's shape of the same name. Brows over VMC are read now too.
- **A switch for it**: Tracking, "Finer face". It follows the Strength
  slider with brows and smile, and the face cutouts hide what's under
  them as before.

An avatar only shows what it has shapes for. Snapera Create's avatars
have the frown, the two smiles and the two brows.

**Untested**: see the list at the top.

## 1.17.4

- Browse: a site whose own server is busy or down (Sketchfab answered
  "504" for a while) is asked once more after two seconds before it's
  shown as a problem, and then says so plainly: "isn't answering right
  now … try again in a little while", not "refused (504)". The other
  sites' results show as before.
- Browse, More places: BowlRoll is gone. It only shows its latest few
  models and is hard to find anything on.

## 1.17.3

- **The FBX, MMD, Unity package, glTF and zip converters are now shared
  with Snapera Create.** Both apps have the same ones built in, so an
  avatar comes out the same whichever app adds it. Nothing changes in
  how adding works here.
- **Fixed: with both apps installed, Live couldn't open Snapera Create**
  (or send it an avatar). Each looked for the other beside itself, and
  left its messages in a folder an installed copy can't write to. Now
  each finds the other in its own folder under Snapera, and they talk
  through %APPDATA%\Snapera.
- **Uninstalling checks for Snapera Create.** While Create is
  installed, nothing the two apps share is touched. When Live is the
  last Snapera app, it asks once whether to also remove the look
  settings they share. Your library in Documents\Snapera always stays.

## 1.17.2

- An avatar whose file can't be read no longer holds Snapera up at
  start: the window waited for it to finish loading, which it never
  does, until it gave up after 30 seconds. Now it opens as soon as the
  rest is ready (0.4 s with a broken file here), and above the output
  it says "This avatar couldn't be read: pick another in Avatar & pose"
  (the reason when you point at it) instead of "Loading avatar…" for
  ever.
- The log says how long the window took to show.

## 1.17.1

- Browse, Smithsonian: each of its objects is looked up once per run
  of Snapera, not on every search. The ones it has taken away were
  looked up again each time, and each filled the log with a warning
  (dozens per search); now one line says how many were left out.
  Searches after the first are quicker too.

## 1.17.0

- A Snapera plugin for Elgato's Stream Deck app, built into Snapera:
  turn on Stream Deck in Triggers, "Keys and other programs" (or on the
  new Stream Deck page of the setup wizard), and "Install the plugin"
  hands it to the Stream Deck app. Its one button can set off a trigger,
  load a scene or take its pose, show or hide a prop, play an animation,
  switch avatar, or turn one of the avatar's switches or pieces on or
  off, each picked from Snapera's own lists on the button's settings.
  Buttons for a prop, a switch or a piece light up while it's on; a
  press that can't reach Snapera shows Stream Deck's warning. It needs
  the Stream Deck app 5.0 or newer (made as an older-style plugin so
  that it runs on 5, 6 and 7), and Snapera running.
- Snapera tells whether the Stream Deck app and the plugin are on this
  PC (it looks again every few seconds), and offers "Update the plugin"
  when its own is newer.
- The Stream Deck switch opens the local address by itself, without
  "Allow"; the address also answers /status (what there is to pick from
  and what's on) for the plugin.
- **Untested** with a real Stream Deck: there's none here to try it.
  Its buttons and settings page were tried in a browser standing in for
  the Stream Deck app and for Snapera (`stream-deck/check.py`).

## 1.16.1

- A Camera lock of its own, beside Avatar lock and Scene lock above the
  output (and on the Framing card). Locked, the camera can't be turned,
  slid or zoomed by mouse over the picture, and its Framing sliders are
  greyed out; loading a scene still brings that scene's camera. Before,
  moving the camera by mouse was stopped by Scene lock, so props and
  camera couldn't be locked apart. Each avatar's scene keeps its own.
- The long line of drag and scroll hints above the output is gone, to
  make room for the three locks; the same hints are in the shortcuts
  at the bottom of the picture, which leave out the camera's while
  it's locked.

## 1.16.0

- Other programs can ask for one thing directly, with no trigger to
  make for it: a scene, a scene's pose, a prop, an animation, another
  avatar, or one of the avatar's own switches or pieces, by its name.
  The same local address as for triggers, with "trigger" changed:
  `http://127.0.0.1:47633/prop/Mug/hide`, `/scene/Desk`,
  `/switch/Hat%20off/on`. A prop, switch or piece goes the other way
  each time unless /show, /hide, /on or /off is added. A switch can be
  asked for by its own name or its English one. What was done, or why
  it couldn't be, shows in the triggers' list of recent events. The
  address is only reachable from this computer and only while "Allow"
  is on, as before. Tried from a browser and it works; not yet from a
  Stream Deck.

## 1.15.6

- Tracked hands sat too low. Hand calibration put a hand held beside
  your face at the avatar's shoulder height; it now puts it a quarter
  of an arm higher, beside its face. **Calibrate hands again** to get
  this: a calibration saved before keeps the old, lower fit.
- Hands' heights are stretched to the avatar's own build: on one whose
  face is high above its shoulders for its arms (a big head on short
  arms), a hand by your face is by its face, not by its chin.
  Person-like avatars barely change. **Untested** on a tracked arm.

## 1.15.5

- An arm stays where it is for about half a second after tracking loses
  its hand, and only then goes back to the pose; it also takes over and
  gives back a little more gently. Tracking drops a hand for a moment
  fairly often (at the edge of the picture, most of all sitting close
  to the camera), and the arm used to start down at once and be
  snatched back. **Untested** on a tracked arm.

## 1.15.4

- Tracked hands came together, and crossed, while yours were still
  well apart: they looked pulled to each other. A wrist is placed in
  arm lengths from its shoulder, and on an avatar whose shoulders are
  nearer together for its arms than a person's (or after a hand fit
  that moved everything inward) the two arms' places overlapped. On
  one avatar the hands met with real hands 35 cm apart. Inward of the
  shoulder a wrist's place is now scaled to the avatar's own shoulders,
  so its hands meet when yours do. Worked out from the avatar's
  measurements and a log of tracked hands; not yet seen on a tracked
  arm.
- The log notes when hands are found and lost, a hand that jumps, and
  two hands tracked in nearly the same place.

## 1.15.3

- Tracked arms spun round as they moved. A forearm twists only so far
  each way; a hand tracked past that was put at whichever limit was
  nearer, and which one was nearer kept changing as the arm moved, so
  the forearm swung most of a turn from one to the other and back. It
  now stays at the limit it's at, and when a hand really is turned
  right over the forearm follows quickly, not at a jump. A test that
  sweeps a hand across the body showed jumps of over a third of a turn
  before, and none after; not yet seen on a tracked arm.

## 1.15.2

- Props downloaded from the Smithsonian or Poly Haven weren't in the
  library's prop list unless they were added to the scene right after
  downloading. They're kept in a folder of their own inside their
  site's folder, one level deeper than the list looked. It looks there
  now, so ones downloaded before show up too.

## 1.15.1

- Browse, Smithsonian: its scans had no pictures. Their pictures were
  looked for in the wrong part of each scan's description; they're
  found now.
- Its search also still lists about a hundred scans it has since taken
  away (downloading one failed), all at the start of the full list.
  Those are left out, so about 1,250 are shown.
- Smithsonian scans have a 3D preview, like Poly Haven's. (It said
  their downloads need a sign-in, which was never true.)

## 1.15.0

- Avatar switches can change materials, not only shapes and pieces: a
  Unity package's menu switch that swaps a material or changes one of
  its settings (glowing eyes, a see-through body) now does that here
  too. Tried on one lilToon avatar: the swaps happen, but effects
  Snapera has no shader for (fur) look the same on and off.
- A trigger that switches to another avatar for a while no longer makes
  the Triggers page show that other avatar's triggers: it keeps showing
  the ones of the avatar you started from, until the visit ends.
  **Untested** by hand.
- Hands tracked in front of the face are kept out of the head: the arm
  stops short of it, scaled by the avatar's own arm length and head
  size, so short-armed avatars don't push a hand through their face.
  **Untested** by hand.
- A Unity package whose prefab is a variant made straight from the
  model file (no prefab in between) is read too. **Untested**: no such
  package to try.
- Browse: paid Sketchfab models say "Find it on Fab" and open a search
  for them on Fab, where Sketchfab's store moved.
- Browse, Smithsonian: with nothing typed it now lists every scan
  (over a thousand), not the dozen a default word matched.

## 1.14.2

- The microphone is first opened ten seconds after Snapera starts, not
  at once. On one PC with a mixer program's virtual microphone (Elgato
  Wave Link), Snapera starting made the microphone crackle in every
  program until Snapera's listening was stopped and started again;
  started again later, it didn't crackle. So the guess is that opening
  it during the busy first seconds is what does it. A **trial**: not
  yet known to cure it. Voice lip sync starts those ten seconds later.

## 1.14.1

- A Voice switch in the top bar, beside Face cutouts: voice lip sync on
  and off without opening Tracking. Off, Snapera doesn't listen to the
  microphone at all.

## 1.14.0

- Triggers can turn one of the avatar's own switches on or off (hat off
  on a chat command or a key), and show or hide one of its pieces. With
  a time, it goes back after. They're of the avatar in use: on another
  avatar the trigger does nothing unless that one has a switch or piece
  of the same name. **Untested** by hand: it builds and its tests pass.
- Browse, Price: Paid showed Sketchfab's free models too, each with a
  "Buy on its site" button. Sketchfab's search stopped telling what's
  for sale (asked for it, it answers with everything), so each model is
  now told by its license: only ones with a store license are shown as
  paid. There are far fewer of those than the list made it look.

## 1.13.1

- Parts: Japanese names of an avatar's switches, menus and pieces are
  shown in English with the name as written after it in brackets ("Hat
  off (帽子オフ)"). It's a list of the words avatar makers use, kept in
  the app (nothing is sent anywhere), not a translator: a katakana word
  that isn't on it is spelled out in Latin letters, and any other word
  that isn't stays as written.

## 1.13.0

- Parts (Avatar & pose, under Facing): every piece an avatar is made of
  has a switch to show or hide it. For any avatar with more than one
  piece. Each avatar keeps its own; "As it came" puts everything back.
- An avatar from a Unity package brings its own switches there too, read
  from its VRChat menu: hat off, armor off, and the like, under the
  menus they were in. They hide parts or set shapes as the avatar's
  maker made them to. On one avatar eight were found, and hat off and
  apron off were seen to work. Switches that swap materials or move
  bones aren't read. They can't be set off by a trigger yet.
- Parts a Unity package has switched off come in switched off, and
  shapes it has set come in set. **Untested**: the avatar tried has
  neither.
- A Unity package with several versions of an avatar (dressed, bare,
  T-pose) asks which to add, like a zip with several characters. Seen:
  the four versions of one avatar listed. Each is named for its version.
- Unity packages: an avatar's eyes are the bones its own settings name,
  and turn as far as they say (on the one tried: 7° across, 5.5° down,
  8° up, where Snapera's own is 10° each way). **Untested** by eye.
- Names in Japanese, Korean and Chinese show as written, not as boxes:
  Windows' own fonts for them are used for the letters Snapera's font
  lacks.
- The log says which of a Unity package's prefabs was read, whether it
  was a variant, and what it had (sway settings, collision shapes), to
  tell what happened when one comes in right or wrong.

## 1.12.0

- Unity packages: a VRChat avatar's face shapes are read from its own
  settings (which shape is each mouth sound, which is the blink), so
  they're found whatever their maker called them. On one avatar this
  found a blink with a Japanese name that names alone had missed.
- A face with two shapes for the same sound (VRChat's "vrc.v_aa" and a
  "mouth_a" beside it) used both and opened its mouth twice as far. One
  is used now, VRChat's own first. For every character made into an
  avatar; ones added before need adding again.
- The Shading sliders work on plain (non-toon) materials too: moved off
  100, such a material is shown toon-shaded with its color and pictures
  kept, and it's the plain one again when both are back at 100. Seen on
  one avatar. It looks brighter toon-shaded than plain: toon materials
  don't take the scene's shine and roughness.
- Unity packages: a prefab that only lists changes to another prefab (a
  "variant") is read with those changes made: its materials, its bones'
  poses, what it adds to sway. And of several prefabs for one model, the
  one with the most set up to sway is used. **Untested** on a real
  package (neither of the two tried has a variant); a variant made
  straight from the model's file still falls back to names.
- Sway is kept out of the body: the shapes set up for that are read
  from Unity packages (PhysBone and Dynamic Bone colliders, balls and
  capsules) and from VRM 1.0 avatars, and hair and tails are pushed out
  of them. **Untested** on a real avatar: neither package tried has
  any.
- A new prop made far too big or too small (a museum scan measured in
  millimeters) comes in a meter long, or 20 cm for a tiny one, instead
  of filling the scene or vanishing. A Smithsonian chair 957 units tall
  comes in a meter tall. Props already added aren't changed.

## 1.11.1

- Triggers: Copy, beside Delete on the selected trigger, makes another
  just like it, right under it and picked, ready to change. The copy
  has the same key or command, so both go until one is changed.
  **Untested** by hand: it builds and the button is there.

## 1.11.0

- Shading, per avatar (Avatar & pose, Facing, under Sway): how dark the
  shaded side of its toon materials is, from lit flat (0) through as
  made (100) to deep (200), and how hard the line between light and
  shade is, from a soft fade (0) to a cartoon line (200). For any
  avatar with toon materials: VRM avatars, and characters made into one
  with their toon shading kept. Seen on one avatar at 0, 100 and 200.
  Plain (non-toon) materials aren't changed by it.
- lilToon materials with their shadows off come in with a darker,
  crisper shade than before. Avatars added before need adding again for
  that; the sliders work on them as they are.

## 1.10.2

- Sway pulled every swaying part of a converted character (and of a VRM
  1.0 avatar) back toward the wrong direction: along the bone it hangs
  from, not to where the part was made. A tail stood straight up the
  back, ears lay flat, hair streamed out sideways. Snapera runs these
  springs itself now and they settle where they were made. Seen on one
  Unity-package avatar, front and side; nothing needs adding again.
  VRM 0.x avatars are as before.

## 1.10.1

- Unity packages: the bones that sway are posed as the package's prefab
  has them, not as the model's file drew them. One avatar's tail is
  drawn straight up in its file and curled down by its prefab; here it
  stood straight up, through the head. Avatars added before need adding
  again.
- Browse, "More places": only places whose things aren't found in Browse
  already (BOOTH, Niconi Solid, BowlRoll, Mixamo). Quaternius, Kenney
  and KayKit are gone from it (they come through Poly Pizza), and so is
  the second BOOTH button above the results.

## 1.10.0

- Browse searches the Smithsonian's 3D scans too: museum objects
  (statues, fossils, furniture, spacecraft), free for any use, no
  account. They come in as props. Tried: searching, the tiles' pictures,
  and downloading and unpacking one; how one looks placed in a scene is
  **untested**. Some are scanned without color, and many are far bigger
  or smaller than life until resized.
- Browse has a "More places" list: BOOTH, Niconi Solid, BowlRoll,
  and Mixamo, with what each has and a button to open it. None of them lets a program search it, so they open in
  your browser; what you download there goes in with Add avatar or Add
  prop, zip and all.

## 1.9.4

- The camera, lights and background are each avatar's own now, like its
  pose and placement: turning the camera for one no longer turns it for
  the others. An avatar keeps its own from the first time you switch
  away from it; one not used since this version starts from whatever is
  set when you switch to it.
- Sway read from PhysBones is calmer: more drag (full "spring" there
  left almost none here, and hair and ears whipped about) and less
  gravity. Avatars added before need adding again to get it.
- lilToon materials with their shadows off: the soft shade is darker and
  covers more, so the avatar reads less flat.

## 1.9.3

- Unity packages: an avatar set up with Dynamic Bone or VRChat's
  PhysBones sways as it was set up to: the same bones, and how stiff,
  heavy and springy each is, as near as VRM's springs come. Before, the
  bones were picked by their names and all moved alike. Tried on two
  avatars for which bones and what settings are read; how the swing
  looks next to VRChat's is **untested**. Colliders aren't read, and a
  prefab that only lists changes to another (a "variant") falls back to
  the bones' names.
- A zip or Unity package with more than one character in it asks which
  to add, or adds them all. Cut-down versions (for Quest, fallbacks) are
  left out of the list when there's a full one.
- lilToon: a material with its shadows switched off gets a soft shade in
  its own shadow color instead of being lit flat, which looked like a
  paper cutout here.

## 1.9.2

- A zip with a Unity package inside it (how most Booth avatars come) is
  added like any other: before, it gave "there's no model in it Snapera
  can use".
- Unity packages: each material is now the one the package's own prefab
  gives that part of the model, not only one with the same name, and it
  brings its color picture when the model's file named none. Tried on a
  lilToon avatar whose materials had other names than the model's: all
  four are found now (one was, before).
- Unity packages: Unity-chan Toon Shader 2 materials keep their toon
  shading too (shade color, where it starts, outline). Tried on one
  avatar.
- lilToon: an outline that is switched off stays off.

## 1.9.1

- Sway, per avatar (Avatar & pose, Facing): how much its hair, tails and
  cloth swing, from held still (0) through as made (100) to loose (200).
  For VRM avatars with spring bones too. **Untested** by hand.
- Unnamed face shapes: a smile is found too (the shape that lifts the
  mouth's corners), and the brows' up and down where a character has
  shapes that move both brows together. Tried on one character: it found
  the smile, and no brow shapes.
- Unity packages: materials made with lilToon or Poiyomi Toon keep their
  toon shading as well (shade, outline, rim light, glow). **Untested**:
  written from those shaders' setting names, with no package to try.
- The face-shape list shows ten rows, never fewer than five, and the bar
  under it drags it taller or shorter.

## 1.9.0

- Overwolf's and OBS's capture hooks are kept out of Snapera. They
  were being loaded into it through the graphics system whether or not
  those programs were running, and were inside it at every freeze on
  record; the earlier way of keeping them out wasn't working.
- The log says which other programs are hooked into Snapera (overlays
  and recorders, which can stall it): half a minute after starting,
  whenever that changes, and when the window freezes.
- Face shapes without names are found by what they move: a character
  whose blink and mouth shapes Sketchfab left unnamed gets them linked
  when it's made into an avatar (blink, each eye's wink, and the mouth
  for a, o, u and i). A guess: the face-shape editor shows what was
  picked and can change it. Add such characters again to get it. Tried
  on one character.
- Unity packages: add a .unitypackage like a zip and Snapera takes the
  model and its pictures out of it. Materials made with the Arktoon
  shader keep their toon shading (where light turns to shade, how dark
  and how sharp, outline, rim light), as VRM's own toon shading. Other
  shaders' settings and the bone settings aren't read. Tried on one
  package.
- Browse: each tile says what kind of file the download is (glTF, GLB,
  VRM) above its button. "Only avatars with face expressions" and
  "Sketchfab: only animated characters" start switched on, and stay as
  you leave them. With the face filter on, a line says how many
  downloaded characters it leaves out for having had no face, with
  "Show them".
- MMD models: add a .pmx (or the zip it came in) like any character.
  Snapera reads it itself and makes it into an avatar: the mesh, bones,
  face shapes (blink, wink, あ い う え お) and pictures (.bmp and .tga
  too). What MMD's physics moved (hair, skirts) sways on springs. Not
  read: .pmd, IK, sphere and toon pictures, edge lines. A note reminds
  you that many MMD models forbid converting or sharing. Tried on one
  real model.
- Sway for characters made into avatars: bones named for hair, tails,
  ears, skirts, ribbons, capes and the like swing as the avatar moves.
  Add a character again to get it. Tried on one real character.
- Browse: Sketchfab characters tagged "mmd" are among the avatars.
- A trigger can switch to another avatar ("Switch to another avatar"),
  play an animation on it once it's there, and, with a time under
  Lasts, bring back the avatar you had.
- Browse: "Sketchfab: only animated characters" (Sketchfab can't be
  asked for a skeleton, but can for an animation, and those nearly
  always have one). "Only avatars with face expressions" asks Sketchfab
  for the face-shape tags alone (blendshapes, shapekeys, ARKit, visemes;
  VRChat and VRM brought too many without) and leaves out characters
  you've downloaded that had none. The "From" list's names no longer run
  into their "only" buttons.
- The camera's mouse controls are in the legend under the preview.
- The camera by mouse, over the preview: hold the right button to turn
  it round the avatar, the middle one (or Shift and the right) to slide
  it, Shift and the wheel for nearer and farther. It sets the scene's
  Framing, so it's saved with scenes and undone with Ctrl+Z.
- Animations move the hips too: a walk walks, a jump leaves the ground.
  Sized to the avatar, starting from where it is; it goes back to its
  place when the animation ends.
- Kick: follows, subs and gifted subs set off triggers ("Kick: a
  follow", "a sub", "gifted subs"), and "Any platform" subs and gifts
  count Kick's too. Kick doesn't say who followed. **Untested**: written
  from how Kick's own page is told of them, with no channel to try on.
- Triggers are each avatar's own: a trigger belongs to the avatar it was
  made on, and switching avatars switches the triggers. "Import from…"
  on the Triggers card copies another avatar's triggers to this one.
- A trigger's hotkey is recorded, not typed: click the Hotkey box and
  press the key. It warns when another trigger has the key, when Snapera
  uses it itself (F1, H, T, C, R, Ctrl+Z), and for a letter or digit
  alone. Snapera's own keys and the triggers stay quiet while recording.
- Painted-on eyes and other see-through layers lying on the skin
  (characters from Sketchfab and the like) bend with the skin under
  them: hung on the head alone, they sank into a face that also bends
  with the neck, and the eyes vanished when you leaned. Add such
  characters again to get it.
- Characters from FBX: an outline shell (a bigger copy of the body,
  facing inward) is drawn from the inside only and black; drawn from
  both sides it hid the whole character in grey.
  A picture with holes or soft edges in it (painted-on eyes) is drawn
  see-through. And when one material is left without a picture and one
  color picture beside the FBX is asked for by nothing, they go together
  (some files name no picture for the body).
- Browse: something downloaded and then removed can be downloaded again
  without restarting.
## 1.8.0

- Animations have Remove (Avatar & pose, Animations): the file goes to
  the Recycle Bin, after asking.
- One Triggers section (it was "Stream triggers"): triggers on a key and
  the switch for other programs moved there from Settings, and "+ Add
  trigger" offers "A key on your keyboard (or another program)" next to
  the stream ones. Settings has no triggers any more. **Untested** with a
  key pressed in another program.
- Voice lip sync hears consonants: the mouth closes for "p", "b" and "m",
  and narrows for "s", "sh" and "f", on every avatar. Avatars with
  lip-sync shapes for them (VRChat's "vrc.v_ss" and the like, Oculus'
  "viseme_SS") show those; the face-shape editor can assign others by
  hand. Camera & output's Voice card has the switch ("Consonants", on).
  Rough by nature: it's told from sound alone. Also "th", the hums "n"
  and "m", and "r"; and a lip-sync set's "sil" shape is shown while
  nothing is said.
- The camera (Framing), the lights and the background are part of the
  scene: their cards moved from Camera & output to Scene, they're saved
  with a scene and come back when it's loaded (by hand or by a trigger),
  and Ctrl+Z undoes changes to them. Scenes saved before keep whatever is
  on screen until they're saved again.
- A trigger that plays an animation "for N seconds" stops it then (and
  plays a shorter one again and again until then); it ran to its end.
- Head movement, per avatar (Avatar & pose, Facing): how much of your
  head's turn the avatar's head makes, for one whose head pokes through a
  helmet or a hood at the far ends.
- Characters from FBX: color pictures are found under Sketchfab's names
  too ("…_Albedo" for a "…_Diffuse"), anywhere in the zip, and by a
  material's other pictures when it names no color picture; a material
  called glass is see-through. Add such characters again to get it.
- **Untested.** VR headsets, read straight from SteamVR: Tracking, "VR headset
  (SteamVR)". The headset turns the avatar's head and the controllers
  move its hands, with no program in between. Every headset that runs
  through SteamVR: Valve Index, HTC Vive, Meta Quest (Link, Air Link,
  Steam Link, Virtual Desktop), Oculus Rift, Windows Mixed Reality, Pico,
  Apple Vision Pro with ALVR. SteamVR has to be running; Snapera uses the
  library SteamVR itself installs and shows nothing in the headset.
  Fingers, the turn of the palm, and waist and foot trackers aren't taken
  (body trackers: through VMC). Written without a headset to try it on.
- Browse: "Hidden: N that couldn't be made into avatars · Show them
  again" brings back the characters hidden for failing (some of them can
  be used anyway since 1.5.0).
- A zip that's still downloading, or cut short, says so when added,
  instead of "Could not find EOCD".
- Kick is among the online features (Settings, and the setup's Online
  page): switched off, Snapera doesn't connect to it. A platform switched
  off there isn't shown under Stream triggers at all.
- Settings showed "Sign in to Sketchfab" and "Sign in to VRoid Hub" to
  someone signed in (it only knew while Browse was open). It now says
  who's signed in, with Sign out.
- VR has its own section in the list on the left (the headset, body
  trackers by VMC, Mirror). iPhone face tracking stays under Tracking.

## 1.7.0

- Stream triggers: Twitch and YouTube are one section now, with Kick. One
  list of triggers for all of them, and a trigger can go for every
  platform at once: "Any platform: a chat command", "Twitch and YouTube: a
  new sub or member", "…: gifted subs or memberships".
- Kick: type your channel's name and Snapera listens to its chat, with no
  sign-in (the public feed Kick's own page uses). Chat commands only;
  follows and subs aren't heard.
- **Untested.** VR and body trackers: Tracking, "Other trackers and VR". Snapera
  receives the VMC protocol (port 39539), so a headset, controllers and
  trackers move the avatar through Virtual Motion Capture or SlimeVR, as
  do VSeeFace, Warudo and mocap suits. It can send its own pose the same
  way. Bone turns only: where the body stands isn't taken.
- **Untested.** iPhone face tracking: the iFacialMocap app's face (Apple's 52 shapes
  and the head's turn) in place of the webcam's.
- Animations: Avatar & pose, "Animations". Add `.vrma` files or a `.glb`
  with an animation in it; they play on any avatar, once or looped, over
  tracking, and a trigger can play one ("Play an animation").
- None of the four above could be tried against the real programs,
  devices or files when written: their formats are tested, how they look
  on an avatar is not. "Mirror" swaps left and right if a tracker comes
  out the wrong way round.

## 1.6.0

- **Untested.** Keys: a trigger can go when you press a key ("Ctrl+Shift+1", "F13",
  "Alt+Numpad5"), whichever program has the keyboard: load a scene, take a
  pose, show or hide a prop, for a while or for good. Settings, "Keys and
  remote control".
- **Untested.** Remote control: switched on there, other programs on this computer can
  set off any trigger by its name by opening
  `http://127.0.0.1:47633/trigger/<name>` (a Stream Deck's Website button,
  a script, a bookmark). Only this computer can reach it.
- Background picture: Camera & output, Background, "Pick a picture…" puts
  a picture behind the avatar in place of the color (png, jpg, webp, bmp).
  It fills the output, cut off where its shape differs, and is kept in the
  library's `backgrounds` folder.
- Camera: Turn, Tilt and Side under Framing move the camera round the
  avatar and slide it sideways.
- Lighting: the key light has a color.
- Browse remembers "Only characters made for avatars".
- **Untested.** YouTube: while the channel isn't live, Snapera looks for a broadcast
  less and less often (every minute and a half at first, every ten
  minutes after an hour), so one left open all day spends about a seventh
  of what it did of the allowance everyone shares. Disconnect and Connect
  looks right away.

## 1.5.0

- Face shapes can be chosen by hand (Avatar section, "Face shapes"): every
  shape the avatar has, each with a slider to try it on the avatar and a
  choice of what it is: blink (both eyes, left, right), the five mouth
  shapes, smile, eyebrows up and down, or not used. For characters whose
  shapes have no names (Sketchfab takes them off) or names Snapera doesn't
  know. Search by name, show one part's shapes, show only the ones in
  use, hide empty ones. "Test" runs through everything the face does,
  one after the other. Kept in the settings for each avatar; the avatar's file isn't
  changed, and "Back to the file's own" undoes it all.
- Characters made into a VRM keep their face shapes again even when none
  could be told apart by name (1.2.8 left those out): the editor above is
  what they're for. (Only where they'd take most of a graphics card's
  memory, hundreds of shapes on a very detailed character, are they still
  left out.) Characters added since 1.2.8 need adding again to get
  theirs back.
- Browse, Sketchfab avatars: only characters made for avatars are searched
  by default (tagged Mixamo, VRChat, VRM or VRoid: nearly always a whole
  human skeleton), instead of everything tagged "rigged". "Only characters
  made for avatars" can be switched off for the wider search.
- Browse remembers the characters that were made into avatars and marks
  them "Worked" (and "has face" where they came with face expressions),
  as it already remembers and hides those that couldn't be.
- A character whose skeleton has a body and a head but not every arm bone
  Snapera looks for can be used anyway: Browse offers "Use it anyway"
  where it said "its skeleton isn't one Snapera recognizes" (without
  downloading it again), and "+ Add avatar" just makes it, saying which
  bones weren't found. Those parts don't move.
- Every section keeps its own place: leaving Browse and coming back, the
  list is where it was left (the sections shared one scroll position).
- Fixed a crash: an avatar with outlines (many from VRoid Hub) stopped the
  program a second after it loaded whenever DLSS or FSR 2/3 were on, and
  again at every start after that. The outline drawing (bevy_mod_outline)
  made its first pass without the motion data those upscalers switch on,
  and the graphics driver refused it. A copy of that crate with the one
  line fixed is in `vendor/` and used in place of the published one.
- Characters made into avatars that then didn't show at all (only the
  empty background): parts carrying mesh data the avatar loader doesn't
  know, such as Sketchfab's extra sets of texture coordinates, were
  dropped whole. That data is now left out when the character is made
  into a VRM. And materials written the older "specular-glossiness" way
  get their color and texture (they came out white). Characters added
  before need adding again.
- Browse: the picture beside the results is sharp for Sketchfab and Poly
  Haven (it was the small tile's picture, blown up).

## 1.4.0

- First-launch setup: a full-window, one-question-a-page setup in place of
  the small welcome card. Camera (with its picture), microphone (with a
  level bar), where the avatar goes (Spout, Snapera Camera or the output
  window, each with what's good and less good about it; Spout is the
  recommended one for OBS), the look, what may go online, and the avatar to
  start with, ending with where things are. Every choice is an ordinary
  setting, "Skip setup" keeps what's chosen so far, and Settings has "Run
  setup again".
- The window's size and place are remembered, with the monitor it was on
  and whether it was maximized. If that monitor is gone it opens in the
  middle of the main one.
- Sketchfab sign-in works: Snapera has its own Sketchfab app now, so
  Browse can download Sketchfab's free models once you've signed in there
  (Sketchfab only gives downloads to signed-in people).
- The Snapera Camera showed nothing (a blank picture in OBS, Discord and
  the rest) whenever the output was set bigger than 1920 by 1080: the
  camera carries at most that, and bigger frames were dropped without a
  word. They're now made smaller to fit on the way to the camera.
- Browse, Avatars: fewer characters that can't be avatars. Sketchfab's
  "rigged" also covers fish, wolves and dragons: those are left out, going
  by the words of their names and tags. And a character that was
  downloaded and couldn't be made into an avatar isn't shown again.
- DLSS (or FSR 4 / 3.1) went back to FSR 1 by itself: closing Snapera
  within a few seconds of starting, or with Raw camera on, was taken at
  the next start for the upscaler having crashed. Closing it in the
  ordinary way no longer counts.
- Raw camera at the top is a switch now, and the avatar and its scene
  aren't drawn at all while it's on.

## 1.3.1

- "Add avatar" and "Add prop" take the .zip a model was downloaded in: it's
  unpacked (a zip inside it too, as Sketchfab wraps originals), the model
  in it is found (.vrm, .glb, .gltf or .fbx) with its textures, and the
  unpacked files are cleared away afterwards. A .rar or .7z inside says so.
- Rigged FBX characters now tested with a real one. Fixed on the way:
  face shapes named like "talk (a)" and "talk (o)" are the mouth, and a
  lone "wink" is the blink; legs named "hip_L"/"knee_L" are found;
  fingers counted from 0 ("index_0") are read right.
- A converted character taller than 2.6 m (was 4 m) is brought to 1.5 m.

## 1.3.0

- FBX files can be added. "Add prop" takes a .fbx and keeps it as a .glb
  (meshes, base colors and their textures: the ones inside the file, or
  the picture files beside it). "Add avatar" takes a rigged .fbx and makes
  it into a VRM like a .glb: bones, skin weights and face shapes with
  their names. Read with the ufbx library (C code, built with the app).
  Not carried over: animations, and textures other than the base color.
  Tested with a model that has no skeleton; a rigged FBX hasn't been
  through it yet.
- A prop that can't be added says why in the library, not only in the log.

## 1.2.9

- Characters built with their arms down (most Sketchfab ones) had them
  folded behind the back once made into an avatar: the app lowers arms
  from straight out to the sides, and theirs were already down. Arms and
  legs are now put straight (a T-pose) when a .glb or .gltf character is
  made into a VRM. Characters added before this need adding again.

## 1.2.8

- "Raw camera" button at the top: the output shows your webcam's own
  picture instead of the avatar (on the Snapera Camera, the OBS window and
  Spout alike), filling the frame. Click again for the avatar. It's always
  off when the app starts.
- Browse, Avatars: Sketchfab was asked for rigged models in a way it
  ignores, so characters with no skeleton were listed too. It's now asked
  for models tagged "rigged". (That's the maker's own tag: a few without a
  usable skeleton can still slip through, and they say so when added.)
- "Add avatar" also takes a .gltf file with its files beside it (what
  Sketchfab's "glTF" download unpacks to: pick the scene.gltf in the
  folder). It's packed into one file and made into a VRM like a .glb.
- Character Creator characters ("CC_Base_L_Upperarm") are recognized, and
  their toes aren't mistaken for fingers.
- Browse loads more results by itself as you scroll toward the end of the
  list; no more clicking "Show more" each time (the button stays for when
  a site has trouble).
- Characters whose meshes sit under a scaled node (Sketchfab's centimeter
  characters) loaded but were invisible. Skinned meshes are now always
  drawn.
- Face shapes that can't be told apart by name are left out when a
  character is made into a VRM (a detailed one can carry hundreds).
- A .glb that's really a zip, or a text glTF, says so instead of "not a
  binary glTF".

## 1.2.7

- Browse starts on "Free", so everything shown can be downloaded here.
  Before, it started on "Any", which also listed Sketchfab models that are
  only for sale (no download button on their page). Pick "Any" or "Paid"
  to see those.
- Rigged characters downloaded from Sketchfab whose bones Sketchfab had
  numbered ("Base_LeftArm_031") weren't recognized ("its skeleton isn't one
  Snapera recognizes"). They are now.

## 1.2.6

- Browse: "From" is now a list of sites to tick. Untick one to leave it out
  of every search (no Sketchfab, say), or click "only" beside one to search
  just that site. What's left out is remembered.
- Removing an avatar or prop from the library also removes the credit note
  Browse saved beside it (both go to the Recycle Bin).

## 1.2.5

- Hands shook and reached toward the camera when they shouldn't: how far a
  hand is from the camera was judged from one bone of the hand, which
  changed a lot from frame to frame (in a test recording it jumped between
  0.57 and 1.06 in two frames, where 1 is level with the face). It's now
  judged from all 21 joints, about twice as steady, and the avatar's hand
  follows it toward and away from the camera more gently than it follows
  across and up and down.
- Because hands now read a little nearer the camera than before, run
  Tracking > Hand tracking > Calibrate once more.

## 1.2.4

- Collision gave up far too much free movement: an avatar sitting close to
  its desk had its body counted as "about to hit the desk" nearly all the
  time (in the test scene 58% of a lean was being held back), and arms were
  pushed about by the chair around them. Collision is now four switches in
  Settings, and only the gentle one is on to start with:
  - Worn props stop at props (on): headphones and hats don't go through
    the desk or monitor.
  - Head and body stop at props (off).
  - Arms and hands avoid props (off).
  - Arms avoid the avatar's body (off).

## 1.2.3

- Collision, smoother:
  - Fixed the snapping: leaning or turning far toward something thin (a
    monitor's edge), the avatar could go through it one frame and be
    thrown back upright the next. The way there is now walked without
    stepping over anything, so it stops at the prop and stays.
  - Coming off a prop glides back over about half a second instead of
    jumping, and an elbow swings round quickly but no longer in one frame,
    with a little slack so it doesn't shake at the edge.
- A selected prop's arrows and circles stay inside the preview when the
  prop itself is at or past its edge.

## 1.2.2

- Sitting in a chair: the avatar leans about freely again. A prop it sits
  or stands in (a good part of its body inside it) is left out of
  collision altogether, for its body and its arms, and that no longer
  flicks on and off (the glitching). A belly against the desk doesn't hold
  it still either; the head and what's worn still stop at the desk.
- Arms and the avatar's own body: an elbow or forearm that would go into
  the body swings out of it, the hand staying where it is.

## 1.2.1

- Fixed: the body (and head) could stop following you entirely. With the
  avatar posed in a chair, or its body against the desk, collision took
  every lean as going further into that prop and held it at none. What the
  body sits in or already touches no longer holds it; the head and what's
  worn on it still stop at the desk. Arms aren't pushed out of the chair
  either.

- Sign-ins show in the Twitch, YouTube and Browse sections only until
  you're signed in (or when one needs attention). After that they're in
  Settings; Twitch and YouTube keep a one-line "Listening to…" status with
  Connect / Disconnect.

## 1.2.0

- A new **Settings** section (in place of Style): what may go online, all
  the sign-ins (Twitch, YouTube, Browse's sites), the app's folders and
  update check, and the look.
- You choose what goes online: switches for Browse, Twitch, YouTube and
  checking for updates, and one to turn them all off. A feature that's off
  makes no connection at all, and its section says so. The first time
  Snapera Live starts, a welcome card asks.
- Check for updates: asks GitHub once at start whether there's a newer
  version and shows a notice with a "Get it" button; there's a button in
  Settings to check by hand. Nothing downloads by itself.
- Collision: an elbow swings clear of a prop at once now. Moving fast, it
  could lag behind and clip through a desk for a moment.

## 1.1.3

- Browse: thumbnails and downloads from the Open Source Avatars sets on
  IPFS (VIPE Heroes, Grifters Squaddies, Halloween Rising, Xmas Chibis)
  are much faster: they come from a quicker IPFS gateway, several at a
  time, with the old one as a backup.
- Started from inside the zip without extracting it, Snapera Live now says
  so at the top of the window. Installing the Snapera Camera that way
  explains what to do instead of seeming to do nothing, and an install that
  fails keeps its reason on screen.

## 1.1.2

- The taskbar shows Snapera's icon from the start: the loading screen has
  it too, and the main window gets it again once it appears.
- Ready for GitHub: the keys for Poly Pizza, VRoid Hub and YouTube are no
  longer written in the code. They come from a `secrets.env` file that
  stays on the developer's PC (see `secrets.env.example`); builds work the
  same. Licensed under MIT.

## 1.1.1

- The look (colors, shapes, glass, sizes) is now shared with Snapera
  Create, in %APPDATA%\Snapera\look.json. It starts as a copy of your
  current look, so nothing changes. Everything else stays each app's own.

## 1.1.0

- Your avatars, props and scenes now live in one place for everyone:
  Documents\Snapera ("Open folder" opens it). Updating or reinstalling
  Snapera Live no longer risks them. The first time, the starter avatar and
  desk are put there, or the library you already had beside the program
  is copied over.
- Settings are in %APPDATA%\Snapera Live for every copy of Snapera Live,
  including the one started with run-dlss.cmd, so they match.

## 1.1.0

- Your avatars, props and scenes now live in one fixed place for
  everyone: **Documents\Snapera**. Updating or moving Snapera Live no
  longer leaves them behind in the old program folder. The first time
  1.1 starts, what's in the program's assets folder (the starter avatar
  and desk, or a library you kept there) is copied over. "Open folder"
  opens it.
- Settings stay in %APPDATA%\Snapera Live; the development start script
  now uses the same settings and library as the installed program.

## 1.0.0

- Snapera Live 1.0: feature complete. Everything from the 0.x versions
  below, with collision (0.46.0) and Browse confirmed working.
- Still to come after 1.0: Sketchfab sign-in in Browse (waiting on
  Sketchfab), VRoid Hub approval by pixiv, and catching short freezes in
  the log.

## 0.46.0

- Collision, a second try, built to hold still:
  - Leaning and turning your head now stops at props: headphones or a hat
    on the avatar don't go into the desk or a monitor, and nor do the
    avatar's own head, hair and chest. The stop is found exactly, before
    the frame is drawn, and stays in the same place however much further
    you lean, so it doesn't shake.
  - An elbow that would go through a prop swings round it instead, easing
    over, and back once there's room.
  - A hand the camera moves is kept out of props, fingers and all. A hand
    resting on its mouse or keyboard keeps its place.
  - Each prop's shape is measured once, in the background, as it loads, so
    collision costs very little while you stream.
- Not yet: props stopping at each other while you drag them, and the arms
  against the avatar's own body.

## 0.45.1
- A fresh install now starts with an avatar and a scene: VIPE Hero #15
  standing in front of a standing desk (both free, credited in their
  .credit.txt files).
- Browse: thumbnails for the VIPE Heroes, Grifters Squaddies, Halloween
  Rising and Xmas Chibis sets now load. Their picture site turned away
  several requests at once; Snapera now asks for them one at a time and
  tries again after a short wait when told to slow down. Downloads from
  those sets do the same.
- Fixed: turning or resizing a prop a hand rests on (a very detailed
  mouse, say) froze the app for seconds each time. Fitting the fingers to
  it now only checks the part of the prop near each finger, and waits until
  the prop has stopped moving for a moment.
- The "mouse buttons and keyboard keys" idea is off the roadmap.

## 0.45.0

- Each avatar keeps its own **face cutout** settings (where they sit on its
  face, how big, hiding its own eyes and mouth…) and its own **tracking
  adjustments** (head strength, mouth and blink strength, mouth shape,
  brows, smile, gaze, hands' reach and Calibrate's hand range, idle and
  body movement), like its scenes, pose and placement already were.
  Changing them for one avatar leaves the others alone.
- Shared by all avatars, since they're about you, your camera and your PC:
  face calibration and how much of your face is cut out, tracking and
  hands on/off, mirrored hands, smoothing, tracking frame rate and threads,
  and the real-mouse options.
- An avatar used before this version starts from the current settings the
  first time it's picked again.

## 0.44.0

- Browse: **a preview**. Click a tile's picture and it shows big where the
  output usually is: in 3D, turning slowly (drag to turn it yourself), for
  Open Source Avatars, Poly Pizza and Poly Haven; the picture for sites
  whose downloads need a sign-in (Sketchfab, VRoid Hub). With its maker,
  license, size, its page, and Download (or Download & convert). The 3D
  view is drawn off to the side: it never shows in the output or in OBS,
  and it's gone (model and all) when Browse closes or on Close.
- Browse: "Sign in to VRoid Hub to search it" is a note again, not a
  warning with Try again.

## 0.43.0

- Browse, Avatars: rigged characters from Poly Pizza and Sketchfab show
  too, with **Download & convert**: they're made into VRM avatars on the
  way in (see 0.42.0). With nothing typed, Poly Pizza shows characters.
- A **Face** filter for avatars: "Only avatars with face expressions"
  leaves out the rigged characters (many have no face shapes).
- **More VRM avatars on BOOTH ↗**: opens BOOTH's VRM 3D characters in your
  browser (BOOTH has no way for apps to search it); add what you download
  with "+ Add avatar".

## 0.42.0

- Rigged characters as avatars: "+ Add avatar" now also takes a rigged
  glTF character (.glb) from Mixamo, Sketchfab, Poly Pizza, games… Snapera
  finds its skeleton and face shapes by their names (Mixamo, VRChat, Unreal,
  Blender, Quaternius and VRoid naming) and saves it as a VRM avatar, sized
  to a person if it was made in centimeters. The Avatar page then says what
  it found (bones, face shapes, no legs). Without face shapes only the head
  and body follow you.
- Browse, Open Source Avatars: the collections kept on IPFS (Grifters
  Squaddies, Halloween Rising, VIPE Heroes, Xmas Chibis, NeonGlitch86) work
  again: their usual IPFS gateways refuse everyone now ("too many
  requests"), so their pictures and files come through Pinata's gateway.

## 0.41.0

- Browse: **Open Source Avatars** (opensourceavatars.com) added for
  avatars: about 3,400 free VRM avatars in 9 collections (the 100Avatars
  series, VIPE Heroes and more), mostly CC0. Search by name, maker or
  collection; Download puts the VRM in your avatars with a credit file.
  Animated (.gif) pictures show too.

## 0.40.0

- Other apps' overlays are kept out of Snapera: game overlays and
  recorders (Overwolf, Steam, Discord, OBS's game capture, frame counters…)
  no longer hook into it. Two short freezes on 2026-11-27 happened with
  three of them loaded. (`SNAPERA_ALLOW_OVERLAYS=1` lets them in.)
- Fixed: after one start that died while setting up Spout's no-copy
  sharing, Snapera copied every frame off the graphics card for good (at
  2560×1440 and 60 fps that's close to 900 MB a second). Now only that one
  session copies; after a minute the next start tries the no-copy way
  again.
- Lighter: Browse's results are only gathered while Browse is open, and
  Spout no longer checks a file on disk every frame.

## 0.39.0

- A splash screen: the Snapera Live art comes up the moment the program
  starts, with a progress bar and what's loading (settings, camera and
  face tracking, graphics, your avatar, its props). The main window
  appears when your avatar and props are in (or after 30 seconds at most).
- The itch.io download opens no terminal window (its log is in
  `%APPDATA%\Snapera Live\logs`). Starting with run-dlss.cmd still shows
  the terminal.

## 0.38.1

- Fixed: Poly Pizza in Browse said "refused (404)". It has no "popular"
  list, so with nothing typed it now searches furniture (or the kind of
  prop picked); "Show more" goes page by page; its pictures (.webp) show.
- When a site refuses a search, that's now written in the terminal and log
  too, not only in Browse.

## 0.38.0

- A log file: everything Snapera writes in the terminal (and the tracking
  lines) also goes to `logs\snapera-live.log` in the settings folder
  (`settings\Snapera Live\logs` when started with run-dlss.cmd,
  `%APPDATA%\Snapera Live\logs` otherwise), so it's still there after
  closing. The last 4 runs are kept as `snapera-live.1.log` … `.4.log`.
  Crashes are written in it too.
- A freeze detector: if the window stops updating for 10 seconds, the log
  says so and a snapshot of what every part of Snapera was doing is saved
  beside it (`freeze-….dmp`), to find out where it got stuck. The last 3
  are kept.

## 0.37.0

- Browse: the Sign-ins card only shows what needs doing (signing in, or a
  sign-in that went wrong). When everything is signed in it's tucked away
  behind a small "Sign-ins…" link, which also lets you sign out; "Show all"
  lists every site.
- Browse: when a site can't be reached (or refuses), a warning box says so
  above the results, with a **Try again** button that searches just that
  site again.

## 0.36.2

- The itch.io download names the program "Snapera Live.exe" (with the
  Snapera icon, which was already built in). Messages about DLSS now say
  "the Snapera Live program" instead of the file name.

## 0.36.1

- DLSS builds put NVIDIA's `nvngx_dlss.dll` next to the program again.
  With newer Rust it was copied one folder too deep, so DLSS couldn't find
  it (and the itch.io packaging stopped).

## 0.36.0

- Browse: **Poly Pizza** added as a fourth site: thousands of free
  low-poly props, each one .glb file, no account needed. Downloads go to
  `props/Poly Pizza/` with a credit file beside them (some ask to credit
  the maker). Pick it under "From", now a drop-down.
- Fixed: signing in to VRoid Hub stopped at "Missing required parameters:
  code_challenge". Sign-ins now send the extra check VRoid Hub asks for.

## 0.35.2

- Browse: VRoid Hub is set up. Sign in under Browse → Sign-ins to search
  VRoid Hub avatars and download those their makers allow. Until pixiv
  approves Snapera, VRoid Hub only lists avatars that can be downloaded
  and limits how many searches an app makes.

## 0.35.1

- Opening Browse no longer freezes Snapera. The first Poly Haven search
  waited on itself forever, and the panel then waited on it. Fixed, and
  the panel can no longer be held up by Browse at all: while Browse is
  busy, it shows what it last had.

## 0.35.0

- **Browse** (new section in the menu): find ready-made avatars and props
  on Poly Haven, Sketchfab and VRoid Hub without leaving Snapera.
  - Search, and filter by type (avatars or props), price (free or paid),
    site and kind of prop (furniture, tech, plants, food, decor, music,
    clothes, animals). It shows what's popular before you type anything.
  - Only things Snapera can use are shown: VRM avatars (from VRoid Hub)
    and glTF/GLB props (from Poly Haven and Sketchfab).
  - Free items: Download puts them straight into your library, then "Add
    to scene" or "Use this avatar". A `.credit.txt` beside each file says
    who made it, the license and where it's from, for crediting makers.
  - Paid items: "Buy on its site" opens the store; once bought, add the
    file with Add as before.
  - Poly Haven works right away, no account. Sketchfab (downloads) and
    VRoid Hub (everything) need a one-time sign-in in the new Sign-ins
    card, once Snapera's apps there are registered: until then they say
    "Not set up yet".
  - Avatars from VRoid Hub are kept locked inside Snapera, the way VRoid
    Hub's own apps keep them: they work in Live like any avatar, but
    aren't plain .vrm files to copy, and can't go to Create.

## 0.34.4

- Switching avatars and loading scenes no longer wait 20 seconds for no
  reason. The props had long finished loading, but Snapera asked the
  file loader whether they had, and it answers "not loaded" once it has
  handed a model over. Now the avatar and props appear as soon as every
  prop is in place.

## 0.34.3

- Switching avatars no longer resizes your props. Going from an avatar
  with no props back to one with props made Snapera think all of them had
  just been added, and it "sized them to fit the scene" (and saved that).
  Only a prop you add yourself is sized now, never a whole scene coming
  in, whether from switching avatars or loading a scene. Load your saved
  scene once to get the old sizes back.
- The top of the output preview says "Loading avatar…" while the avatar
  loads.
- While a switch is waiting for props, Snapera's log says every 5 seconds
  which props are still loading and how far they got, to find what makes
  switching slow.

## 0.34.2

- Avatars with outlines sized "in the world" (like Daily Miku) no longer
  fill the whole picture with their outline color (the blue background
  instead of transparency). The outline drawing measured its thickness
  from the nearest camera, and Snapera has cameras right at the avatar,
  so the outline grew without end. Such outlines are now drawn the same
  thin size on screen. Probably also what crashed Snapera the first time
  Miku was loaded.
- VRM 1.0 avatars with screen-sized outlines no longer get outlines a
  hundred times too thick.

## 0.34.1

- Switching avatars, loading a scene or starting Snapera no longer shows
  the avatar half set up while its props load (reaching for a desk that
  isn't there yet, props popping in one by one). The avatar and its props
  now stay out of sight until every prop has loaded, textures and all,
  then appear together. The top of the output preview says "Loading
  props: 3 of 7" meanwhile. A single prop you add still just appears. If
  a prop never finishes, the scene shows anyway after 20 seconds.
- Snapera's log now says how long each scene took to load, to find which
  props are slow.

## 0.34.0

- **Idle animations** (Tracking → Idle):
  - Breathing: the avatar's chest rises and falls slowly, all the time.
  - When you're away: while the camera doesn't see your face (or face
    tracking is off), the avatar no longer freezes. Its head moves a
    little, its eyes look about now and then, and it blinks.
  - "How much" makes all of it bigger or smaller; each part can be
    turned off.

## 0.33.0

- **Hand calibration** (Tracking → Hands → Calibrate): hold both hands up
  beside your face with your elbows down, then reach both straight toward
  the camera, a few seconds each (Snapera says when). The avatar's hands
  are then lined up with yours, and go as far toward the camera as yours
  do. Fine-tune afterwards with the new sliders: how far the hands move
  sideways, up and down and toward the camera, and where they sit (wider,
  higher, forward). "Reset" goes back to how it was.
- **Face cutout calibration** (Face cutouts → Calibrate): look straight
  at the camera for a few seconds. Both eye cutouts then come out the
  same size and level with each other, and the mouth is centred under
  them. The new "Line up on your face" card moves what's cut out (eyes
  inward and up, mouth up) to centre your eyes and mouth in their
  cutouts; watch "From camera" while you do. "Reset" undoes both.

## 0.32.2

- Started with `run-dlss.cmd`, Snapera Live keeps its settings in the
  Snapera folder (`settings\Snapera Live`) instead of in Windows' user
  folder. The first time, everything from the usual place is copied over;
  the old copy stays where it was. Copies of Snapera started any other
  way (your friends' builds) still use the usual place. The new folder
  holds your Twitch and YouTube sign-ins, so it isn't saved into git.

## 0.32.1

- Twitch: a "Sign out" button, also while connected (it was "Forget
  sign-in", and only showed while disconnected). To use another account:
  sign out, then sign in again; Twitch approves whichever account your
  browser is signed in to there.
- Twitch: a setting kept from an older Snapera could make Twitch refuse
  every sign-in ("invalid client"). Snapera now clears it by itself when
  that happens and asks you to sign in again; signing out clears it too.

## 0.32.0

- Collision is taken out, all of it: props no longer stop at each other
  or at the avatar when dragged (and the avatar no longer stops at
  props), the body's lean is no longer stopped by headphones touching the
  desk, arms no longer bend to stay out of the body, and the sliding
  mouse is no longer held to the desk top or kept out of the body.
  Everything moves freely again, as before 0.31.0.
- Still there, from before collision: a hand resting on its mouse or
  keyboard keeps its elbow above the desk, and a hand following yours
  doesn't go down through the desk its prop is on.
- The removed code is kept in `backups/collision-0.31.5` in the Snapera
  folder, outside the app.

## 0.31.5

- Twisting your hand no longer rolls the avatar's hand too far or makes
  it glitch. The hand now turns only as far as a real wrist can (bend and
  twist), most of a twist is done by the forearm, as on a real arm,
  instead of the hand spinning on the end of a still arm, and a hand the
  camera reads the wrong way round for a moment only twitches slightly
  instead of flipping.
- The side panel fits its width again. A long description beside a
  switch (Real mouse, under Hands) ran on in one line and pushed the
  cards and sliders wider than the panel; text beside a control now
  wraps.

## 0.31.4

- Leaning in with headphones (or anything else worn on the head or body)
  now stops dead at the desk instead of shaking. Before, how far the body
  could lean was worked out as a share of how far you were leaning, in
  steps, so the stopping point moved every time you moved; and if you
  looked down far enough for the headphones to touch the desk by
  themselves, the stop switched off and on. Now the stop is one exact
  spot, known a little before you get there, and it stays put however
  much further you lean. Leaning back out is never held.

## 0.31.3

- Twitch stays signed in. Snapera's Twitch app was registered as one that
  needs a secret to renew a sign-in, which an app on your PC can't keep, so
  Twitch refused every renewal and asked for a new code. It now uses an app
  registered for that (a "public" one). Sign in once more after updating;
  after that it renews on its own, as long as Snapera is opened at least
  once a month.

## 0.31.2

- The avatar's mouse now moves in games. Games hide the pointer and hold
  it still, so Snapera reads the mouse's own movement while the pointer is
  hidden (or stays put while the mouse moves): only how far it moved, no
  clicks or keys. The avatar's mouse goes that way and drifts back to the
  middle when yours stops. "Mouse in games" (Tracking, Hands) sets how far
  it goes. On the desktop it follows the pointer as before; while Windows
  hides the pointer as you type, the avatar's mouse stays where it was.
- The hand snaps back to the mouse less: how far yours is from it is now
  measured from where the mouse is, not where it started, and "Snap to
  props" goes down to 0 (never while the camera sees your hand). New
  settings start at 0.08; if yours is still 0.15, lower it.

## 0.31.1

- The pull of a mouse or keyboard on its hand is shorter, and can be set:
  "Snap to props" in Tracking, under Hands (default 0.15 of the avatar's
  arm length). While the camera sees your hand, the avatar's hand now lets
  go as soon as yours moves that far from its prop (half as far again, so
  it doesn't flick), in any direction, not only when lifted; it snaps back
  once yours comes that near again, or the camera loses it. If the camera
  sees your hand on the keyboard and the avatar's keeps letting go of it,
  make it larger.
- Leaning no longer pushes things worn on the head or body (headphones, a
  hat) into the desk or other props: the avatar leans only as far as there
  is room, and eases back to the full lean once there is.
- Faster: the room a hand has to slide on its prop was being measured again
  every frame (whenever a prop moved with the hand, or something attached
  to the avatar moved), which could pull the output down to about 20 fps.
  It's now measured only when the avatar or a prop is moved or resized in
  the editor, and the measuring itself is lighter.

## 0.31.0

- Collision. Snapera measures each prop's surface and the avatar's body
  (from its mesh: the parts that go with its hips, spine, chest, neck and
  head, not its arms or legs) as they load, and keeps them apart:
  - Props don't go into each other when dragged: one stops at what it
    runs into, still sliding along it the other ways. A cable lying low
    beside a prop doesn't count. What a prop sits on (a desk) and what sits
    on it aren't run into.
  - Props don't go into the avatar, and the avatar dragged doesn't go into
    props.
  - Something already overlapping can always be moved out (only going
    further in is stopped), and a jump (a number typed, an undo, a scene
    loaded) isn't stopped.
  - The mouse a hand slides stays on what it's on (not past the desk's
    edge), clear of other props, and out of the avatar's body.
  - Arms bend their elbows around the body where they can, as well as
    staying above the desk; and a hand following yours is kept out of the
    body.
- An arm that's too short to reach around the body to where its hand
  rests (a mouse right in front of the middle of a round body, say) still
  goes into it: move the mouse further out to the side.

## 0.30.3

- Arms no longer go under the desk. A hand that rests on a mouse or
  keyboard isn't given back to the pose any more: while it's let go it
  follows your tracked hand (as last seen, never lower than the prop),
  and otherwise it's on its prop. The pose's arms, made for an older
  scene, were what went under the desk whenever the camera lost your
  hand for a moment. Its elbow is kept above the desk too, turned up as
  little as that takes.
- A hand is let go only when the camera sees yours lifted (waving,
  reaching), not whenever it sees it: a hand the camera sees on the
  keyboard stays on the keyboard. Back down, or out of sight, it returns.

## 0.30.2

- A hand let go of its mouse or keyboard (the camera sees yours) no longer
  drops under the desk: it follows your hand, but not lower than where it
  rests on its prop.
- Fingers follow yours while the camera sees your hand, also on a hand
  that had a finger shape chosen for a prop ("Left hand's fingers" or
  "Right hand's fingers"): that shape gave way to nothing before. And on
  a hand let go of its prop, the fingers follow yours from the moment it
  lets go, not once it has got all the way.
- Size of a prop: the slider goes from 0.0005× to 200×, evenly through
  the powers of ten, so small sizes are as fine to set as large ones; the
  number beside it can be typed or dragged, to three figures. Scrolling
  over a prop in the preview resizes it over the same range.
- New props come in at a sensible size: a prop added from the library or
  a file is sized to what it is (a mouse, a keyboard, a desk, a monitor,
  headphones, a mug and a few more, told from its name) next to what's
  in the scene already, measured from the props there whose size is known,
  else from the avatar's height. Something of unknown kind is only
  changed when it's far out, like a file made in centimetres (a hundred
  times too big): then to about 40 cm. A second one of the same file
  takes the size of the first. Ctrl+Z takes the sizing back.

## 0.30.1

- The hand on the mouse moved twice as far as the mouse, so the two came
  apart. Where the hand goes was measured from the mouse after it had
  slid, and then the slide was added again. Now the hand and the mouse
  move by the same amount, in the same frame.
- A prop's body is measured without what lies low beside it, such as a
  cable on the desk. A mouse or keyboard whose cable runs off across the
  desk put the hand far off it (or into the avatar's body).
- One hand alone on a keyboard (the left, with the right on the mouse)
  rests over WASD, on the keyboard's left as the avatar sees it.
- Lifting your hand: the hand on the mouse used to stay there while the
  camera saw yours near it, dragging the mouse around. Now, while the
  camera sees your hand, the avatar's lets go and follows yours; once the
  camera loses it again (back on the mouse, usually out of view), it
  returns to the mouse. A hand lost for a moment doesn't flick back and
  forth. With a hand on a prop, the mouse now moves with the real mouse
  pointer only, not with the tracked hand.

## 0.30.0

- Magnetizing: things find their places by themselves.
  - Snapera tells what a prop is (a mouse, a keyboard, a desk) from its
    name or its file's, and "What it is" under a selected prop lets you
    say. A keyboard and mouse in one piece is neither: there's no telling
    which part is which, so use them as two props.
  - Props onto props: a mouse or keyboard set down close above another
    prop (a desk) drops onto its surface and attaches to it; moved well
    away, it lets go. "Snaps onto props" turns that on or off for any
    prop. It happens a moment after you stop moving the prop, and not
    while the scene is locked.
  - Hands onto props: the right hand rests on a mouse and the left on a
    keyboard (both, with no mouse) by themselves. The arm reaches the prop
    and the fingers close onto its surface: no posing. "Hands on it"
    chooses the hands for any prop. With hand tracking, a hand lets go
    while your own is lifted well away, and comes back to its prop.
  - A mouse slides across what it's on with the hand on it ("Slides with
    the hand", on for mice).
- The avatar's mouse moves as your real mouse does: where the pointer is
  on your screens decides where the mouse is on the desk ("Real mouse" in
  Tracking, under Hands). Only the pointer's place is read, once a frame:
  no clicks, no keys. A game that holds the pointer in the middle of the
  screen keeps the mouse still.
- A prop just added (from the library, a file, or a copy) is selected for
  editing.
- Undo: Ctrl+Z takes back the last edit to the scene (props, the avatar's
  place, the pose, hidden body parts), a whole drag at a time; Ctrl+Y or
  Ctrl+Shift+Z puts it back. Up to 100 steps, per avatar, not while the
  scene is locked.
- The finger shapes of 0.29 are now "Left hand's fingers" and "Right
  hand's fingers": Automatic leaves them to the hand's own prop (fitted)
  or to the pose; a shape chosen there is used instead.
- Fixed: "Fit fingers" and a prop's measured size no longer count other
  props sitting on it.

## 0.29.1

- "Slides with the hand", a switch under a prop that one hand is on (a
  mouse on a desk). With hand tracking, that hand stays on the prop and
  moves it across the desk, following your hand sideways and forward and
  back; it is never lifted off, however high your own hand goes. The prop
  stays attached to whatever it was on, goes at most about a third of an
  arm's length from its place, and comes back to it when tracking lets
  go. The hand keeps the angle the pose gave it.
- Only for a prop with one hand on it that isn't attached to the avatar:
  a prop attached to a hand still goes wherever that hand goes.

## 0.29.0

- Hands that hold props. A prop can say how each hand's fingers lie on
  it: in Scene, under a selected prop, "Left hand on it" and "Right hand
  on it". While the prop is shown, that hand's fingers take that shape,
  whatever the pose or hand tracking would do (the arm still follows
  tracking). One prop can hold both hands, such as a keyboard and mouse
  in one piece. It is saved with the scene.
- Ready-made shapes: Flat, Keyboard, Mouse, Cup, Handle and Pinch, with a
  slider per finger to adjust ("Free" gives the fingers back).
- Fit fingers: closes each finger of that hand, joint by joint from the
  knuckle out, until it touches the prop's surface, and says how many
  fingers ended up resting on it. Fingers that don't reach the prop stay
  as they were. Put the prop under the hand first.
- The hand itself isn't moved to the prop yet: pose the arm (or attach
  the prop to the hand) as before.

## 0.28.1

- Twitch asked for a new code too easily. Three things could do it, and
  all three are closed:
  - Twitch gives a new sign-in each time the kept one is renewed, and the
    old one stops working at once. The new one is now written to the
    settings file the moment it arrives (before, it waited for the next
    step to succeed and then for the usual short delay; closing Snapera or
    a hiccup in between lost it).
  - Not reaching Twitch (no network yet as Snapera starts, the PC waking
    from sleep, Twitch answering with an error) counted as the sign-in
    being refused. Now it's tried again every few seconds for as long as
    it takes, and a code is asked for only when Twitch itself says the
    sign-in is no longer good.
  - The sign-in was renewed on every reconnection. Now only when the token
    is old (three hours) or Twitch turned it down.
  The log says which it was: "couldn't be reached" or "the kept sign-in is
  no longer good", with Twitch's own reason.
- Swap hands: the hands also swap sides. Before, each arm was given the
  other hand where it was seen, so it reached across the body and into it.

## 0.28.0

- YouTube chat now comes by Google's pushed stream, the way Google means
  it to be used (gRPC: `liveChatMessages.streamList`), instead of the web
  request that didn't hold. Messages arrive as they're said, and a quiet
  chat costs nothing. When Google closes the connection in the ordinary
  way, Snapera carries on from the same place on a new one, never more
  often than once every 15 seconds, so it can't cost more of the daily
  allowance than asking did. If the stream can't be had at all, it still
  falls back to asking every 15 seconds. The log says how long Google kept
  the first connection open. Tried against a stand-in server and Google's
  real address (which answers the call); not yet with a live broadcast.
- Brows and smile now work on avatars from VRoid Studio: their face shapes
  carry a prefix (`Face.M_F00_000_00_Fcl_BRW_Surprised`) that wasn't
  recognised. `eye_brow_up` / `eye_brow_down` are known too.
- Eyes that turn by bones turn as far as the avatar's file says they can
  (about 10° on VRoid avatars). They turned up to 25° before, far enough
  for the iris to leave the eye.
- Tried on real avatars (VRoid's sample avatar, and VirtualCast's
  Seed-san, whose eyes move by face shapes): brows up and down, smile, and
  eyes left, right, up and down all go the right way.
- Spout: frames are shared without the copy with any upscaler, FSR 1
  included. Snapera runs on the Vulkan renderer wherever the graphics
  driver has it, not only with DLSS and FSR 4/3.1 as the Spout card said;
  the card now says so, and says why on a PC that can't.

## 0.27.1

- "Real shoulders" (the body model of 0.27.0) is taken out again: on a
  real camera it was glitchy and didn't track well, and the body following
  the head does the job. Its model is no longer compiled in.

## 0.27.0

- Real shoulders, an optional switch in the Upper body card (off by
  default): a body model reads your actual shoulders. The body then turns
  and tilts as they do (taking over from the guess made from your head),
  and each shoulder lifts when you raise it. Hands posed on a mouse or
  keyboard stay put through that too.
- The model is Google's MediaPipe pose model, compiled in like the others.
  It is several times the face model's work, so it runs on a thread of its
  own about ten times a second, on a copy of a frame: face tracking never
  waits for it. The card shows what one look costs, whether it sees both
  shoulders, and a meter for the turn, the tilt and each shoulder.
- Where to look is worked out from the face (hips some four face-widths
  under it), so there is no second detector. C sets how the shoulders rest.
- Not yet seen on a real camera: which way each of these goes is taken
  from how the models number their points, and checked on made-up bodies.

## 0.26.1

- Hands stay put while the body leans. The arms hang off the body, so a
  leaning body carried the hands off the mouse and keyboard they were posed
  on. Now each arm gives instead (the elbow bends or opens a little and the
  arm swings over) so the wrist stays where the pose put it and the hand
  keeps facing the way it did. "Hands stay put" in the Upper body card
  turns it off. Arms that hand tracking is moving go where your hands are,
  as before.

## 0.26.0

- Upper body, first part: the body follows your head. Move sideways and it
  leans that way; come nearer and it leans in; turn or tilt your head and
  it goes a little along. The head still ends up looking where it was
  tracked to look, and tracked hands still reach where they did. It's
  worked out from the head alone, so it costs nothing extra. Tracking has
  an "Upper body" card with a switch and a "how far" slider.
- It's measured from where your head rests: sit as you usually do and press
  C. Until that has been done once, the body stays still.
- Still to come: real shoulders from a body model, as an optional switch.

## 0.25.4

- Tracking threads has an Auto choice, the new default: 2 on a processor
  with 12 threads or more, else 1. (Measured on a 16-thread processor: 11.3
  ms per tracked frame with 1 thread, 9.0 with 2, 8.7 with 4.)

## 0.25.3

- Tracking threads, under Performance: 1, 2 or 4 processor threads for the
  face and hand models (1 as before). Whether more helps depends on the PC;
  "tracking … ms" under Right now shows it.
- Steadier numbers: frames per second and milliseconds per frame are an
  average over half a second, shown twice a second (they were updated every
  frame and jumped about). The tracking numbers were already a one-second
  average and stay so.

## 0.25.2

- YouTube: the chat is only listened to while the channel is live. It was
  also connecting to the chat of a scheduled stream, and since Google's
  pushed chat doesn't hold over this kind of connection, Snapera fell back
  to asking every 15 seconds: about 1,200 of the 10,000 daily units an hour,
  with nobody streaming. Waiting for a live stream costs about 40 an hour.

## 0.25.1

- While face cutouts are on, what they cover is left alone on the avatar
  and not tracked for it: blinks and eye direction with the eye cutouts;
  mouth opening, mouth shape, lip sync and smile with the mouth cutout;
  brows with either. Reading where the eyes look from the picture stops
  altogether meanwhile. It all comes back when the cutouts go off.
- Faster tracking, same result: the face's crop for the face model is
  worked out a row at a time and read straight from the frame (it took a
  sine and cosine per pixel before). The crop itself is about eight times
  quicker; the picture it gives is the same, checked pixel by pixel.

## 0.25.0

- Spout without the copy. With the Vulkan renderer (which Snapera uses with
  DLSS and with FSR 4/3.1), the output now goes into Spout's shared texture
  on the graphics card itself: Vulkan opens the DirectX texture Spout
  shares, and one copy on the card fills it each frame. Nothing is read
  back to the processor. The Spout2 card says "no copy" while it's so.
- Where that can't be set up (another renderer, or a graphics driver that
  can't open DirectX textures from Vulkan), frames are copied the way they
  were, and the card says why. If Snapera closes unexpectedly while setting
  it up, the next start goes straight to copying.
- Checked with a stand-in for Spout's texture; the real thing still has to
  be seen on Windows.

## 0.24.0

- Richer face tracking: the camera now also follows your brows (up and
  down, each side), your smile, how wide or pursed your mouth is, and where
  your eyes look. Tracking has a card for them, with a live meter each.
- What reaches the avatar depends on what the avatar has:
  - brows and a mouth-only smile need face shapes for them, found by name:
    VRoid Studio's (Fcl_BRW_Surprised, Fcl_BRW_Angry, Fcl_MTH_Fun) and
    ARKit's (browInnerUp, browDownLeft, mouthSmileLeft and so on);
  - eye direction turns the avatar's eye bones, or its look-left/right/up/
    down expressions on avatars that move their eyes that way;
  - a wide or pursed mouth moves the camera-driven mouth shape toward "ee"
    or "oo", on any avatar with those vowel shapes.
  The card says which of these the loaded avatar can't show.
- Eye direction is read from the picture (the face model has no pupils):
  where the dark of each eye sits in its opening, kept through blinks.
- All of it is measured against your face at rest, set with C like the
  head's straight-ahead.

## 0.23.2

- Spout keeps the upscaler you chose: it no longer switches to FSR 1 when
  it comes on, now that the transparent output is confirmed with DLSS on a
  real card (Spout into OBS at 2560 × 1440, DLSS 4, clean edges). An
  upscaler an earlier version put aside for Spout comes back by itself.

## 0.23.1

- Thin dark or background-colored lines along the avatar with a transparent
  output and DLSS or FSR 4/3.1: the kept alpha's edge didn't sit exactly
  where the upscaler put the colors' edge. Two changes bring them together:
  the alpha's edge is now built up as it would be drawn at the output's
  size (it was a blurrier edge, the small picture's), and what was blended
  before follows the avatar's movement, so the edge no longer lags behind
  when it moves.

## 0.23.0

- Transparency with DLSS and FSR 4/3.1. Those upscalers make a picture with
  no see-through part, so Snapera now keeps the avatar's alpha itself and
  brings it up to the output's size beside them: the small picture's alpha,
  with each frame's shift undone and blended over time for a smooth edge,
  and held to what the picture shows now so nothing trails. Checked with
  stand-ins for the two upscalers; still to be tested with the real ones.
- Spout still switches to FSR 1 when it comes on, until transparency is
  confirmed with DLSS on a real card: pick DLSS (or FSR 4/3.1) under
  Upscaling while Spout is on to try it.

## 0.22.1

- Spout's background is always transparent now, and only Spout's: turning
  Spout on turns transparency on, and the camera and the OBS window get the
  background color back. The separate Transparent switch is gone.
- "Where the output goes", at the top of the output cards: the three
  choices with what's good and what's not about each, and which one is
  suggested for this PC (from its graphics card and processor: Spout where
  there's room for copying frames, the OBS window otherwise).
- "Camera & output" sits above Twitch and YouTube in the menu.

## 0.22.0

- "Output to" at the top has a third choice, Spout, beside Snapera Camera
  and OBS window: one at a time. Picking Spout turns the virtual camera off
  and switches the upscaler to FSR 1 (which keeps transparency); picking the
  camera or the OBS window turns Spout off and brings back the upscaler that
  was chosen before. The switches in the Output cards follow the same rule.
- The Spout2 card shows whether the Spout2 plugin for OBS is installed, has
  a link to its page, and can install it: after a yes in Snapera, it
  downloads the plugin's own installer (version 1.12.0, from its GitHub
  page), checks it's exactly that file, and opens it.
- Fewer sections: Avatar and Pose are one section ("Avatar & pose"), and
  Camera and Output are one ("Camera & output").

## 0.21.0

- Spout2 output (Windows), under Output: other apps on the same computer
  see the output as the sender "Snapera Live". In OBS that's a "Spout2
  Capture" source, from the Spout2 plugin for OBS. No Spout files are needed
  beside Snapera. While it's on, each frame is copied off the graphics card
  (as for the virtual camera while an app watches it), whether or not
  anything is receiving.
- Transparent output: nothing behind the avatar in place of the background
  color, for Spout receivers that understand transparency (in OBS, set the
  source's composite mode to premultiplied alpha). It works with Native and
  FSR 1; FSR 4/3.1 and DLSS don't keep transparency, and Snapera says so.

## 0.20.0

- YouTube section, with its own triggers: a chat command (from anyone,
  members, moderators or only you), a Super Chat or Super Sticker of at
  least some amount, a new member, gifted memberships. They do the same
  things Twitch triggers do: load a scene, take a scene's pose, show or hide
  a prop, for a while or for good.
- Sign in to YouTube from Snapera with a code typed at google.com/device.
  Snapera asks for one permission, read-only. Once signed in it finds the
  channel's live (or scheduled) broadcast by itself and listens to its chat;
  while there is none it looks again every minute and a half.
- Chat is pushed to Snapera over one open connection rather than asked for
  over and over, to spend little of Google's daily allowance, which everyone
  using Snapera's built-in sign-in shares. The section shows how much has
  been spent since Snapera started. If the push doesn't hold, Snapera asks
  every 15 seconds instead.
- While Snapera's YouTube sign-in is in Google's testing stage, only Google
  accounts on its list of testers can sign in, and a sign-in lasts 7 days.

## 0.19.2

- New scene can bring a whole scene along. Each scene in the picker now has
  checkboxes for its pose and its hidden body parts as well as the avatar's
  position and each prop, and an "Everything" button that ticks all of it.
  A prop comes with where it is, what it's attached to and whether it's
  shown or hidden (hidden ones are marked).
- Scene lock, next to the avatar lock above the preview (and on the selected
  prop's card): while it's on, props can't be dragged, resized with the
  scroll wheel, moved with the arrows and circles, re-attached, duplicated
  or deleted, and their position, rotation and size are greyed out. Showing
  and hiding still works, and so do triggers. The two locks are now labelled
  "Avatar lock" and "Scene lock".
- Turning face cutouts off turns lip sync back on (turning them on already
  turned it off). Lip sync you turn off by hand stays off.
- Import no longer lists the scenes from before scenes were kept per avatar
  once they've been copied to an avatar: they showed under their old names
  after the copies were renamed. The old files are still in the scenes
  folder, untouched.

## 0.19.1

- Twitch sign-in no longer asks for a Client ID: Snapera Live's own is
  built in. Everyone clicks "Sign in to Twitch" and types the code as
  themselves; Snapera listens to the channel of whoever signed in.
- While signing in, the Twitch card now has an "Open Twitch to approve"
  button and says plainly that Snapera isn't connected until you approve
  there.
- The Triggers section is now called Twitch (YouTube gets its own next).
- DLSS is shown by NVIDIA's name for it ("DLSS 4 running") instead of the
  library's number, which moved to the line under it. A library this
  version doesn't know is shown by its number.

## 0.19.0

Stream triggers (a new Triggers section):
- A trigger makes something happen in Snapera when something happens on
  stream. What sets one off: a chat command (from anyone, subs, mods or
  only you), a channel point reward (by its title), a follow, a sub, gifted
  subs, a raid, or bits (the last three with a least amount).
- What it does: loads one of the avatar's saved scenes, takes only a saved
  scene's pose, or shows or hides a prop (by name, in whichever scene is
  loaded).
- "Lasts" sets how long before everything goes back to how it was (0 = it
  stays); "Rest" sets the least time before it can go again. If Snapera is
  closed while a trigger is holding something, it is put back first, so it
  isn't saved as the scene.
- Test sets a trigger off without the stream. "Lately" lists what happened
  and what it set off.

Twitch:
- Sign in from Snapera with a code: Snapera shows a short code, you type it
  at twitch.tv/activate, and Snapera listens to your channel. No password
  goes through Snapera. It asks only to read (chat, channel points,
  follows, subs, bits) and can't post or change anything.
- It needs a Client ID: the public name of an app registered once, free,
  at dev.twitch.tv (client type Public). The Twitch card says how.
- The sign-in is kept (in Snapera's settings file on this PC) so the code
  is needed only once; "Forget sign-in" drops it. "At start" connects when
  Snapera starts.
- Twitch only offers channel points, subs and bits to affiliates and
  partners; for other channels the card says which it couldn't listen for,
  and the rest works.
- If the connection drops, Snapera connects again by itself.

DLSS:
- While DLSS runs, the chip beside the upscaler reads "DLSS 310.4.0
  running" (the version read from NVIDIA's library itself), and a line under
  it names the model: for 310.4, NVIDIA's transformer model (preset K),
  which that version picks itself for these render sizes.

## 0.18.3

- `.\run-dlss.cmd` builds Snapera Live with DLSS and starts it. Starting it
  with plain `cargo run --release` after `.\build-dlss.cmd` built it again
  without DLSS, which is why the prompt kept saying "made without DLSS".
  The prompt now says so.

## 0.18.2

- Snapera can fetch NVIDIA's DLSS library itself. When it's missing, the
  "Setting up DLSS" prompt has a "Download it from NVIDIA" button: it gets
  the file (about 30 MB) from NVIDIA's own repository, keeps it only if it
  is exactly the file this copy of Snapera Live was made for, puts it beside
  the program and asks for a restart. NVIDIA's license is linked beside the
  button.
- With face cutouts off, their work stops: the tracker no longer finds and
  steadies the eye and mouth boxes on every camera frame, the avatar's file
  isn't read again to find its face, and the cutout panels aren't placed.
  All of it starts when cutouts are turned on.
- Choosing "OBS window" at the top now hides the controls right away. While
  only the output shows, a small "Show controls" button appears when the
  mouse moves over the window and fades out when it rests, so it isn't in
  what OBS captures. It starts at the bottom left and can be dragged
  anywhere; F1 still works too.

## 0.18.1

- The first time DLSS is chosen while something it needs is missing, a
  "Setting up DLSS" prompt lists what it needs and where each thing stands
  on this PC: an RTX card, a current NVIDIA driver, a copy of Snapera Live
  that includes DLSS, NVIDIA's library beside the program, and a restart.
  It links to NVIDIA's DLSS page, driver downloads and the library's
  download, and can open Snapera's folder to put the library in.
- "Setup help" beside the upscaler brings the prompt back while anything is
  still missing.

## 0.18.0

FSR 4 / 3.1:
- Fixed keyboard keys turning plain blue, and anything else see-through
  going missing. AMD's upscaler was running before the see-through things
  were drawn each frame, so it never saw them: only the keyboard's blue
  backlight under its keys. The cause: the graphics layer under Bevy (wgpu
  27) writes Bevy's drawing commands out only when a batch of them is
  closed, but AMD's commands were written at once, into the same batch, and
  so landed in front. AMD's commands now get a batch of their own, after.
- This could be reproduced without AMD's library: the developer check
  (`SNAPERA_FSR_DRY_RUN=1`) now puts a plain enlarging copy exactly where
  AMD's upscaler goes, written to the graphics card the same way. It showed
  the blue keys before the fix and the real keys after.
- The mask of see-through things from 0.17.0 was reaching AMD's upscaler a
  frame late for the same reason; it is in time now.

DLSS:
- NVIDIA DLSS is a third upscaler choice (Output → Performance), for
  GeForce RTX cards. It uses the DLSS that Bevy has built in, at the same
  render sizes as the other two (Quality, Balanced, Performance).
- It is only in builds made with it: run `.\build-dlss.cmd` in the Snapera
  folder instead of `cargo build --release`. The ordinary build is unchanged and says "This build of Snapera Live doesn't include
  DLSS" if DLSS is chosen. What the DLSS build needs is in `third_party`
  (see its README); the build copies NVIDIA's `nvngx_dlss.dll` beside
  `snapera-live.exe`.
- Like FSR 4 / 3.1 it needs the Vulkan renderer, so choosing it takes a
  restart, and if Snapera closes while it's starting, the next start goes
  back to FSR 1.
- Bevy's DLSS step had the same ordering problem as AMD's (it would upscale
  the picture without see-through things); Snapera closes the batch before
  it for the same cure.
- With DLSS the camera renders in high dynamic range, as DLSS expects. The
  avatar's colors are the same; lit props can look slightly more contrasty.
  The Sharpness setting is FSR's and doesn't apply.

## 0.17.0

Props:
- A prop can be attached to another prop (a mug on a desk, a mouse on a
  mouse pad), as well as to a body part. "Attached to" in the prop's card
  lists the hands first, then the other body parts, then the other props.
- Attaching keeps the prop where it is; from then on it follows what it's
  on. Deleting a prop leaves what sat on it in place, in the scene.
- "Pick in preview" shows the spots a prop can go on, in the output
  preview: body parts in blue, other props in orange, and "Scene" for none.
  Click one.
- The selected prop has handles in the preview while Scene is open: three
  arrows to move it along each axis (X red, Y green, Z blue) and three
  circles to turn it. Dragging the prop itself still slides it across the
  view, and scrolling still resizes it.

Avatars:
- Rename is back, on each avatar in the library. It renames the file, and
  the avatar's saved scenes, pose and placement come along.
- "+ New in Create (coming soon)" moved below the list, so the card's
  title isn't covered.

FSR 4 / 3.1:
- Fixed the face cutouts leaving trails. With this upscaler they are drawn
  onto the finished picture by their own camera, which was set up
  differently from the step before it, so Bevy gave it a picture of its own
  that was never cleared.
- See-through things (keyboard keys over their backlight, glass, blended
  parts of an avatar) are now marked for AMD's upscaler, as AMD asks: it
  can't follow them from frame to frame. (This was thought to be why the
  keys turned plain blue. It wasn't: see 0.18.0.) Snapera keeps a copy of
  the picture from before they are drawn and marks what they changed.
- The whole of Snapera's side of this upscaler now runs on a software
  renderer for checking (`SNAPERA_FSR_DRY_RUN=1`, or `=mask` to see the
  mask), without AMD's library.

## 0.16.1

- Voice lip sync and face cutouts now take turns: turning one on turns the
  other off. If both were on from before, the cutouts stay on.
- Hiding the controls (F1 or the button) turns the Snapera Camera off while
  only the output shows, and it comes back with the controls. The "Output
  to" switch itself doesn't change.
- The buttons and notes that mention Snapera Create now say "(coming soon)".
  Without Create, the buttons say so instead of showing an error.
- Tried to fix keyboard keys turning plain blue with the FSR 4 / 3.1
  upscaler by drawing see-through parts of props a hair nearer. That wasn't
  the cause; it was taken out again in 0.17.0.

## 0.16.0

- **Hand tracking (Tracking → Hands)**: the avatar's arms, hands and
  fingers follow yours, from the same webcam as the face. Off until you
  turn it on.
  - Hold a hand up where the camera sees it: the arm on that side of the
    screen follows, like a mirror (your right hand moves the avatar's left
    arm, as the head already mirrors you). Out of view, the arm eases back
    to its pose.
  - **Where the hand goes**: measured against your face (how far to the
    side, how high, and how much nearer the camera), and scaled to the
    avatar's own arm length, so it reaches the same way whatever its size.
    The elbow bends down and out.
  - **How the hand is turned**, and **fingers** bending joint by joint
    (switch: Fingers). Avatars without finger bones just don't move them.
  - **Reach** makes the avatar's hands travel further or less far than
    yours. **Swap hands** is for cameras that mirror their picture.
  - A label shows which hands are in view.
  - Two more small models (a palm detector and a 21-joint hand model, 8 MB
    together) run on the processor, built into Snapera Live: nothing to
    download. They add to the tracking time under Output → Performance.
  - First version: tested on the math and on a still picture, not yet on
    an avatar with a live camera.

## 0.15.0

- **FSR 4 / 3.1 (Output → Performance → Upscaler)**: beside the built-in
  FSR 1, the performance modes can use AMD's own upscaler from its FSR SDK
  (2.4). It builds each picture from several frames, so it keeps more
  detail and steadier edges at the smaller render sizes than FSR 1.
  - AMD's library picks the version: **FSR 4** (machine learning) on Radeon
    cards that support it, **FSR 3.1** on every other card (NVIDIA and
    Intel included). The card beside the switch shows which one is running.
  - It needs **AMD's two files** in `assets\fsr` (see the README there)
    and the **Vulkan renderer**: with this upscaler chosen, Snapera Live
    starts on Vulkan (close and start it again after choosing it).
  - Whenever it can't run (files missing, not on Vulkan yet, an error from
    AMD's library), Snapera uses FSR 1 and says why under the switch. If
    Snapera closed while it was starting, the next start goes back to FSR 1
    by itself.
  - Anti-aliasing (MSAA) is off on the avatar while it's in use: AMD's
    upscaler does that itself. Face cutouts are drawn on top at full size.
  - Not yet tested on a graphics card. FSR 4 itself can only be tested on a
    Radeon card.
- **Pose**: a note that the pose is part of the scene (it has been since
  0.13: saving a scene keeps it, loading a scene brings it back), and a
  marker when the scene has unsaved changes.

## 0.14.0

- **Output to** (top bar): switch between **Snapera Camera** (apps pick it
  like a webcam) and **OBS window** (the camera is off; capture this window
  in OBS with Window Capture, and press F1 for only the output). The window
  is the lighter way: no frames are copied off the graphics card. It's the
  same setting as Output → Snapera Camera, now one click away; the button
  beside it hides the controls (F1).
- **Performance modes** (Output → Performance → Render size): the avatar
  can be rendered smaller and upscaled to the output's size with **FSR 1**
  (AMD's FidelityFX Super Resolution 1.0: edge-following upsampling, then
  sharpening).
  - **Native** (as before), **Quality** (67% of the width and height),
    **Balanced** (59%), **Performance** (50%: a quarter of the pixels).
  - The preview, the OBS window and the Snapera Camera all still get the
    full output resolution; only the 3D rendering gets cheaper.
  - **Sharpness** sets how much the upscaled picture is sharpened.
  - It helps most on integrated and older graphics; a fast graphics card
    renders an avatar so quickly that there's little to save.
  - The preview isn't a separate rendering (it shows the same picture the
    camera gets), so there was nothing to save by shrinking only the
    preview; this lowers the cost of the rendering itself instead.

## 0.13.0

- **Each avatar has its own scenes.** Changing avatars brings that
  avatar's scene list, and the scene, pose and placement it had when you
  last used it (unsaved changes included). A new avatar starts with an
  empty scene and the standard pose.
  - Scenes are kept in `assets/scenes/<avatar name>/`.
  - Scenes saved before this version were copied, once, to the avatar in
    use. The originals stay in `assets/scenes/` and can be imported for
    other avatars.
- **Scenes keep the pose** now, along with the props, hidden limbs and
  where the avatar stands. Loading a scene from before 0.13 leaves the pose
  as it is.
- **Import** (Scene card): bring a scene over from another avatar, with its
  pose or without ("Bring its pose too"). A copy is added to this avatar's
  scenes and loaded; the other avatar's scene isn't changed.
- **Rename** on each saved scene.
- **The avatar's position, size and turn moved to Scene** ("Avatar in this
  scene"), since they're saved per scene. Avatar keeps "Face away fix",
  which each avatar now remembers for itself.

## 0.12.0

- **Voice lip sync (Tracking → Voice)**: the mouth follows your voice
  through the microphone, so it keeps moving when the camera loses your
  face. Off until you turn it on.
  - **Moves the mouth**: *With the camera* (whichever opens the mouth
    more, and your voice alone when the face is lost), *When the face is
    lost* (only then), or *Voice only*.
  - **Vowel shapes**: the mouth takes the shape of the vowel you're saying
    (A, I, U, E, O) on avatars that have those shapes; a missing shape uses
    the nearest one the avatar has. The card says which are missing. Off:
    your voice opens the shape chosen under Mouth.
  - **Noise gate** and **Sensitivity**, with a live level bar that shows
    the gate. **Set gate from room** puts the gate just above the room's
    noise (stay quiet for a second or two, then click).
  - **Microphone**: Windows' default one, or pick one; it's found again
    by itself after being unplugged.
  - A "Voice" light in the top bar while it's on (green while you speak).
  - The sound is only measured on this PC (loudness and vowel): nothing is
    recorded, kept or sent anywhere. The microphone is only open while lip
    sync is on.
  - Nothing new to install: it uses the sound library Snapera already
    included.
- Mouth → Live now shows how open the avatar's mouth is asked to be, from
  the camera and your voice together.

## 0.11.0

- **Snapera is now two apps.** This one, **Snapera Live**, is your
  avatar live: face tracking, pose, scenes and props, face cutouts, the
  output and the Snapera Camera. Making and editing avatars (the Create
  tab, the AI designer, AI textures, sculpting) moved to its own app,
  **Snapera Create**, which is paused while Live is finished.
  - Live has no AI in it any more: nothing to download, nothing loaded in
    the background, and it builds without CMake, Ninja, the Vulkan SDK or
    LLVM.
  - The header says "live" after the name.
- **The apps are linked.**
  - **Edit in Create**, on each avatar in Avatar → Library, opens it in
    Snapera Create (starting Create if it isn't running).
  - **+ New in Create** (same card) starts a new avatar there.
  - Avatars you save or create in Create show up in Live within a second.
    If Live already shows that avatar, it reloads it.
  - Both apps use the same assets folder (avatars, props, scenes), so
    everything you download in Live is in Create's library too, and the
    other way round.
- **Which files to download**: under "+ Add avatar" and "+ Add prop" the
  supported formats are listed (avatars: VRM 0.x or 1.0; props: glTF/GLB
  or VRM), with where to find them and what to do with other formats
  (FBX, PMX, OBJ, .blend).
- **Settings**: Live keeps its own, in `%APPDATA%\Snapera Live\settings.json`.
  The first time, it copies them from `%APPDATA%\Snapera` (left as it was).

## 0.10.0

- **The AI designer (Create → Shape)** now works like a chat: describe
  anything ("a potato", "a kaiju monster with a human head", "a frog
  wizard"), pick the closest of the rough options it offers, then type
  changes ("bigger tail", "make it purple", "add horns") until it's right.
  - **It builds the whole avatar, not just a person.** The AI writes in a
    small shape language: body proportions (parts can be hidden, so a
    potato is one big lumpy ball with a face on it), skin, clothes and
    hair, plus:
    - up to 12 **features**, ready-made and fitted to the avatar's own head
      and body, each small to huge in any color: pointed, round, long or
      floppy ears, horns or a horn, antennae, a snout, a beak, eye bumps,
      a crest, a beard, tusks, a belly, a shell, wings, four kinds of tail,
      back spikes, claws, paws, hooves and big feet;
    - up to 16 free-form **shapes** (balls, tubes, cones and boxes on any
      bone, mirrored or not, with their own color and lumpiness) for
      anything else.
  - **Options per description**: 1 to 6 (4 by default). The first is the
    AI's best guess, the rest are varied. Each starts with an "idea" line
    (what it's going for), shown when you point at it.
  - **Versions**: every pick and change is kept as a version you can go
    back to; Start over clears them.
  - Every answer builds: the AI can only write words and numbers the
    language allows, and repeated shapes are dropped.
  - Bodies can have several colors now (a cream belly on a green kaiju):
    each color is its own part and material, to recolor or texture later.
  - The face is placed on whatever is at the front of the head (or the
    body, when the head is hidden) and follows its surface.
  - **Model**: Qwen2.5 7B Instruct (Apache 2.0), run on the processor by
    candle, built into Snapera. Downloaded the first time (about 4.7 GB,
    resumable, checked against its SHA-256); loaded only when you ask, and
    unloaded when you leave Create or an app uses the Snapera Camera. The
    0.9.0 describe model (1.1 GB) is deleted when the new one downloads.
  - **Memory while loaded**: about 5 GB, or about 11 GB on PCs with 32 GB
    or more, where it uses candle's faster kernels (about 1.7 times
    faster per word, 4 times faster reading the instructions).
  - **Speed**: about half a minute per option on a modern 8-core
    processor. The instructions and examples are read once (the first ask
    after downloading takes a minute or so longer) and that reading is
    saved next to the model (about 250 MB), so later asks only read your
    request. Words the AI has no choice about aren't asked of it.
  - The AI designer switch turns the word reader of 0.9.0 back on instead.
- **Your face, from a photo (Create → Shape → AI designer → Photo)**: add
  a photo of a face and the avatar's face is made like it, on any body (a
  kaiju with your face, a potato with your face). The photo itself isn't
  put on the avatar or kept with it.
  - **Shaped like it**: the face's relief (nose, brows, cheeks, chin) is
    sculpted into the head from the photo's 468 face points (the same face
    model as tracking).
  - **Drawn like it**: eyes (whites, irises in your eye color, pupils, a
    lash line), brows and lips in your shapes and colors. They blink and
    talk: the lids close onto a line, the lips part over a dark mouth.
  - **Your coloring**: skin, hair color and roughly how long (short, bob,
    long), eyes, brows and lips are read from the photo. The AI designer
    is told the skin, hair and eyes for people and human heads (switch
    this off with "Tell the AI designer").
  - **Paint the face with AI** (optional): the texture AI paints a
    stylized face from the photo and lays it over the shaped face, in
    place of the drawn eyes, brows and lips. It blinks and talks too (the
    painted lids close; the lips part). Paint again for another; switch
    back to the drawn face any time.
  - "Face like this" turns the likeness off; Remove photo forgets it.
- **Scene → props: hide and show**: each prop has a visibility switch,
  and Hide all / Show all hides every prop at once.
- **Limbs**:
  - **Scene → Body parts in this scene**: hide arms, hands, legs and feet
    for this scene only (saved with the scene; the avatar isn't changed).
  - **Create → Body → Limbs** (any avatar) and **Create → Shape → Limbs**
    (avatars made in Snapera): remove them for good, saved in the avatar.
- The 1.5B describe model is gone (the 7B designer replaces it).

## 0.9.0

- **Snapera has a logo**: the mask, orange on a dark tile. It's the app
  icon (in snapera.exe, so Explorer, shortcuts and the taskbar show it; and
  on the window while Snapera runs) and sits next to the name in the
  header. The source and every size are in `assets/icon` (SVG, .ico with
  16 to 256 px, PNGs).
- **Describe your avatar (Create → Shape)**: describe the whole avatar
  ("tall, broad shoulders, oversized green hoodie, ripped black jeans, red
  sneakers, beanie") and click Build. Snapera sets the height, build and
  proportions, skin color, hair, and clothes, and shows what it read.
  - Knows heights (180 cm, 5'8, 6 foot 2), builds (slim, athletic,
    muscular, curvy…), proportions (broad shoulders, long legs…), skin and
    hair colors, about 40 colors with dark/light/pastel/neon, and styles
    (goth, witch, cowboy, punk, sporty, office, cozy).
  - Materials it finds ("ripped black denim", "purple velvet") get AI
    textures right after, one piece at a time (turn this off in the card).
  - **Understand with AI** (on by default): a small AI on this PC reads
    the description, so looser ones work too ("a sleepy librarian who loves
    autumn", "an elf princess", "a cyberpunk hacker girl"). It fills in
    anything unsaid to fit the character; anything you said outright wins.
    - Qwen2.5 1.5B Instruct (Apache 2.0), run by candle, built into
      Snapera. It runs on the processor, so it works on any PC: a few
      seconds on a modern one.
    - Downloaded the first time (about 1.1 GB, resumable, checked against
      its SHA-256), loaded when you click Build, unloaded when you leave
      Create or an app uses the Snapera Camera.
    - It can only answer with words Snapera knows (each line is limited to
      its allowed words while it writes), so its answer always works.
    - Off, or if it can't run: the word reader alone, instantly.
  - On the Create page, "Describe a new avatar" starts a new avatar from a
    description.
- **Clothes and hair (Create → Shape)**: tops (tank top, T-shirt,
  long-sleeve, sweater, hoodie, jacket), bottoms (shorts, pants, leggings,
  skirt, long skirt, dress), shoes (sneakers, boots, flat shoes), hats
  (beanie, cap, wide-brim, pointed) and hair (buzz cut, short, bob, long,
  ponytail, bun).
  - Each piece is fitted to the body (sculpting included), moves with the
    skeleton, and is its own part with its own material: recolor or texture
    it like any other part.
  - Each piece has a color and an optional material for an AI texture.
- **Sculpting (Create → Shape → Sculpt)**, for avatars made in Snapera:
  - **Shape parts**: drag a body part in the view. Along it makes it longer
    or shorter, across it wider or thinner (like Character Creator and The
    Sims). Shift for small changes. The part under the mouse is outlined.
    Click a part for its Length and Width sliders and Reset.
  - **Brushes**: Build up, Carve and Restore, with size and strength
    ([ and ] change the size, Ctrl swaps Build up and Carve).
  - **Mirror left and right** is on by default; turn it off to shape one
    side only.
  - Drags that start beside the avatar still turn the view.
  - Undo and Redo (Ctrl+Z / Ctrl+Y) cover the shape, sliders, sculpting
    and clothes while making a new avatar.
  - Sculpting is saved in the avatar, so "New from this one" keeps it.
- Building a new avatar's preview takes a little longer with clothes
  (about a tenth of a second more on a fast PC).
- The first build of 0.9.0 recompiles more than usual (new libraries for
  the describe AI).

## 0.8.0

- **Create keeps to itself**: the Snapera Camera and the output now keep
  showing your selected avatar in your scene while you work in Create. Create
  shows its own copy of the avatar you're editing or making, with its own
  lighting, so editing never changes what your viewers see until you save.
  - Face cutouts and props stay on the output's avatar only.
  - Create's light no longer moves the scene's key light.
- **Scenes keep the avatar's place**: saving a scene now saves where the
  avatar stands (position, size, turn), and loading it puts the avatar back
  there. Scenes saved before 0.8 load as before and leave the avatar where it
  is. Moving the avatar now counts as an unsaved change to the scene.
- **New scene**: starts empty with your avatar back in the middle at normal
  size, facing the camera. It opens a list of your other scenes (and the one
  you're in): tick the props, and the avatar position, to bring along.
- Developer checks: `SNAPERA_SECTION=create` starts on a section;
  `SNAPERA_SHOTS=folder` saves screenshots of the window, the output and
  Create's view, then quits.

## 0.7.0

- **AI textures (Create → AI)**: describe a material ("blue denim", "freckled
  skin", "dragon scales") and Snapera makes a seamless, repeating texture for
  the part you pick, shown on the avatar right away and saved with it.
  - Runs on this PC with stable-diffusion.cpp, built into Snapera (Vulkan),
    and the SD-Turbo model (about 2 GB).
  - The model downloads by itself the first time you click Generate (or
    Download now): resumable, and checked against its SHA-256.
  - The AI loads only when you click Generate, and unloads (freeing its video
    memory) when you leave Create, hide the controls (F1), or an app starts
    using the Snapera Camera. Downloads pause while the camera is in use.
  - "Repeats" sets the pattern size. Applying a texture sets the part's color
    to white (it tints the texture); change it in Colors if you like.
  - Textures made this session can be put on any part with "Use here".
- **AI on this PC**: the AI tab rates your graphics card for the AI (RTX 2060
  class or better, 6 GB of its own memory; AMD and Intel equivalents) and says
  what to expect. After your first texture it shows real times.
- Snapera still starts on PCs without Vulkan: the AI's Vulkan library loads
  only when the AI first runs.
- Building Snapera now needs CMake, Ninja, the Vulkan SDK and LLVM (see
  SYSTEM_REQUIREMENTS.md). Users need none of them.

## 0.6.8

- **Face cutouts in sync with the tracker**: each cutout is now cut from the
  exact camera frame the tracker measured it on. Before, the tracker's boxes
  (from a frame or so earlier) were applied to the newest frame, so the
  picture slid inside the cutouts whenever you moved and jittered as that gap
  varied between frames.
- The cutouts now refresh with each tracking result, so Tracking → Max fps
  also sets how smooth they are (60 for the smoothest).

## 0.6.7

- **Stabilized face cutouts**, like a phone camera's digital stabilization.
  Each frame, every cutout lines its eye or mouth picture up with the
  previous frame's (to a fraction of a pixel) and moves by exactly that much;
  the face landmarks only pull it back gently so it can't drift off. On a
  recorded test clip this cuts the visible jitter about 2–3.5× (far eye
  2.17% → 0.61% of the cutout's width per frame, near eye 1.16% → 0.50%,
  mouth 1.33% → 0.43%). Cost: a fraction of a millisecond per frame.

## 0.6.6

- **Camera preview hidden by default**: Camera → Preview has a **Show camera**
  switch, off by default (remembered), so your raw webcam picture isn't seen
  if you stream the Snapera window.

## 0.6.5

- **Face tracking back to how it was in 0.6.1.** The cutout and eye/mouth
  changes in 0.6.2–0.6.4 made the cutouts shakier, so they are all undone.

## 0.6.4

- **Face cutouts: fixed the extra shaking from 0.6.2 and 0.6.3.**
  - The face crop eases smoothly toward the face instead of holding still and
    then jumping (each jump shook both eyes and the mouth).
  - Eye and mouth boxes are sized from the distance between the outer eye
    corners, a long and steady distance, instead of 3D sizes (the face
    model's depth is noisy).
  - The boxes are smoothed more.
  - The avatar's eye and mouth openings are measured in the picture again,
    still averaged over several points.

## 0.6.3

- **Steady face cutouts with the head turned**: the eye and mouth cutouts no
  longer shake when you turn away from the camera. Their boxes are now sized
  from the face's real (3D) size, so a turned eye or mouth doesn't make them
  shrink and jump, and they're smoothed like the head: steady while you're
  still, quick when you move.

## 0.6.2

- **Create keeps its avatar to itself**: a new avatar being made, and unsaved
  edits, show only in Create. Every other section (and the output) shows the
  avatar picked in Avatar, as saved. Going back to Create picks up where you
  left off, including after restarting Snapera.
- **The settings column keeps its width**: it is drawn at the saved width every
  time, and dragging its right edge changes it. Its narrowest width now fits
  the controls, so they no longer get cut off.
- **Steadier eyes and mouth, especially with the head turned or tilted**:
  - eye and mouth openings are measured in 3D across several points, so they
    don't wobble when the face is seen at an angle;
  - an eye seen nearly edge-on follows the other eye instead of shaking;
  - the face crop holds still for tiny movements, so the landmarks don't
    jitter with it;
  - a closed mouth ignores tiny lip movements, and the smoothing holds still
    when you're still but follows quickly when you talk or blink.

## 0.6.1

- **Shape sliders update live**: the new avatar follows the sliders while you
  drag them, instead of once after you let go.
- **No blink on rebuild**: the old mannequin stays on screen until the
  rebuilt one has loaded.
- **Edits kept while shaping**: colors, body, parts and face changes made to a
  new avatar are no longer lost when its shape changes.
- **Quieter terminal**: known harmless warnings (VRM extension not found,
  TEXCOORD_2, B0004 while a VRM 1.0 avatar loads, the renderer's "Unbatchable
  binned" notice) are no longer printed. Set `RUST_LOG` to see everything.

## 0.6

- **Scenes**: the Props section is now **Scene**. A scene is your props and
  where they are, kept apart from avatars. **Save scene** by name, click a
  saved scene to load it (with any avatar: attached props go to the same
  body part), **New empty scene**, and **Remove** saved scenes. Unsaved
  changes are marked, and replacing them asks first. Saved in
  `assets/scenes`.
- While making a new avatar, the scene is hidden (not deleted); it comes
  back when you create or discard the new avatar.
- **Fixed:** shape sliders not updating a new avatar. Each rebuild now
  writes its own preview file and switches to it, instead of reloading one
  file in place; old preview files are cleaned up.
- If reloading an avatar after Save ever stalls, it shows again after a few
  seconds instead of staying gone.

## 0.5.2

- **Fixed a crash** when a new avatar rebuilt (and possibly after Save):
  removed avatars stayed registered with Bevy's scene spawner, which then
  tried to update them when their file reloaded. Avatars are now fully
  unregistered when removed (this also stops a small leak on every avatar
  switch).
- **Fixed** generated avatars' toon shading failing to compile ("invalid
  field accessor uv"): they now have texture coordinates.
- Fixed a visibility warning for generated avatars (their face hangs from
  the head bone, which had no visibility).

## 0.5.1

- **"+ New avatar"** button (Avatar section, and the top card in Create):
  replaces the current avatar with a fresh default mannequin and opens it in
  Create. No separate Preview step.
- While making a new avatar, the top card says **New avatar · Not saved
  yet**, with a name box, **Create avatar**, **Discard** (back to the avatar
  from before) and undo/redo.
- The New tab is now **Shape**; its sliders update the new avatar live.
- Colors, Body, Parts, Face and other edits made to the new avatar survive
  shape changes and are saved into it when created.
- **New from this one** (Shape tab, on an avatar made in Snapera) starts a
  new avatar with its shape.

## 0.5

- **New base avatar** (Create → New): a plain mannequin generated from
  scratch, with sliders for height, build, shoulders, hips, head, neck, legs
  and arms, body and face colors, eyes and mouth on/off, and detail level.
  - **Preview** shows it on the right and rebuilds it a moment after you
    change something; **Stop preview** goes back to your avatar.
  - **Create avatar** saves it with your avatars (VRM 1.0) and switches to
    it. It's rigged for tracking and poses, blinks (both eyes, or one) and
    opens its mouth ("ah", "oh"), and works with every Create tool.
  - The settings are stored in the file: **Use its settings** brings them
    back to make a variation.
  - Built on a background thread, so the app keeps running.

## 0.4.1

- **Fixed:** Save as VRM 1.0 wrote empty (null) rotation and matrix entries
  into every node, and an empty references list, so the VRM validator
  rejected the file. It now passes those checks.
- Converted files mark which data is vertex data and which is index data
  (a glTF recommendation the validator hinted at).

## 0.4

- **VRM 1.0 avatars work fully**: face tracking and poses (humanoid bones),
  hair and clothes physics (spring bones), and toon shading with shade
  colors and outlines (MToon). Before, they loaded as plain models.
- **Save as VRM 1.0** (Create → Avatar card, for VRM 0.x avatars): a VRM 1.0
  copy with your edits. You review the VRM 1.0 license terms first
  (suggested from the current license) and confirm you may set them.
  Converts the model's facing, bones, expressions, look-at, spring bones,
  materials and license, following UniVRM's migration.
- VRM 0.x avatars now show their colors and toon shading the way other VRM
  apps do (colors were read as linear instead of sRGB, and the shading
  values weren't converted for the shader). Shadows may look a little
  different than before.
- The Avatar card shows the file's VRM version.

## 0.3.1

- **Drag props** in the output preview, like the avatar: drag to move
  (static or attached to a bone), scroll to resize, click to open it in
  Props. The avatar's position lock doesn't lock props.
- The face cutouts camera is switched off when no cutouts are shown, so it
  no longer runs an empty render pass every frame.

## 0.3

- **Avatar editing** in Create, with live preview, Undo / Redo (Ctrl+Z,
  Ctrl+Y) and saving:
  - **Colors**: every material's color, shade color and glow. Click the
    avatar in the editor to pick what's under the mouse.
  - **Body**: head, neck, torso, shoulders, arms, hands, legs and feet size.
  - **Parts**: hide pieces (glasses, hats, extra outfits); hidden parts are
    left out of the saved file.
  - **Face**: choose which face shapes blink, blink left/right, "ah" and
    "oh" move, and how much.
  - **Textures**: export any texture to paint elsewhere, replace it with
    your PNG or JPEG.
  - **Info**: name, version, author, contact (license shown).
  - **Save** (Ctrl+S) overwrites the file and keeps the previous version in
    `assets/backups`; **Save as new** writes a copy into your avatars and
    switches to it. Works for VRM 0.x and VRM 1.0 files.
  - Unsaved edits are kept when you switch to another avatar and back.
- The Create tab's sections are now tabs: View, Colors, Body, Parts, Face,
  Textures, Info, AI.
- **Prop library** card in Props: every prop file, click to add it to the
  scene, **Remove** sends the file to the Recycle Bin (and out of the scene).
- JPEG textures are supported.

## 0.2

- **Create tab** (first stage of the avatar creator):
  - an editor view of the avatar: drag to orbit, right-drag to pan, scroll
    to zoom, double-click to frame; Front, Side, Back, Full body and Face
    views; dark, gray or light background; a light that follows the camera;
  - pose switch: T-pose, your pose, or live tracking;
  - face tests: blink, "ah", "oh", and talking;
  - "AI on this PC": checks your graphics card, memory and free space, says
    how well the AI tools will run, and what to expect before anything
    downloads (nothing downloads yet).
  The editor only renders while Create is open. While it's open, the output
  shows the editor's pose and face too.
- **Shortcut strip** along the bottom of the preview (F1, T, C, R, mouse,
  Ctrl + scroll). H or a click hides it; "Shortcuts (H)" brings it back.
- **Fixed:** the letter shortcuts (T, C, R) fired while typing in a text
  box, such as a color code.
- The "Snapera Camera isn't installed" reminder now sits at the top-right of
  the preview.

## 0.1.2

- The status chips at the top (Output, Face and Camera fps) keep a fixed
  width, so changing numbers no longer shift the top bar around.
- The frame cap is now a hard limit. Before, mouse movement and new tracking
  results could draw extra frames past it (over 60 fps at a lower cap).

## 0.1.1

- **Fixed:** Discord (and other Chromium-based apps and browsers) crashing
  or lagging with Snapera Camera. The camera answered every frame request
  instantly, so those apps pulled hundreds of frames a second. It now
  delivers a steady 30 fps like real camera hardware.
- Frame conversion inside the camera is about 40% faster.
- A small reminder appears at start-up when Snapera Camera isn't installed,
  with a button that opens its settings. Close it with × (until next start)
  or "Don't remind me".

## 0.1

First numbered build. Everything so far, plus:

- **Snapera Camera**, a virtual webcam (Windows 11). Install it once from
  Output → Virtual camera; then any app that asks for a webcam (Discord, Zoom,
  Teams, OBS, browsers) can pick "Snapera Camera". Frames are only copied off
  the GPU while an app is watching, so it costs nothing otherwise.
- **Less delay**:
  - a new frame is drawn the moment face tracking has a result, instead of
    waiting for the next scheduled frame;
  - at most one frame waits for the screen (was two), and frames are no
    longer drawn one frame behind;
  - smoothing now follows real head movements almost at once and only
    smooths small jitter;
  - with the Auto camera format, cameras that offer uncompressed video at
    the chosen size and rate use it, skipping MJPEG decoding.
