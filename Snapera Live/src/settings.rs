//! Everything the user can change, saved to `settings.json`.
//!
//! Windows: `%APPDATA%\Snapera Live\settings.json` (copied from the old
//! `%APPDATA%\Snapera` the first time). Elsewhere: `~/.config/snapera-live/`.
//! Started with `run-dlss.cmd`: `settings\Snapera Live\` in the project
//! folder (see `snapera_shared::paths::settings_dir`).
//! Unknown or missing fields fall back to defaults, so older files keep working.
//!
//! This file has no Bevy code; the app wraps [`Settings`] in a resource.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use snapera_shared::Rgb;

/// What the Home page's setup checklist can't see for itself, and the page
/// the controls were left on.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct HomeSettings {
    /// A face calibration has worked at least once.
    pub face_calibrated: bool,
    /// Where the output goes has been chosen at least once.
    pub output_chosen: bool,
    /// The newest setup guide this person has been through (see
    /// `ui::wizard::GUIDE`): 0 before 1.19, whatever was set up then.
    pub setup_seen: u32,
    /// Every step is done (or was skipped): Snapera opens on the last page.
    pub set_up: bool,
    /// The page that was open last (`Section::name`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub last_page: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Settings {
    pub theme: ThemeSettings,
    pub camera: CameraSettings,
    pub tracking: TrackingSettings,
    pub voice: VoiceSettings,
    pub output: OutputSettings,
    pub avatar: AvatarSettings,
    pub pose: PoseSettings,
    /// The props of the current scene.
    pub props: Vec<PropSettings>,
    /// Which saved scene the props came from.
    pub scene: SceneSettings,
    pub cutouts: CutoutSettings,
    /// What stream events and keys set off, for the avatar in use (see
    /// `triggers`; the other avatars' are in `avatar_states`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<crate::triggers::Trigger>,
    pub twitch: crate::twitch::TwitchSettings,
    pub youtube: crate::youtube::YouTubeSettings,
    pub kick: crate::kick::KickSettings,
    /// Tracking from other programs and devices (see `remote`).
    pub remote: crate::remote::RemoteSettings,
    /// Sign-ins for Browse (Sketchfab, VRoid Hub).
    pub browse: crate::browse::BrowseSettings,
    /// Which features may go online.
    pub online: OnlineSettings,
    /// What is kept from passing through what.
    pub collision: CollisionSettings,
    /// The Home page's checklist and the page the panel opens on.
    pub home: HomeSettings,
    /// Where the window was (see `placement`).
    pub window: WindowPlace,
    /// Minimizing hides the window and leaves an icon by the clock (see `tray`).
    pub to_tray: bool,
    /// A picture behind the avatar (a file in the library, see
    /// `backdrop`), or none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub background_image: String,
    /// Setting triggers off from other programs (see `shortcuts`).
    pub control: crate::shortcuts::ControlSettings,
    /// Face shapes chosen by hand, by avatar file (see `faceshapes`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub face_maps: BTreeMap<String, Vec<crate::faceshapes::FaceChoice>>,
    /// What each other avatar had when it was last used (its scene, pose
    /// and placement), by avatar name. The avatar in use has its own in
    /// `props`, `scene`, `pose` and `avatar`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub avatar_states: BTreeMap<String, AvatarState>,
    /// A trigger is about to switch to another avatar for a while (see
    /// `swap_avatar_state`). Not kept.
    #[serde(skip)]
    pub visiting: bool,
    /// While a trigger's visit to another avatar lasts: that avatar's own
    /// triggers, put by until it's left. Not kept.
    #[serde(skip)]
    pub visited_triggers: Option<Option<Vec<crate::triggers::Trigger>>>,
    /// And the avatar it left (by name). Not kept.
    #[serde(skip)]
    pub visited_from: String,
}

/// One avatar's scene, pose and placement, kept while another avatar is in
/// use.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct AvatarState {
    pub scene: SceneSettings,
    pub props: Vec<PropSettings>,
    pub placement: AvatarPlacement,
    pub flipped: bool,
    /// How far its head turns (see `AvatarSettings::head_reach`); none
    /// for avatars kept before 1.8: all the way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head_reach: Option<f32>,
    /// How much it sways (see `AvatarSettings::sway`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sway: Option<f32>,
    /// Its toon shading (see `AvatarSettings::shade`): strength, edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shade: Option<[f32; 2]>,
    /// Its switches and parts as the user has them (see
    /// `AvatarSettings::toggles`, `parts`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<(BTreeMap<String, bool>, BTreeMap<String, bool>)>,
    pub pose: PoseSettings,
    /// Its face cutouts (where they sit on this avatar, how big…); `None`
    /// for avatars kept before 0.45, which take the current ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cutouts: Option<CutoutSettings>,
    /// How it follows you (mouth, blinks, hands' reach…).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tracking: Option<AvatarTracking>,
    /// Its triggers (1.8 on).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triggers: Option<Vec<crate::triggers::Trigger>>,
    /// Its camera, lights and background (1.9.4 on); none for avatars
    /// kept before, which take the current ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub look: Option<SceneLook>,
}

/// The tracking settings that belong to an avatar: how far its head turns,
/// how its mouth and eyes and brows move, how far its hands reach, how big
/// its idle and body moves are. The rest of `TrackingSettings` is about you,
/// your camera and your PC, and is shared by every avatar.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct AvatarTracking {
    pub head_strength: f32,
    pub mouth_gain: f32,
    pub mouth_range: f32,
    pub mouth_shape: MouthShape,
    pub blink_gain: f32,
    pub hand_reach: f32,
    pub hand_range: [f32; 3],
    pub hand_offset: [f32; 3],
    pub hand_snap: f32,
    pub idle_breathing: bool,
    pub idle_away: bool,
    pub idle_strength: f32,
    pub body_gain: f32,
    pub brows: bool,
    pub smile: bool,
    pub fine: bool,
    pub face_gain: f32,
    pub mouth_follows_shape: bool,
    pub gaze: bool,
    pub gaze_gain: f32,
}

impl Default for AvatarTracking {
    fn default() -> Self {
        Self::of(&TrackingSettings::default())
    }
}

impl AvatarTracking {
    pub fn of(t: &TrackingSettings) -> Self {
        Self {
            head_strength: t.head_strength,
            mouth_gain: t.mouth_gain,
            mouth_range: t.mouth_range,
            mouth_shape: t.mouth_shape,
            blink_gain: t.blink_gain,
            hand_reach: t.hand_reach,
            hand_range: t.hand_range,
            hand_offset: t.hand_offset,
            hand_snap: t.hand_snap,
            idle_breathing: t.idle_breathing,
            idle_away: t.idle_away,
            idle_strength: t.idle_strength,
            body_gain: t.body_gain,
            brows: t.brows,
            smile: t.smile,
            fine: t.fine,
            face_gain: t.face_gain,
            mouth_follows_shape: t.mouth_follows_shape,
            gaze: t.gaze,
            gaze_gain: t.gaze_gain,
        }
    }

    pub fn apply(&self, t: &mut TrackingSettings) {
        t.head_strength = self.head_strength;
        t.mouth_gain = self.mouth_gain;
        t.mouth_range = self.mouth_range;
        t.mouth_shape = self.mouth_shape;
        t.blink_gain = self.blink_gain;
        t.hand_reach = self.hand_reach;
        t.hand_range = self.hand_range;
        t.hand_offset = self.hand_offset;
        t.hand_snap = self.hand_snap;
        t.idle_breathing = self.idle_breathing;
        t.idle_away = self.idle_away;
        t.idle_strength = self.idle_strength;
        t.body_gain = self.body_gain;
        t.brows = self.brows;
        t.smile = self.smile;
        t.fine = self.fine;
        t.face_gain = self.face_gain;
        t.mouth_follows_shape = self.mouth_follows_shape;
        t.gaze = self.gaze;
        t.gaze_gain = self.gaze_gain;
    }
}

impl CutoutSettings {
    /// This avatar's cutouts, keeping what's about your face (Calibrate's
    /// fit, the shifts, how much is cut out) from `yours`.
    pub fn for_avatar(mut self, yours: &CutoutSettings) -> Self {
        self.fit = yours.fit;
        self.eye_shift = yours.eye_shift;
        self.mouth_shift = yours.mouth_shift;
        self.zoom = yours.zoom;
        self
    }
}

/// The name an avatar's scenes are kept under: its file name without the
/// folder and ".vrm" ("avatars/Kaiju.vrm" is "Kaiju").
pub fn avatar_key(file: &str) -> String {
    let name = file.rsplit('/').next().unwrap_or(file);
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    crate::edits::file_stem(stem)
}

// ---------------------------------------------------------------------------
// Cutouts
// ---------------------------------------------------------------------------

/// Your real eyes and mouth from the webcam, shown on the avatar's face.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct CutoutSettings {
    // (See `covers` for what the cutouts take over from tracking.)
    pub enabled: bool,
    pub eyes: bool,
    pub mouth: bool,
    /// Place the cutouts on the avatar's own eyes and mouth, found from its
    /// blink and mouth shapes. Off: use the manual positions below.
    pub auto_place: bool,
    /// Hide the avatar's own eyes and mouth while their cutouts show.
    pub hide_avatar_features: bool,
    /// Auto placement fine-tuning, in meters in the avatar's own space
    /// (x to its left, y up, z forward), and size multipliers.
    pub eye_nudge: [f32; 3],
    pub eye_scale: f32,
    pub mouth_nudge: [f32; 3],
    pub mouth_scale: f32,
    /// Positions in meters from the avatar's head bone, in the avatar's own
    /// space (x to its left, y up, z forward).
    pub eye_spacing: f32,
    pub eye_height: f32,
    pub eye_forward: f32,
    /// Width of each eye cutout, in meters.
    pub eye_size: f32,
    pub mouth_height: f32,
    pub mouth_forward: f32,
    pub mouth_size: f32,
    /// How soft the edges are (0 = hard, 1 = very soft).
    pub feather: f32,
    /// How much of your face around each feature is included (1 = tight).
    pub zoom: f32,
    /// What Calibrate measured, to line the cutouts up on your face.
    pub fit: CutoutFit,
    /// Moves the part of your face that's cut out (in eye spans, the
    /// distance between your eyes): the eyes toward your nose and up, the
    /// mouth up.
    pub eye_shift: [f32; 2],
    pub mouth_shift: f32,
}

/// Lines the cutouts up on your face, measured by Calibrate while you look
/// straight at the camera: for your right eye, left eye and mouth, how far
/// to move what's cut out (across and down your face, in eye spans) and
/// how much bigger to cut it. Both eyes come out the same size and level.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct CutoutFit {
    pub eye_right: [f32; 3],
    pub eye_left: [f32; 3],
    pub mouth: [f32; 3],
}

impl Default for CutoutFit {
    fn default() -> Self {
        Self {
            eye_right: [0.0, 0.0, 1.0],
            eye_left: [0.0, 0.0, 1.0],
            mouth: [0.0, 0.0, 1.0],
        }
    }
}

impl CutoutSettings {
    /// What the cutouts show in place of the avatar's own: (eyes, mouth).
    /// Tracking leaves those alone meanwhile: blinks and eye direction for
    /// the eyes; mouth opening, mouth shape, lip sync and smile for the
    /// mouth.
    pub fn covers(&self) -> (bool, bool) {
        (self.enabled && self.eyes, self.enabled && self.mouth)
    }
}

impl Default for CutoutSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            eyes: true,
            mouth: true,
            auto_place: true,
            hide_avatar_features: true,
            eye_nudge: [0.0; 3],
            eye_scale: 1.0,
            mouth_nudge: [0.0; 3],
            mouth_scale: 1.0,
            eye_spacing: 0.032,
            eye_height: 0.07,
            eye_forward: 0.095,
            eye_size: 0.045,
            mouth_height: 0.02,
            mouth_forward: 0.095,
            mouth_size: 0.06,
            feather: 0.35,
            zoom: 1.0,
            fit: CutoutFit::default(),
            eye_shift: [0.0; 2],
            mouth_shift: 0.0,
        }
    }
}

// ---------------------------------------------------------------------------
// Theme (shared with the other app: see snapera_shared::look)
// ---------------------------------------------------------------------------

pub use snapera_shared::look::{Palette, ThemeMode, ThemeSettings};

// ---------------------------------------------------------------------------
// Camera and tracking
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PixelFormat {
    #[default]
    Auto,
    Mjpeg,
    Yuyv,
    Nv12,
}

impl PixelFormat {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Mjpeg, Self::Yuyv, Self::Nv12];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Mjpeg => "MJPEG",
            Self::Yuyv => "YUYV",
            Self::Nv12 => "NV12",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct CameraSettings {
    /// Index in the camera list, used if the name below is not found.
    pub device: u32,
    /// Name of the chosen camera. Empty means "pick a real (not virtual) one".
    pub device_name: String,
    /// No camera: the app runs without a webcam (and without face tracking).
    pub off: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub format: PixelFormat,
    /// Show the control panel's webcam preview mirrored, like a selfie.
    pub mirror_preview: bool,
    /// Show the raw webcam picture in the Camera section. Off by default, so
    /// it isn't seen if the app window is streamed.
    pub show_preview: bool,
}

impl Default for CameraSettings {
    fn default() -> Self {
        Self {
            device: 0,
            device_name: String::new(),
            off: false,
            width: 1280,
            height: 720,
            fps: 30,
            format: PixelFormat::Auto,
            mirror_preview: true,
            show_preview: false,
        }
    }
}

/// Which of the avatar's mouth shapes opening your mouth drives.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MouthShape {
    /// The "A" (aa) shape, the standard open mouth.
    #[default]
    A,
    /// The "O" (oh) shape, often a bigger opening.
    O,
    /// Both together.
    Both,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct TrackingSettings {
    pub enabled: bool,
    /// How far the avatar's head follows yours (1 = same amount).
    pub head_strength: f32,
    /// 0 = snappy, 1 = very smooth.
    pub smoothing: f32,
    /// Multiplies how far the mouth opens.
    pub mouth_gain: f32,
    /// How far past 100% the avatar's mouth shape may go (1 = not past it).
    /// Some avatars have very small mouth shapes.
    pub mouth_range: f32,
    pub mouth_shape: MouthShape,
    /// Multiplies how strongly the eyes close.
    pub blink_gain: f32,
    /// Highest number of camera frames tracked per second. Lower uses less CPU.
    pub max_fps: u32,
    /// Follow your hands with the webcam: the avatar's arms, hands and fingers.
    pub hands: bool,
    /// Exchange left and right (for cameras that mirror their picture).
    pub hands_swap: bool,
    /// Move the fingers too.
    pub hand_fingers: bool,
    /// How far the avatar's hands reach for a given movement of yours.
    pub hand_reach: f32,
    /// How far the avatar's hands move for yours along each way (sideways,
    /// up and down, toward the camera): from Calibrate, or set by hand.
    pub hand_range: [f32; 3],
    /// Where the avatar's hands are moved to (arm lengths: outward, up,
    /// forward), on top of tracking: from Calibrate, or set by hand.
    pub hand_offset: [f32; 3],
    /// Idle animations (see `idle`): the chest breathing, and the head,
    /// eyes and blinks kept moving while the camera doesn't see your face.
    pub idle_breathing: bool,
    pub idle_away: bool,
    /// How big the idle movements are (1 = as designed).
    pub idle_strength: f32,
    /// The avatar's mouse (a prop that slides with the hand on it) moves
    /// as the real mouse pointer does.
    pub mouse_moves: bool,
    /// How near your tracked hand has to come to its mouse or keyboard
    /// (arm lengths) for the avatar's to snap onto it; it lets go at half as
    /// far again.
    pub hand_snap: f32,
    /// How far the avatar's mouse moves for a movement of yours while a game
    /// hides the pointer (read from the mouse itself, not the pointer).
    pub game_mouse: f32,
    /// The body follows the head: it leans when you move sideways or come
    /// nearer, and turns a little with your head.
    pub body: bool,
    /// Multiplies how far the body moves.
    pub body_gain: f32,
    /// While the body leans, the hands stay where the pose put them (on a
    /// mouse, on a keyboard): the arms give instead.
    pub body_hands_stay: bool,
    /// How many processor threads the tracking models may use: 1, 2 or 4
    /// (0, not chosen, is 1: see `tracking_threads`).
    pub threads: u32,
    /// Carry your brows onto the avatar (if it has brow shapes).
    pub brows: bool,
    /// Carry your smile onto the avatar (if it has a smile shape).
    pub smile: bool,
    /// Carry the finer parts of your face onto the avatar: a crooked
    /// smile, a frown, wide eyes, puffed cheeks… (where it has the shapes).
    pub fine: bool,
    /// Multiplies how strongly brows and smile show.
    pub face_gain: f32,
    /// A wide or pursed mouth picks the avatar's mouth shape (camera-driven
    /// mouth only).
    pub mouth_follows_shape: bool,
    /// Turn the avatar's eyes where yours look (if its eyes can turn).
    pub gaze: bool,
    /// Multiplies how far the eyes turn.
    pub gaze_gain: f32,
}

impl Default for TrackingSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            head_strength: 1.0,
            smoothing: 0.35,
            mouth_gain: 1.0,
            mouth_range: 1.0,
            mouth_shape: MouthShape::A,
            blink_gain: 1.0,
            max_fps: 30,
            hands: false,
            hands_swap: false,
            hand_fingers: true,
            hand_reach: 1.0,
            hand_range: [1.0; 3],
            hand_offset: [0.0; 3],
            idle_breathing: true,
            idle_away: true,
            idle_strength: 1.0,
            mouse_moves: true,
            hand_snap: 0.08,
            game_mouse: 1.0,
            body: true,
            body_gain: 1.0,
            body_hands_stay: true,
            threads: 0,
            brows: true,
            smile: true,
            fine: true,
            face_gain: 1.0,
            mouth_follows_shape: true,
            gaze: true,
            gaze_gain: 1.0,
        }
    }
}

/// When your voice moves the avatar's mouth.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VoiceMode {
    /// Together with the camera: whichever opens the mouth more. Voice
    /// alone when the camera loses your face.
    #[default]
    WithCamera,
    /// Only while the camera can't see your face.
    FaceLost,
    /// Always the voice; the camera doesn't move the mouth.
    VoiceOnly,
}

/// Microphone lip sync.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct VoiceSettings {
    pub enabled: bool,
    /// The microphone's name; empty for Windows' default one.
    pub device: String,
    /// Sounds quieter than this (decibels, 0 = loudest) don't open the mouth.
    pub gate_db: f32,
    /// Multiplies how far a given loudness opens the mouth.
    pub sensitivity: f32,
    pub mode: VoiceMode,
    /// Shape the mouth by the vowel you're saying (A, I, U, E, O), on
    /// avatars that have those shapes.
    pub vowels: bool,
    /// Show the consonants heard ("p", "s", "f"…): the mouth closes,
    /// narrows, or takes the avatar's own shape for them.
    pub consonants: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            device: String::new(),
            gate_db: -45.0,
            sensitivity: 1.0,
            mode: VoiceMode::WithCamera,
            vowels: true,
            consonants: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Output window and rendering
// ---------------------------------------------------------------------------

/// How large the avatar is rendered, compared with the output. Smaller is
/// cheaper for the graphics card; FSR 1 brings it up to the output's size.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RenderScale {
    /// The output's own size (no upscaling).
    #[default]
    Native,
    /// 67% of the width and height.
    Quality,
    /// 59%.
    Balanced,
    /// 50%: a quarter of the pixels.
    Performance,
}

impl RenderScale {
    pub fn factor(self) -> f32 {
        match self {
            Self::Native => 1.0,
            Self::Quality => 0.67,
            Self::Balanced => 0.59,
            Self::Performance => 0.5,
        }
    }
}

/// What brings the smaller rendering up to the output's size.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Upscaler {
    /// FSR 1, built into Snapera: works everywhere.
    #[default]
    Fsr1,
    /// AMD's FSR SDK: FSR 4 on Radeon cards that support it, FSR 3.1 on
    /// the others. Needs the Vulkan renderer and AMD's files.
    FsrSdk,
    /// NVIDIA DLSS, on GeForce RTX cards. Needs the Vulkan renderer and a
    /// build of Snapera Live that includes it.
    Dlss,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct OutputSettings {
    /// Raw camera: the output shows the webcam's own picture, not the
    /// avatar. Not saved: the app always starts with the avatar.
    #[serde(skip)]
    pub raw_camera: bool,
    /// Resolution the avatar is rendered at, independent of the window size.
    pub width: u32,
    pub height: u32,
    /// Highest frame rate the output renders at.
    pub fps_cap: u32,
    pub vsync: bool,
    /// Run below normal priority, so games get the CPU first.
    pub low_priority: bool,
    /// Multisample anti-aliasing: 1 (off), 2, 4 or 8.
    pub msaa: u32,
    pub background: Rgb,
    pub light_intensity: f32,
    /// The key light's color.
    pub light_color: Rgb,
    /// Light direction, in degrees.
    pub light_yaw: f32,
    pub light_pitch: f32,
    pub ambient: f32,
    pub shadows: bool,
    /// Camera framing.
    pub camera_distance: f32,
    pub camera_height: f32,
    pub camera_fov: f32,
    /// The camera moved round the avatar (degrees: to the side, and up),
    /// and shifted sideways (meters).
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub camera_side: f32,
    /// Send the output to "Snapera Camera", the virtual webcam.
    pub virtual_camera: bool,
    /// Share the output with other apps as a Spout2 sender (Windows).
    pub spout: bool,
    /// Nothing behind the avatar: the output's background is see-through.
    /// Always on with Spout and off without (see `one_output`).
    pub transparent: bool,
    /// The upscaler chosen before Spout switched to FSR 1, in settings from
    /// 0.22 to 0.23.1 (see `one_output`). Not set any more.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub upscaler_before_spout: Option<Upscaler>,
    /// Render the avatar smaller and upscale it to the output size (FSR 1).
    pub render_scale: RenderScale,
    /// How much the upscaled picture is sharpened, 0 to 1.
    pub sharpness: f32,
    pub upscaler: Upscaler,
    /// At start-up, remind me if Snapera Camera isn't installed.
    pub remind_camera_install: bool,
    /// The "Setting up DLSS" prompt has been shown (it comes up by itself
    /// the first time DLSS is chosen and something is still needed).
    pub dlss_help_seen: bool,
    /// Where the "show controls" button sits while only the output shows,
    /// as a share of the window (across, down). It can be dragged.
    pub controls_button: [f32; 2],
}

impl Default for OutputSettings {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            fps_cap: 30,
            vsync: true,
            low_priority: true,
            msaa: 4,
            background: [0, 255, 0],
            light_color: [255, 255, 255],
            camera_yaw: 0.0,
            camera_pitch: 0.0,
            camera_side: 0.0,
            light_intensity: 10_000.0,
            light_yaw: 0.0,
            light_pitch: 60.0,
            ambient: 400.0,
            shadows: false,
            camera_distance: 1.7,
            camera_height: 1.35,
            camera_fov: 35.0,
            virtual_camera: true,
            spout: false,
            transparent: false,
            upscaler_before_spout: None,
            render_scale: RenderScale::Native,
            sharpness: 0.8,
            upscaler: Upscaler::Fsr1,
            remind_camera_install: true,
            dlss_help_seen: false,
            controls_button: [0.02, 0.95],
            raw_camera: false,
        }
    }
}

// ---------------------------------------------------------------------------
// Avatar, pose and props
// ---------------------------------------------------------------------------

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct AvatarSettings {
    /// Path inside the `assets` folder, with forward slashes.
    pub file: String,
    pub position: [f32; 3],
    pub scale: f32,
    /// Turn in degrees.
    pub yaw: f32,
    /// Extra 180-degree turn, for avatars that show their back.
    pub flipped: bool,
    /// How much of your head's turn this avatar's head makes (1: all of
    /// it), for avatars whose head sits inside something: a helmet, a
    /// hood, a high collar.
    pub head_reach: f32,
    /// How much its hair, tails and cloth swing (1: as the avatar was
    /// made; 0: held still; 2: loose).
    pub sway: f32,
    /// How strong its toon shading is: 0 lit flat, 1 as made, 2 deep.
    pub shade: f32,
    /// How hard the edge of that shade is: 0 a soft fade, 1 as made, 2 a
    /// hard line.
    pub shade_edge: f32,
    /// Its menu's switches the user has turned (by name: on or off; one
    /// not here is as it starts). See `parts`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub toggles: BTreeMap<String, bool>,
    /// Its parts the user has shown or hidden (by the mesh's name; one
    /// not here is as the avatar came, or as its switches leave it).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, bool>,
    /// Placement can't be changed (sliders greyed out, no dragging).
    pub locked: bool,
}

/// Where the avatar stands (position, size, turn), kept with a scene.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct AvatarPlacement {
    pub position: [f32; 3],
    pub scale: f32,
    /// Turn in degrees.
    pub yaw: f32,
}

impl AvatarPlacement {
    /// Centered, normal size, facing the camera.
    pub const NEUTRAL: Self = Self {
        position: [0.0; 3],
        scale: 1.0,
        yaw: 0.0,
    };
}

impl Default for AvatarPlacement {
    fn default() -> Self {
        Self::NEUTRAL
    }
}

impl AvatarSettings {
    /// Where the avatar stands now.
    pub fn placement(&self) -> AvatarPlacement {
        AvatarPlacement {
            position: self.position,
            scale: self.scale,
            yaw: self.yaw,
        }
    }

    /// Moves the avatar to `p`. (`flipped` isn't part of a placement: it
    /// fixes avatars that face away, so it belongs to the avatar.)
    pub fn place(&mut self, p: AvatarPlacement) {
        self.position = p.position;
        self.scale = p.scale;
        self.yaw = p.yaw;
    }
}

impl Default for AvatarSettings {
    fn default() -> Self {
        Self {
            file: "avatar.vrm".into(),
            position: [0.0; 3],
            scale: 1.0,
            yaw: 0.0,
            flipped: false,
            head_reach: 1.0,
            sway: 1.0,
            shade: 1.0,
            shade_edge: 1.0,
            toggles: BTreeMap::new(),
            parts: BTreeMap::new(),
            locked: false,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct PoseSettings {
    /// Degrees. Lowers both arms from the T-pose.
    pub arms_down: f32,
    pub arms_forward: f32,
    pub elbow_bend: f32,
    /// Forward lean of the spine.
    pub lean: f32,
    /// Turn of the upper body.
    pub body_turn: f32,
    /// Extra rotation per bone, in degrees (X, Y, Z), in the avatar's own space.
    pub bones: BTreeMap<String, [f32; 3]>,
}

impl Default for PoseSettings {
    fn default() -> Self {
        Self {
            arms_down: 70.0,
            arms_forward: 0.0,
            elbow_bend: 0.0,
            lean: 0.0,
            body_turn: 0.0,
            bones: BTreeMap::new(),
        }
    }
}

fn is_zero(id: &u64) -> bool {
    *id == 0
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PropMode {
    /// Stays put in the scene, like a desk.
    #[default]
    Static,
    /// Follows a bone of the avatar, like a hat.
    Attached,
    /// Follows another prop, like a mug on a desk.
    OnProp,
}

/// What a prop can be attached to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AttachTarget {
    /// Nothing: it stays where it is in the scene.
    Scene,
    /// A bone of the avatar, by name ("Head", "RightHand").
    Bone(String),
    /// Another prop, by id.
    Prop(u64),
}

impl PropSettings {
    pub fn attached_to(&self) -> AttachTarget {
        match self.mode {
            PropMode::Static => AttachTarget::Scene,
            PropMode::Attached => AttachTarget::Bone(self.bone.clone()),
            PropMode::OnProp => AttachTarget::Prop(self.on_prop),
        }
    }

    pub fn attach(&mut self, to: &AttachTarget) {
        match to {
            AttachTarget::Scene => self.mode = PropMode::Static,
            AttachTarget::Bone(bone) => {
                self.mode = PropMode::Attached;
                self.bone.clone_from(bone);
            }
            AttachTarget::Prop(id) => {
                self.mode = PropMode::OnProp;
                self.on_prop = *id;
            }
        }
    }
}

/// Whether prop `id` may be attached to prop `to`: not to itself, and not to
/// a prop that hangs from it (they'd carry each other in a circle).
pub fn can_attach_to_prop(props: &[PropSettings], id: u64, to: u64) -> bool {
    let mut at = to;
    for _ in 0..=props.len() {
        if at == id {
            return false;
        }
        match props.iter().find(|p| p.id == at) {
            Some(p) if p.mode == PropMode::OnProp => at = p.on_prop,
            Some(_) => return true,
            None => return false,
        }
    }
    false
}

/// The current scene: a set of props, saved and loaded on its own, apart
/// from avatars.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct SceneSettings {
    /// Name of the saved scene the props were loaded from or saved as
    /// (empty: not saved).
    pub name: String,
    /// Limbs hidden in this scene (keys of [`LIMBS`]); the avatar itself
    /// isn't changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hidden_limbs: Vec<String>,
    /// Props can't be moved, turned, resized, re-attached or deleted (no
    /// dragging, no handles, their sliders greyed out).
    pub locked: bool,
    /// The camera can't be moved: not by mouse over the picture, and its
    /// Framing sliders greyed out. (Loading a scene still sets it.)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub camera_locked: bool,
}

pub use snapera_shared::LIMBS;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct PropSettings {
    pub id: u64,
    pub name: String,
    /// Path inside the `assets` folder, with forward slashes.
    pub file: String,
    pub mode: PropMode,
    /// Bone name for attached props, such as "Head" or "RightHand".
    pub bone: String,
    /// The prop it's on (its id), for props attached to another prop.
    #[serde(skip_serializing_if = "is_zero")]
    pub on_prop: u64,
    pub position: [f32; 3],
    /// Degrees (X, Y, Z).
    pub rotation: [f32; 3],
    pub scale: f32,
    pub visible: bool,
    /// How each hand's fingers lie on it, while it's shown (see `grip`).
    #[serde(skip_serializing_if = "PropGrips::is_none")]
    pub grips: PropGrips,
    /// What it is, which decides what magnetizes to it (see `magnet`).
    #[serde(skip_serializing_if = "PropKind::is_auto")]
    pub kind: PropKind,
    /// Whether it snaps onto a prop under it when set down near one (none:
    /// mice and keyboards do, the rest don't).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sticks: Option<bool>,
    /// Which of the avatar's hands rest on it by themselves.
    #[serde(skip_serializing_if = "HandsOn::is_auto")]
    pub hands: HandsOn,
}

/// How small and how large a prop can be made (its file's size times this):
/// files made in centimetres come in a hundred times too big.
pub const PROP_SCALE: (f32, f32) = (0.0005, 200.0);

/// What a prop is, as far as magnetizing goes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PropKind {
    /// Told from its name.
    #[default]
    Auto,
    Mouse,
    Keyboard,
    Desk,
    Other,
}

impl PropKind {
    fn is_auto(&self) -> bool {
        *self == PropKind::Auto
    }

    /// What a prop called this (its name, or its file's) most likely is.
    /// One thing only: a keyboard and mouse in one piece is neither, since
    /// there's no telling which part is which.
    pub fn from_name(name: &str) -> PropKind {
        let name = name.to_lowercase().replace(['_', '-'], " ");
        let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
        // (A mouse pad is no mouse, a desk lamp no desk.)
        if has(&["mouse pad", "mousepad", "mouse mat", "desk mat", "lamp"]) {
            return PropKind::Other;
        }
        let found = [
            (PropKind::Mouse, has(&["mouse", "mice"])),
            (PropKind::Keyboard, has(&["keyboard", "keeb"])),
            (PropKind::Desk, has(&["desk", "table", "workbench"])),
        ];
        match found.iter().filter(|(_, is)| *is).collect::<Vec<_>>().as_slice() {
            [(kind, _)] => *kind,
            _ => PropKind::Other,
        }
    }
}

/// Which hands rest on a prop by themselves.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HandsOn {
    /// The right on a mouse, the left on a keyboard (both, with no mouse
    /// for the right), none on anything else.
    #[default]
    Auto,
    None,
    Left,
    Right,
    Both,
}

impl HandsOn {
    fn is_auto(&self) -> bool {
        *self == HandsOn::Auto
    }
}

/// A hand's fingers on a prop: thumb, index, middle, ring, little, each
/// joint from the knuckle out, from 0 (straight) to 1 (closed).
pub type Curls = [[f32; 3]; 5];

/// The grips a prop gives the avatar's hands (none: the fingers are left to
/// the pose and to hand tracking).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
#[serde(default)]
pub struct PropGrips {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Curls>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Curls>,
    /// With hand tracking, the prop slides along with the hand on it (a
    /// mouse on a desk): across the surface, never lifted off it. (None:
    /// a mouse does, the rest don't.)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slides: Option<bool>,
}

impl PropGrips {
    fn is_none(&self) -> bool {
        self.left.is_none() && self.right.is_none() && self.slides.is_none()
    }
}

impl PropSettings {
    /// What it is: as chosen, else told from its name and its file's.
    pub fn kind(&self) -> PropKind {
        match self.kind {
            PropKind::Auto => match PropKind::from_name(&self.name) {
                PropKind::Other => {
                    let file = self.file.rsplit('/').next().unwrap_or(&self.file);
                    PropKind::from_name(file)
                }
                kind => kind,
            },
            kind => kind,
        }
    }

    /// Whether it snaps onto a prop under it when set down near one.
    pub fn sticks(&self) -> bool {
        self.mode != PropMode::Attached && self.sticks.unwrap_or(matches!(self.kind(), PropKind::Mouse | PropKind::Keyboard))
    }

    /// Whether it slides with the one hand that's on it.
    pub fn slides(&self) -> bool {
        self.mode != PropMode::Attached && self.grips.slides.unwrap_or(self.kind() == PropKind::Mouse)
    }
}

impl Settings {
    /// The prop each hand rests on by itself: `[left, right]`, by id. A
    /// prop's own choice comes first, then the usual places: the right
    /// hand on a mouse, the left on a keyboard, and the right there too if
    /// nothing else has it. (Props on the avatar itself, and hidden ones,
    /// aren't rested on.)
    pub fn hands_on(&self) -> [Option<u64>; 2] {
        let mut out = [None, None];
        let props = || self.props.iter().filter(|p| p.visible && p.mode != PropMode::Attached);
        let mut give = |side: usize, id: u64| {
            if out[side].is_none() {
                out[side] = Some(id);
            }
        };
        for p in props() {
            match p.hands {
                HandsOn::Left => give(0, p.id),
                HandsOn::Right => give(1, p.id),
                HandsOn::Both => {
                    give(0, p.id);
                    give(1, p.id);
                }
                HandsOn::Auto | HandsOn::None => {}
            }
        }
        let auto = |kind: PropKind| props().filter(move |p| p.hands == HandsOn::Auto && p.kind() == kind);
        for p in auto(PropKind::Mouse) {
            give(1, p.id);
        }
        for p in auto(PropKind::Keyboard) {
            give(0, p.id);
        }
        for p in auto(PropKind::Keyboard) {
            give(1, p.id);
        }
        out
    }

    /// The prop that slides with each hand (`[left, right]`): one that hand
    /// alone is on, by itself (`hands_on`) or by a finger shape given it.
    pub fn slides_with(&self) -> [Option<u64>; 2] {
        let resting = self.hands_on();
        let on = |p: &PropSettings, side: usize| {
            resting[side] == Some(p.id) || (p.visible && [p.grips.left, p.grips.right][side].is_some())
        };
        [0, 1].map(|side| {
            self.props
                .iter()
                .find(|p| p.visible && p.slides() && on(p, side) && !on(p, 1 - side))
                .map(|p| p.id)
        })
    }
}

impl Default for PropSettings {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            file: String::new(),
            mode: PropMode::Static,
            bone: "Head".into(),
            on_prop: 0,
            position: [0.0, 1.0, 0.35],
            rotation: [0.0; 3],
            scale: 1.0,
            visible: true,
            grips: PropGrips::default(),
            kind: PropKind::Auto,
            sticks: None,
            hands: HandsOn::Auto,
        }
    }
}

impl Settings {
    /// The avatar changed from `old` to `new` (files): puts away the old
    /// one's scene, pose and placement, and brings back the new one's (an
    /// empty scene and the standard pose if it was never used).
    pub fn swap_avatar_state(&mut self, old: &str, new: &str) {
        let (old, new) = (avatar_key(old), avatar_key(new));
        if old == new {
            return;
        }
        let next = self.avatar_states.remove(&new).unwrap_or_default();
        let look = SceneLook::of_settings(self);
        // A trigger's visit to another avatar (it switches, plays
        // something, comes back): the triggers stay those of the avatar
        // it left, on the Triggers page and for what can go off, and the
        // visited avatar's own wait untouched.
        let leaving = self.visited_triggers.take();
        let entering = std::mem::take(&mut self.visiting);
        let previous = AvatarState {
            scene: std::mem::replace(&mut self.scene, next.scene),
            props: std::mem::replace(&mut self.props, next.props),
            placement: self.avatar.placement(),
            flipped: self.avatar.flipped,
            head_reach: Some(self.avatar.head_reach),
            sway: Some(self.avatar.sway),
            shade: Some([self.avatar.shade, self.avatar.shade_edge]),
            parts: Some((std::mem::take(&mut self.avatar.toggles), std::mem::take(&mut self.avatar.parts))),
            pose: std::mem::replace(&mut self.pose, next.pose),
            cutouts: Some(self.cutouts),
            tracking: Some(AvatarTracking::of(&self.tracking)),
            triggers: match &leaving {
                Some(own) => own.clone(),
                None => Some(self.triggers.clone()),
            },
            look: Some(look),
        };
        // Its own camera, lights and background; one never used starts
        // from the current ones.
        if let Some(look) = &next.look {
            look.apply_to(self);
        }
        self.avatar.place(next.placement);
        self.avatar.flipped = next.flipped;
        self.avatar.head_reach = next.head_reach.unwrap_or(1.0);
        self.avatar.sway = next.sway.unwrap_or(1.0);
        [self.avatar.shade, self.avatar.shade_edge] = next.shade.unwrap_or([1.0, 1.0]);
        (self.avatar.toggles, self.avatar.parts) = next.parts.unwrap_or_default();
        // Its own cutouts and tracking; one never used (or kept before
        // these were per avatar) starts from the current ones.
        if let Some(cutouts) = next.cutouts {
            self.cutouts = cutouts.for_avatar(&self.cutouts);
        }
        if let Some(tracking) = next.tracking {
            tracking.apply(&mut self.tracking);
        }
        // Its own triggers: a trigger belongs to the avatar it was made
        // on, and one with none has none (they can be imported).
        if entering {
            self.visited_triggers = Some(next.triggers);
            // (A visit from a visit: still from the first.)
            if leaving.is_none() {
                self.visited_from.clone_from(&old);
            }
        } else if leaving.is_none() {
            self.triggers = next.triggers.unwrap_or_default();
        } else if self.visited_from != new {
            // Not back from the visit, but on to an avatar chosen by hand:
            // the triggers go back to the one they're from.
            let theirs = std::mem::replace(&mut self.triggers, next.triggers.unwrap_or_default());
            if let Some(first) = self.avatar_states.get_mut(&self.visited_from) {
                first.triggers = Some(theirs);
            }
        }
        self.avatar_states.insert(old, previous);
    }

    /// The other avatars that have triggers: (name, how many).
    pub fn avatars_with_triggers(&self) -> Vec<(String, usize)> {
        self.avatar_states
            .iter()
            .filter_map(|(name, state)| Some((name.clone(), state.triggers.as_ref()?.len())))
            .filter(|(_, count)| *count > 0)
            .collect()
    }

    /// Copies another avatar's triggers to this one's (after its own, as
    /// new ones). Returns how many.
    pub fn import_triggers(&mut self, from: &str) -> usize {
        let Some(theirs) = self.avatar_states.get(from).and_then(|s| s.triggers.clone()) else { return 0 };
        let mut id = self.triggers.iter().map(|t| t.id).max().unwrap_or(0);
        let count = theirs.len();
        for mut trigger in theirs {
            id += 1;
            trigger.id = id;
            self.triggers.push(trigger);
        }
        count
    }

    /// An avatar file was renamed: what's kept for it goes by the new name,
    /// and it stays the avatar in use if it was.
    pub fn avatar_renamed(&mut self, old: &str, new: &str) {
        if self.avatar.file == old {
            new.clone_into(&mut self.avatar.file);
        }
        if old != new
            && let Some(choices) = self.face_maps.remove(old)
        {
            self.face_maps.insert(new.to_owned(), choices);
        }
        let (old, new) = (avatar_key(old), avatar_key(new));
        if old != new
            && let Some(state) = self.avatar_states.remove(&old)
        {
            self.avatar_states.insert(new, state);
        }
    }

    /// A new prop id, one higher than any in use.
    pub fn next_prop_id(&self) -> u64 {
        self.props.iter().map(|p| p.id).max().unwrap_or(0) + 1
    }
}

// ---------------------------------------------------------------------------
// Loading and saving
// ---------------------------------------------------------------------------

/// This app's settings file (a copy of the one from before the split, the
/// first time).
pub fn settings_path() -> PathBuf {
    snapera_shared::paths::settings_file(snapera_shared::paths::App::Live)
}

/// Loads settings, falling back to defaults if the file is missing or broken.
pub fn load() -> Settings {
    let mut settings = load_own();
    // The look is shared with Snapera Create (`%APPDATA%\Snapera\look.json`).
    settings.theme = snapera_shared::look::load_shared(&settings.theme);
    settings
}

/// Live's own settings file, as it is.
fn load_own() -> Settings {
    read_or_recover(&settings_path())
}

/// Reads the settings file. Each time that works, a spare copy is kept
/// beside it (`settings.backup.json`). A file that can't be read (the power
/// went while it was being written) is put aside as
/// `settings.unreadable.json`, not saved over, and the spare is used.
fn read_or_recover(path: &Path) -> Settings {
    let (spare, aside) = (path.with_extension("backup.json"), path.with_extension("unreadable.json"));
    let why = match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(settings) => {
                keep_spare(&bytes, &spare);
                return settings;
            }
            Err(why) => why.to_string(),
        },
        Err(why) if why.kind() == std::io::ErrorKind::NotFound => return Settings::starter(),
        Err(why) => why.to_string(),
    };
    let _ = std::fs::copy(path, &aside);
    let from_spare = std::fs::read(&spare).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    eprintln!("[settings] {} can't be read ({why}): using {}", path.display(), if from_spare.is_some() { "the spare copy" } else { "the usual settings" });
    from_spare.unwrap_or_default()
}

/// Writes the spare copy of the settings, without the sign-ins: those
/// change as they're used, and signing out should leave none behind.
fn keep_spare(bytes: &[u8], spare: &Path) {
    fn without_sign_ins(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(all) => {
                for (name, value) in all {
                    if name.ends_with("_token") {
                        *value = "".into();
                    } else {
                        without_sign_ins(value);
                    }
                }
            }
            serde_json::Value::Array(all) => all.iter_mut().for_each(without_sign_ins),
            _ => {}
        }
    }
    let Ok(mut value) = serde_json::from_slice(bytes) else { return };
    without_sign_ins(&mut value);
    let Ok(text) = serde_json::to_vec_pretty(&value) else { return };
    if std::fs::read(spare).is_ok_and(|before| before == text) {
        return;
    }
    if let Err(why) = std::fs::write(spare, text) {
        eprintln!("[settings] couldn't keep a spare copy: {why}");
    }
}

/// Where the window was last, read before anything else is (the splash
/// opens on the same monitor).
pub fn last_window() -> Option<WindowPlace> {
    #[derive(Deserialize)]
    struct OnlyThat {
        window: WindowPlace,
    }
    let text = std::fs::read(settings_path()).ok()?;
    serde_json::from_slice::<OnlyThat>(&text).ok().map(|s| s.window).filter(|w| w.known)
}

/// What collision does. Each part can be switched off on its own: an
/// avatar posed right up against its desk moves more freely without the
/// body part, and one with a very round body without the arms-and-body one.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct CollisionSettings {
    /// What the avatar wears (headphones, a hat) stops at props.
    pub worn: bool,
    /// The avatar's own head and body stop at props.
    pub body: bool,
    /// Arms and hands are kept out of props.
    pub arms: bool,
    /// Arms are kept out of the avatar's own body.
    pub arms_body: bool,
}

impl Default for CollisionSettings {
    fn default() -> Self {
        Self { worn: true, body: false, arms: false, arms_body: false }
    }
}

/// The window's place and size on the desktop, in pixels (`placement`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPlace {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    /// Whether a place has been saved at all (not before the first run).
    pub known: bool,
}

/// Which features may use the internet. With one off, Snapera makes no
/// connection for it at all; with all off it never goes online.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct OnlineSettings {
    /// Whether the person has been asked (the card at first launch).
    pub asked: bool,
    pub browse: bool,
    pub twitch: bool,
    pub youtube: bool,
    pub kick: bool,
    /// Asking GitHub whether there's a newer Snapera Live.
    pub updates: bool,
}

impl Default for OnlineSettings {
    fn default() -> Self {
        Self { asked: false, browse: true, twitch: true, youtube: true, kick: true, updates: true }
    }
}

impl OnlineSettings {
    pub fn all_off(&self) -> bool {
        !(self.browse || self.twitch || self.youtube || self.kick || self.updates)
    }
}

/// A scene's camera, lights and background (in scenes saved since 1.8).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct SceneLook {
    pub camera_distance: f32,
    pub camera_height: f32,
    pub camera_fov: f32,
    pub camera_yaw: f32,
    pub camera_pitch: f32,
    pub camera_side: f32,
    pub light_intensity: f32,
    pub light_yaw: f32,
    pub light_pitch: f32,
    pub light_color: Rgb,
    pub ambient: f32,
    pub background: Rgb,
    pub background_image: String,
}

impl Default for SceneLook {
    fn default() -> Self {
        Self::of(&OutputSettings::default(), "")
    }
}

impl SceneLook {
    pub fn of(o: &OutputSettings, background_image: &str) -> Self {
        Self {
            camera_distance: o.camera_distance,
            camera_height: o.camera_height,
            camera_fov: o.camera_fov,
            camera_yaw: o.camera_yaw,
            camera_pitch: o.camera_pitch,
            camera_side: o.camera_side,
            light_intensity: o.light_intensity,
            light_yaw: o.light_yaw,
            light_pitch: o.light_pitch,
            light_color: o.light_color,
            ambient: o.ambient,
            background: o.background,
            background_image: background_image.to_owned(),
        }
    }

    pub fn apply(&self, o: &mut OutputSettings, background_image: &mut String) {
        o.camera_distance = self.camera_distance;
        o.camera_height = self.camera_height;
        o.camera_fov = self.camera_fov;
        o.camera_yaw = self.camera_yaw;
        o.camera_pitch = self.camera_pitch;
        o.camera_side = self.camera_side;
        o.light_intensity = self.light_intensity;
        o.light_yaw = self.light_yaw;
        o.light_pitch = self.light_pitch;
        o.light_color = self.light_color;
        o.ambient = self.ambient;
        o.background = self.background;
        background_image.clone_from(&self.background_image);
    }

    pub fn of_settings(settings: &Settings) -> Self {
        Self::of(&settings.output, &settings.background_image)
    }

    pub fn apply_to(&self, settings: &mut Settings) {
        self.apply(&mut settings.output, &mut settings.background_image);
    }
}

/// The avatar a fresh install starts with (shipped in `packaging/starter`).
pub const STARTER_AVATAR: &str = "avatars/VIPE Hero 15.vrm";
/// The prop a fresh install starts with, behind the avatar.
pub const STARTER_PROP: &str = "props/Poly Pizza/Standing Desk.glb";

impl Settings {
    /// What a fresh install starts with: the starter avatar in front of the
    /// starter desk.
    pub fn starter() -> Self {
        let mut settings = Settings::default();
        settings.avatar.file = STARTER_AVATAR.into();
        settings.props.push(PropSettings {
            id: 1,
            name: "Standing Desk".into(),
            file: STARTER_PROP.into(),
            mode: PropMode::Static,
            position: [-0.456, 0.0, -7.47],
            rotation: [0.0, 180.0, 0.0],
            ..PropSettings::default()
        });
        settings
    }
}

/// Saves settings, writing a temporary file first so a crash can't corrupt them.
pub fn save(settings: &Settings) -> std::io::Result<()> {
    let path = settings_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)?;
    // The look, shared with Snapera Create.
    snapera_shared::look::save_shared(&settings.theme)
}

/// Voice lip sync and the face cutouts both decide what the mouth shows, so
/// only one is on at a time: turning one on turns the other off. Takes
/// (lip sync, cutouts) as they were and as they are now, and returns how
/// they should be. If both come on together (settings from before this
/// rule), the cutouts stay: they show the real mouth. Turning the cutouts
/// off turns lip sync back on, so the mouth isn't left with nothing moving it.
pub fn one_mouth_source(was: (bool, bool), now: (bool, bool)) -> (bool, bool) {
    if was.1 && !now.1 {
        return (true, false);
    }
    if !(now.0 && now.1) {
        return now;
    }
    let voice_new = !was.0;
    let cutouts_new = !was.1;
    if voice_new && !cutouts_new { (true, false) } else { (false, true) }
}

/// How many processor threads the tracking models use: what was chosen, or
/// (chosen 0) one. (Two were used on bigger processors before 1.20: a frame
/// took a fifth less, but the two together took twice the processor, mostly
/// waiting for each other.)
pub fn tracking_threads(chosen: u32) -> u32 {
    chosen.clamp(1, 4)
}

/// Where the output goes: one place at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputTo {
    /// Snapera Camera, the virtual webcam.
    Camera,
    /// This window, captured in OBS.
    Window,
    /// A Spout2 sender.
    Spout,
}

impl OutputSettings {
    pub fn output_to(&self) -> OutputTo {
        if self.spout {
            OutputTo::Spout
        } else if self.virtual_camera {
            OutputTo::Camera
        } else {
            OutputTo::Window
        }
    }

    pub fn send_to(&mut self, to: OutputTo) {
        self.spout = to == OutputTo::Spout;
        self.virtual_camera = to == OutputTo::Camera;
    }

    /// Keeps Spout and the virtual camera from both being on. `was` is
    /// (camera, Spout) as they were:
    /// - Spout coming on turns the camera off;
    /// - the camera coming on turns Spout off;
    /// - the background is see-through with Spout, and only with Spout
    ///   (the camera and the window need the background color to key out).
    ///
    /// The upscaler stays as chosen: all of them keep transparency now.
    /// (Up to 0.23.1 Spout switched to FSR 1 and remembered the one chosen
    /// before; one still remembered from then comes back here.)
    pub fn one_output(&mut self, was: (bool, bool)) {
        let (camera_was, _) = was;
        if self.spout && self.virtual_camera && !camera_was {
            self.spout = false;
        } else if self.spout {
            self.virtual_camera = false;
        }
        if let Some(before) = self.upscaler_before_spout.take()
            && self.upscaler == Upscaler::Fsr1
        {
            self.upscaler = before;
        }
        self.transparent = self.spout;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_that_cant_be_read_are_kept_and_the_spare_is_used() {
        let dir = std::env::temp_dir().join(format!("snapera-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        // The very first start.
        assert_eq!(read_or_recover(&path), Settings::starter());
        // A good file, signed in to Twitch.
        let mut mine = Settings { background_image: "mine.png".into(), ..Default::default() };
        mine.twitch.refresh_token = "a-sign-in".into();
        std::fs::write(&path, serde_json::to_string(&mine).unwrap()).unwrap();
        assert_eq!(read_or_recover(&path), mine);
        // Then the power goes while it's written.
        std::fs::write(&path, [0u8; 64]).unwrap();
        let back = read_or_recover(&path);
        assert_eq!(back.background_image, "mine.png");
        // Its sign-ins aren't in the spare copy.
        assert_eq!(back.twitch.refresh_token, "");
        assert!(!std::fs::read_to_string(dir.join("settings.backup.json")).unwrap().contains("a-sign-in"));
        // And the unreadable one is still there to look at.
        assert_eq!(std::fs::read(dir.join("settings.unreadable.json")).unwrap(), [0u8; 64]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_avatar_chosen_during_a_visit_has_its_own_triggers() {
        let named = |names: &[&str]| -> Vec<crate::triggers::Trigger> {
            names.iter().map(|n| crate::triggers::Trigger { name: (*n).into(), ..Default::default() }).collect()
        };
        let own = |names: &[&str]| AvatarState { triggers: Some(named(names)), ..Default::default() };
        let mut s = Settings { triggers: named(&["dance"]), ..Default::default() };
        s.avatar_states.insert("b".into(), own(&["wave"]));
        s.avatar_states.insert("c".into(), own(&["jump"]));
        // A trigger visits b, one is added meanwhile, then c is chosen.
        s.visiting = true;
        s.swap_avatar_state("avatars/a.vrm", "avatars/b.vrm");
        s.triggers = named(&["dance", "new"]);
        s.swap_avatar_state("avatars/b.vrm", "avatars/c.vrm");
        assert_eq!(s.triggers, named(&["jump"]));
        assert_eq!(s.avatar_states["b"].triggers, Some(named(&["wave"])));
        // And the first one's are all there when it's back.
        s.swap_avatar_state("avatars/c.vrm", "avatars/a.vrm");
        assert_eq!(s.triggers, named(&["dance", "new"]));
        assert_eq!(s.avatar_states["c"].triggers, Some(named(&["jump"])));
        // A visit from a visit, then back.
        for (from, to, visit) in [("a", "b", true), ("b", "c", true), ("c", "a", false)] {
            s.visiting = visit;
            s.swap_avatar_state(&format!("{from}.vrm"), &format!("{to}.vrm"));
            assert_eq!(s.triggers, named(&["dance", "new"]), "{from} to {to}");
        }
        assert_eq!(s.avatar_states["b"].triggers, Some(named(&["wave"])));
        assert_eq!(s.avatar_states["c"].triggers, Some(named(&["jump"])));
    }

    #[test]
    fn a_triggers_visit_to_another_avatar_keeps_the_triggers() {
        let trigger = |name: &str| crate::triggers::Trigger { name: name.into(), ..Default::default() };
        let mut s = Settings { triggers: vec![trigger("dance")], ..Default::default() };
        s.avatar_states.insert("b".into(), AvatarState { triggers: Some(vec![trigger("wave")]), ..Default::default() });
        // The visit: the triggers stay the first avatar's.
        s.visiting = true;
        s.swap_avatar_state("avatars/a.vrm", "avatars/b.vrm");
        assert_eq!(s.triggers[0].name, "dance");
        // Back: still its own, and the visited one's are as they were.
        s.swap_avatar_state("avatars/b.vrm", "avatars/a.vrm");
        assert_eq!(s.triggers[0].name, "dance");
        assert_eq!(s.avatar_states["b"].triggers.as_ref().unwrap()[0].name, "wave");
        // Switched by hand: each avatar's own.
        s.swap_avatar_state("avatars/a.vrm", "avatars/b.vrm");
        assert_eq!(s.triggers[0].name, "wave");
    }

    #[test]
    fn each_avatar_keeps_its_own_camera() {
        let mut s = Settings::default();
        s.output.camera_yaw = 30.0;
        s.swap_avatar_state("avatars/a.vrm", "avatars/b.vrm");
        // (One never used starts from the current camera.)
        assert_eq!(s.output.camera_yaw, 30.0);
        s.output.camera_yaw = -12.0;
        s.swap_avatar_state("avatars/b.vrm", "avatars/a.vrm");
        assert_eq!(s.output.camera_yaw, 30.0);
        s.swap_avatar_state("avatars/a.vrm", "avatars/b.vrm");
        assert_eq!(s.output.camera_yaw, -12.0);
    }

    #[test]
    fn props_are_told_apart_by_name() {
        for (name, kind) in [
            ("Gaming Mouse", PropKind::Mouse),
            ("mechanical_keyboard", PropKind::Keyboard),
            ("Adjustable Desk", PropKind::Desk),
            ("Coffee table", PropKind::Desk),
            ("Keyboard and Mouse", PropKind::Other),
            ("CRT Monitor", PropKind::Other),
            ("gaming_mouse_pad", PropKind::Other),
            ("desk-lamp", PropKind::Other),
        ] {
            assert_eq!(PropKind::from_name(name), kind, "{name}");
        }
        // The file's name counts when the prop's own doesn't say; a choice
        // made by hand beats both.
        let mut p = PropSettings {
            name: "Thing".into(),
            file: "props/desk_by_someone.glb".into(),
            ..Default::default()
        };
        assert_eq!(p.kind(), PropKind::Desk);
        p.kind = PropKind::Mouse;
        assert_eq!(p.kind(), PropKind::Mouse);
        // Mice and keyboards snap onto what's under them; a mouse slides.
        assert!(p.sticks() && p.slides());
        p.kind = PropKind::Keyboard;
        assert!(p.sticks() && !p.slides());
        p.kind = PropKind::Desk;
        assert!(!p.sticks());
        p.sticks = Some(true);
        assert!(p.sticks());
        // Nothing on the avatar itself does either.
        p.mode = PropMode::Attached;
        assert!(!p.sticks() && !p.slides());
        // Old files read as before, and nothing new is written unasked.
        assert!(!serde_json::to_string(&PropSettings::default()).unwrap().contains("kind"));
        let old: PropSettings = serde_json::from_str(r#"{"id":3,"grips":{"right":[[0,0,0],[0,0,0],[0,0,0],[0,0,0],[0,0,0]],"slides":true}}"#).unwrap();
        assert_eq!(old.grips.slides, Some(true));
    }

    #[test]
    fn hands_find_their_props() {
        let prop = |id, name: &str| PropSettings {
            id,
            name: name.into(),
            ..Default::default()
        };
        let mut s = Settings {
            props: vec![prop(1, "Desk"), prop(2, "Keyboard"), prop(3, "Mouse")],
            ..Default::default()
        };
        // The left hand on the keyboard, the right on the mouse, which
        // slides with it.
        assert_eq!(s.hands_on(), [Some(2), Some(3)]);
        assert_eq!(s.slides_with(), [None, Some(3)]);
        // Without a mouse, both on the keyboard.
        s.props[2].visible = false;
        assert_eq!(s.hands_on(), [Some(2), Some(2)]);
        assert_eq!(s.slides_with(), [None, None]);
        s.props[2].visible = true;
        // A prop's own choice comes first.
        s.props[2].hands = HandsOn::Left;
        assert_eq!(s.hands_on(), [Some(3), Some(2)]);
        assert_eq!(s.slides_with(), [Some(3), None]);
        s.props[2].hands = HandsOn::None;
        assert_eq!(s.hands_on(), [Some(2), Some(2)]);
        // A finger shape given by hand (0.29) still makes a prop slide,
        // when asked and one hand only is on it.
        s.props[2].hands = HandsOn::None;
        s.props[1].hands = HandsOn::None;
        s.props[0].grips.right = Some([[0.0; 3]; 5]);
        assert_eq!(s.slides_with(), [None, None]);
        s.props[0].grips.slides = Some(true);
        assert_eq!(s.slides_with(), [None, Some(1)]);
        s.props[0].grips.left = Some([[0.0; 3]; 5]);
        assert_eq!(s.slides_with(), [None, None]);
    }

    #[test]
    fn tracking_uses_one_thread_unless_told() {
        assert_eq!(tracking_threads(TrackingSettings::default().threads), 1);
        assert_eq!(tracking_threads(1), 1);
        assert_eq!(tracking_threads(4), 4);
        assert_eq!(tracking_threads(99), 4);
    }

    #[test]
    fn spout_and_the_camera_take_turns() {
        let mut o = OutputSettings {
            virtual_camera: true,
            upscaler: Upscaler::Dlss,
            ..Default::default()
        };
        assert_eq!(o.output_to(), OutputTo::Camera);
        // Spout on: the camera goes off, the background goes see-through,
        // and the upscaler stays.
        let was = (o.virtual_camera, o.spout);
        o.send_to(OutputTo::Spout);
        o.one_output(was);
        assert_eq!((o.spout, o.virtual_camera, o.upscaler), (true, false, Upscaler::Dlss));
        assert!(o.transparent, "Spout's background is always see-through");
        // The camera's own switch turns Spout off.
        let was = (o.virtual_camera, o.spout);
        o.virtual_camera = true;
        o.one_output(was);
        assert_eq!((o.spout, o.virtual_camera, o.upscaler), (false, true, Upscaler::Dlss));
        assert!(!o.transparent, "the camera needs the background color");
        // Spout's own switch, then the OBS window.
        let was = (o.virtual_camera, o.spout);
        o.spout = true;
        o.one_output(was);
        assert_eq!(o.output_to(), OutputTo::Spout);
        let was = (o.virtual_camera, o.spout);
        o.send_to(OutputTo::Window);
        o.one_output(was);
        assert_eq!((o.output_to(), o.upscaler, o.transparent), (OutputTo::Window, Upscaler::Dlss, false));
        // An upscaler remembered by an earlier version comes back once, if
        // FSR 1 is still what that version left; one picked since is kept.
        o.upscaler = Upscaler::Fsr1;
        o.upscaler_before_spout = Some(Upscaler::FsrSdk);
        o.one_output((o.virtual_camera, o.spout));
        assert_eq!((o.upscaler, o.upscaler_before_spout), (Upscaler::FsrSdk, None));
        o.upscaler = Upscaler::Dlss;
        o.upscaler_before_spout = Some(Upscaler::FsrSdk);
        o.one_output((o.virtual_camera, o.spout));
        assert_eq!((o.upscaler, o.upscaler_before_spout), (Upscaler::Dlss, None));
        // Nothing changing changes nothing.
        let same = o;
        o.one_output((o.virtual_camera, o.spout));
        assert_eq!(o, same);
    }

    #[test]
    fn props_cannot_carry_each_other_in_a_circle() {
        let prop = |id, on: Option<u64>| PropSettings {
            id,
            mode: if on.is_some() { PropMode::OnProp } else { PropMode::Static },
            on_prop: on.unwrap_or(0),
            ..Default::default()
        };
        // 3 is on 2, 2 is on 1.
        let props = [prop(1, None), prop(2, Some(1)), prop(3, Some(2)), prop(4, None)];
        assert!(can_attach_to_prop(&props, 4, 3));
        assert!(can_attach_to_prop(&props, 3, 4));
        assert!(!can_attach_to_prop(&props, 1, 1));
        assert!(!can_attach_to_prop(&props, 1, 2));
        assert!(!can_attach_to_prop(&props, 1, 3));
        // A prop that isn't there.
        assert!(!can_attach_to_prop(&props, 1, 9));
    }

    #[test]
    fn older_props_load_without_a_parent_prop() {
        let p: PropSettings = serde_json::from_str(r#"{"id":5,"mode":"Attached","bone":"Head"}"#).unwrap();
        assert_eq!(p.attached_to(), AttachTarget::Bone("Head".into()));
        assert!(!serde_json::to_string(&p).unwrap().contains("on_prop"));
        let mut p = p;
        p.attach(&AttachTarget::Prop(2));
        assert_eq!((p.mode, p.on_prop), (PropMode::OnProp, 2));
        let back: PropSettings = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!(back, p);
    }

    #[test]
    fn lip_sync_and_cutouts_take_turns() {
        // Turning one on turns the other off.
        assert_eq!(one_mouth_source((false, true), (true, true)), (true, false));
        assert_eq!(one_mouth_source((true, false), (true, true)), (false, true));
        // Both on in old settings: the cutouts stay.
        assert_eq!(one_mouth_source((false, false), (true, true)), (false, true));
        assert_eq!(one_mouth_source((true, true), (true, true)), (false, true));
        // Turning the cutouts off turns lip sync back on.
        assert_eq!(one_mouth_source((false, true), (false, false)), (true, false));
        // Anything else is left alone: lip sync turned off by hand stays off,
        // and so does everything at startup.
        assert_eq!(one_mouth_source((true, false), (false, false)), (false, false));
        for now in [(false, false), (true, false), (false, true)] {
            assert_eq!(one_mouth_source((false, false), now), now);
        }
    }

    #[test]
    fn round_trips_through_json() {
        let mut settings = Settings::default();
        settings.props.push(PropSettings {
            id: 3,
            name: "Desk".into(),
            file: "props/desk.glb".into(),
            ..PropSettings::default()
        });
        settings
            .pose
            .bones
            .insert("LeftHand".into(), [10.0, 0.0, -5.0]);
        let text = serde_json::to_string(&settings).expect("serialize");
        let back: Settings = serde_json::from_str(&text).expect("deserialize");
        assert_eq!(back, settings);
        assert_eq!(back.next_prop_id(), 4);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let back: Settings =
            serde_json::from_str(r#"{"output": {"fps_cap": 60}}"#).expect("deserialize");
        assert_eq!(back.output.fps_cap, 60);
        assert_eq!(back.output.width, 1280);
        assert_eq!(back.theme, ThemeSettings::default());
    }

    #[test]
    fn each_avatar_keeps_its_own_scene_and_pose() {
        let mut s = Settings::default();
        s.avatar.file = "avatars/Kaiju.vrm".into();
        s.scene.name = "Desk".into();
        s.props.push(PropSettings { id: 1, name: "Desk".into(), ..PropSettings::default() });
        s.avatar.position = [0.4, 0.0, 0.0];
        s.avatar.flipped = true;
        s.pose.arms_down = 12.0;
        let kaiju = s.clone();

        // A new avatar starts with an empty scene and the standard pose.
        s.avatar.file = "avatars/Potato.vrm".into();
        s.swap_avatar_state("avatars/Kaiju.vrm", "avatars/Potato.vrm");
        assert!(s.props.is_empty() && s.scene.name.is_empty());
        assert_eq!(s.avatar.placement(), AvatarPlacement::NEUTRAL);
        assert!(!s.avatar.flipped);
        assert_eq!(s.pose, PoseSettings::default());
        s.pose.lean = 5.0;
        s.scene.name = "Kitchen".into();

        // Going back brings everything back, and remembers the other.
        s.avatar.file = "avatars/Kaiju.vrm".into();
        s.swap_avatar_state("avatars/Potato.vrm", "avatars/Kaiju.vrm");
        assert_eq!(s.props, kaiju.props);
        assert_eq!(s.scene, kaiju.scene);
        assert_eq!(s.pose, kaiju.pose);
        assert_eq!(s.avatar.position, [0.4, 0.0, 0.0]);
        assert!(s.avatar.flipped);
        assert_eq!(s.avatar_states["Potato"].scene.name, "Kitchen");
        assert_eq!(s.avatar_states["Potato"].pose.lean, 5.0);
        // Cutouts and tracking are each avatar's own; what's about your
        // face and camera is shared.
        s.cutouts.eye_scale = 1.7;
        s.tracking.mouth_gain = 2.0;
        s.tracking.max_fps = 24;
        s.cutouts.eye_shift = [0.1, 0.2];
        s.avatar.file = "avatars/Potato.vrm".into();
        s.swap_avatar_state("avatars/Kaiju.vrm", "avatars/Potato.vrm");
        assert_ne!(s.cutouts.eye_scale, 1.7, "Potato's own");
        assert_ne!(s.tracking.mouth_gain, 2.0, "Potato's own");
        assert_eq!(s.tracking.max_fps, 24, "the camera's, shared");
        assert_eq!(s.cutouts.eye_shift, [0.1, 0.2], "your face's, shared");
        s.avatar.file = "avatars/Kaiju.vrm".into();
        s.swap_avatar_state("avatars/Potato.vrm", "avatars/Kaiju.vrm");
        assert_eq!((s.cutouts.eye_scale, s.tracking.mouth_gain), (1.7, 2.0), "Kaiju's back");
        assert!(!s.avatar_states.contains_key("Kaiju"));
        // It survives saving.
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }

    #[test]
    fn avatar_keys() {
        assert_eq!(avatar_key("avatars/Kaiju.vrm"), "Kaiju");
        assert_eq!(avatar_key("avatar.vrm"), "avatar");
        let starter = Settings::starter();
        assert_eq!(starter.avatar.file, STARTER_AVATAR);
        assert_eq!(starter.props.len(), 1);
        assert_eq!(avatar_key("avatars/My: one.v2.vrm"), "My_ one.v2");
    }

    #[test]
    fn reads_settings_from_before_the_split() {
        // Snapera 0.10 kept Create's settings in the same file.
        let old = r#"{"avatar": {"file": "avatars/Kaiju.vrm", "new_avatar": "avatars/.new.vrm"},
            "create": {"designer_options": 4, "base": {"height": 1.7}}}"#;
        let back: Settings = serde_json::from_str(old).expect("deserialize");
        assert_eq!(back.avatar.file, "avatars/Kaiju.vrm");
    }
    #[test]
    fn the_camera_lock_is_kept_and_left_out_when_off() {
        let mut s = Settings::default();
        let text = serde_json::to_string(&s.scene).unwrap();
        assert!(!text.contains("camera_locked"), "{text}");
        s.scene.camera_locked = true;
        let back: SceneSettings = serde_json::from_str(&serde_json::to_string(&s.scene).unwrap()).unwrap();
        assert!(back.camera_locked && !back.locked);
        // Older settings without it: unlocked.
        let old: SceneSettings = serde_json::from_str(r#"{"name":"Desk","locked":true}"#).unwrap();
        assert!(old.locked && !old.camera_locked);
    }

}
